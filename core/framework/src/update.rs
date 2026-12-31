//! Cached release guidance. User commands never wait for a network check.

use crate::{
    release::advisories::Advisory,
    upgrades::{Level, NOTES, Notes, Notice, POLICY, ReleaseNotes},
};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

/// The existing opt-out for notices that policy allows to be quieted.
pub const OFF: &str = "LNK_UPDATE_NOTICE";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seen {
    #[serde(default)]
    pub checked: u64,
    /// The latest release each source of them offered, by where it is: only
    /// the one in use is heeded.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub releases: BTreeMap<String, Latest>,
    #[serde(default)]
    pub told_at: u64,
    #[serde(default)]
    pub advisories_told_at: BTreeMap<String, u64>,
    /// The release whose notes were last shown, or that `lnk upgrade`
    /// upgraded from ([`upgrading_from`]): the new release shows the notes
    /// of every release after it, once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noted: Option<link_version::Version>,
}

/// What a source offered: its latest release, the newest it ever did,
/// and that one's advisories affecting this release.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Latest {
    pub latest: link_version::Version,
    pub newest: link_version::Version,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advisories: Vec<Advisory>,
}

link_files::specification!(Seen, include_str!("update.schema.toml"));

/// What an upgrade converts of the update notice's file.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Seen>()
}

