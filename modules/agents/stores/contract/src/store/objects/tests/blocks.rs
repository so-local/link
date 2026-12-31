//! Blocks: what a read makes of good, stale, cut, missing and overlapping
//! ones, what it asks for, and what a removal leaves of them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use super::super::blocks::{Block, block_of};
use super::*;
use crate::constants::BLOCK_BYTES;
use crate::files::{Damaged, Fetched, Object};

/// A bucket in memory: it counts what a cloud would be asked, one object
/// each and one a page of 1,000 names, and stops when it's told to.
#[derive(Default)]
struct Cloud {
    objects: Mutex<BTreeMap<String, (Vec<u8>, i64)>>,
    /// Its clock, moved on by each write.
    clock: AtomicI64,
    /// Whether its listing leaves out the times.
    timeless: AtomicBool,
    requests: AtomicUsize,
    /// Names that can't be read, as they don't decrypt.
    damaged: Mutex<BTreeSet<String>>,
    /// Names whose reads fail for now, as a busy cloud's do.
    busy: Mutex<BTreeSet<String>>,
    removals: AtomicU64,
    /// How many calls it answers before it fails each: none for no end.
    left: Mutex<Option<usize>>,
    /// Done once, as objects are next read many at once.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Done once, as an object is next written.
    before_put: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The lock file whoever writes holds, where there's one.
    lock: std::sync::OnceLock<std::path::PathBuf>,
    /// Done after each part of events is removed: an error stops there.
    #[expect(clippy::type_complexity, reason = "one field, taken whole")]
    between: Mutex<Option<Box<dyn Fn() -> anyhow::Result<()> + Send>>>,
    /// Each name removed, in order.
    removed: Mutex<Vec<String>>,
}

impl Cloud {
    fn answers(&self) -> anyhow::Result<()> {
        if let Some(left) = &mut *self.left.lock().unwrap() {
            anyhow::ensure!(*left > 0, "stopped");
            *left -= 1;
        }
        Ok(())
    }
}

/// The bucket, others kept from writing.
struct Writing<'a> {
    cloud: &'a Cloud,
    _held: std::fs::File,
}

impl Store for Writing<'_> {
    fn get_many(
        &self,
        folder: &str,
        names: &[String],
    ) -> anyhow::Result<BTreeMap<String, (Vec<u8>, Version)>> {
        self.cloud.get_many(folder, names)
    }
    fn get(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, Version)>> {
        self.cloud.get(name)
    }
    fn put(&self, name: &str, data: &[u8], expect: &Expect) -> anyhow::Result<Version> {
        self.cloud.put(name, data, expect)
    }
    fn delete(&self, name: &str, expect: &Expect) -> anyhow::Result<()> {
        self.cloud.delete(name, expect)
    }
    fn delete_many(&self, folder: &str, names: &[String]) -> anyhow::Result<()> {
        self.cloud.delete_many(folder, names)
    }
    fn removing(&self) -> anyhow::Result<()> {
        self.cloud.removing()
    }
    fn removals(&self) -> anyhow::Result<u64> {
        self.cloud.removals()
    }
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<Object>> {
        self.cloud.list(prefix)
    }
}

