//! What this process last read of each conversation kept compact or by
//! a store driver, so the next read asks for only what was added since
//! its last event, as [`super::seen`] does for a log. Derived: a process
//! without it reads from the window's start, and one that finds the
//! last event it read changed (the conversation moved, or begun again)
//! reads again.
//!
//! While this process holds a conversation's turn ([`Recent::leased`]),
//! what it holds of it is the conversation, once it has read it from its
//! store since taking the turn: it adds what it writes itself
//! ([`Recent::appended`]), so a read or a look at its last number asks
//! the store nothing. A write the store refuses, because another wrote
//! first, makes the next read ask again ([`Recent::forget`]). Each call
//! to a store a region away costs a round trip, and a turn reads its
//! conversation's tail several times before it asks its model.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::event::Event;

/// The most conversations remembered: past it, the one read longest ago
/// is forgotten.
const KEPT_MAX: usize = 64;

/// The most bytes of events remembered of all of them together: past it,
/// those read longest ago are forgotten, but for the one read now and
/// those whose turn this process holds.
const BYTES_MAX: u64 = 16 << 20;

/// How long a conversation no one reads is remembered: past it, the next
/// message to it reads it again.
pub(super) const IDLE: Duration = Duration::from_secs(10 * 60);

/// A conversation, by how it's kept, its agent's owner and ID, and its
/// thread.
pub(super) type Key = (String, String, String, String);

/// The conversations a process has read, by [`Key`].
#[derive(Default)]
pub(super) struct Recent {
    held: Mutex<(u64, HashMap<Key, Kept>)>,
    /// The conversations whose turn this process holds: when it took
    /// each (the tick of what's held), and whether what it holds of it
    /// was read from its store since.
    leased: Mutex<HashMap<Key, (u64, bool)>>,
    /// The events read anew, all told ([`Recent::fetched`]).
    fetched: AtomicU64,
}

struct Kept {
    /// Every event numbered `from` and on, as the store keeps them.
    from: u64,
    events: Vec<Event>,
    /// How many bytes `events` are, as the store keeps them.
    bytes: u64,
    used: u64,
    /// When it was last read or added to.
    at: Instant,
    /// Which change of what's held this is: a read that began before a
    /// later one keeps nothing over it.
    version: u64,
}

impl Kept {
    /// The number of its last event: one before `from` when it holds none.
    fn last(&self) -> u64 {
        self.events
            .last()
            .map_or(self.from.saturating_sub(1), |e| e.seq)
    }
}

impl Recent {
    /// The events numbered `first` and on, `read` reading those numbered
    /// its argument and on: those held, while this process holds the
    /// conversation's turn and has read it since it took it; else from
    /// the last event held, when what's held reaches back to `first` and
    /// that event is still there as it was; else from `first`.
    pub(super) fn read(
        &self,
        key: Key,
        first: u64,
        mut read: impl FnMut(u64) -> anyhow::Result<Vec<Event>>,
    ) -> anyhow::Result<Vec<Event>> {
        let first = first.max(1);
        let current = self.current(&key);
        // What's held now, left in place for whoever reads or writes
        // meanwhile.
        let (began, version, held) = {
            let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
            let (tick, conversations) = &mut *held;
            *tick += 1;
            let began = *tick;
            match conversations.get_mut(&key) {
                Some(kept) => {
                    kept.used = *tick;
                    kept.at = Instant::now();
                    let version = Some(kept.version);
                    if current && kept.from <= first {
                        let at = kept.events.partition_point(|e| e.seq < first);
                        return Ok(kept.events[at..].to_vec());
                    }
                    let copy = (kept.from <= first).then(|| (kept.from, kept.events.clone()));
                    (began, version, copy)
                }
                None => (began, None, None),
            }
        };
        let mut read = |from: u64| {
            let events = read(from)?;
            self.fetched
                .fetch_add(events.len() as u64, Ordering::Relaxed);
            anyhow::Ok(events)
        };
        let (from, events) = match held {
            Some((from, mut events)) if !events.is_empty() => {
                let last = events.last().cloned();
                let newer = read(last.as_ref().map_or(first, |e| e.seq))?;
                match newer.first() == last.as_ref() {
                    true => {
                        // The last held, read again to see it's as it was.
                        self.fetched.fetch_sub(1, Ordering::Relaxed);
                        events.extend(newer.into_iter().skip(1));
                        (from, events)
                    }
                    false => (first, read(first)?),
                }
            }
            _ => (first, read(first)?),
        };
        let at = events.partition_point(|e| e.seq < first);
        let asked = events[at..].to_vec();
        self.keep(key, began, version, from, events);
        Ok(asked)
    }