/// The file of what this machine has seen of releases.
pub fn file() -> anyhow::Result<PathBuf> {
    link_files::layout::Hidden::Update.try_path()
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
/// What this machine has seen of releases: nothing yet when its file is
/// missing. It's a cache the next check fills, so one that can't be read
/// is said, and written anew at once.
fn load() -> Seen {
    match file().and_then(|file| load_from(&file)) {
        Ok(seen) => seen,
        Err(err) => {
            use link_format::{Note, Sentence, aside};
            aside(Note(Sentence::adopt(&format!(
                "lnk forgot what it saw of releases until its next check: {}",
                link_format::clean(&format!("{err:#}"))
            ))));
            let seen = Seen::default();
            save(&seen);
            seen
        }
    }
}

/// [`load`] of the file at `path`: its error where it can't be read.
fn load_from(path: &std::path::Path) -> anyhow::Result<Seen> {
    let Some(read) =
        link_files::fs::read_control_optional(path, link_spec::MAX_BYTES, "an update cache's")?
    else {
        return Ok(Seen::default());
    };
    link_files::saved::parse_json(read.text.as_bytes())
        .with_context(|| format!("reading {}", path.display()))
}
/// Whether `seen` was saved: why it wasn't is said.
fn save(seen: &Seen) -> bool {
    let saved = link_files::saved::print_json(seen)
        .and_then(|bytes| Ok(link_files::write_private(&file()?, &bytes)?));
    let made = saved.is_ok();
    link_format::Reported::reported(saved, "save what lnk saw of releases");
    made
}

/// Pure scheduling, with a caller-owned clock for deterministic checks:
/// whether to check, and the newer release at `source`, the one
/// `lnk upgrade` installs from, to say is out.
pub fn due(
    seen: &Seen,
    source: &str,
    now: u64,
    current: &link_version::Version,
) -> (bool, Option<link_version::Version>) {
    (
        POLICY.notice.check.due(seen.checked, now),
        seen.releases
            .get(source)
            .map(|release| release.latest.clone())
            .filter(|latest| latest > current)
            .filter(|_| POLICY.notice.newer.due(seen.told_at, now)),
    )
}

/// The lock of what this machine has seen of releases, held while it's
/// read and written: none where it can't be taken, which is said, since
/// the notes of a release and its notices then wait.
fn locked() -> Option<std::fs::File> {
    let path = match file() {
        Ok(path) => path,
        Err(why) => {
            link_format::aside_failed("find what lnk saw of releases", &format!("{why:#}"));
            return None;
        }
    };
    match link_files::lock_of(&path) {
        Ok(lock) => Some(lock),
        Err(err) => {
            use link_format::{Path, Report, Sentence, aside, sentence};
            aside(
                Report::warning(sentence!(
                    "Couldn't lock {}: release notes and notices wait.",
                    Path::new(&path)
                ))
                .why(Sentence::adopt(&link_format::clean(&format!("{err:#}")))),
            );
            None
        }
    }
}

/// Records a check: when it was made, and the latest release it `found`
/// at `source`, with the advisories affecting this one ([`Seen::found`]).
/// A failed check records its time alone, and what's known stays. The
/// later release `source` offered before, where it offers an older one.
pub fn record_release(
    source: &crate::release::Source,
    found: Option<(link_version::Version, Vec<Advisory>)>,
) -> Option<link_version::Version> {
    let _lock = locked()?;
    let mut seen = load();
    seen.checked = now();
    let later =
        found.and_then(|(latest, advisories)| seen.found(&source.to_string(), latest, advisories));
    save(&seen);
    later
}

impl Seen {
    /// Takes `latest`, with `advisories`, as the latest release at
    /// `source`, whose own word alone it replaces. A release stays signed
    /// for good, so one that came before the newest seen there takes back
    /// no advisory: its own are added, and the newest is returned.
    fn found(
        &mut self,
        source: &str,
        latest: link_version::Version,
        advisories: Vec<Advisory>,
    ) -> Option<link_version::Version> {
        match self.releases.get_mut(source) {
            Some(known) if latest < known.newest => {
                known.latest = latest;
                for advisory in advisories {
                    if known.advisories.iter().all(|a| a.id != advisory.id) {
                        known.advisories.push(advisory);
                    }
                }
                Some(known.newest.clone())
            }
            _ => {
                let release = Latest {
                    newest: latest.clone(),
                    latest,
                    advisories,
                };
                self.releases.insert(source.to_string(), release);
                let every = self
                    .releases
                    .values()
                    .flat_map(|release| &release.advisories);
                let known: BTreeSet<&String> = every.map(|advisory| &advisory.id).collect();
                self.advisories_told_at.retain(|id, _| known.contains(id));
                None
            }
        }
    }
}

/// Called by `lnk upgrade` before it puts a new release in place: the
/// release it's upgrading from, so the new one shows the notes of every
/// release since, once. A release whose notes are still to be shown is
/// kept, so none are lost to a second upgrade.
pub fn upgrading_from(current: &link_version::Version) {
    let Some(_lock) = locked() else {
        return;
    };
    let mut seen = load();
    if seen.noted.as_ref().is_none_or(|noted| noted > current) {
        seen.noted = Some(current.clone());
        save(&seen);
    }
}

/// What this release says of its notes, given the release last `noted`:
/// the notes to show now, oldest first, and the release to note instead,
/// where it changes. The first release noted, as on a new install, is
/// noted without its notes; a release's notes wait until they can be
/// `shown`, and are shown once.
pub fn noting<'a>(
    notes: &'a Notes,
    noted: Option<&link_version::Version>,
    current: &link_version::Version,
    shown: bool,
) -> (Vec<&'a ReleaseNotes>, Option<link_version::Version>) {
    match noted {
        Some(noted) if noted == current => (Vec::new(), None),
        Some(noted) if noted < current => match shown {
            true => (notes.between(noted, current), Some(current.clone())),
            false => (Vec::new(), None),
        },
        _ => (Vec::new(), Some(current.clone())),
    }
}

/// One release's notes as a person reads them: a line naming it, then
/// each note on a bullet.
fn show(release: &ReleaseNotes) {
    use link_format::{List, Note, Prose, Sentence, Version, aside, sentence};
    aside(Note(sentence!(
        "New in lnk {}:",
        Version::new(release.version.to_string())
    )));
    let list = release
        .notes
        .iter()
        .fold(List::new(sentence!("Nothing.")), |list, note| {
            list.item(Prose::from(Sentence::adopt(note)))
        });
    aside(list);
}