impl Store for Cloud {
    fn get_many(
        &self,
        _: &str,
        names: &[String],
    ) -> anyhow::Result<BTreeMap<String, (Vec<u8>, Version)>> {
        self.answers()?;
        let meanwhile = self.meanwhile.lock().unwrap().take();
        if let Some(meanwhile) = meanwhile {
            meanwhile();
        }
        let mut found = BTreeMap::new();
        for name in names {
            if let Some(object) = self.get(name)? {
                found.insert(name.clone(), object);
            }
        }
        Ok(found)
    }
    fn get_some(&self, _: &str, names: &[String]) -> anyhow::Result<Fetched> {
        self.answers()?;
        let mut fetched = Fetched::default();
        for name in names {
            match self.get(name) {
                Ok(Some(object)) => drop(fetched.found.insert(name.clone(), object)),
                Ok(None) => {}
                Err(_) => fetched.unread.push(name.clone()),
            }
        }
        Ok(fetched)
    }
    fn get(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, Version)>> {
        self.requests.fetch_add(1, SeqCst);
        if self.damaged.lock().unwrap().contains(name) {
            let why = "damaged".into();
            return Err(Damaged { why }.into());
        }
        anyhow::ensure!(!self.busy.lock().unwrap().contains(name), "503");
        let held = self.objects.lock().unwrap().get(name).cloned();
        Ok(held.map(|(bytes, _)| (bytes, String::new())))
    }
    fn put(&self, name: &str, data: &[u8], _: &Expect) -> anyhow::Result<Version> {
        self.answers()?;
        let before_put = self.before_put.lock().unwrap().take();
        if let Some(before_put) = before_put {
            before_put();
        }
        let at = self.clock.fetch_add(1, SeqCst) + 1;
        let object = (data.to_vec(), at);
        self.objects.lock().unwrap().insert(name.into(), object);
        Ok(String::new())
    }
    fn delete(&self, name: &str, _: &Expect) -> anyhow::Result<()> {
        self.damaged.lock().unwrap().remove(name);
        if self.objects.lock().unwrap().remove(name).is_some() {
            self.removed.lock().unwrap().push(name.into());
        }
        Ok(())
    }
    fn delete_many(&self, _: &str, names: &[String]) -> anyhow::Result<()> {
        for name in names {
            self.delete(name, &Expect::Any)?;
        }
        let events = names.iter().any(|name| name.contains("/events/"));
        match &*self.between.lock().unwrap() {
            Some(between) if events => between(),
            _ => Ok(()),
        }
    }
    fn hold(&self) -> anyhow::Result<Option<Box<dyn Store + '_>>> {
        let Some(lock) = self.lock.get() else {
            return Ok(None);
        };
        let held = std::fs::File::open(lock)?;
        held.lock()?;
        Ok(Some(Box::new(Writing {
            cloud: self,
            _held: held,
        })))
    }
    fn removing(&self) -> anyhow::Result<()> {
        self.removals.fetch_add(1, SeqCst);
        Ok(())
    }
    fn removals(&self) -> anyhow::Result<u64> {
        self.answers()?;
        Ok(self.removals.load(SeqCst))
    }
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<Object>> {
        self.answers()?;
        let objects = self.objects.lock().unwrap();
        let listed: Vec<Object> = objects
            .iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .map(|(path, (bytes, at))| Object {
                path: path.clone(),
                size: bytes.len() as u64,
                version: String::new(),
                modified: match self.timeless.load(SeqCst) {
                    true => 0,
                    false => *at,
                },
            })
            .collect();
        self.requests
            .fetch_add(listed.len().div_ceil(1000).max(1), SeqCst);
        Ok(listed)
    }
}

fn event(seq: u64) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"seq": seq, "text": format!("event {seq}")})).unwrap()
}

/// Conversation `t` of `events` events, no block yet.
fn conversation(events: u64) -> Objects<Arc<Cloud>> {
    let objects = Objects::new(Arc::<Cloud>::default(), agent());
    for seq in 1..=events {
        put(&objects, &objects.event("t", seq), event(seq));
    }
    objects
}

fn put(objects: &Objects<Arc<Cloud>>, name: &str, bytes: Vec<u8>) {
    objects.store.put(name, &bytes, &Expect::Any).unwrap();
}

/// A block of events `first` to `last`, put: its name.
fn blocked(objects: &Objects<Arc<Cloud>>, first: u64, last: u64) -> String {
    let listing = objects.listing(&objects.store, "t").unwrap();
    let at = |seq: u64| listing.entries[&seq].1;
    let entries: Vec<_> = (first..=last)
        .map(|seq| (seq, at(seq), event(seq)))
        .collect();
    let (block, bytes) = block_of(&entries).unwrap();
    let name = objects.block("t", &block);
    put(objects, &name, bytes);
    name
}