    /// The number of the conversation's last event, while this process
    /// holds its turn and has read it since it took it: none otherwise,
    /// for the store to say.
    pub(super) fn last(&self, key: &Key) -> Option<u64> {
        if !self.current(key) {
            return None;
        }
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.1.get(key).map(Kept::last)
    }

    /// Where what's held of the conversation starts, when it holds an
    /// event: read again from there, it's checked and brought up to date
    /// in one call.
    pub(super) fn held_from(&self, key: &Key) -> Option<u64> {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.1
            .get(key)
            .filter(|kept| !kept.events.is_empty())
            .map(|kept| kept.from)
    }

    /// This process took the conversation's turn: what it holds of it is
    /// read once more, then held as the conversation until the turn ends.
    pub(super) fn leased(&self, key: Key) {
        let taken = {
            let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
            held.0 += 1;
            held.0
        };
        self.leased
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (taken, false));
    }

    /// The conversation's turn ended, or isn't this process's any more.
    pub(super) fn released(&self, key: &Key) {
        self.leased
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }

    /// This process wrote `event` to the conversation, as the store keeps
    /// it: added to what's held when it's the next, else what's held is
    /// read again.
    pub(super) fn appended(&self, key: &Key, event: Event) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let (tick, conversations) = &mut *held;
        match conversations.get_mut(key) {
            Some(kept) if kept.last() + 1 == event.seq => {
                *tick += 1;
                kept.bytes += bytes_of(&event);
                kept.at = Instant::now();
                kept.events.push(event);
                kept.version = *tick;
            }
            _ => {
                conversations.remove(key);
                drop(held);
                self.unread(key);
            }
        }
    }

    /// What's held of the conversation may not be what it holds: a write
    /// was refused, or failed. The next read asks the store.
    pub(super) fn forget(&self, key: &Key) {
        self.held
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .1
            .remove(key);
        self.unread(key);
    }

    /// How many events reads took from the conversations anew, all told:
    /// each past the last one held, or every one read where what was held
    /// didn't reach back far enough or had changed. The last event held,
    /// read again to see it's still there as it was, isn't counted.
    pub(super) fn fetched(&self) -> u64 {
        self.fetched.load(Ordering::Relaxed)
    }

    /// Whether what's held of the conversation is it: its turn is this
    /// process's, read since it was taken.
    fn current(&self, key: &Key) -> bool {
        self.leased
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .is_some_and(|(_, read)| *read)
    }

    /// Read from its store by a read that began at tick `began`: what's
    /// held is the conversation, if its turn is this process's and was
    /// taken before.
    fn read_since_leased(&self, key: &Key, began: u64) {
        if let Some((taken, read)) = self
            .leased
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(key)
            && *taken < began
        {
            *read = true;
        }
    }

    /// While its turn is this process's, to be read again.
    fn unread(&self, key: &Key) {
        if let Some((_, read)) = self
            .leased
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(key)
        {
            *read = false;
        }
    }

    /// Keeps `events`, every one numbered `from` and on, as read from the
    /// store, for the next read: only those from the first a turn reads
    /// by the latest window mark among them. Kept only over what was held
    /// as the read began (`version`, at tick `began`): a read or a write
    /// since is newer.
    fn keep(&self, key: Key, began: u64, version: Option<u64>, from: u64, mut events: Vec<Event>) {
        let before = super::seen::before_window(&events);
        let from = events.get(before).map_or(from, |e| e.seq.max(from));
        events.drain(..before);
        // Room for a whole log isn't kept for what a window holds of it.
        events.shrink_to_fit();
        let bytes = events.iter().map(bytes_of).sum();
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let (tick, conversations) = &mut *held;
        if conversations.get(&key).map(|kept| kept.version) != version {
            return;
        }
        *tick += 1;
        conversations.insert(
            key.clone(),
            Kept {
                from,
                events,
                bytes,
                used: *tick,
                at: Instant::now(),
                version: *tick,
            },
        );
        self.read_since_leased(&key, began);
        let leased = self.leases();
        while conversations.len() > KEPT_MAX
            || conversations.values().map(|kept| kept.bytes).sum::<u64>() > BYTES_MAX
        {
            let Some(oldest) = conversations
                .iter()
                .filter(|(held, _)| **held != key && !leased.contains(held))
                .min_by_key(|(_, kept)| kept.used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            conversations.remove(&oldest);
        }
    }

    /// Forgets each conversation no one read for `idle`, but for those
    /// whose turn this process holds.
    pub(super) fn rest(&self, idle: Duration) {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let leased = self.leases();
        held.1
            .retain(|key, kept| kept.at.elapsed() < idle || leased.contains(key));
        held.1.shrink_to_fit();
    }

    /// The conversations whose turn this process holds.
    fn leases(&self) -> HashSet<Key> {
        self.leased
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }

    /// The bytes of events it holds, of every conversation.
    #[cfg(test)]
    fn bytes(&self) -> u64 {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.1.values().map(|kept| kept.bytes).sum()
    }
}

