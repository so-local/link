//! Native session operations share the capture barrier. A capture owns it
//! exclusively until its native calls, file operations and routing commit end.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use link_interactions::stops::{News, Work};
use tokio::sync::{
    Mutex as AsyncMutex, MutexGuard, OwnedMutexGuard, OwnedRwLockReadGuard, OwnedRwLockWriteGuard,
    RwLock, watch,
};

pub(crate) type Capture = Arc<OwnedRwLockWriteGuard<()>>;

pub(crate) struct Activity {
    access: Arc<RwLock<()>>,
    serial: Option<AsyncMutex<()>>,
    threads: Mutex<HashMap<String, Running>>,
    /// When the last operation ended.
    ended: Mutex<std::time::Instant>,
}

/// A conversation's operations: the lock each holds as it runs, and its
/// turns.
#[derive(Clone, Default)]
struct Running {
    lock: Arc<AsyncMutex<()>>,
    turns: watch::Sender<Turns>,
}

/// A conversation's turns, numbered as they came in, from 1.
#[derive(Default)]
struct Turns {
    last: u64,
    /// Each that runs, or waits to.
    open: BTreeMap<u64, Turn>,
}

/// One turn that runs, or waits to.
struct Turn {
    /// What it answers.
    work: Work,
    /// Whether it's past its wait, and so under way.
    running: bool,
    /// Whether it was asked to end.
    asked: bool,
}

impl Turns {
    fn asked(&self, turn: u64) -> bool {
        self.open.get(&turn).is_some_and(|turn| turn.asked)
    }
}

/// A turn's own view of whether it was asked to end.
#[derive(Clone)]
pub(crate) struct Stop {
    turns: watch::Receiver<Turns>,
    turn: u64,
}

impl Stop {
    /// Whether it was asked to end.
    pub fn asked(&self) -> bool {
        self.turns.borrow().asked(self.turn)
    }

    /// `work`'s own, or none once the turn is asked to end, the work
    /// dropped where it was.
    pub async fn unless<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        let mut turns = self.turns.clone();
        tokio::select! {
            biased;
            Ok(_) = turns.wait_for(|turns| turns.asked(self.turn)) => None,
            done = work => Some(done),
        }
    }
}

/// The turns a stop asked to end.
pub(crate) struct Stopping {
    turns: watch::Receiver<Turns>,
    which: Vec<u64>,
}

impl Stopping {
    /// Once each has ended.
    pub async fn ended(mut self) {
        let which = self.which;
        let ended = |turns: &Turns| !which.iter().any(|turn| turns.open.contains_key(turn));
        // An error is its channel closed: no operation of it is left.
        drop(self.turns.wait_for(ended).await);
    }
}

impl Activity {
    pub fn new(single_session: bool) -> Self {
        Self {
            access: Arc::default(),
            serial: single_session.then(AsyncMutex::default),
            threads: Mutex::default(),
            ended: Mutex::new(std::time::Instant::now()),
        }
    }

    /// Exclude every operation and capture, only when none runs or waits
    /// and the last ended at least `idle` ago.
    pub fn unused(&self, idle: std::time::Duration) -> Option<OwnedRwLockWriteGuard<()>> {
        let alone = self.access.clone().try_write_owned().ok()?;
        (crate::harness::lock(&self.ended).elapsed() >= idle).then_some(alone)
    }

    /// An admitted session operation, including time waiting behind an
    /// earlier operation. A queued capture prevents later admissions.
    pub async fn enter<'a>(&'a self, thread: &'a str) -> SessionOperation<'a> {
        let mut operation = self.begin(thread, None).0;
        operation.admitted().await;
        operation
    }

