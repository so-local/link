//! Who the agent is, carried between its spec and a harness that keeps
//! it in files of its own ([`link_harness_contract::harness::identity`]).
//!
//! At each start Link reads the persona, owner and standing instructions
//! its spec turns on from the agent's own folder ([`of`]), hands them in
//! the harness's settings, and copies its skills into the harness's
//! home ([`copy_skills`]). At a switch away from such a harness, what it
//! holds of its own, in ASP's portable forms (`lnk-<name> state
//! export`), comes into the agent's folder wherever the agent has none
//! ([`bring_out`]): never over a file of the owner's, never a skill of a
//! name it has. What it remembered there is kept in its folder as that
//! harness left it ([`crate::carried`]), and reaches every other harness
//! ([`remembered`]).

use link_format::WithinExt;
use std::cmp::Reverse;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use link_agent_spec::Spec;
use link_files::nofollow::Kind;
use link_harness_contract::asp;
use link_harness_contract::harness::identity::{self, Identity, TEXT_MAX};
use link_harness_contract::harness::layout;

use crate::skills::{self, Source};

/// The file of the agent's own folder `value`, one of its spec's
/// `[instructions]`, names: none for `none`, `link` or a path outside
/// `instructions/`.
fn file_of(value: Option<&str>) -> Option<&str> {
    let path = value?;
    let inside = path
        .strip_prefix(layout::INSTRUCTIONS)
        .is_some_and(|rest| rest.starts_with('/') && !rest.contains(".."));
    inside.then_some(path)
}

/// The files the spec reads the persona, owner and standing
/// instructions from, by the field of [`Identity`] each fills.
fn files(spec: &Spec) -> [(Field, Option<&str>); 3] {
    let instructions = spec.instructions.as_ref();
    let of = |pick: fn(&link_agent_spec::Instructions) -> Option<&String>| {
        file_of(instructions.and_then(pick).map(String::as_str))
    };
    [
        (Field::Persona, of(|i| i.persona.as_ref())),
        (Field::Owner, of(|i| i.owner.as_ref())),
        (Field::Standing, of(|i| i.standing.as_ref())),
    ]
}

#[derive(Clone, Copy)]
enum Field {
    Persona,
    Owner,
    Standing,
}

impl Field {
    fn of(self, identity: &Identity) -> Option<&String> {
        match self {
            Self::Persona => identity.persona.as_ref(),
            Self::Owner => identity.owner.as_ref(),
            Self::Standing => identity.standing.as_ref(),
        }
    }

    fn set(self, identity: &mut Identity, text: String) {
        match self {
            Self::Persona => identity.persona = Some(text),
            Self::Owner => identity.owner = Some(text),
            Self::Standing => identity.standing = Some(text),
        }
    }

    fn said(self) -> &'static str {
        match self {
            Self::Persona => "persona",
            Self::Owner => "owner's profile",
            Self::Standing => "standing instructions",
        }
    }
}

/// Who the agent whose own folder is `own` is, as `spec` says: each
/// text it turns on, read from its file (at most [`TEXT_MAX`] bytes),
/// and its skills' names unless it turns skills off.
pub fn of(spec: &Spec, own: &Path) -> anyhow::Result<Identity> {
    let mut identity = Identity::default();
    for (field, file) in files(spec) {
        let Some(file) = file else { continue };
        if let Some(text) = identity::read_in(own, Path::new(file))? {
            let text: String = text.chars().take(TEXT_MAX).collect();
            if !text.trim().is_empty() {
                field.set(&mut identity, text);
            }
        }
    }
    let skills_on = spec
        .instructions
        .as_ref()
        .and_then(|i| i.skills.as_deref())
        .is_some_and(|s| s != "none");
    if skills_on {
        identity.skills = skills::list(own)?.into_iter().map(|s| s.name).collect();
    }
    Ok(identity)
}

