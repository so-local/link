//! Where each log's first message of each delivery and sender is, so a
//! message repeating one ([`Repeat`]) is found without reading the
//! conversation. Derived, and grown only by the lines added since: a
//! process without it reads the log's lines once, parsing only those that
//! name a delivery or a sender. A conversation that's no log is looked
//! through whole once, then from the last event seen.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, Read, Seek};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::recent::Key;
use super::{EVENT_MAX, Held, LOG, Repeat, nofollow};
use crate::event::Event;

/// The most logs remembered: past it, the one asked of longest ago is
/// forgotten, and read again when it's next asked of.
const LOGS_MAX: usize = 64;

/// The most bytes of names remembered of each kind of conversation, all
/// told, forgetting as [`LOGS_MAX`] does. The one just asked of is held
/// whatever its size.
const BYTES_MAX: usize = 4 << 20;

/// What a delivery or sender is remembered by: a digest of it, since a
/// conversation remembers each it ever had, and their own text is several
/// times as long.
pub(super) type Name = [u8; 16];

pub(super) fn name(of: &str) -> Name {
    let mut name = [0; 16];
    name.copy_from_slice(&link_digest::sha256_bytes(of.as_bytes())[..16]);
    name
}

// None holds anything outside its table, which [`Remembered::bytes`] counts.
const _: () = assert!(!std::mem::needs_drop::<Name>());

/// Where the first event naming each is.
type Names = HashMap<Name, u64>;

/// What's remembered of one conversation.
trait Remembered {
    fn names(&self) -> &Names;

    /// When it was last asked of.
    fn used(&self) -> u64;

    /// The bytes its names take: their room, not only what's in it.
    fn bytes(&self) -> usize {
        self.names().capacity() * (size_of::<(Name, u64)>() + 1)
    }
}

/// Forgets of `held` what was asked of longest ago, past [`LOGS_MAX`] or
/// [`BYTES_MAX`], but for the last.
fn forget_oldest<K: Clone + Eq + Hash, T: Remembered>(held: &mut HashMap<K, T>) {
    while held.len() > LOGS_MAX
        || (held.len() > 1 && held.values().map(T::bytes).sum::<usize>() > BYTES_MAX)
    {
        let oldest = held.iter().min_by_key(|(_, found)| found.used());
        let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
            break;
        };
        held.remove(&oldest);
    }
}

/// How many bytes before where a log was read to are compared with the
/// file before what was found is used: a log put in its place differs.
const TAIL: u64 = 256;

/// What each log's lines name, by path.
#[derive(Default)]
pub(super) struct Firsts {
    held: Mutex<(u64, HashMap<PathBuf, Found>)>,
    /// The same of the conversations that are no logs, by how each is kept.
    named: Mutex<(u64, HashMap<Key, Named>)>,
    /// The bytes of lines read, all told.
    read: std::sync::atomic::AtomicU64,
}

/// One log's: where the first line naming each key starts, read to `end`
/// of the file `dev` and `ino` name, whose bytes before `end` are `tail`.
#[derive(Default)]
struct Found {
    dev: u64,
    ino: u64,
    end: u64,
    tail: Vec<u8>,
    firsts: Names,
    used: u64,
}

/// One conversation's that's no log: the number of the first event naming
/// each key, looked through to the event numbered `last`, whose digest is
/// `print`.
#[derive(Default)]
struct Named {
    last: u64,
    print: u64,
    firsts: Names,
    used: u64,
}

impl Remembered for Found {
    fn names(&self) -> &Names {
        &self.firsts
    }

    fn used(&self) -> u64 {
        self.used
    }
}

impl Remembered for Named {
    fn names(&self) -> &Names {
        &self.firsts
    }

    fn used(&self) -> u64 {
        self.used
    }
}

impl Named {
    fn add(&mut self, events: &[Event]) -> anyhow::Result<()> {
        for event in events {
            for key in Repeat::keys(event) {
                self.firsts.entry(key).or_insert(event.seq);
            }
        }
        if let Some(last) = events.last() {
            (self.last, self.print) = (last.seq, print(last)?);
        }
        Ok(())
    }
}

/// A digest of `event`, to tell whether the event of its number is still
/// the one that was looked at.
fn print(event: &Event) -> anyhow::Result<u64> {
    let mut hasher = std::hash::DefaultHasher::new();
    serde_json::to_vec(event)?.hash(&mut hasher);
    Ok(hasher.finish())
}

impl Firsts {
    /// The first message `repeat` names of the conversation `key`, that's
    /// no log, `read` reading its events numbered its argument and on:
    /// only those from the last one looked at, once it was looked through,
    /// while that one is still as it was.
    pub(super) fn first_named(
        &self,
        key: Key,
        repeat: &Repeat,
        read: impl Fn(u64) -> anyhow::Result<Vec<Event>>,
    ) -> anyhow::Result<Option<Event>> {
        let held = {
            let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
            named.1.remove(&key)
        };
        let mut found = match held {
            Some(mut held) if held.last > 0 => {
                let newer = read(held.last)?;
                match newer.first() {
                    Some(last) if last.seq == held.last && print(last)? == held.print => {
                        held.add(&newer)?;
                        held
                    }
                    // Begun again, or another put in its place.
                    _ => Named::default(),
                }
            }
            _ => Named::default(),
        };
        if found.last == 0 {
            found.add(&read(1)?)?;
        }
        let at = found.firsts.get(&repeat.key()).copied();
        {
            let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
            let (tick, conversations) = &mut *named;
            *tick += 1;
            found.used = *tick;
            conversations.insert(key, found);
            forget_oldest(conversations);
        }
        match at {
            Some(at) => Ok(read(at)?.into_iter().find(|event| repeat.names(event))),
            None => Ok(None),
        }
    }

