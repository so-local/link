//! The turns an agent answers now, and whether anyone but its owner has had
//! one since it started: what a call that comes from its sandbox is held to,
//! whatever the call says of itself.
//!
//! Kept beside the interactions' records, outside every sandbox. Each start
//! of an agent has a folder of its own, named by its key for that start, so
//! an agent that sleeps and wakes goes on with what it had, and one started
//! again begins with nothing. The connection that sends a message records
//! its turn before the message is sent, and ends it once its answer is in.
//! A turn whose end nobody heard counts as open until its conversation's
//! next answer, or the next start, and says nobody waits for it.

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_secretive::Secret;
use serde::{Deserialize, Serialize};

use crate::Standing;

/// The folder of the turns, in the interactions' folder.
const TURNS: &str = "turns";
/// The file that says someone else has had a turn, in a start's folder.
const OTHERS: &str = "others";
/// What a turn's file ends in, once it's written whole.
const TURN: &str = ".json";
/// The most a turn's file holds.
const MOST: u64 = 64 << 10;

/// One start of an agent: its ID, and its key for that start.
#[derive(Clone, Copy, Debug)]
pub struct Start<'a> {
    pub agent: &'a str,
    pub key: &'a Secret,
}

/// A turn, as the message it answers says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// Its conversation.
    pub thread: String,
    /// How far whoever it answers is let in, at most what set it off.
    pub standing: Standing,
    /// Who it answers, as the message says: none, the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Whether anyone but the owner writes in its conversation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    /// How many firings led to its message.
    pub hops: u32,
}

/// A turn whose answer isn't in.
#[derive(Clone, Debug)]
pub struct Open {
    /// The name it keeps until it ends.
    pub name: String,
    pub turn: Turn,
    /// Whether someone waits for its answer: if not, nobody heard how it
    /// ended, and it may run no more.
    pub waited: bool,
}

impl Turn {
    /// Whether it's the owner's alone: theirs, in a conversation nobody else
    /// writes in.
    pub fn is_owners(&self) -> bool {
        self.standing == Standing::Owner && !self.shared
    }
}

/// The turns of a machine's agents.
#[derive(Clone, Debug)]
pub struct Turns {
    dir: PathBuf,
}

/// A turn being answered. Dropped before [`Running::ended`], nobody knows
/// how it ended: it counts as running.
pub struct Running {
    path: PathBuf,
    thread: String,
    _held: std::fs::File,
}

impl Turns {
    /// This machine's, beside its interactions' records.
    pub fn machine() -> anyhow::Result<Self> {
        Ok(Self::at(&link_files::layout::Hidden::Approvals.try_path()?))
    }

    /// Those kept in interactions' folder `dir`.
    pub fn at(dir: &Path) -> Self {
        Self {
            dir: dir.join(TURNS),
        }
    }

    /// Records that `start` is about to answer `turn`: that someone else has
    /// had one first, when it isn't the owner's alone. Call it before the
    /// message is sent, and never send one it can't record.
    pub fn begin(&self, start: Start<'_>, turn: &Turn) -> anyhow::Result<Running> {
        let dir = self.folder(start)?;
        link_files::create_private_dir(&dir)
            .with_context(|| format!("creating {}", dir.display()))?;
        if !turn.is_owners() {
            let others = dir.join(OTHERS);
            link_files::write_private(&others, b"")
                .with_context(|| format!("writing {}", others.display()))?;
        }
        let name = link_files::random_token()?;
        // Held before it's there to read, and there only once it's whole.
        let part = dir.join(&name);
        let held = link_files::lock_file(&part)?;
        std::io::Write::write_all(&mut &held, &link_files::saved::print_json(turn)?)
            .with_context(|| format!("writing {}", part.display()))?;
        let path = dir.join(format!("{name}{TURN}"));
        std::fs::rename(&part, &path).with_context(|| format!("writing {}", path.display()))?;
        Ok(Running {
            path,
            thread: turn.thread.clone(),
            _held: held,
        })
    }

