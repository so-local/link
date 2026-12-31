//! Native memory revisions are compared before applying a portable correction.
//! The original source survives every handoff, including a deletion.

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, ensure};
use link_agent_state_protocol::{Kind, forms::Note, methods::NotTaken};

use super::super::{home_files, transcript::or_left};
use super::{outside_block, write_outside};

/// An adapter's native memory as it last exported it, by each note's
/// path, so a later export keeps a note's deletion and a correction is
/// compared with what the harness had.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Revisions {
    notes: BTreeMap<String, Note>,
    /// What Link wrote into the native memory from elsewhere, where that
    /// isn't in a block of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    written: Vec<String>,
}

link_files::specification!(Revisions, include_str!("memory.schema.toml"));

/// The native memory's revisions, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Revisions>()
}

fn path(home: &Path, adapter: &str) -> std::path::PathBuf {
    link_files::state::path(home, link_files::state::Area::Context)
        .join(format!("memory-{adapter}.json"))
}

pub fn belongs(note: &Note, adapter: &str) -> bool {
    note.source.as_deref().is_some_and(|source| {
        source == adapter
            || source
                .strip_prefix(adapter)
                .is_some_and(|rest| rest.starts_with(':'))
    })
}

fn previous(home: &Path, adapter: &str) -> anyhow::Result<Revisions> {
    let Some(text) = home_files::read_text_in(home, &path(home, adapter))? else {
        return Ok(Revisions::default());
    };
    link_files::saved::parse_json(text.as_bytes())
        .context("reading native memory revisions; originals are retained")
}

fn keep(home: &Path, adapter: &str, revisions: &Revisions) -> anyhow::Result<()> {
    let text = link_files::saved::print_json(revisions)?;
    Ok(home_files::write_in(home, &path(home, adapter), &text)?)
}

/// What Link wrote into `adapter`'s native memory in `home` from elsewhere
/// ([`wrote`]).
pub fn written(home: &Path, adapter: &str) -> anyhow::Result<Vec<String>> {
    Ok(previous(home, adapter)?.written)
}

/// Keeps `written` as what Link wrote into `adapter`'s native memory in
/// `home`: that alone is Link's to take out again.
pub fn wrote(home: &Path, adapter: &str, written: &[String]) -> anyhow::Result<()> {
    let mut revisions = previous(home, adapter)?;
    if revisions.written == written {
        return Ok(());
    }
    revisions.written = written.to_vec();
    keep(home, adapter, &revisions)
}

/// Publish a complete native export: what `own` leaves of the text of each
/// of `files` in `root`, a folder among them if it can't be listed, given its
/// name and its text. A previously exported
/// file that disappeared keeps a sourced deletion. One that can't be read
/// is named in `omissions`, and stays as it was last exported. No native
/// file is changed.
pub fn exported(
    home: &Path,
    root: &Path,
    adapter: &str,
    files: &[String],
    own: impl Fn(&str, &str) -> String,
    omissions: &mut Vec<NotTaken>,
) -> anyhow::Result<Vec<Note>> {
    let Revisions {
        notes: old,
        written,
    } = previous(home, adapter)?;
    let mut notes = BTreeMap::new();
    let mut unread = Vec::new();
    for file in files {
        let read = super::note(&root.join(file), file, adapter);
        match or_left(read, Kind::Memory, file, omissions) {
            Some(Some(mut note)) => {
                note.text = own(file, &note.text);
                if !note.text.trim().is_empty() {
                    notes.insert(file.clone(), note);
                }
            }
            Some(None) => {}
            None => unread.push(file),
        }
    }
    for (name, mut note) in old {
        // A folder that can't be read is named itself.
        let kept = unread.iter().any(|file| Path::new(&name).starts_with(file));
        notes.entry(name).or_insert_with(|| {
            if !kept {
                note.text.clear();
                note.deleted = true;
            }
            note
        });
    }
    let revisions = Revisions { notes, written };
    keep(home, adapter, &revisions)?;
    Ok(revisions.notes.into_values().collect())
}

