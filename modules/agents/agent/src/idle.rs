//! An idle agent holding nothing but its bridge: an agent its spec lets
//! stop when idle (`[run] idle_after`) runs no harness, helper or sandbox
//! between messages. Its bridge, its own ([`crate::bridge::run`]) or this
//! machine's one for all ([`crate::bridges`]), listens on the agent's
//! endpoint port for it, its
//! front door ([`Door`]): each connection is passed into the agent's
//! sandbox through its proxy's folder (`in.sock`), as its proxy would,
//! and an agent asleep is started first. With no byte through the door,
//! no answer still coming through it (however long the answer pauses:
//! [`exchange`]), no turn running and no background command for
//! `idle_after`, the agent's job is stopped: its service, or, in a
//! terminal, the start's child. A command the harness left running
//! ([`commands`]) keeps it awake too, and so does a turn its harness says
//! is open ([`reaching::turns`]), whose caller may be gone.
//!
//! What it may reach is its start's to say. So one whose access changed
//! while it slept ([`access`]) is started anew, never woken with what it
//! had; and one that's paused is never woken.
//!
//! On Linux, for an agent sandboxed behind its proxy, its proxy serves
//! its endpoint into the sandbox through its folder, so the bridge serves
//! it in the proxy's place, awake or asleep, and sees every byte. Any
//! other (a Mac, where the harness listens on the loopback itself, or an
//! agent with no proxy) is handed its port as it wakes ([`Sleep::handoff`]):
//! the bridge listens only while it's asleep, lets go of the port at the
//! first connection, starts it, and passes that connection on once it
//! listens; a connection's connection meanwhile is refused and tried again
//! (`link_connection_contract`). Awake, it's idle with no connection to its
//! port open, no turn running and no background command.

use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::bridge::Carrying;

mod access;
mod anew;
pub use access::access;
mod commands;
mod exchange;
use exchange::Exchange;
mod jobs;
mod listening;
mod reaching;
pub use jobs::run_in_terminal;
use jobs::{job_pid, job_runs, start_job, start_shared, stop_job};
use reaching::{
    Asked, answers, asked, busy, connected, pipe_tcp, proxy_runs, reach_inside, set_mark, turns,
};
pub use reaching::{forget, make_ready, open_turns};

/// How an agent that stops when idle is woken and put to sleep: what its
/// plan says ([`crate::bridge::Plan`]), or its record with this machine's
/// one bridge ([`crate::bridges::Record`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sleep {
    /// Whose it is, by name.
    pub agent: String,
    /// What its access was made from as it started ([`access`]).
    pub access: String,
    /// Its endpoint's port, which the bridge serves for it.
    pub port: u16,
    /// Its proxy's folder: `in.sock`, into its sandbox, and `out.sock`,
    /// there while its proxy runs.
    pub net: PathBuf,
    /// How long it may be idle, in milliseconds (`[run] idle_after`).
    pub after_ms: u64,
    /// Its background commands' records (`run/`): one whose lock is held
    /// is running.
    pub run: PathBuf,
    /// Its conversations' folders in its data: one holding `turn.json`
    /// has a turn running.
    pub conversations: PathBuf,
    /// How its job is stopped and started.
    pub job: Job,
    /// Whether its harness listens on its port itself: the bridge then
    /// holds the port only while it's asleep, and hands it over as it
    /// wakes.
    #[serde(default)]
    pub handoff: bool,
    /// The harness its owner's agents share, which it's served by, if it
    /// is: started again when it wakes and none runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<Shared>,
}

/// Where an agent's job runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Job {
    /// Its service: its launchd label and systemd unit.
    Service { label: String, unit: String },
    /// Its start in a terminal, told through this socket.
    Terminal(PathBuf),
}

/// The harness an owner's agents share ([`Sleep::shared`]): its folder,
/// its service, and the command it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    pub dir: PathBuf,
    pub unit: String,
    pub argv: Vec<String>,
}

/// The mark of an agent asleep: `~/.lnk/safe/agents/bridges/asleep/<agent id>`,
/// so the harness its owner's agents share keeps serving it.
fn mark_of(key: &str) -> PathBuf {
    crate::bridges::dir().join("asleep").join(key)
}

/// Whether the agent keyed `key` is asleep, its job stopped for being
/// idle, to start at its next message.
pub fn asleep(key: &str) -> bool {
    mark_of(key).exists()
}

/// Whether the agent of a name may start again by itself now, asked as it
/// wakes: why not, or what holds it for that while, none where a move
/// that's still copying it does.
pub type MayWake = fn(&str) -> anyhow::Result<Option<Box<dyn std::any::Any>>>;