    /// Whether anyone but its owner has had a turn since `start`, or writes
    /// where one was answered.
    pub fn others(&self, start: Start<'_>) -> anyhow::Result<bool> {
        let path = self.folder(start)?.join(OTHERS);
        path.try_exists()
            .with_context(|| format!("looking for {}", path.display()))
    }

    /// The turns `start` is answering in conversation `thread`: several
    /// where a message joined a turn, or waits for one.
    pub fn running(&self, start: Start<'_>, thread: &str) -> anyhow::Result<Vec<Open>> {
        let mut turns = in_folder(&self.folder(start)?)?;
        turns.retain(|(_, open)| open.turn.thread == thread);
        Ok(turns.into_iter().map(|(_, open)| open).collect())
    }

    /// Forgets agent `agent`'s turns, each start's: once it stopped, or its
    /// key is another.
    pub fn forget(&self, agent: &str) -> anyhow::Result<()> {
        let dir = self.of(agent)?;
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).with_context(|| format!("removing {}", dir.display()))
            }
            _ => Ok(()),
        }
    }

    fn of(&self, agent: &str) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(
            !agent.is_empty()
                && agent
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "{:?} isn't an agent's ID",
            link_format::clean(agent)
        );
        Ok(self.dir.join(agent))
    }

    /// A start's folder, by its name.
    fn folder(&self, start: Start<'_>) -> anyhow::Result<PathBuf> {
        Ok(self.of(start.agent)?.join(name_of_start(start.key)))
    }
}

/// The name of the start whose key is `key`: a digest, which says nothing of
/// the key.
pub fn name_of_start(key: &Secret) -> String {
    let named = key.expose_map(|key| format!("{TURNS}\n{key}"));
    link_digest::sha256(named.expose().as_bytes())
}

impl Running {
    /// Its answer is in: it runs no more, nor does a turn of its
    /// conversation nobody waits for, which joined it or ended before it.
    pub fn ended(self) -> anyhow::Result<()> {
        let dir = self.path.parent().context("a turn is in a folder")?;
        for (path, open) in in_folder(dir)? {
            if open.turn.thread == self.thread && (path == self.path || !open.waited) {
                remove(&path)?;
            }
        }
        Ok(())
    }
}

/// A turn's name, for as long as it runs.
fn name_of(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Every turn recorded in `dir`, by its file: none where there's no folder.
fn in_folder(dir: &Path) -> anyhow::Result<Vec<(PathBuf, Open)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
    };
    let mut turns = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("reading {}", dir.display()))?
            .path();
        if !path.to_string_lossy().ends_with(TURN) {
            continue;
        }
        // One that ended meanwhile is gone.
        let Some(file) = open(&path)? else { continue };
        // Its connection holds it whole until the answer is in.
        let waited = match file.try_lock_shared() {
            Ok(()) => false,
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(e).with_context(|| format!("locking {}", path.display()));
            }
        };
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(file, MOST), &mut bytes)
            .with_context(|| format!("reading {}", path.display()))?;
        let turn = link_files::saved::parse_json(&bytes)
            .with_context(|| format!("reading {}", path.display()))?;
        let name = name_of(&path);
        turns.push((path, Open { name, turn, waited }));
    }
    Ok(turns)
}

fn open(path: &Path) -> anyhow::Result<Option<std::fs::File>> {
    match std::fs::File::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("opening {}", path.display())),
    }
}