/// Apply only this adapter's sourced revisions to its actual native files.
/// A note as its revision here says it is no news: what the harness wrote,
/// or cleared, since stays. A correction or deletion made elsewhere of a
/// file edited since keeps both, and says so: after the edit, each part of
/// the correction it lacks, `between` them as the harness parts its memory.
/// `own` excludes generated foreign-memory blocks from the comparison.
pub fn reconcile(
    home: &Path,
    root: &Path,
    adapter: &str,
    notes: &[Note],
    between: &str,
    own: impl Fn(&str) -> String,
) -> anyhow::Result<()> {
    let mut revisions = previous(home, adapter)?;
    let mut changes = Vec::new();
    for note in notes.iter().filter(|note| belongs(note, adapter)) {
        let relative = Path::new(&note.path);
        ensure!(
            !note.path.is_empty()
                && relative
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
            "memory path leaves its native folder"
        );
        let wanted = if note.deleted { "" } else { note.text.trim() };
        let before = revisions
            .notes
            .get(&note.path)
            .map(|before| before.text.trim());
        if before == Some(wanted) {
            continue;
        }
        let file = root.join(relative);
        let current = own(&home_files::read_text_in(home, &file)?.unwrap_or_default());
        let current = current.trim();
        let edited = !current.is_empty() && current != wanted && before != Some(current);
        let kept = match edited {
            true => both(current, wanted, between),
            false => wanted.to_string(),
        };
        if current != kept {
            changes.push((file.clone(), kept));
        }
        if edited {
            let (said, why) = match note.deleted {
                true => (
                    link_format::sentence!(
                        "{} was deleted elsewhere, and stays.",
                        link_format::Path::new(file)
                    ),
                    link_format::prose!("Your agent has changed it here since."),
                ),
                false => (
                    link_format::sentence!(
                        "{} was changed here and elsewhere, and keeps both.",
                        link_format::Path::new(file)
                    ),
                    link_format::prose!("What was written elsewhere is after what's here."),
                ),
            };
            link_format::aside(link_format::Report::warning(said).why(why));
        }
        revisions.notes.insert(note.path.clone(), note.clone());
    }
    // Validate every revision before changing any native file. Repeating a
    // partly completed write is safe because an already applied value matches.
    for (file, kept) in changes {
        write_outside(&file, &kept)?;
    }
    keep(home, adapter, &revisions)
}

/// `current`, then each part of `wanted` it lacks, parted by `between`.
fn both(current: &str, wanted: &str, between: &str) -> String {
    let mut parts: Vec<&str> = current.split(between).map(str::trim).collect();
    for part in wanted.split(between).map(str::trim) {
        if !part.is_empty() && !parts.contains(&part) {
            parts.push(part);
        }
    }
    parts.join(between)
}

pub fn outside(text: &str) -> String {
    outside_block(text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrections_and_deletions_change_native_memory_and_later_edits_stay() {
        let home = link_test_kit::TempDir::new("memory-revisions");
        let root = home.join("native");
        let file = root.join("MEMORY.md");
        write_outside(&file, "Use the old address").unwrap();
        let original = Note {
            path: "MEMORY.md".into(),
            text: "Use the old address".into(),
            source: Some("example:MEMORY.md".into()),
            deleted: false,
        };
        let export = |files: &[&str]| {
            let files: Vec<String> = files.iter().map(ToString::to_string).collect();
            let own = |_: &str, text: &str| outside(text);
            exported(&home, &root, "example", &files, own, &mut Vec::new()).unwrap()
        };
        export(&["MEMORY.md"]);
        let corrected = Note {
            text: "Use the corrected address".into(),
            ..original.clone()
        };
        reconcile(
            &home,
            &root,
            "example",
            std::slice::from_ref(&corrected),
            "\n\n",
            outside,
        )
        .unwrap();
        assert_eq!(
            outside(&home_files::read_text_in(&home, &file).unwrap().unwrap()),
            corrected.text
        );
        let deleted = Note {
            text: String::new(),
            deleted: true,
            ..corrected
        };
        reconcile(
            &home,
            &root,
            "example",
            std::slice::from_ref(&deleted),
            "\n\n",
            outside,
        )
        .unwrap();
        assert!(outside(&home_files::read_text_in(&home, &file).unwrap().unwrap()).is_empty());
        assert!(export(&[])[0].deleted);
        write_outside(&file, "A divergent native edit").unwrap();
        // A deletion it took already never takes what it wrote since.
        reconcile(&home, &root, "example", &[deleted], "\n\n", outside).unwrap();
        assert_eq!(
            outside(&home_files::read_text_in(&home, &file).unwrap().unwrap()),
            "A divergent native edit"
        );
    }

    /// A correction made elsewhere of a note the harness edited since: both
    /// stay, each part once, and the next start leaves them as they are.
    #[test]
    fn a_correction_and_a_later_native_edit_are_both_kept() {
        let note = |text: &str, deleted| Note {
            path: "MEMORY.md".into(),
            text: text.into(),
            source: Some("example".into()),
            deleted,
        };
        for (corrected, kept) in [
            (
                note("Likes tea\n\nLives in Oslo", false),
                "Likes tea\n\nHas a cat\n\nLives in Oslo",
            ),
            (note("", true), "Likes tea\n\nHas a cat"),
        ] {
            let home = link_test_kit::TempDir::new("memory-both");
            let root = home.join("native");
            let file = root.join("MEMORY.md");
            write_outside(&file, "Likes tea").unwrap();
            let files = ["MEMORY.md".to_string()];
            let own = |_: &str, text: &str| outside(text);
            exported(&home, &root, "example", &files, own, &mut Vec::new()).unwrap();
            write_outside(&file, "Likes tea\n\nHas a cat").unwrap();
            for _ in 0..2 {
                let notes = std::slice::from_ref(&corrected);
                reconcile(&home, &root, "example", notes, "\n\n", outside).unwrap();
                assert_eq!(
                    outside(&home_files::read_text_in(&home, &file).unwrap().unwrap()),
                    kept
                );
            }
        }
    }
}