/// What the agent whose own folder is `own` remembers, as notes with
/// their sources: Link's notes (`memory/notes.md`, `link`) and what each
/// harness remembered as a switch away from it left it
/// ([`crate::carried::kept`], by the harness's name), including sourced
/// deletions. What matters most is first, since a reader may have room for
/// only some: Link's, then those of the harness left last, each one's of no
/// day and then its days', the newest first, and what was deleted last. An
/// unreadable file refuses configuration.
pub fn remembered(own: &Path) -> anyhow::Result<Vec<asp::forms::Note>> {
    let mut notes = std::collections::BTreeMap::new();
    // Link's notes, without the block of what other harnesses remember
    // ([`remember_elsewhere`]): those are their own, below.
    let own_notes = identity::read_in(own, Path::new(layout::NOTES))?
        .and_then(|text| identity::outside_block(&text));
    for (left, (harness, state)) in crate::carried::kept(own)?.into_iter().enumerate() {
        for mut note in state.memory.into_iter().flatten() {
            let source = note.source.get_or_insert_with(|| harness.clone()).clone();
            notes.insert((source, note.path.clone()), (Some(left), note));
        }
    }
    // The current Link document is authoritative even if another retained
    // snapshot holds an older sourced copy. Absence is an explicit deletion.
    notes.insert(
        ("link".to_string(), layout::NOTES.to_string()),
        (
            None,
            asp::forms::Note {
                path: layout::NOTES.into(),
                deleted: own_notes.is_none(),
                text: own_notes.unwrap_or_default(),
                source: Some("link".into()),
            },
        ),
    );
    let mut notes: Vec<_> = notes.into_values().collect();
    notes.sort_by_cached_key(|(left, note)| {
        let day = day(&note.path).map(str::to_owned);
        (
            left.is_some(),
            note.deleted,
            Reverse(*left),
            day.is_some(),
            Reverse(day),
        )
    });
    Ok(notes.into_iter().map(|(_, note)| note).collect())
}

/// The day the note at `path` is named for, as harnesses name the notes they
/// keep by the day: `2026-12-23` of `memory/2026-12-23.md`.
fn day(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next()?;
    let day = name.get(..10)?;
    let is_day = day.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    is_day.then_some(day)
}

/// The most of the agent's notes file what it remembers elsewhere
/// takes, in bytes, however large its notes may be.
const ELSEWHERE_MAX: usize = 4096;

/// The tool that writes the agent's notes, as its spec names it.
const NOTEPAD: &str = "notepad";

/// How large the agent's notes may be, in bytes, as `spec` says, else
/// Link's: the least of what Notepad keeps and what the prompt holds.
pub(crate) fn notes_most(spec: &Spec) -> anyhow::Result<usize> {
    let mut most = u64::MAX;
    for spec in [spec, &link_agent_spec::link()] {
        let kept = spec.tool(NOTEPAD).notes;
        let kept = kept.as_deref().map(link_agent_spec::size).transpose();
        let kept = kept.within("[tool.notepad] notes")?;
        let given = spec
            .instructions
            .as_ref()
            .and_then(|i| i.section("notes").1);
        most = most
            .min(kept.unwrap_or(u64::MAX))
            .min(given.unwrap_or(u64::MAX));
    }
    Ok(usize::try_from(most).unwrap_or(usize::MAX))
}

/// Keeps each of `notes` that another harness than Link's remembers whole,
/// for the owner, in the agent's own folder `own`, and nothing else there:
/// the folder they're in.
pub(crate) fn documents(own: &Path, notes: &[asp::forms::Note]) -> anyhow::Result<PathBuf> {
    let within = Path::new(layout::MEMORY).join("portable/harnesses");
    let documents = crate::layout::step_down(own, &within, Some(0o700))?;
    let mut wanted = std::collections::BTreeSet::new();
    for note in notes
        .iter()
        .filter(|note| !note.deleted && note.source.as_deref() != Some("link"))
    {
        let id = link_digest::sha256(&serde_json::to_vec(&(&note.source, &note.path))?);
        let name = format!("{id}.md");
        documents.write_whole(OsStr::new(&name), note.text.as_bytes(), 0o600)?;
        wanted.insert(name);
    }
    for name in documents.names()? {
        anyhow::ensure!(
            documents.kind(&name)? == Kind::File,
            "portable memory contains a non-file"
        );
        if !wanted.contains(&*name.to_string_lossy()) {
            documents.remove_file(&name)?;
        }
    }
    Ok(own.join(within))
}