/// Suppression is policy-driven. Critical fixes remain visible with JSON,
/// redirected output and the ordinary notice opt-out.
pub fn visible(policy: &Notice, level: Level, quiet: bool, json: bool, terminal: bool) -> bool {
    !policy.quiet.contains(&level) || (!quiet && !json && terminal)
}

/// Says what's to say of releases on stderr, and starts the next check
/// where it's due. With `keeps` false, for a command that only asks (`lnk
/// --version`), nothing is written: neither what was said nor a cache
/// that can't be read, which the next command says. Nothing is said where
/// the cache can't be found: every command starts here, one that shows or
/// mends what's wrong too, and the one that needs the map says why.
pub fn notice(json: bool, keeps: bool) {
    let quiet = std::env::var_os(OFF).is_some_and(|v| v == "off");
    let terminal = link_format::streams::stderr_is_terminal();
    let Ok(file) = file() else {
        return; // said by the command that needs the map
    };
    if !visible(&POLICY.notice, Level::Newer, quiet, json, terminal) && !file.is_file() {
        return;
    }
    let (lock, mut seen) = match keeps {
        true => match locked() {
            Some(lock) => (Some(lock), load()),
            None => return,
        },
        false => match load_from(&file) {
            Ok(seen) => (None, seen),
            // Not swallowed: the next command that keeps says it.
            Err(_unread) => return,
        },
    };
    let now = now();
    let current = link_version::version();
    // One that can't be read is the next upgrade's or check's to refuse.
    let source = crate::release::Source::here().map_or_else(|_| String::new(), |s| s.to_string());
    let (due_check, say) = due(&seen, &source, now, &current);
    let check = keeps && due_check && visible(&POLICY.notice, Level::Newer, quiet, json, terminal);
    let mut changed = false;
    // Shown once, so only where that's kept.
    let shown = keeps && visible(&POLICY.notice, Level::Newer, quiet, json, terminal);
    let (notes, noted) = noting(&NOTES, seen.noted.as_ref(), &current, shown);
    notes.into_iter().for_each(show);
    if noted.is_some() {
        seen.noted = noted;
        changed = true;
    }
    use link_format::{Note, Version, aside, cmd, sentence};
    let advisories = seen
        .releases
        .get(&source)
        .map_or_else(Vec::new, |release| release.advisories.clone());
    for advisory in &advisories {
        let last = seen
            .advisories_told_at
            .get(&advisory.id)
            .copied()
            .unwrap_or_default();
        if advisory.affects(&current)
            && visible(&POLICY.notice, advisory.level, quiet, json, terminal)
            && POLICY.notice.cadence(advisory.level).due(last, now)
        {
            aside(Note(sentence!(
                "{} advisory {}: {} Fixed in lnk {}. Run {}.",
                advisory.level.to_string(),
                link_format::clean(&advisory.id),
                link_format::clean(&advisory.summary),
                Version::new(advisory.fixed.to_string()),
                cmd!("lnk upgrade")
            )));
            seen.advisories_told_at.insert(advisory.id.clone(), now);
            changed = true;
        }
    }
    if let Some(latest) = say
        && visible(&POLICY.notice, Level::Newer, quiet, json, terminal)
    {
        aside(Note(sentence!(
            "A newer lnk is out, {}, and you have {}: {} installs it.",
            Version::new(latest.to_string()),
            Version::new(current.to_string()),
            cmd!("lnk upgrade")
        )));
        seen.told_at = now;
        changed = true;
    }
    // Persist before spawning: a fast check must not be overwritten by
    // this invocation after its result has already been recorded, and one
    // that can't be recorded would be due again at every command.
    if check {
        seen.checked = now;
        changed = true;
    }
    let saved = keeps && changed && save(&seen);
    drop(lock);
    if check && saved {
        check_in_background(&file);
    }
}