/// Every event from `first` to `last` is read, in order, with `asked`
/// requests.
fn reads(objects: &Objects<Arc<Cloud>>, first: u64, last: u64, asked: usize) {
    objects.store.requests.store(0, SeqCst);
    let read = objects.read("t", first).unwrap();
    let numbers: Vec<u64> = read.iter().filter_map(seq_of).collect();
    assert_eq!(numbers, (first..=last).collect::<Vec<_>>());
    assert!(read.iter().zip(first..).all(|(read, seq)| {
        serde_json::to_vec(read).unwrap()
            == serde_json::to_vec(&serde_json::from_slice::<Value>(&event(seq)).unwrap()).unwrap()
    }));
    assert_eq!(objects.store.requests.load(SeqCst), asked);
}

fn there(objects: &Objects<Arc<Cloud>>, name: &str) -> bool {
    objects.store.objects.lock().unwrap().contains_key(name)
}

/// A whole read asks for a page of names for each 1,000, a request a
/// block, and one for each event no block holds.
#[test]
fn a_long_conversation_is_read_in_few_requests() {
    for (events, pages) in [(5_000, 6), (50_000, 51)] {
        let objects = conversation(events);
        let blocks = events / 256;
        for group in 0..blocks {
            blocked(&objects, group * 256 + 1, (group + 1) * 256);
        }
        let newest = (events - blocks * 256) as usize;
        reads(&objects, 1, events, pages + blocks as usize + newest);
        reads(&objects, events - 9, events, pages + 10);
        // Up to 32 of a block's are read alone: it spares nothing.
        let end = blocks * 256;
        reads(&objects, end - 31, events, pages + 32 + newest);
        reads(&objects, end - 32, events, pages + 1 + newest);
    }
}

/// A block that isn't a copy of exactly what's there is never read from:
/// its events are, and it's removed.
#[test]
fn a_block_that_is_no_copy_is_passed_over_and_removed() {
    let whole =
        |objects: &Objects<Arc<Cloud>>, name: &str| objects.store.get(name).unwrap().unwrap().0;
    type Spoil = fn(&mut Vec<u8>);
    let spoils: [Spoil; 6] = [
        |bytes| bytes.truncate(bytes.len() / 2),
        |bytes| bytes.truncate(bytes.len() - 1),
        |bytes| bytes.clear(),
        |bytes| bytes.push(b'\n'),
        // Another event's number than the listing's.
        |bytes| {
            let listed = format!("[2,{},2]", event(2).len()).into_bytes();
            let at = bytes.windows(listed.len()).position(|w| w == listed);
            bytes[at.unwrap() + 1] = b'3';
        },
        // Whole, of events since written again another size.
        |bytes| {
            let entries: Vec<_> = (1..=256)
                .map(|seq| (seq, seq as i64, b"{}".to_vec()))
                .collect();
            *bytes = block_of(&entries).unwrap().1;
        },
    ];
    for spoil in spoils {
        let objects = conversation(300);
        let name = blocked(&objects, 1, 256);
        let mut bytes = whole(&objects, &name);
        spoil(&mut bytes);
        put(&objects, &name, bytes);
        reads(&objects, 1, 300, 1 + 45 + 256);
        assert!(!there(&objects, &name));
        reads(&objects, 1, 300, 1 + 300);
    }
}

/// One block that can't be read fails neither the rest nor the read, and
/// one that's gone since it was listed is no error either.
#[test]
fn a_block_that_cannot_be_read_is_found_among_the_rest() {
    let objects = conversation(600);
    let (good, bad) = (blocked(&objects, 1, 256), blocked(&objects, 257, 512));
    objects.store.damaged.lock().unwrap().insert(bad.clone());
    let read = objects.read("t", 1).unwrap();
    assert_eq!(read.len(), 600);
    assert!(there(&objects, &good) && !there(&objects, &bad));

    let mut listing = objects.listing(&objects.store, "t").unwrap();
    listing.blocks.push(Block {
        first: 257,
        last: 512,
    });
    assert_eq!(
        objects
            .entries("t", &listing, 1, std::time::Instant::now())
            .unwrap()
            .len(),
        600
    );
}