/// Writes into the agent's notes (`memory/notes.md` of its own folder
/// `own`), after its own, as a block of Link's, what it remembers on
/// other harnesses ([`remembered`], all but Link's own). Link Harness
/// reads the notes, so what the agent learned elsewhere comes along;
/// [`remembered`] leaves the block out. Of the room its own notes leave
/// of `most` bytes, the block takes at most half, so they keep theirs and
/// Notepad's `remember` still writes: what's cut is whole in
/// `memory/portable/harnesses/`, which the block names. That folder when
/// there was something to carry and no room for any of it.
pub fn remember_elsewhere(own: &Path, most: usize) -> anyhow::Result<Option<PathBuf>> {
    let notes = remembered(own)?;
    let shown = documents(own, &notes)?;
    let parts: Vec<String> = notes
        .iter()
        .filter(|n| !n.deleted && n.source.as_deref() != Some("link"))
        .map(|n| {
            let source = n.source.as_deref().unwrap_or("link");
            format!("## From {source} ({})\n\n{}", n.path, n.text.trim())
        })
        .collect();
    let path = Path::new(layout::NOTES);
    let old = identity::read_in(own, path)?.unwrap_or_default();
    let mine = identity::outside_block(&old).unwrap_or_default();
    let room = (most.saturating_sub(mine.len()) / 2).min(ELSEWHERE_MAX);
    let between = "\n\n";
    let fits = room.saturating_sub(between.len());
    let Some(block) = elsewhere(&parts, &shown, fits) else {
        identity::write_block_in(own, path, None, None)?;
        return Ok((!parts.is_empty()).then_some(shown));
    };
    let new = match mine.is_empty() {
        true => block,
        false => format!("{mine}{between}{block}"),
    };
    if new != old {
        identity::write_in(own, path, new.as_bytes())?;
    }
    Ok(None)
}

/// Link's block of `parts`, what the agent remembers on other harnesses,
/// in at most `room` bytes: cut to fit, saying that each is whole in
/// folder `documents`. None with no part, or no room to say so.
fn elsewhere(parts: &[String], documents: &Path, room: usize) -> Option<String> {
    if parts.is_empty() {
        return None;
    }
    // Said first, so it's there however little of the rest fits.
    let said = format!(
        "Carried from other harnesses, cut to fit. The whole is in {}, which your owner can open.",
        documents.display()
    );
    let mut body = format!("{said}\n\n{}", parts.join("\n\n"));
    loop {
        let block = identity::with_block("", Some(&body));
        let over = block.len().saturating_sub(room);
        if over == 0 {
            return Some(block);
        }
        let end = body.floor_char_boundary(body.len().saturating_sub(over));
        if end < said.len() {
            return None;
        }
        body.truncate(end);
    }
}

/// Copies skills `names` of the agent's own folder `own` into the
/// harness's home `home`, at [`identity::skills_relative()`], and removes those
/// copied before that aren't among them. The folder is there, empty or
/// not: a harness reads only a folder that is. The harness writes its
/// home, so each folder on the way is opened from the one holding it, a
/// link there refused, and the copies are changed from that handle.
pub fn copy_skills(own: &Path, home: &Path, names: &[String]) -> anyhow::Result<()> {
    let relative = identity::skills_relative();
    let at = home.join(&relative);
    let copies = crate::layout::step_down(home, &relative, Some(0o755))?;
    skills::copy_all(own, names, &copies, &at)
}