fn remove(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

link_files::specification!(Turn, include_str!("turns.schema.toml"));

/// Each turn being answered, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Turn>()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "aaaaaaaaaaaa";

    fn turn(thread: &str, standing: Standing, shared: bool) -> Turn {
        Turn {
            thread: thread.into(),
            standing,
            from: None,
            shared,
            hops: 0,
        }
    }

    fn names(turns: &Turns, start: Start<'_>, thread: &str) -> usize {
        turns.running(start, thread).unwrap().len()
    }

    /// A turn's file that doesn't say how many firings led to it isn't read
    /// as one no firing did.
    #[test]
    fn a_turn_without_its_hops_is_refused() {
        let dir = link_test_kit::TempDir::new("turns-hopless");
        let turns = Turns::at(&dir);
        let key = Secret::from("one".to_string());
        let start = Start {
            agent: ME,
            key: &key,
        };
        let running = turns
            .begin(start, &turn("telegram:42", Standing::Owner, false))
            .unwrap();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&running.path).unwrap()).unwrap();
        assert!(saved.as_object_mut().unwrap().remove("hops").is_some());
        std::fs::write(&running.path, saved.to_string()).unwrap();
        let refused = turns.running(start, "telegram:42").unwrap_err();
        assert!(format!("{refused:#}").contains("hops"), "{refused:#}");
    }

    /// Only the owner's own turns leave it unsaid: a member's, a lower
    /// firing's and the owner's where others write each say it, for that
    /// start alone, and it stays said once the turn is over.
    #[test]
    fn someone_elses_turn_is_remembered_until_the_next_start() {
        use Standing::*;
        for (said, standing, shared) in [
            (false, Owner, false),
            (true, Owner, true),
            (true, Member, false),
            (true, Stranger, false),
        ] {
            let dir = link_test_kit::TempDir::new("turns-others");
            let turns = Turns::at(&dir);
            let (one, two) = (
                Secret::from("one".to_string()),
                Secret::from("two".to_string()),
            );
            let start = Start {
                agent: ME,
                key: &one,
            };
            let running = turns
                .begin(start, &turn("telegram:42", standing, shared))
                .unwrap();
            assert_eq!(turns.others(start).unwrap(), said, "{standing:?} {shared}");
            running.ended().unwrap();
            assert_eq!(turns.others(start).unwrap(), said, "{standing:?} {shared}");
            let again = Start {
                agent: ME,
                key: &two,
            };
            assert!(!turns.others(again).unwrap());
            turns.forget(ME).unwrap();
            assert!(!turns.others(start).unwrap());
        }
    }

    /// A turn runs until its answer is in. One whose end nobody heard runs
    /// until its conversation's next answer, and one waiting its turn there
    /// goes on past another's end.
    #[test]
    fn a_turn_runs_until_its_answer_is_in() {
        let dir = link_test_kit::TempDir::new("turns-running");
        let turns = Turns::at(&dir);
        let key = Secret::from("one".to_string());
        let start = Start {
            agent: ME,
            key: &key,
        };
        let begin = |thread: &str| {
            turns
                .begin(start, &turn(thread, Standing::Owner, false))
                .unwrap()
        };
        let elsewhere = begin("telegram:7");
        drop(begin("telegram:42"));
        let [unheard] = &turns.running(start, "telegram:42").unwrap()[..] else {
            panic!("nobody heard it end");
        };
        assert!(!unheard.waited);
        // Being read, it can still be told from one that's waited for.
        let [first] = &turns.running(start, "telegram:7").unwrap()[..] else {
            panic!("one runs there");
        };
        assert!(first.waited);
        let (first, waiting) = (begin("telegram:42"), begin("telegram:42"));
        assert_eq!(names(&turns, start, "telegram:42"), 3);
        first.ended().unwrap();
        assert_eq!(names(&turns, start, "telegram:42"), 1, "one still waits");
        waiting.ended().unwrap();
        assert_eq!(names(&turns, start, "telegram:42"), 0);
        assert_eq!(names(&turns, start, "telegram:7"), 1);
        elsewhere.ended().unwrap();
    }

    /// What can't be recorded or read is an error, never nobody's turn.
    #[test]
    fn what_cant_be_kept_or_read_is_said() {
        let dir = link_test_kit::TempDir::new("turns-broken");
        let turns = Turns::at(&dir);
        let key = Secret::from("one".to_string());
        let start = |agent| Start { agent, key: &key };
        let owners = turn("telegram:42", Standing::Owner, false);
        assert!(turns.begin(start("../x"), &owners).is_err());
        let _running = turns.begin(start(ME), &owners).unwrap();
        let folder = turns.folder(start(ME)).unwrap();
        std::fs::write(folder.join("broken.json"), "{").unwrap();
        assert!(turns.running(start(ME), "telegram:42").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&*dir, "").unwrap();
        assert!(turns.begin(start(ME), &owners).is_err());
        assert!(turns.others(start(ME)).is_err());
    }
}