/// An event that can't be read is an error, block or none.
#[test]
fn an_event_that_cannot_be_read_is_an_error() {
    let objects = conversation(300);
    blocked(&objects, 1, 256);
    let lost = objects.event("t", 280);
    objects.store.damaged.lock().unwrap().insert(lost);
    assert!(objects.read("t", 1).is_err());
    assert_eq!(objects.read("t", 281).unwrap().len(), 20);
}

/// Of two blocks that overlap, the one that starts first is read, then the
/// longer, and events fill what's between.
#[test]
fn blocks_that_overlap_are_read_once() {
    let objects = conversation(600);
    for (first, last) in [(1, 100), (1, 200), (150, 400), (301, 500)] {
        blocked(&objects, first, last);
    }
    // 1 to 200 and 301 to 500, then the 200 events neither holds.
    reads(&objects, 1, 600, 1 + 2 + 200);
}

/// A missing event is named with the next one there, whatever holds them,
/// and only from the first one asked for. Nothing else fails for it.
#[test]
fn a_gap_is_named_with_what_follows_it() {
    let objects = conversation(600);
    blocked(&objects, 1, 256);
    for lost in [300, 301] {
        let lost = objects.event("t", lost);
        objects.store.delete(&lost, &Expect::Any).unwrap();
    }
    let said = format!("{:#}", objects.read("t", 1).unwrap_err());
    assert!(
        said.contains("event 300 ") && said.contains("event 302 "),
        "{said}"
    );
    assert_eq!(objects.read("t", 302).unwrap().len(), 299);
    assert_eq!(objects.last("t").unwrap(), 600);
    assert_eq!(objects.threads().unwrap()[0].last, 600);
    objects.remove("t").unwrap();
    assert!(objects.store.objects.lock().unwrap().is_empty());
}

/// A removal takes every block before any event, and says it's begun
/// before each part, so no copy of what's removed stays or comes after.
#[test]
fn a_removal_takes_the_blocks_first() {
    let mut objects = conversation(1000);
    for group in 0..3 {
        blocked(&objects, group * 256 + 1, (group + 1) * 256);
    }
    // Stopped after its blocks: every event is still there.
    objects.remove_within = Duration::ZERO;
    objects.remove("t").unwrap_err();
    assert_eq!(objects.store.removals.load(SeqCst), 1);
    assert!(
        objects
            .listing(&objects.store, "t")
            .unwrap()
            .blocks
            .is_empty()
    );
    objects.remove_within = REMOVED_WITHIN;
    reads(&objects, 1, 1000, 1 + 1000);
    blocked(&objects, 1, 256);
    objects.remove("t").unwrap();
    assert!(objects.store.objects.lock().unwrap().is_empty());
    let removed = objects.store.removed.lock().unwrap();
    assert!(removed[..4].iter().all(|name| name.contains("/blocks/")));
    // Once for the listing, each of 4 parts, and the look after them.
    assert_eq!(objects.store.removals.load(SeqCst), 1 + 1 + 4 + 1);
}

/// An event past the most one may be is refused before it's written.
#[test]
fn an_event_too_large_is_refused_with_its_size() {
    let objects = conversation(0);
    let text = "x".repeat(EVENT_MAX as usize);
    let said = objects.append("t", &serde_json::json!({"seq": 1, "text": text}));
    assert!(format!("{:#}", said.unwrap_err()).contains("16777"));
    assert_eq!(objects.last("t").unwrap(), 0);
}

/// The first and last number of each block there.
fn folded(objects: &Objects<Arc<Cloud>>) -> Vec<(u64, u64)> {
    let listing = objects.listing(&objects.store, "t").unwrap();
    let blocks = listing.blocks.iter();
    blocks.map(|block| (block.first, block.last)).collect()
}