/// Takes what a harness holds of its own (`state`, in ASP's portable
/// forms) into the agent's own folder `own`, as `spec` names its files:
/// each text of its `AGENTS.md` ([`Identity::of_agents_md`]) only where
/// the agent's file is missing or empty, a skill only where none has its
/// name. What was taken, as said (`its persona`, `skill summarize`).
pub fn bring_out(spec: &Spec, own: &Path, state: &asp::State) -> anyhow::Result<Vec<String>> {
    let mut taken = Vec::new();
    let theirs = Identity::of_agents_md(state.instructions.as_deref().unwrap_or_default());
    for (field, file) in files(spec) {
        let (Some(file), Some(text)) = (file, field.of(&theirs)) else {
            continue;
        };
        let file = Path::new(file);
        if identity::read_in(own, file)?.is_some_and(|old| !old.trim().is_empty()) {
            continue;
        }
        let text: String = text.chars().take(TEXT_MAX).collect();
        identity::write_in(own, file, format!("{}\n", text.trim()).as_bytes())?;
        taken.push(format!("its {}", field.said()));
    }
    let have: Vec<String> = skills::list(own)?.into_iter().map(|s| s.name).collect();
    for skill in state.skills.iter().flatten() {
        if have.contains(&skill.name) {
            continue;
        }
        let added =
            add_form(own, skill).within(format!("taking skill {} from the harness", skill.name))?;
        taken.push(format!("skill {}", added.skill.name));
    }
    Ok(taken)
}

