//! The change journal ([`Journal`]): the paths that may have changed
//! since they were indexed, written by whoever learns of a change (a
//! watch on the folder, the files bridge's notice, a conversation's
//! store) and drained by the index's writer, so no call walks the folder.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What wakes the writer when a change is noted.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The paths that may have changed, and whether a whole walk is asked.
#[derive(Default)]
pub struct Journal {
    noted: Mutex<Noted>,
    /// Whether a walk of the whole folder is asked: a watch lost events
    /// or can't see a part, or a folder appeared.
    walk: AtomicBool,
    /// Whether the folder's watch reaches all of it: else it's walked
    /// more often ([`crate::limits::Limits::walk_unwatched_secs`]).
    watched: AtomicBool,
    /// Why a watch can't reach all of it, said in memory's status.
    unwatched: Mutex<Option<String>>,
    waker: Mutex<Option<Waker>>,
    /// How many changes were noted ([`Journal::note`]), ever: a batch
    /// being written stops at the next file once it grows
    /// ([`Journal::notes`]).
    notes: AtomicU64,
}

#[derive(Default)]
struct Noted {
    paths: BTreeSet<String>,
    /// The paths that couldn't be reached, each tried again when it's due.
    later: BTreeMap<String, Later>,
    /// The walk to try again, the last one's listing having failed: it
    /// finds every path noted before it.
    walk: Option<Later>,
    /// When a path was last noted.
    last: Option<Instant>,
}

/// When a path that couldn't be reached, or a walk that failed, is tried
/// again.
struct Later {
    due: Instant,
    /// How long it waits, twice as long after each try.
    wait: Duration,
    /// Taken to be tried, and not heard of since.
    taken: bool,
}

impl Later {
    /// The next try after one that failed, `before` it: after
    /// [`crate::limits::Limits::reread_secs`] at first, and twice as long
    /// each time, up to [`crate::limits::Limits::walk_every_secs`].
    fn after(before: Option<&Later>, now: Instant) -> Later {
        let limits = crate::limits::limits();
        let wait = before.map_or(Duration::from_secs(limits.reread_secs), |later| {
            (later.wait * 2).min(Duration::from_secs(limits.walk_every_secs))
        });
        Later {
            due: now + wait,
            wait,
            taken: false,
        }
    }

    fn ready(&self, now: Instant) -> bool {
        !self.taken && self.due <= now
    }
}

impl Journal {
    /// `path` (from the folder served) may have changed: the writer is
    /// woken to index it.
    pub fn note(&self, path: impl Into<String>) {
        {
            let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
            noted.paths.insert(path.into());
            noted.last = Some(Instant::now());
        }
        self.notes.fetch_add(1, Ordering::SeqCst);
        self.wake();
    }

    /// How many changes were noted, ever: a path tried again
    /// ([`Journal::retry`]) isn't one.
    pub(crate) fn notes(&self) -> u64 {
        self.notes.load(Ordering::SeqCst)
    }

    /// `path` couldn't be reached: it's tried again after a while, twice
    /// as long after each try that fails, up to
    /// [`crate::limits::Limits::walk_every_secs`], when a walk finds it
    /// anyway. The writer isn't woken for it. Whether this is news: its
    /// first try to fail, to be said once.
    pub(crate) fn retry(&self, path: &str) -> bool {
        let limits = crate::limits::limits();
        let most = Duration::from_secs(limits.walk_every_secs);
        let now = Instant::now();
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        // One tried and not back since was read.
        noted
            .later
            .retain(|_, later| !later.taken || now < later.due + most);
        let failing = noted.later.contains_key(path);
        if noted.later.len() < limits.passed_max || failing {
            let later = Later::after(noted.later.get(path), now);
            noted.later.insert(path.to_string(), later);
        }
        !failing
    }

    /// `path` was read: it isn't failing any more.
    pub(crate) fn reached(&self, path: &str) {
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.later.remove(path);
    }

    /// Whether `path` couldn't be reached when it was last tried.
    pub(crate) fn failing(&self, path: &str) -> bool {
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.later.contains_key(path)
    }

    /// A walk ended, whether it `listed` the folder or failed: then it's
    /// tried again after a while, twice as long each time.
    pub(crate) fn walked(&self, listed: bool) {
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.walk = (!listed).then(|| Later::after(noted.walk.as_ref(), Instant::now()));
    }

    /// Whether the last walk failed, and is to be tried again.
    pub(crate) fn unlisted(&self) -> bool {
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.walk.is_some()
    }

    /// Whether a walk that failed is due again.
    fn walk_due(&self) -> bool {
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        noted.walk.as_ref().is_some_and(|later| later.ready(now))
    }

    /// A walk of the whole folder is asked, soon.
    pub fn walk(&self) {
        self.walk.store(true, Ordering::SeqCst);
        self.wake();
    }

    /// Whether a walk of the whole folder is asked, and not taken yet.
    pub fn walk_asked(&self) -> bool {
        self.walk.load(Ordering::SeqCst)
    }