/// A fold copies each finished group's events, never the newest group's,
/// and has nothing more to do until another is finished.
#[test]
fn a_fold_copies_each_finished_group() {
    let objects = conversation(512);
    assert_eq!(objects.fold("t").unwrap(), 1);
    assert_eq!(folded(&objects), [(1, 256)]);
    put(&objects, &objects.event("t", 513), event(513));
    objects.store.requests.store(0, SeqCst);
    assert_eq!(objects.fold("t").unwrap(), 1);
    // A listing and the group's events.
    assert_eq!(objects.store.requests.load(SeqCst), 1 + 256);
    reads(&objects, 1, 513, 1 + 2 + 1);
    objects.store.requests.store(0, SeqCst);
    assert_eq!(objects.fold("t").unwrap(), 0);
    assert_eq!(objects.store.requests.load(SeqCst), 1);
}

/// A group that blocks hold only a part of is finished around them, and no
/// two blocks overlap.
#[test]
fn a_fold_goes_on_around_the_blocks_there() {
    let objects = conversation(300);
    blocked(&objects, 60, 160);
    assert_eq!(objects.fold("t").unwrap(), 2);
    assert_eq!(folded(&objects), [(1, 59), (60, 160), (161, 256)]);
    reads(&objects, 1, 300, 1 + 3 + 44);
}

/// Large events make several blocks of a group, none over its most bytes,
/// and none so small that no read would take it.
#[test]
fn a_group_of_large_events_makes_several_blocks() {
    let objects = conversation(257);
    let text = "x".repeat(25_000);
    for seq in 1..=256 {
        let large = serde_json::json!({"seq": seq, "text": text});
        put(
            &objects,
            &objects.event("t", seq),
            serde_json::to_vec(&large).unwrap(),
        );
    }
    assert_eq!(objects.fold("t").unwrap(), 6);
    assert_eq!(folded(&objects).last(), Some(&(206, 246)));
    let held = objects.store.objects.lock().unwrap();
    let blocks = held.iter().filter(|(name, _)| name.contains("/blocks/"));
    assert!(
        blocks
            .map(|(_, (bytes, _))| bytes.len() as u64)
            .all(|size| size < BLOCK_BYTES + 4096)
    );
    drop(held);
    assert_eq!(objects.read("t", 1).unwrap().len(), 257);
}

/// Stopped at any of its steps, a fold leaves a conversation that reads
/// whole and takes the next event, and the next fold finishes.
#[test]
fn a_fold_stopped_at_any_step_is_finished_by_the_next() {
    let mut finished = false;
    for step in 0..32 {
        let objects = conversation(600);
        *objects.store.left.lock().unwrap() = Some(step);
        let stopped = objects.fold("t");
        *objects.store.left.lock().unwrap() = None;
        assert_eq!(objects.read("t", 1).unwrap().len(), 600);
        let next = serde_json::json!({"seq": 601});
        assert_eq!(objects.append("t", &next).unwrap(), Reply::Done);
        finished = stopped.is_ok();
        let wrote = objects.fold("t").unwrap();
        assert!(!finished || wrote == 0);
        assert_eq!(folded(&objects), [(1, 256), (257, 512)], "step {step}");
        if finished {
            break;
        }
    }
    assert!(finished);
}

/// A conversation removed and begun again while a fold holds its events
/// gets no block of the old one.
#[test]
fn a_removal_ends_a_fold_that_began_before_it() {
    let objects = conversation(300);
    let other = Objects::new(objects.store.clone(), agent());
    *objects.store.meanwhile.lock().unwrap() = Some(Box::new(move || {
        other.remove("t").unwrap();
        // As many again, each as large, so only the count tells.
        for seq in 1..=300 {
            put(&other, &other.event("t", seq), event(seq));
        }
    }));
    assert_eq!(objects.fold("t").unwrap(), 0);
    assert_eq!(folded(&objects), []);
    assert_eq!(objects.read("t", 1).unwrap().len(), 300);
}