/// An agent's front door while the bridge carries it.
pub struct Door {
    state: Arc<State>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

struct State {
    key: String,
    name: String,
    may_wake: MayWake,
    sleep: Sleep,
    carrying: Arc<Carrying>,
    /// Its background commands' sweep, run as it wakes.
    sweeper: Option<Vec<String>>,
    /// Held while it's woken or put to sleep: whether it's asleep.
    asleep: Mutex<bool>,
    /// Connections open through the door now, by a number of its own:
    /// ended as it stops, an idle one kept open by its client among them.
    open: Mutex<std::collections::BTreeMap<usize, Open>>,
    /// Numbers them.
    opened: AtomicUsize,
    /// When a byte last went through the door, or it last woke.
    last: Mutex<Instant>,
    stop: AtomicBool,
    /// The access it was last started anew for, and when, so a start that
    /// fails is tried again, but not again and again.
    anew: Mutex<Option<anew::Tried>>,
    /// The helpers its harness keeps for itself, each seen before anyone
    /// could ask it anything: no work it left running.
    helpers: Mutex<commands::Helpers>,
}

/// A connection open through the door: to end as the agent stops, and
/// what it carries, whether an answer is still coming on it.
struct Open {
    client: TcpStream,
    /// Whether it's past the wake: one that isn't waits for the agent to
    /// sleep, then wakes it.
    inside: Arc<AtomicBool>,
    exchange: Arc<Mutex<Exchange>>,
}

/// Whether an answer is still coming on any of `open`.
fn answering(open: &std::collections::BTreeMap<usize, Open>) -> bool {
    open.values().any(|open| {
        open.exchange
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .answering()
    })
}

/// How often an agent is looked at for being idle.
const LOOK: Duration = Duration::from_secs(1);

/// How often a starting harness's own helpers are looked for.
const LEARN: Duration = Duration::from_millis(250);

/// How long a harness that listens is looked at while the gateway behind
/// it hasn't opened: longer than any adapter waits for its own.
const OPENING: Duration = Duration::from_secs(300);

/// How many times in its `idle_after` the connections to an agent's port
/// are asked of the system, which on a Mac starts a program.
const PORT_LOOKS: u32 = 10;

// How long a woken agent may take to answer: the connection contract's,
// which a bridge's challenge waits as long for.
use link_connection_contract::constants::WAKING;

impl Door {
    /// Opens the front door of `agent`, its key and its name: its port
    /// listened on, and a look each second whether it's been idle long
    /// enough to stop. Whether it's asleep now is read from its proxy: none
    /// running, it is.
    pub fn open(
        agent: (&str, &str),
        sleep: Sleep,
        may_wake: MayWake,
        carrying: Arc<Carrying>,
        sweeper: Option<Vec<String>>,
    ) -> Self {
        Self::open_on(agent, sleep, may_wake, None, carrying, sweeper)
    }

    /// [`Door::open`], on `bound` when given: its port's listener, bound
    /// already (by a test, to a port none can take in between). An agent
    /// handed its port binds it only while it's asleep, and takes none.
    fn open_on(
        (key, name): (&str, &str),
        sleep: Sleep,
        may_wake: MayWake,
        bound: Option<TcpListener>,
        carrying: Arc<Carrying>,
        sweeper: Option<Vec<String>>,
    ) -> Self {
        // One whose job runs is awake, or starting, its proxy not up yet.
        // One handed its port has no proxy to say so: it's asleep where
        // it was marked so, its bridge started again since.
        let awake = match sleep.handoff {
            true => !asleep(key) || job_runs(&sleep.job),
            false => proxy_runs(&sleep.net) || job_runs(&sleep.job),
        };
        set_mark(key, !awake);
        let state = Arc::new(State {
            key: key.to_string(),
            name: name.to_string(),
            may_wake,
            sleep,
            carrying,
            sweeper,
            asleep: Mutex::new(!awake),
            open: Mutex::new(Default::default()),
            opened: AtomicUsize::new(0),
            last: Mutex::new(Instant::now()),
            stop: AtomicBool::new(false),
            anew: Mutex::default(),
            helpers: Mutex::default(),
        });
        let mut threads = Vec::new();
        let listening = state.clone();
        threads.push(std::thread::spawn(move || listening.listen(bound)));
        let watching = state.clone();
        threads.push(std::thread::spawn(move || watching.watch()));
        // What it finished that nobody took, once it answers.
        if awake {
            let asking = state.clone();
            std::thread::spawn(move || asking.recover_soon());
            let learning = state.clone();
            std::thread::spawn(move || learning.learn_helpers());
        }
        Self { state, threads }
    }

    /// Closes it: its port let go, at once, for the agent's next start,
    /// and no more looks. A connection already in goes on.
    pub fn close(self) {
        self.state.stop.store(true, Ordering::Relaxed);
        link_format::Reported::reported(
            TcpStream::connect(("127.0.0.1", self.state.sleep.port)),
            "wake the idle listener to close it",
        );
        self.wait();
    }

    /// Whether it's closed.
    pub fn closed(&self) -> bool {
        let mut threads = self.threads.iter();
        threads.all(std::thread::JoinHandle::is_finished)
    }

    /// Waits until it's closed.
    pub fn wait(self) {
        for thread in self.threads {
            if thread.join().is_err() {
                link_format::aside_failed("wait for a front door to close", &"it panicked");
            }
        }
    }
}