    /// Whether anything waits: a path noted, or a walk asked or due again.
    pub(crate) fn news(&self) -> bool {
        self.walk.load(Ordering::SeqCst) || self.walk_due() || self.ready()
    }

    /// Whether a path is to be indexed now: noted, or due again.
    pub(crate) fn ready(&self) -> bool {
        let now = Instant::now();
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        !noted.paths.is_empty() || noted.later.values().any(|later| later.ready(now))
    }

    /// Whether a walk was asked, the ask taken, or is due again.
    pub(crate) fn take_walk(&self) -> bool {
        self.walk.swap(false, Ordering::SeqCst) || self.walk_due()
    }

    /// Up to `most` paths noted, taken, the first by name.
    pub(crate) fn take(&self, most: usize) -> Vec<String> {
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        let mut taken: Vec<String> = noted.paths.iter().take(most).cloned().collect();
        for path in &taken {
            noted.paths.remove(path);
        }
        let now = Instant::now();
        let due = noted.later.iter_mut().filter(|(_, later)| later.ready(now));
        let left = most - taken.len();
        for (path, later) in due.take(left) {
            later.taken = true;
            taken.push(path.clone());
        }
        taken
    }

    /// Every path noted, forgotten: a walk sees them all.
    pub(crate) fn clear(&self) {
        let mut noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        noted.paths.clear();
        for later in noted.later.values_mut() {
            later.taken = true;
        }
    }

    /// How many paths wait to be indexed, those to try again too, a walk
    /// to try again as one.
    pub fn waiting(&self) -> usize {
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        let later = noted.later.values().filter(|later| !later.taken).count();
        noted.paths.len() + later + usize::from(noted.walk.is_some())
    }

    /// When a path was last noted, while any waits, or was due again.
    pub(crate) fn last(&self) -> Option<Instant> {
        let noted = self.noted.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let due = noted.later.values().filter(|later| later.ready(now));
        let due = due.map(|later| later.due).min();
        noted.last.filter(|_| !noted.paths.is_empty()).or(due)
    }

    /// Notes whether a watch reaches the whole folder, and why not.
    pub fn watching(&self, why_not: Option<String>) {
        self.watched.store(why_not.is_none(), Ordering::SeqCst);
        *self.unwatched.lock().unwrap_or_else(|e| e.into_inner()) = why_not;
    }

    /// Whether a watch reaches the whole folder.
    pub(crate) fn watched(&self) -> bool {
        self.watched.load(Ordering::SeqCst)
    }

    /// Why a watch can't reach all of it, if it can't.
    pub(crate) fn unwatched(&self) -> Option<String> {
        self.unwatched
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// What wakes the writer from now on.
    pub fn wake_with(&self, waker: Waker) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
    }

    fn wake(&self) {
        let waker = self.waker.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(waker) = waker {
            waker();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path that keeps failing waits twice as long each time, up to a
    /// walk's, and is taken only once it's due.
    #[test]
    fn a_path_that_keeps_failing_waits_longer_each_time() {
        let journal = Journal::default();
        let limits = crate::limits::limits();
        let mut waits = Vec::new();
        for _ in 0..12 {
            let first = waits.is_empty();
            assert_eq!(journal.retry("memory/a.md"), first, "said once");
            assert_eq!(journal.waiting(), 1);
            assert!(!journal.ready() && journal.take(10).is_empty());
            let mut noted = journal.noted.lock().unwrap();
            let later = noted.later.get_mut("memory/a.md").unwrap();
            waits.push(later.wait.as_secs());
            // Its time comes.
            later.due = Instant::now();
            drop(noted);
            assert!(journal.ready());
            assert_eq!(journal.take(10), ["memory/a.md"]);
            assert_eq!(journal.waiting(), 0);
        }
        assert_eq!(waits[..3], [2, 4, 8]);
        assert_eq!(waits[11], limits.walk_every_secs);
        // Read, it's forgotten: failing again is news.
        journal.reached("memory/a.md");
        assert!(journal.retry("memory/a.md"));
    }

    /// A walk that fails is tried again only once it's due, later each
    /// time, and one that lists the folder ends it.
    #[test]
    fn a_walk_that_keeps_failing_waits_longer_each_time() {
        let journal = Journal::default();
        let mut waits = Vec::new();
        for _ in 0..12 {
            journal.walked(false);
            assert!(journal.unlisted() && !journal.news() && !journal.take_walk());
            let mut noted = journal.noted.lock().unwrap();
            let later = noted.walk.as_mut().unwrap();
            waits.push(later.wait.as_secs());
            later.due = Instant::now();
            drop(noted);
            assert!(journal.news() && journal.take_walk());
        }
        assert_eq!(waits[..3], [2, 4, 8]);
        assert_eq!(waits[11], crate::limits::limits().walk_every_secs);
        journal.walked(true);
        assert!(!journal.unlisted() && !journal.news() && journal.waiting() == 0);
    }
}