/// Two folds at once write each block once.
#[test]
fn two_folds_at_once_write_no_block_twice() {
    let objects = conversation(600);
    let other = Objects::new(objects.store.clone(), agent());
    *objects.store.meanwhile.lock().unwrap() =
        Some(Box::new(move || assert_eq!(other.fold("t").unwrap(), 2)));
    assert_eq!(objects.fold("t").unwrap(), 0);
    assert_eq!(folded(&objects), [(1, 256), (257, 512)]);
}

/// Another computer, which no lock here keeps out, folds between a fold's
/// look and its write: the blocks are the same, or overlap, and every event
/// is read once.
#[test]
fn another_computers_fold_changes_no_event() {
    for (first, last) in [(1, 256), (1, 100), (100, 256)] {
        let objects = conversation(600);
        let other = Objects::new(objects.store.clone(), agent());
        *objects.store.before_put.lock().unwrap() = Some(Box::new(move || {
            blocked(&other, first, last);
        }));
        assert_eq!(objects.fold("t").unwrap(), 2);
        let asked = 1 + 2 + 88;
        reads(&objects, 1, 600, asked);
        assert_eq!(objects.fold("t").unwrap(), 0);
        objects.remove("t").unwrap();
        assert!(objects.store.objects.lock().unwrap().is_empty());
    }
}

/// Another computer's removal isn't counted here, so a fold may write a
/// block after it, of events it read before. A conversation begun again
/// under that name, each event as large as the old one, reads its own.
#[test]
fn a_block_of_replaced_events_is_never_read() {
    for reading in [false, true] {
        let objects = conversation(300);
        let other = Objects::new(objects.store.clone(), agent());
        let replaced = Box::new(move || {
            for seq in 1..=300 {
                let new = String::from_utf8(event(seq))
                    .unwrap()
                    .replace("event ", "OTHER ");
                let name = other.event("t", seq);
                other.store.delete(&name, &Expect::Any).unwrap();
                put(&other, &name, new.into_bytes());
            }
        });
        let when = match reading {
            true => &objects.store.meanwhile,
            false => &objects.store.before_put,
        };
        *when.lock().unwrap() = Some(replaced);
        assert_eq!(objects.fold("t").unwrap(), 1);
        let read = objects.read("t", 1).unwrap();
        assert_eq!(read.len(), 300);
        let old = read
            .iter()
            .filter(|event| !event["text"].as_str().unwrap().starts_with("OTHER"));
        assert_eq!(old.count(), 0);
        assert_eq!(folded(&objects), []);
    }
}

/// An event added while a fold reads, or as it writes, is kept in its order.
#[test]
fn an_append_during_a_fold_is_kept() {
    for writing in [false, true] {
        let objects = conversation(600);
        let other = Objects::new(objects.store.clone(), agent());
        let added = Box::new(move || {
            let next = serde_json::json!({"seq": 601, "text": "event 601"});
            assert_eq!(other.append("t", &next).unwrap(), Reply::Done);
        });
        let when = match writing {
            true => &objects.store.before_put,
            false => &objects.store.meanwhile,
        };
        *when.lock().unwrap() = Some(added);
        assert_eq!(objects.fold("t").unwrap(), 2);
        reads(&objects, 1, 601, 1 + 2 + 89);
    }
}

/// Only an event that was written and begins a group starts a fold.
#[test]
fn an_event_that_begins_a_group_starts_a_fold() {
    let append = |seq: u64| Request::Append {
        agent: agent(),
        thread: "t".into(),
        event: serde_json::json!({"seq": seq}),
    };
    for (seq, reply, folds) in [
        (1, Reply::Done, false),
        (256, Reply::Done, false),
        (257, Reply::Done, true),
        (258, Reply::Done, false),
        (513, Reply::Done, true),
        (257, Reply::Taken { last: 300 }, false),
    ] {
        assert_eq!(to_fold(&append(seq), &reply).is_some(), folds, "{seq}");
    }
}