/// How many bytes `event` is as the store keeps it, counted and not kept.
fn bytes_of(event: &Event) -> u64 {
    struct Count(u64);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len() as u64;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    link_format::Reported::reported(
        serde_json::to_writer(&mut count, event),
        "count an event's bytes",
    );
    count.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn conversation(n: u64, from: &str) -> Vec<Event> {
        (1..=n)
            .map(|seq| Event {
                seq,
                ..Event::user(&format!("{from} {seq}"))
            })
            .collect()
    }

    /// However many conversations are read, what's held of them stays
    /// within its bytes, the one read now and one whose turn is held kept;
    /// and once no one has read them for a while, only the latter is.
    #[test]
    fn what_is_held_is_bounded_and_let_go() {
        let line = "x".repeat(1 << 10);
        let megabyte: Vec<Event> = (1..=1000)
            .map(|seq| Event {
                seq,
                ..Event::user(&line)
            })
            .collect();
        let key = |i: usize| -> Key { ("compact".into(), "o".into(), "a".into(), i.to_string()) };
        for count in [8, 16, 64] {
            let recent = Recent::default();
            recent.leased(key(0));
            for i in 0..count {
                recent.read(key(i), 1, |_| Ok(megabyte.clone())).unwrap();
            }
            let held = recent.bytes();
            assert!(held <= 16 << 20, "{count} conversations: {held} bytes held");
            assert_eq!(recent.last(&key(0)), Some(1000), "its turn is held");
            assert_eq!(recent.held_from(&key(count - 1)), Some(1));
            recent.rest(IDLE);
            assert_eq!(recent.bytes(), held, "read a moment ago");
            recent.rest(Duration::ZERO);
            assert_eq!(recent.last(&key(0)), Some(1000));
            assert_eq!(recent.held_from(&key(count - 1)), None);
        }
    }

    /// Read again, only the events after the last one held are asked
    /// for; a conversation begun again in its place is read whole.
    #[test]
    fn a_read_asks_only_for_what_was_added() {
        let recent = Recent::default();
        let key: Key = ("compact".into(), "o".into(), "main".into(), "t".into());
        let log = RefCell::new(conversation(1000, "first"));
        let returned = RefCell::new(0usize);
        let read = |from: u64| {
            let events: Vec<Event> = log
                .borrow()
                .iter()
                .filter(|e| e.seq >= from)
                .cloned()
                .collect();
            *returned.borrow_mut() += events.len();
            Ok(events)
        };
        assert_eq!(recent.read(key.clone(), 1, read).unwrap().len(), 1000);
        *returned.borrow_mut() = 0;
        assert_eq!(recent.read(key.clone(), 990, read).unwrap().len(), 11);
        assert_eq!(
            *returned.borrow(),
            1,
            "it asked for more than the last event"
        );
        log.borrow_mut()
            .extend(conversation(1002, "first").into_iter().skip(1000));
        *returned.borrow_mut() = 0;
        assert_eq!(recent.read(key.clone(), 1001, read).unwrap().len(), 2);
        assert_eq!(*returned.borrow(), 3);
        // Begun again: its last event isn't the one held.
        *log.borrow_mut() = conversation(1002, "again");
        let events = recent.read(key, 1, read).unwrap();
        assert_eq!(events[0].text, "again 1");
        assert_eq!(events.len(), 1002);
    }

    /// While its turn is this process's, a conversation read once is
    /// read from what's held, its own writes added: the store is asked
    /// again only after a write of its is refused, and not once the turn
    /// is let go.
    #[test]
    fn a_held_turn_reads_its_conversation_once() {
        let recent = Recent::default();
        let key: Key = ("store.x".into(), "o".into(), "main".into(), "t".into());
        let log = RefCell::new(conversation(10, "first"));
        let asked = RefCell::new(0usize);
        let read = |from: u64| {
            *asked.borrow_mut() += 1;
            Ok(log
                .borrow()
                .iter()
                .filter(|e| e.seq >= from)
                .cloned()
                .collect())
        };
        recent.leased(key.clone());
        assert_eq!(recent.last(&key), None, "not read since the turn was taken");
        assert_eq!(recent.read(key.clone(), 1, read).unwrap().len(), 10);
        assert_eq!(*asked.borrow(), 1);
        assert_eq!(recent.last(&key), Some(10));
        assert_eq!(recent.read(key.clone(), 8, read).unwrap().len(), 3);
        // Its own write, as the store keeps it.
        let eleventh = Event {
            seq: 11,
            ..Event::user("first 11")
        };
        log.borrow_mut().push(eleventh.clone());
        recent.appended(&key, eleventh);
        assert_eq!(recent.last(&key), Some(11));
        assert_eq!(
            recent.read(key.clone(), 11, read).unwrap()[0].text,
            "first 11"
        );
        assert_eq!(*asked.borrow(), 1, "the store was asked again");
        // Refused: another wrote first. The next read asks.
        log.borrow_mut().push(Event {
            seq: 12,
            ..Event::user("another's 12")
        });
        recent.forget(&key);
        assert_eq!(recent.last(&key), None);
        assert_eq!(
            recent.read(key.clone(), 12, read).unwrap()[0].text,
            "another's 12"
        );
        assert_eq!(*asked.borrow(), 2);
        // Let go: every read checks with the store.
        recent.released(&key);
        recent.read(key.clone(), 12, read).unwrap();
        assert_eq!(*asked.borrow(), 3);
        assert_eq!(recent.last(&key), None);
    }

    /// A read that began before a write keeps nothing over it, and one
    /// begun before the turn was taken never stands for the conversation.
    #[test]
    fn a_read_keeps_nothing_over_what_came_since() {
        let recent = Recent::default();
        let key: Key = ("store.x".into(), "o".into(), "main".into(), "t".into());
        recent
            .read(key.clone(), 1, |_| Ok(conversation(3, "first")))
            .unwrap();
        recent.leased(key.clone());
        // Begun before the turn: kept, but not the conversation.
        recent
            .read(key.clone(), 1, |_| {
                recent.leased(key.clone());
                Ok(conversation(3, "first"))
            })
            .unwrap();
        assert_eq!(recent.last(&key), None);
        recent
            .read(key.clone(), 1, |_| Ok(conversation(3, "first")))
            .unwrap();
        assert_eq!(recent.last(&key), Some(3));
        // A write lands while a read is out: what's held keeps the write.
        recent.released(&key);
        let wrote = std::cell::Cell::new(false);
        let read = recent.read(key.clone(), 1, |from| {
            if !wrote.replace(true) {
                recent.appended(
                    &key,
                    Event {
                        seq: 4,
                        ..Event::user("first 4")
                    },
                );
            }
            Ok(conversation(3, "first")
                .into_iter()
                .filter(|e| e.seq >= from)
                .collect())
        });
        assert_eq!(read.unwrap().len(), 3);
        let asked = RefCell::new(Vec::new());
        recent
            .read(key, 1, |from| {
                asked.borrow_mut().push(from);
                Ok(conversation(4, "first")
                    .into_iter()
                    .filter(|e| e.seq >= from)
                    .collect())
            })
            .unwrap();
        assert_eq!(*asked.borrow(), [4], "the write held was lost");
    }
}