    /// A turn of `thread` answering `work`, to be
    /// admitted: from here on, before it waits for anything, a stop of the
    /// conversation reaches it.
    pub fn turn<'a>(&'a self, thread: &'a str, work: Work) -> (SessionOperation<'a>, Stop) {
        self.begin(thread, Some(work))
    }

    fn begin<'a>(&'a self, thread: &'a str, work: Option<Work>) -> (SessionOperation<'a>, Stop) {
        // Held until it's numbered: a stop that tells the harness sees it.
        let mut threads = crate::harness::lock(&self.threads);
        let running = threads.entry(thread.to_string()).or_default().clone();
        let mut number = 0;
        if let Some(work) = work {
            running.turns.send_modify(|turns| {
                turns.last += 1;
                number = turns.last;
                let turn = Turn {
                    work,
                    running: false,
                    asked: false,
                };
                turns.open.insert(number, turn);
            });
        }
        drop(threads);
        let stop = Stop {
            turns: running.turns.subscribe(),
            turn: number,
        };
        // Made before waiting, so cancellation removes an unused entry.
        let operation = SessionOperation {
            activity: self,
            thread,
            running,
            turn: number,
            held: None,
            serial: None,
            reading: None,
        };
        (operation, stop)
    }

    /// How many turns run, or wait to, whoever still listens for them.
    pub fn open(&self) -> usize {
        let threads = crate::harness::lock(&self.threads);
        let open = |running: &Running| running.turns.borrow().open.len();
        threads.values().map(open).sum()
    }

    /// Whether a turn of `thread` runs, or waits to.
    pub fn busy(&self, thread: &str) -> bool {
        let threads = crate::harness::lock(&self.threads);
        let running = threads.get(thread);
        running.is_some_and(|running| !running.turns.borrow().open.is_empty())
    }

    /// How many turns of `thread` run, or wait to.
    #[cfg(test)]
    pub fn turns(&self, thread: &str) -> usize {
        let threads = crate::harness::lock(&self.threads);
        let open = |running: &Running| running.turns.borrow().open.len();
        threads.get(thread).map_or(0, open)
    }

    /// Asks each turn of `thread` that runs, or waits to, to end: none
    /// when it has none. A turn that comes in later runs.
    pub fn stop(&self, thread: &str) -> Option<Stopping> {
        self.ask(thread, |_| true)
    }

    /// Asks the turn of `thread` under way to end, if `news` ends it: none
    /// when there's no such turn. One still waiting looks for itself as its
    /// turn comes.
    pub fn end(&self, thread: &str, news: &News) -> Option<Stopping> {
        self.ask(thread, |turn| {
            turn.running && news.holds(turn.work).is_some()
        })
    }

    fn ask(&self, thread: &str, which: impl Fn(&Turn) -> bool) -> Option<Stopping> {
        let threads = crate::harness::lock(&self.threads);
        let turns = &threads.get(thread)?.turns;
        let mut asked = Vec::new();
        turns.send_modify(|turns| {
            for (number, turn) in &mut turns.open {
                if which(turn) {
                    turn.asked = true;
                    asked.push(*number);
                }
            }
        });
        (!asked.is_empty()).then(|| Stopping {
            turns: turns.subscribe(),
            which: asked,
        })
    }

    /// Does `tell`, which has the harness end what it runs of `thread`,
    /// unless every turn `stopping` asked to end has, and another runs or
    /// waits: that one is a later message's. No turn comes in or ends as
    /// it tells.
    pub fn tell(&self, thread: &str, stopping: Option<&Stopping>, tell: impl FnOnce()) {
        let threads = crate::harness::lock(&self.threads);
        let theirs = stopping.is_some_and(|stopping| {
            let turns = stopping.turns.borrow();
            (stopping.which.iter()).any(|turn| turns.open.contains_key(turn))
        });
        let other = threads
            .get(thread)
            .is_some_and(|running| !running.turns.borrow().open.is_empty());
        if theirs || !other {
            tell();
        }
    }

    /// Wait for admitted operations, then exclude new ones through the
    /// complete capture. A blocking store retains a clone during its I/O.
    pub async fn capture(&self) -> anyhow::Result<Capture> {
        tokio::time::timeout(crate::harness::TURN_WAIT, self.access.clone().write_owned())
            .await
            .map(Arc::new)
            .map_err(|_| anyhow::anyhow!("a session operation is running: ask again once it ends"))
    }
}

pub(crate) struct SessionOperation<'a> {
    activity: &'a Activity,
    thread: &'a str,
    running: Running,
    /// Its number, when it's a turn; else 0.
    turn: u64,
    held: Option<OwnedMutexGuard<()>>,
    serial: Option<MutexGuard<'a, ()>>,
    reading: Option<OwnedRwLockReadGuard<()>>,
}

impl SessionOperation<'_> {
    /// Waits behind a capture, and the operations before it.
    pub async fn admitted(&mut self) {
        self.reading = Some(self.activity.access.clone().read_owned().await);
        if let Some(serial) = &self.activity.serial {
            self.serial = Some(serial.lock().await);
        }
        self.held = Some(self.running.lock.clone().lock_owned().await);
        if self.turn > 0 {
            // From here a stop of the conversation ends it.
            self.running.turns.send_modify(|turns| {
                if let Some(turn) = turns.open.get_mut(&self.turn) {
                    turn.running = true;
                }
            });
        }
    }
}

impl Drop for SessionOperation<'_> {
    fn drop(&mut self) {
        *crate::harness::lock(&self.activity.ended) = std::time::Instant::now();
        let mut threads = crate::harness::lock(&self.activity.threads);
        if self.turn > 0 {
            self.running.turns.send_modify(|turns| {
                turns.open.remove(&self.turn);
            });
        }
        // The table and this operation, plus its acquired lock when present.
        // Every other waiter also owns a reference under this same table lock.
        let own = 2 + usize::from(self.held.is_some());
        if Arc::strong_count(&self.running.lock) == own {
            threads.remove(self.thread);
        }
    }
}

#[cfg(test)]
mod tests;