/// A store whose listing gives no times gets no block, and one that's
/// there is neither read nor removed.
#[test]
fn a_store_without_times_has_no_blocks() {
    let objects = conversation(300);
    let name = blocked(&objects, 1, 256);
    objects.store.timeless.store(true, SeqCst);
    reads(&objects, 1, 300, 1 + 300);
    assert!(there(&objects, &name));
    objects.store.delete(&name, &Expect::Any).unwrap();
    assert_eq!(objects.fold("t").unwrap(), 0);
    assert_eq!(folded(&objects), []);
}

/// A block whose first line is right, with a line that isn't its event, is
/// passed over and removed as any other bad one, and every event is read.
#[test]
fn a_block_with_a_bad_line_is_passed_over_and_removed() {
    let whole = String::from_utf8(event(7)).unwrap();
    let lines = [
        whole.replace(":7,", ":8,"),
        whole.replace("event 7", "event\n7"),
        whole.replace('{', "["),
        whole.replace("seq", "sEq"),
    ];
    for line in lines {
        assert_eq!(line.len(), whole.len());
        let objects = conversation(300);
        let name = blocked(&objects, 1, 256);
        let bytes = String::from_utf8(objects.store.get(&name).unwrap().unwrap().0).unwrap();
        put(&objects, &name, bytes.replace(&whole, &line).into_bytes());
        reads(&objects, 1, 300, 1 + 45 + 256);
        assert!(!there(&objects, &name));
    }
}

/// A cloud that's busy for now costs no block: its events are read, and
/// it's there for the next read.
#[test]
fn a_block_that_fails_for_now_is_kept() {
    let objects = conversation(600);
    let names = [blocked(&objects, 1, 256), blocked(&objects, 257, 512)];
    objects.store.busy.lock().unwrap().insert(names[1].clone());
    assert_eq!(objects.read("t", 1).unwrap().len(), 600);
    assert!(names.iter().all(|name| there(&objects, name)));
    objects.store.busy.lock().unwrap().clear();
    reads(&objects, 1, 600, 1 + 2 + 88);
}

/// A block that holds an event whose own object is gone is kept: it may
/// have the only copy. A removal still takes it.
#[test]
fn a_block_with_the_only_copy_of_an_event_is_kept() {
    let objects = conversation(300);
    let name = blocked(&objects, 1, 256);
    let lost = objects.event("t", 100);
    objects.store.delete(&lost, &Expect::Any).unwrap();
    assert!(objects.read("t", 1).is_err());
    assert!(there(&objects, &name));
    objects.remove("t").unwrap();
    assert!(objects.store.objects.lock().unwrap().is_empty());
}

/// Of many blocks, one that's damaged costs its own events and two looks
/// more, never a look at each of the rest. All that are bad are gone before
/// any of their events is read, so a read stopped then leaves none to look
/// at, and a fold is told of the conversation.
#[test]
fn bad_blocks_are_removed_before_their_events_are_read() {
    let mut objects = conversation(5_121);
    let names: Vec<_> = (0..20)
        .map(|group| blocked(&objects, group * 256 + 1, (group + 1) * 256))
        .collect();
    let damage = |name: &String| objects.store.damaged.lock().unwrap().insert(name.clone());
    damage(&names[11]);
    reads(&objects, 1, 5_121, 6 + 20 + 1 + 1 + 256);
    assert!(!there(&objects, &names[11]));
    // The rest stale or damaged, as in a bucket copied elsewhere.
    for (n, name) in names.iter().enumerate() {
        match n % 2 {
            0 => drop(damage(name)),
            _ => put(&objects, name, b"stale".to_vec()),
        }
    }
    let told = Arc::new(Mutex::new(Vec::new()));
    let tell = told.clone();
    objects = objects.telling(move |thread| tell.lock().unwrap().push(thread.to_string()));
    // Its listing and its blocks, and none of their events.
    *objects.store.left.lock().unwrap() = Some(2);
    assert!(objects.read("t", 1).is_err());
    *objects.store.left.lock().unwrap() = None;
    assert!(!names.iter().any(|name| there(&objects, name)));
    assert_eq!(*told.lock().unwrap(), ["t"]);
    assert_eq!(objects.fold("t").unwrap(), 20);
    reads(&objects, 1, 5_121, 6 + 20 + 1);
    assert_eq!(told.lock().unwrap().len(), 1);
}