/// Where the check [`check_in_background`] starts keeps what it says on its
/// stderr, until the next check starts: it has no terminal of its own.
fn check_errors(file: &std::path::Path) -> PathBuf {
    let mut name = file.as_os_str().to_os_string();
    name.push(".stderr");
    PathBuf::from(name)
}

/// Starts `lnk upgrade --check` detached, its errors kept in
/// [`check_errors`] beside `file`; what the last one left there is said
/// first.
fn check_in_background(file: &std::path::Path) {
    let kept = check_errors(file);
    match std::fs::read(&kept) {
        Ok(said) if !said.is_empty() => {
            link_format::aside_failed("run the last update check", &link_format::said(&said));
        }
        Ok(_) => {}
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => {}
        Err(why) => link_format::aside_failed("read what the last update check said", &why),
    }
    let errors = match std::fs::File::create(&kept) {
        Ok(file) => std::process::Stdio::from(file),
        Err(why) => {
            link_format::aside_failed("keep what the update check says", &why);
            return;
        }
    };
    link_format::Reported::reported(
        crate::lnk()
            .args(["upgrade", "--check"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(errors)
            .spawn(),
        "start the update check",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A missing cache is nothing seen yet; one that can't be read names
    /// itself.
    #[test]
    fn a_missing_cache_is_empty_and_an_unreadable_one_names_itself() {
        let dir = link_test_kit::TempDir::new("update-cache");
        let path = dir.join("update.json");
        assert_eq!(load_from(&path).unwrap(), Seen::default());
        link_files::write_private(&path, b"{\"schema\": 1, \"checked\": ").unwrap();
        let refused = load_from(&path).unwrap_err();
        assert!(
            format!("{refused:#}").contains("update.json"),
            "{refused:#}"
        );
    }

    #[test]
    fn checks_and_says_at_configured_intervals() {
        let day = POLICY.notice.check.seconds();
        let now = day * 10;
        let current = "1.0.0".parse().unwrap();
        let mut seen = Seen::default();
        assert_eq!(due(&seen, "ours", now, &current), (true, None));
        seen.checked = now;
        seen.found("ours", v("1.1.0"), Vec::new());
        assert!(due(&seen, "ours", now, &current).1.is_some());
        seen.told_at = now;
        assert_eq!(due(&seen, "ours", now + 1, &current), (false, None));
        assert!(due(&seen, "ours", now + day, &current).1.is_some());
        assert!(
            due(&seen, "ours", now + day, &"1.1.0".parse().unwrap())
                .1
                .is_none()
        );
    }
    #[test]
    fn critical_guidance_survives_every_suppression_combination() {
        for quiet in [false, true] {
            for json in [false, true] {
                for terminal in [false, true] {
                    assert!(visible(
                        &POLICY.notice,
                        Level::Critical,
                        quiet,
                        json,
                        terminal
                    ));
                    assert_eq!(
                        visible(&POLICY.notice, Level::Recommended, quiet, json, terminal),
                        !quiet && !json && terminal
                    );
                }
            }
        }
    }
    fn v(text: &str) -> link_version::Version {
        text.parse().unwrap()
    }

    /// A source that offers an older release than it did, as when one was
    /// withdrawn or an old one is served again, takes back nothing known
    /// and may add to it; another source's releases say nothing of its.
    #[test]
    fn an_older_latest_release_takes_back_no_advisory() {
        let advisory = |id: &str| Advisory {
            id: id.into(),
            level: Level::Critical,
            summary: "Upgrade now.".into(),
            affects: crate::release::advisories::Affects {
                from: v("1.0.0"),
                before: v("1.2.0"),
            },
            fixed: v("1.2.0"),
        };
        let ids = |seen: &Seen| -> Vec<String> {
            let ours = &seen.releases["ours"].advisories;
            ours.iter().map(|advisory| advisory.id.clone()).collect()
        };
        let (first, late) = (advisory("LINK-1"), advisory("LINK-2"));
        let mut seen = Seen::default();
        assert_eq!(seen.found("ours", v("1.2.0"), vec![first.clone()]), None);
        // Withdrawn, for the one before, which names another hole.
        assert_eq!(seen.found("ours", v("1.1.0"), Vec::new()), Some(v("1.2.0")));
        assert_eq!(ids(&seen), ["LINK-1"]);
        assert!(seen.found("ours", v("1.1.0"), vec![late.clone()]).is_some());
        assert_eq!(ids(&seen), ["LINK-1", "LINK-2"]);
        // What an upgrade would install is what's said to be out.
        assert_eq!(due(&seen, "ours", 0, &v("1.0.0")).1, Some(v("1.1.0")));
        // Looks at another, however often, take none away, nor change
        // what the usual one offers.
        for _ in 0..2 {
            assert_eq!(seen.found("staging", v("9.0.0"), Vec::new()), None);
            assert_eq!(ids(&seen), ["LINK-1", "LINK-2"]);
        }
        assert_eq!(due(&seen, "ours", 0, &v("1.0.0")).1, Some(v("1.1.0")));
        // A later release says what still holds.
        assert_eq!(seen.found("ours", v("1.3.0"), vec![late]), None);
        assert_eq!(ids(&seen), ["LINK-2"]);
        assert_eq!(seen.found("ours", v("1.3.0"), Vec::new()), None);
        assert!(ids(&seen).is_empty());
    }

    /// After an upgrade the new release shows the notes of every release
    /// since, once, and only where they can be shown; a new install or a
    /// downgrade shows none.
    #[test]
    fn release_notes_are_shown_once_after_an_upgrade() {
        let notes = Notes::parse(
            "[[release]]\nversion = \"0.0.3\"\nnotes = [\"Three.\"]\n\
             [[release]]\nversion = \"0.0.2\"\nnotes = [\"Two.\"]\n",
        )
        .unwrap();
        let current = v("0.0.3");
        let versions = |shown: Vec<&ReleaseNotes>| -> Vec<String> {
            shown.iter().map(|r| r.version.to_string()).collect()
        };
        // Upgraded from 0.0.1: both releases' notes, and 0.0.3 noted.
        let (shown, noted) = noting(&notes, Some(&v("0.0.1")), &current, true);
        assert_eq!(versions(shown), ["0.0.2", "0.0.3"]);
        assert_eq!(noted, Some(current.clone()));
        // Then quiet.
        let (shown, noted) = noting(&notes, Some(&current), &current, true);
        assert!(shown.is_empty() && noted.is_none());
        // Where they can't be shown, as with --json, they wait.
        let (shown, noted) = noting(&notes, Some(&v("0.0.2")), &current, false);
        assert!(shown.is_empty() && noted.is_none());
        // A new install notes its release, showing nothing.
        let (shown, noted) = noting(&notes, None, &current, true);
        assert!(shown.is_empty());
        assert_eq!(noted, Some(current.clone()));
        // So does a downgrade.
        let (shown, noted) = noting(&notes, Some(&v("0.0.4")), &current, true);
        assert!(shown.is_empty());
        assert_eq!(noted, Some(current));
    }

    #[test]
    fn existing_cache_reads_and_future_shapes_are_refused() {
        assert_eq!(serde_json::from_str::<Seen>("{}").unwrap(), Seen::default());
        assert!(
            serde_json::from_str::<Seen>(
                r#"{"releases":{"ours":{"latest":"garbage","newest":"1.1.0"}}}"#
            )
            .is_err()
        );
        let seen: Seen =
            serde_json::from_str(r#"{"checked":5,"releases":{"ours":{"latest":"1.1.0","newest":"1.1.0"}},"told_at":3,"noted":"1.0.0"}"#)
                .unwrap();
        assert_eq!(
            serde_json::from_str::<Seen>(&serde_json::to_string(&seen).unwrap()).unwrap(),
            seen
        );
    }
}