    /// The first message of the log in `folder` that `repeat` names: none
    /// when there's none.
    pub(super) fn first(&self, folder: &Held, repeat: &Repeat) -> anyhow::Result<Option<Event>> {
        let path = folder.at(LOG);
        let mut file = match folder.open(LOG, libc::O_RDONLY, 0) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        nofollow::lock_fd(file.as_raw_fd(), libc::LOCK_SH)?;
        let meta = file.metadata()?;
        let mut found = self.take(&path, &file).unwrap_or_default();
        found.dev = meta.dev();
        found.ino = meta.ino();
        // Only the lines added since are read.
        file.seek(std::io::SeekFrom::Start(found.end))?;
        let mut reader = std::io::BufReader::new(&file);
        let mut line = Vec::new();
        loop {
            line.clear();
            (&mut reader)
                .take(EVENT_MAX + 2)
                .read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                break;
            }
            let begins = found.end;
            found.end += line.len() as u64;
            self.read
                .fetch_add(line.len() as u64, std::sync::atomic::Ordering::Relaxed);
            if !(holds(&line, br#""delivery":"#) || holds(&line, br#""from":"#)) {
                continue;
            }
            let event: Event =
                super::log::kept_event(&super::depth::clipped(&line[..line.len() - 1]))?;
            for key in Repeat::keys(&event) {
                found.firsts.entry(key).or_insert(begins);
            }
        }
        drop(reader);
        let n = TAIL.min(found.end);
        found.tail = vec![0; n as usize];
        file.read_exact_at(&mut found.tail, found.end - n)?;
        let at = found.firsts.get(&repeat.key()).copied();
        self.keep(path, found);
        let Some(at) = at else {
            return Ok(None);
        };
        file.seek(std::io::SeekFrom::Start(at))?;
        let mut reader = std::io::BufReader::new(&file);
        line.clear();
        (&mut reader)
            .take(EVENT_MAX + 2)
            .read_until(b'\n', &mut line)?;
        let line = line.strip_suffix(b"\n").unwrap_or(&line);
        let mut event: Event = super::log::kept_event(&super::depth::clipped(line))?;
        event.seq = super::log::seq_of_line(line).unwrap_or(event.seq);
        Ok(Some(event))
    }

    /// The bytes of lines it has read, all told.
    #[cfg(test)]
    pub(super) fn read(&self) -> u64 {
        self.read.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn take(&self, path: &Path, file: &std::fs::File) -> Option<Found> {
        let found = self
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .1
            .remove(path)?;
        let meta = file.metadata().ok()?;
        let mut tail = vec![0; found.tail.len()];
        (meta.dev() == found.dev
            && meta.ino() == found.ino
            && meta.len() >= found.end
            && file
                .read_exact_at(&mut tail, found.end - found.tail.len() as u64)
                .is_ok()
            && tail == found.tail)
            .then_some(found)
    }

    fn keep(&self, path: PathBuf, mut found: Found) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let (tick, logs) = &mut *held;
        *tick += 1;
        found.used = *tick;
        logs.insert(path, found);
        forget_oldest(logs);
    }

    /// Forgets the conversation whose log is at `path`, or that one
    /// of `keys` names: it's gone.
    pub(super) fn forget(&self, path: Option<&Path>, keys: &[Key]) {
        if let Some(path) = path {
            let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
            held.1.remove(path);
        }
        let mut named = self.named.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            named.1.remove(key);
        }
    }

    /// How many conversations it remembers, and the bytes of their names.
    #[cfg(test)]
    pub(super) fn held(&self) -> (usize, usize) {
        let logs = &self.held.lock().unwrap_or_else(|e| e.into_inner()).1;
        let named = &self.named.lock().unwrap_or_else(|e| e.into_inner()).1;
        let bytes = logs.values().map(Found::bytes).sum::<usize>();
        (
            logs.len() + named.len(),
            bytes + named.values().map(Named::bytes).sum::<usize>(),
        )
    }
}

/// Whether `line` holds `bytes`.
fn holds(line: &[u8], bytes: &[u8]) -> bool {
    line.windows(bytes.len()).any(|window| window == bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_of(deliveries: u64) -> impl Fn(u64) -> anyhow::Result<Vec<Event>> {
        move |from| {
            let one = |seq| Event {
                seq,
                delivery: Some(format!("d-{seq}").try_into().unwrap()),
                ..Event::user("Hi.")
            };
            Ok((from..=deliveries).map(one).collect())
        }
    }

    /// Conversations with many deliveries are remembered up to a limit in
    /// bytes, the one just asked of whatever its size, and a deleted one
    /// not at all.
    #[test]
    fn what_deliveries_take_is_limited() {
        let firsts = Firsts::default();
        let key = |n: usize| -> Key { (n.to_string(), "o".into(), "a".into(), "t".into()) };
        let delivery = |seq: u64| Repeat::Delivery(format!("d-{seq}").try_into().unwrap());
        let asked = |n: usize| {
            let read = read_of(20_000);
            let found = firsts.first_named(key(n), &delivery(19_000), read).unwrap();
            assert_eq!(found.unwrap().seq, 19_000);
        };
        asked(0);
        let (_, one) = firsts.held();
        assert!(one < 20_000 * 64, "{one} bytes for 20,000 deliveries");
        for n in 1..12 {
            asked(n);
        }
        let (held, bytes) = firsts.held();
        assert!(bytes <= BYTES_MAX, "{bytes} bytes of {held} conversations");
        assert!((1..12).contains(&held), "{held}");
        firsts.forget(None, &[key(11)]);
        assert_eq!(firsts.held().0, held - 1);
    }
}