/// A fold between two parts of a removal writes a block of what's still
/// there: the next part takes it before those events, so a removal stopped
/// at any step leaves no block with an event that's gone.
#[test]
fn a_removal_leaves_no_block_of_what_it_took() {
    let folded = Arc::new(AtomicUsize::new(0));
    for stop in 0..8 {
        let objects = conversation(1_000);
        let (other, parts) = (
            Objects::new(objects.store.clone(), agent()),
            AtomicUsize::new(0),
        );
        let (store, wrote) = (objects.store.clone(), folded.clone());
        *objects.store.between.lock().unwrap() = Some(Box::new(move || {
            anyhow::ensure!(parts.fetch_add(1, SeqCst) != stop, "stopped");
            wrote.fetch_add(other.fold("t")?, SeqCst);
            Ok(())
        }));
        let stopped = objects.remove("t").is_err();
        *store.between.lock().unwrap() = None;
        let listing = objects.listing(&objects.store, "t").unwrap();
        for block in &listing.blocks {
            let there = listing.entries.range(block.first..=block.last).count();
            assert_eq!(there as u64, block.last - block.first + 1, "stop {stop}");
        }
        if !stopped {
            assert!(objects.store.objects.lock().unwrap().is_empty());
            break;
        }
    }
    assert!(folded.load(SeqCst) > 0, "no fold wrote a block");
}

/// A read that finds blocks missing, however they went, has them made
/// before it reads any event, and ends in time for that to go on. One
/// whose blocks are all there, or that nothing makes blocks for, takes as
/// long as it takes.
#[test]
fn a_read_without_its_blocks_has_them_made_and_ends_in_time() {
    let mut objects = conversation(5_121);
    objects.read_within = Duration::ZERO;
    assert_eq!(objects.read("t", 1).unwrap().len(), 5_121);
    let told = Arc::new(AtomicUsize::new(0));
    let tell = told.clone();
    objects = objects.telling(move |_| {
        tell.fetch_add(1, SeqCst);
    });
    // None there, then some.
    for reads in 1..=2 {
        objects.store.requests.store(0, SeqCst);
        let said = format!("{:#}", objects.read("t", 1).unwrap_err());
        assert!(said.contains("try again"), "{said}");
        assert_eq!(told.load(SeqCst), reads);
        assert!(objects.store.requests.load(SeqCst) <= 6 + 1 + 1_024);
        blocked(&objects, 1, 256);
    }
    assert_eq!(objects.fold("t").unwrap(), 19);
    reads(&objects, 1, 5_121, 6 + 20 + 1);
    assert_eq!(told.load(SeqCst), 2);
}

/// Whoever waits to write has a turn before a long removal is done.
#[test]
fn a_removal_gives_way_between_its_parts() {
    let objects = conversation(320 * 20);
    let dir = link_test_kit::TempDir::new("removal-turns");
    let lock = dir.join("lock");
    std::fs::write(&lock, "").unwrap();
    objects.store.lock.set(lock).unwrap();
    let store = objects.store.clone();
    let (waits, waiting) = std::sync::mpsc::channel();
    let waits = Mutex::new(Some(waits));
    *objects.store.between.lock().unwrap() = Some(Box::new(move || {
        if let Some(waits) = waits.lock().unwrap().take() {
            waits.send(()).unwrap();
        }
        Ok(())
    }));
    let writer = std::thread::spawn(move || {
        waiting.recv().unwrap();
        let _held = store.hold().unwrap();
        store.objects.lock().unwrap().len()
    });
    objects.remove("t").unwrap();
    assert!(writer.join().unwrap() > 0, "it waited for the whole of it");
}