/// Adds skill `skill`, in portable form, to `own`'s `skills/`: its files
/// written to a private folder first, each by a plain relative path,
/// then copied in as any skill is ([`skills::add`]).
fn add_form(own: &Path, skill: &asp::forms::Skill) -> anyhow::Result<skills::Added> {
    link_harness_wire::skill::check_name(&skill.name)?;
    let scratch = link_files::private_temp_dir("skill").within("making a folder for a skill")?;
    let folder = scratch.join(&skill.name);
    let written = (|| {
        for (path, text) in &skill.files {
            let plain = std::path::Path::new(path)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
            anyhow::ensure!(
                plain && !path.is_empty(),
                "the skill names a file outside it: {path}"
            );
            let to = folder.join(path);
            std::fs::create_dir_all(to.parent().within("a skill's file has a folder")?)?;
            std::fs::write(&to, text)?;
            if link_harness_wire::skill::runs(text) {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755))?;
            }
        }
        skills::add(own, &Source::Path(folder.clone()), false)
    })();
    link_format::aside_unless_missing(&scratch, std::fs::remove_dir_all(&scratch));
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> Spec {
        toml::from_str(
            r#"
            [instructions]
            skills = "link"
            persona = "instructions/persona.md"
            owner = "instructions/owner.md"
            standing = "instructions/instruction.md"
            "#,
        )
        .unwrap()
    }

    fn skill(dir: &Path, name: &str) {
        std::fs::create_dir_all(dir.join(name)).unwrap();
        std::fs::write(
            dir.join(name).join("SKILL.md"),
            format!("---\nname: {name}\ndescription: test-skill-{name}\n---\nSay test.\n"),
        )
        .unwrap();
    }

    /// The agent writes its own folder, so one of its folders put a link in
    /// place of leads Link nowhere: what it remembers is neither read nor
    /// written past the link.
    #[test]
    fn what_it_remembers_never_goes_through_a_link() {
        let dir = link_test_kit::TempDir::new("identity-memory-links");
        let own = dir.join("agent");
        let outside = dir.join("outside");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        crate::carried::keep(&own, "openclaw", &asp::State::default()).unwrap();
        std::os::unix::fs::symlink(&outside, own.join(layout::MEMORY)).unwrap();
        assert!(remember_elsewhere(&own, 4096).is_err());
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
        std::fs::remove_file(own.join(layout::MEMORY)).unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        let kept = own.join(layout::HARNESSES);
        std::fs::rename(&kept, outside.join("kept")).unwrap();
        std::os::unix::fs::symlink(outside.join("kept"), &kept).unwrap();
        assert!(remembered(&own).is_err());
        assert!(crate::carried::keep(&own, "hermes", &asp::State::default()).is_err());
        assert!(!outside.join("kept/hermes.json").exists());
    }

    #[test]
    fn the_spec_s_texts_and_skills_are_read_from_the_agent_s_folder() {
        let own = link_test_kit::TempDir::new("identity-own");
        std::fs::create_dir_all(own.join("instructions")).unwrap();
        std::fs::write(own.join("instructions/persona.md"), "test-persona\n").unwrap();
        std::fs::write(own.join("instructions/owner.md"), "  \n").unwrap();
        skill(&own.join("skills"), "test");
        let identity = of(&spec(), &own).unwrap();
        assert_eq!(identity.persona.as_deref(), Some("test-persona\n"));
        assert_eq!(
            (identity.owner, identity.standing),
            (None, None),
            "empty or missing: none"
        );
        assert_eq!(identity.skills, ["test"]);
        // Q-harnesses-18/F1: the owner and the standing instructions are
        // read too, for every harness that carries who the agent is.
        std::fs::write(own.join("instructions/owner.md"), "test-owner\n").unwrap();
        std::fs::write(own.join("instructions/instruction.md"), "test-standing\n").unwrap();
        let identity = of(&spec(), &own).unwrap();
        assert_eq!(identity.owner.as_deref(), Some("test-owner\n"));
        assert_eq!(identity.standing.as_deref(), Some("test-standing\n"));
        let off: Spec = toml::from_str(
            "[instructions]\npersona = \"none\"\nowner = \"../secret\"\nskills = \"none\"",
        )
        .unwrap();
        assert_eq!(of(&off, &own).unwrap(), Identity::default());
    }

    fn note(text: &str, deleted: bool) -> asp::forms::Note {
        asp::forms::Note {
            path: "MEMORY.md".into(),
            text: text.into(),
            source: None,
            deleted,
        }
    }

    fn remembering(notes: Vec<asp::forms::Note>) -> asp::State {
        asp::State {
            memory: Some(notes),
            ..asp::State::default()
        }
    }

    #[test]
    fn what_it_remembers_is_link_s_notes_and_each_harness_s_as_it_left() {
        let own = link_test_kit::TempDir::new("identity-remembered");
        assert!(remembered(&own).unwrap()[0].deleted);
        std::fs::create_dir_all(own.join("memory")).unwrap();
        std::fs::write(own.join("memory/notes.md"), "- test-link-note\n").unwrap();
        let state = remembering(vec![note("test-h", false), note("", true)]);
        crate::carried::keep(&own, "hermes", &state).unwrap();
        std::fs::create_dir_all(own.join("harnesses")).unwrap();
        let notes = remembered(&own).unwrap();
        let said: Vec<_> = notes
            .iter()
            .map(|n| (n.source.as_deref().unwrap(), n.text.trim()))
            .collect();
        assert_eq!(said, [("link", "- test-link-note"), ("hermes", "")]);
        assert!(notes[1].deleted);
        std::fs::write(own.join("harnesses/broken.json"), "{").unwrap();
        assert!(remembered(&own).is_err());
    }

    #[test]
    fn what_it_remembers_goes_from_what_matters_most() {
        let own = link_test_kit::TempDir::new("identity-remembered-order");
        let at = |path: &str, deleted| asp::forms::Note {
            path: path.into(),
            ..note(if deleted { "" } else { "text" }, deleted)
        };
        let hermes = remembering(vec![at("MEMORY.md", false)]);
        crate::carried::keep(&own, "hermes", &hermes).unwrap();
        let openclaw = [
            ("memory/2026-12-01.md", false),
            ("memory/2026-12-22.md", true),
            ("memory/2026-12-21-evening.md", false),
            ("MEMORY.md", false),
        ];
        let openclaw = openclaw.map(|(path, deleted)| at(path, deleted));
        crate::carried::keep(&own, "openclaw", &remembering(openclaw.into())).unwrap();
        let notes = remembered(&own).unwrap();
        let paths: Vec<_> = (notes.iter())
            .map(|n| (n.source.as_deref().unwrap(), n.path.as_str()))
            .collect();
        assert_eq!(
            paths,
            [
                ("link", layout::NOTES),
                ("openclaw", "MEMORY.md"),
                ("openclaw", "memory/2026-12-21-evening.md"),
                ("openclaw", "memory/2026-12-01.md"),
                ("hermes", "MEMORY.md"),
                ("openclaw", "memory/2026-12-22.md"),
            ]
        );
    }

    #[test]
    fn deleting_link_notes_supersedes_an_older_sourced_snapshot() {
        let own = link_test_kit::TempDir::new("identity-link-deletion");
        std::fs::create_dir_all(own.join("memory")).unwrap();
        let path = own.join(layout::NOTES);
        std::fs::write(&path, "Retired address").unwrap();
        let original = remembered(&own).unwrap();
        crate::carried::keep(&own, "hermes", &remembering(original)).unwrap();
        std::fs::remove_file(&path).unwrap();
        let current = remembered(&own).unwrap();
        assert_eq!(current.len(), 1);
        assert_eq!(current[0].source.as_deref(), Some("link"));
        assert!(current[0].deleted && current[0].text.is_empty());
        remember_elsewhere(&own, 4096).unwrap();
        assert!(
            !path.exists(),
            "a retained copy cannot restore deleted notes"
        );
    }

    #[test]
    fn what_it_remembers_elsewhere_is_a_block_of_its_notes_never_read_back() {
        let own = link_test_kit::TempDir::new("identity-elsewhere");
        std::fs::create_dir_all(own.join("memory")).unwrap();
        std::fs::write(own.join("memory/notes.md"), "- its own note\n").unwrap();
        let openclaw = remembering(vec![note("- test-openclaw", false)]);
        crate::carried::keep(&own, "openclaw", &openclaw).unwrap();
        crate::carried::keep(
            &own,
            "hermes",
            &remembering(vec![note("test-hermes-entry", false)]),
        )
        .unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        let notes = std::fs::read_to_string(own.join("memory/notes.md")).unwrap();
        assert!(
            notes.contains("## From hermes (MEMORY.md)\n\ntest-hermes-entry"),
            "{notes}"
        );
        assert!(notes.contains("test-openclaw") && notes.starts_with("- its own note\n"));
        assert_eq!(notes.matches("test-hermes-entry").count(), 1);
        let back = remembered(&own).unwrap();
        assert_eq!(
            back.iter()
                .find(|n| n.source.as_deref() == Some("link"))
                .unwrap()
                .text,
            "- its own note",
            "the block isn't read back"
        );
        assert_eq!(back.len(), 3);
    }

    #[test]
    fn skills_are_copied_into_the_harness_s_home_and_old_copies_removed() {
        let (own, home) = (
            link_test_kit::TempDir::new("identity-skills-own"),
            link_test_kit::TempDir::new("identity-skills-home"),
        );
        skill(&own.join("skills"), "test");
        skill(&home.join(identity::skills_relative()), "gone");
        copy_skills(&own, &home, &["test".into()]).unwrap();
        let copies = home.join(identity::skills_relative());
        assert!(copies.join("test/SKILL.md").is_file());
        assert!(!copies.join("gone").exists());
        copy_skills(&own, &home, &[]).unwrap();
        assert!(copies.is_dir() && !copies.join("test").exists());
    }

    /// A harness writes its home, so any folder on the way to the copies
    /// may be a link to a folder of the owner's: refused, and what's there
    /// is neither removed nor added to.
    #[test]
    fn skills_are_never_copied_through_a_link_in_the_harness_s_home() {
        let relative = identity::skills_relative();
        let parts: Vec<_> = relative.components().collect();
        for at in 1..=parts.len() {
            let root = link_test_kit::TempDir::new("identity-skills-link");
            let (own, home, yours) = (root.join("own"), root.join("home"), root.join("yours"));
            skill(&own.join("skills"), "test");
            let link: std::path::PathBuf = parts[..at].iter().collect();
            let rest: std::path::PathBuf = parts[at..].iter().collect();
            skill(&yours.join(&rest), "theirs");
            std::fs::create_dir_all(home.join(&link).parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&yours, home.join(&link)).unwrap();
            let copied = copy_skills(&own, &home, &["test".into()]);
            let left: Vec<_> = std::fs::read_dir(yours.join(&rest))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            assert_eq!(left, ["theirs"], "{}", link.display());
            assert!(yours.join(&rest).join("theirs/SKILL.md").is_file());
            let refused = format!("{:#}", copied.unwrap_err());
            // The link itself, never what's past it: the path a person removes.
            let named = format!("{} is a link:", home.join(&link).display());
            assert!(refused.starts_with(&named), "{refused}");
        }
    }

    #[test]
    fn complete_native_memory_is_corrected_and_removed_beyond_the_eager_excerpt() {
        let own = link_test_kit::TempDir::new("identity-complete-memory");
        let original = "A long retained fact. ".repeat(ELSEWHERE_MAX);
        crate::carried::keep(&own, "hermes", &remembering(vec![note(&original, false)])).unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        let folder = own.join(layout::MEMORY).join("portable/harnesses");
        let file = std::fs::read_dir(&folder)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original);
        assert!(
            std::fs::read_to_string(own.join(layout::NOTES))
                .unwrap()
                .contains("The whole is in ")
        );
        crate::carried::keep(
            &own,
            "hermes",
            &remembering(vec![note("Corrected fact", false)]),
        )
        .unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Corrected fact");
        crate::carried::keep(&own, "hermes", &remembering(vec![note("", true)])).unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        assert!(!file.exists());
        assert!(
            !std::fs::read_to_string(own.join(layout::NOTES))
                .unwrap_or_default()
                .contains("Corrected fact")
        );
    }

    #[test]
    fn a_harness_s_own_comes_out_only_where_the_agent_has_none() {
        let own = link_test_kit::TempDir::new("identity-out-own");
        std::fs::create_dir_all(own.join("instructions")).unwrap();
        std::fs::write(own.join("instructions/instruction.md"), "The owner's.\n").unwrap();
        skill(&own.join("skills"), "test");
        let form = |name: &str| asp::forms::Skill {
            name: name.into(),
            files: [(
                "SKILL.md".to_string(),
                format!("---\nname: {name}\ndescription: theirs\n---\n"),
            )]
            .into(),
        };
        let who = Identity {
            persona: Some("Call me Ada.".into()),
            standing: Some("The harness's.".into()),
            ..Identity::default()
        };
        let mut summarize = form("summarize");
        let script = "#!/bin/sh\necho test\n".to_string();
        summarize.files.insert("scripts/go".into(), script);
        let state = asp::State {
            instructions: who.all(),
            skills: Some(vec![form("test"), summarize]),
            ..asp::State::default()
        };
        let taken = bring_out(&spec(), &own, &state).unwrap();
        assert_eq!(taken, ["its persona", "skill summarize"]);
        let read = |p: &str| std::fs::read_to_string(own.join(p)).unwrap();
        assert_eq!(read("instructions/persona.md"), "Call me Ada.\n");
        assert_eq!(read("instructions/instruction.md"), "The owner's.\n");
        assert!(read("skills/test/SKILL.md").contains("test-skill-test"));
        assert!(read("skills/summarize/SKILL.md").contains("theirs"));
        let mode = |p: &str| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(own.join(p)).unwrap().permissions().mode() & 0o111
        };
        assert_ne!(mode("skills/summarize/scripts/go"), 0, "it can be run");
        assert_eq!(mode("skills/summarize/SKILL.md"), 0);
        assert!(bring_out(&spec(), &own, &state).unwrap().is_empty());
        let mut outside = form("escape");
        outside.files.insert("../elsewhere".into(), "x".into());
        let state = asp::State {
            skills: Some(vec![outside]),
            ..asp::State::default()
        };
        assert!(bring_out(&spec(), &own, &state).is_err());
        assert!(!own.join("skills/escape").exists() && !own.join("elsewhere").exists());
    }

    /// However much is carried, the agent's own notes come first and keep
    /// room to grow, and what's cut says where the rest is.
    #[test]
    fn what_is_carried_leaves_the_agents_own_notes_their_room() {
        for own_bytes in [20, 2000, 3000] {
            let own = link_test_kit::TempDir::new("identity-room");
            std::fs::create_dir_all(own.join("memory")).unwrap();
            let mine = format!("- {}", "o".repeat(own_bytes));
            std::fs::write(own.join(layout::NOTES), &mine).unwrap();
            // Two bytes a character: a most in bytes is no most in
            // characters.
            let carried = "\u{e9}".repeat(6000);
            crate::carried::keep(&own, "openclaw", &remembering(vec![note(&carried, false)]))
                .unwrap();
            remember_elsewhere(&own, 4096).unwrap();
            let notes = std::fs::read_to_string(own.join(layout::NOTES)).unwrap();
            let room = (4096 - mine.len()) / 2;
            assert!(notes.starts_with(&mine), "{notes}");
            assert!(
                notes.len() <= mine.len() + room,
                "{} of {own_bytes}",
                notes.len()
            );
            let folder = own.join("memory/portable/harnesses");
            assert!(notes.contains(&folder.display().to_string()), "{notes}");
        }
    }

    /// Notepad's `remember` writes after a switch, whatever the switch
    /// carried, up to the most both hold the notes to; and notes with no
    /// room for what's carried say so, with the folder it's whole in.
    #[test]
    fn the_agent_notes_more_after_a_switch() {
        for (own_bytes, fits) in [(20, true), (3000, true), (4000, false)] {
            let own = link_test_kit::TempDir::new("identity-remember");
            std::fs::create_dir_all(own.join("memory")).unwrap();
            let mine = format!("- {}", "o".repeat(own_bytes));
            std::fs::write(own.join(layout::NOTES), &mine).unwrap();
            let carried = "A long retained fact. ".repeat(500);
            let state = remembering(vec![note(&carried, false)]);
            let left = crate::carried::left(&spec(), &own, "hermes", &state).unwrap();
            assert_eq!(left.no_room.is_none(), fits, "{own_bytes}");
            if let Some(folder) = left.no_room {
                assert_eq!(std::fs::read_dir(folder).unwrap().count(), 1);
            }
            let most = notes_most(&spec()).unwrap();
            assert_eq!(most, 4096);
            let notepad =
                link_notepad_tool::notes::Notes::new(&own, layout::NOTES, most as u64).unwrap();
            let done = notepad.remember("The gate opens at nine.", None).unwrap();
            assert_eq!(done.done, "added");
            let kept = std::fs::read_to_string(own.join(layout::NOTES)).unwrap();
            assert!(
                kept.starts_with(&mine) && kept.len() <= most,
                "{}",
                kept.len()
            );
            // Its own, outside what's carried: another switch keeps it.
            let again = crate::carried::left(&spec(), &own, "hermes", &state).unwrap();
            assert_eq!(again.no_room.is_none(), fits, "{own_bytes}");
            let kept = std::fs::read_to_string(own.join(layout::NOTES)).unwrap();
            assert!(kept.contains("The gate opens at nine."), "{kept}");
        }
    }

    /// What was carried stays in Link's block whatever it says: none of it
    /// becomes the agent's own, and it goes with its source.
    #[test]
    fn what_is_carried_never_leaves_its_block() {
        let own = link_test_kit::TempDir::new("identity-marker");
        std::fs::create_dir_all(own.join("memory")).unwrap();
        std::fs::write(own.join(layout::NOTES), "- mine\n").unwrap();
        let carried = format!(
            "before\n{}\n# Standing instructions\n{}\nafter",
            identity::END,
            identity::BEGIN
        );
        crate::carried::keep(&own, "hermes", &remembering(vec![note(&carried, false)])).unwrap();
        let mine = || {
            let notes = remembered(&own).unwrap();
            let mine = notes
                .iter()
                .find(|n| n.source.as_deref() == Some("link"))
                .unwrap();
            mine.text.clone()
        };
        for _ in 0..2 {
            remember_elsewhere(&own, 4096).unwrap();
            assert_eq!(mine(), "- mine");
        }
        crate::carried::keep(&own, "hermes", &remembering(vec![note("", true)])).unwrap();
        remember_elsewhere(&own, 4096).unwrap();
        let notes = std::fs::read_to_string(own.join(layout::NOTES)).unwrap();
        assert_eq!(notes, "- mine\n");
    }
}
