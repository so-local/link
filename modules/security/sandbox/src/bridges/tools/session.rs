//! A tool's server, running outside for one session: its stdin, and
//! the requests waiting on its answers.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, RawFd};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::bail;
use link_format::WithinExt;
use link_sandbox_contract::constants::DESCRIBE;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{oneshot, watch};

use super::calls::Calls;
use super::handing::{Handed, Unsent};
use super::room::Part;
use super::word::Word;
use super::{START_TIMEOUT, Tool, server};

/// The calls one session holds waiting on its server at once: one that
/// never answers holds no more than these.
pub(super) const MOST_PENDING: usize = 64;
/// The tools one session keeps what its server says of: a server listing
/// ever more names grows nothing past these.
const MOST_HINTS: usize = 1024;
mod activity;
mod answered;
mod calls;
mod pending;
mod reading;
mod started;
#[cfg(test)]
mod tests;

use activity::Activity;
pub(super) use activity::InFlight;
pub use answered::Answered;
pub use calls::calls;
pub(super) use pending::{Caller, Pending};
use reading::read_server;
pub(super) use started::{InputGone, Started};

/// Where a server is written to.
pub(super) type Input = Box<dyn AsyncWrite + Send + Unpin>;

/// A server running outside, for one session: its stdin, and the
/// requests waiting on its answers.
pub struct Session {
    pub(super) tool: String,
    /// What it was started as: a session whose tool has changed since
    /// (a new command, folder or `--env`, such as a token replaced) is
    /// ended, so the old process and its environment don't stay in use.
    pub(super) started: Started,
    /// What its server is taken at: nothing of Link's until it's said.
    word: OnceLock<Word>,
    /// Whether its client is Link's own, which is given each answer whole,
    /// as every client is until it's said ([`super::fenced`]).
    own_client: OnceLock<bool>,
    /// Its server's input: the process's own, or its hub's connection for
    /// a shared tool.
    pub(super) stdin: tokio::sync::Mutex<Input>,
    /// Borrowed from `stdin`, used only while its lock is held and the
    /// session hasn't ended.
    pub(super) input_fd: Option<RawFd>,
    /// How long its server may take none of what it's sent.
    pub(super) reads: Duration,
    pub(super) pending: Mutex<Pending>,
    /// The room its answers are held in, of whoever calls it.
    pub(super) part: std::sync::OnceLock<Part>,
    /// What the server says of each of its tools (from `tools/list`),
    /// shown when a call asks.
    hints: Mutex<HashMap<String, Value>>,
    /// The calls its server can put in words before they're made.
    describes: std::sync::OnceLock<Vec<String>>,
    /// Its calls being answered, until each reaches the server or is let go.
    pub(super) calls: Arc<Calls>,
    pub(super) activity: Mutex<Activity>,
    /// Whether its server's output has ended: killed, or ended on its
    /// own, it answers nothing more, so the session is gone. One cut
    /// ([`Self::cut`]) takes no more, and answers what it has.
    pub(super) ended: watch::Sender<bool>,
    /// Its server's process, when it runs its own: the leader of a group
    /// of its own, ended whole with the session.
    child: Mutex<Option<tokio::process::Child>>,
    /// Its agent's lock on [`link_files::layout::Runtime::ToolServers`],
    /// held until the server has ended: a stop of the agent waits for it.
    serving: Mutex<Option<std::fs::File>>,
}

/// An ended session's server stops whole: its input closed, then it and
/// what it started, a language server or a browser, given the sandbox's
/// `tool_stop` and ended ([`crate::bridges::stop`]), apart from the
/// session's caller.
impl Drop for Session {
    fn drop(&mut self) {
        *self.stdin.get_mut() = Box::new(tokio::io::sink());
        end_server(
            self.child.get_mut().unwrap_or_else(|err| err.into_inner()),
            self.serving
                .get_mut()
                .unwrap_or_else(|err| err.into_inner())
                .take(),
        );
    }
}

/// Stops the server `child`, its input closed, unless it was.
fn end_server(child: &mut Option<tokio::process::Child>, serving: Option<std::fs::File>) {
    let Some(child) = child.take() else {
        return;
    };
    let Some(pid) = child.id() else {
        return;
    };
    let grace = crate::settings::get().tool_stop;
    crate::bridges::stop::aside(move || {
        crate::bridges::stop::server(pid, grace);
        // Reaped once ended, with Tokio's other orphans.
        drop(child);
        drop(serving);
    });
}

impl Session {
    /// `tool`'s server, started, with what `told` says of the session it
    /// serves in its variables, over its own ([`super::route::start`]).
    pub fn start(
        tool: &Tool,
        told: &[(&str, &std::ffi::OsStr)],
        network: &link_sandbox_contract::owner_network::OwnerNetwork,
    ) -> anyhow::Result<Arc<Self>> {
        let mut command = server(tool, network);
        command.envs(told.iter().copied());
        // In a group of its own, so it ends whole; and on Linux, with this
        // proxy, as it did in the proxy's group.
        link_secretive::process::ends_with_parent(&mut command, libc::SIGKILL);
        crate::bridges::stop::whole(&mut command);
        let mut child = tokio::process::Command::from(command)
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| super::unstarted(tool, err))?;
        let stdin = child.stdin.take().within("the tool's stdin")?;
        let input_fd = Some(stdin.as_raw_fd());
        let stdout = child.stdout.take().within("the tool's stdout")?;
        Ok(Self::on(tool, stdin, input_fd, stdout, Some(child)))
    }

    /// A session of the namespace `tool`, defined in `file`, which this
    /// process serves for the sandbox whose `tools` these are.
    pub(super) fn inside(
        tool: &Tool,
        file: &Path,
        tools: &super::Tools,
    ) -> anyhow::Result<Arc<Self>> {
        let (lines, answers) = super::namespace::inside(tool, file, tools)
            .within(format!("starting tool {}", tool.name))?;
        let fd = lines.as_raw_fd();
        let session = Self::on(tool, lines, Some(fd), answers, None);
        session.takes(Word::Bridge);
        Ok(session)
    }

    /// `tool`'s session, its server written to on `stdin` and read from
    /// `stdout`, and `child` when it runs its own.
    fn on(
        tool: &Tool,
        stdin: impl AsyncWrite + Send + Unpin + 'static,
        input_fd: Option<RawFd>,
        stdout: impl AsyncRead + Send + Unpin + 'static,
        child: Option<tokio::process::Child>,
    ) -> Arc<Self> {
        let session = Arc::new(Self {
            tool: tool.name.clone(),
            started: Started::of(tool),
            word: OnceLock::new(),
            own_client: OnceLock::new(),
            stdin: tokio::sync::Mutex::new(Box::new(stdin)),
            input_fd,
            reads: crate::constants::TOOL_READS,
            pending: Default::default(),
            part: Default::default(),
            hints: Default::default(),
            describes: Default::default(),
            calls: Default::default(),
            activity: Default::default(),
            ended: Default::default(),
            child: Mutex::new(child),
            serving: Mutex::new(None),
        });
        tokio::spawn(read_server(Arc::downgrade(&session), stdout));
        session
    }

    /// A session of shared `tool`, its server the hub's (started first if
    /// it isn't running): a connection to it, ended when the session is.
    pub async fn connect(
        runtime: &Path,
        dir: &Path,
        tool: &Tool,
        network: &link_sandbox_contract::owner_network::OwnerNetwork,
        caller: Option<&str>,
    ) -> anyhow::Result<Arc<Self>> {
        let stream = crate::bridges::shared::connect(runtime, dir, tool, network, caller).await?;
        let (read, write) = stream.into_split();
        let input_fd = Some(write.as_ref().as_raw_fd());
        Ok(Self::on(tool, write, input_fd, read, None))
    }

    /// Holds `lock` until its server has ended.
    pub(super) fn serves(&self, lock: std::fs::File) {
        *self.serving.lock().unwrap_or_else(|err| err.into_inner()) = Some(lock);
    }

    /// Takes its server at `word`, before it's sent anything.
    pub(super) fn takes(&self, word: Word) {
        // Said once, as it starts.
        let _first = self.word.get_or_init(|| word);
    }

    pub(super) fn word(&self) -> Word {
        self.word.get().copied().unwrap_or_default()
    }

    /// Serves the client that said `initialize`, before it's passed on.
    pub(super) fn serves_client(&self, initialize: &Value) {
        // Said once, as it starts.
        let _first = self
            .own_client
            .get_or_init(|| super::fenced::own_client(initialize));
    }

    /// `answer`, its server's, as its client is given it.
    fn given(&self, answer: &mut Value) {
        self.word().vouch(answer);
        if self.own_client.get() == Some(&false) {
            super::fenced::text_alone(answer);
        }
    }

    /// Sends `message` (a request: it has an `id`) and waits for its
    /// answer; an error if the server ends first.
    pub async fn request(self: &Arc<Self>, message: &Value) -> anyhow::Result<Answered> {
        let _using = self.in_flight();
        let handed = self.hand(message, None).await;
        self.answered(handed.map_err(Unsent::into_inner)?).await
    }

    /// The answer to the request `handed` over. One whose outcome is
    /// reported is followed to its answer, for a while even once its caller
    /// left ([`super::left`]): no call is replayed.
    pub(super) async fn answered(self: &Arc<Self>, handed: Handed) -> anyhow::Result<Answered> {
        let Handed {
            id,
            answer,
            called,
            mut caller,
            application,
            follower,
        } = handed;
        caller.followed = application.is_some();
        let tool = self.tool.clone();
        let answer = async move {
            answer.await.map_err(|_| {
                let ended = format!("tool {tool} ended before answering");
                // It was handed the call, so it may have done it.
                match called {
                    true => anyhow::anyhow!(
                        "{ended}. Whether the call was done is unknown: check before you repeat it"
                    ),
                    false => anyhow::anyhow!(ended),
                }
            })
        };
        let Some(application) = application else {
            return answer.await;
        };
        let session = self.clone();
        let (mut sent, received) = oneshot::channel();
        tokio::spawn(async move {
            let _using = session.in_flight();
            let followed = async {
                sent.closed().await;
                match &follower {
                    Some(follower) => follower.over().await,
                    None => std::future::pending().await,
                }
            };
            let result = tokio::select! {
                biased;
                result = answer => result,
                why = followed => {
                    session.pending().remove(&id);
                    Err(anyhow::anyhow!("its caller left, and {why}"))
                }
            };
            let result = application.report(answered::outcome(&result)).and(result);
            if let Err(Err(err)) = sent.send(result) {
                // Its caller left, so only the log hears of it.
                link_format::daemon::warn!("a call whose caller left: {err:#}");
            }
        });
        received
            .await
            .map_err(|_| anyhow::anyhow!("source observer ended"))?
    }

    /// Ends it: its server is sent nothing more, a message it has half of
    /// least of all. One at work on calls answers them first, its `input`
    /// left open, as many a server ends once that closes; it's stopped as
    /// the last who waits lets the session go. One with none is stopped now.
    pub(super) fn cut(&self, input: &mut Input) {
        self.ended.send_replace(true);
        if self.pending().is_empty() {
            *input = Box::new(tokio::io::sink());
            end_server(
                &mut self.child.lock().unwrap_or_else(|err| err.into_inner()),
                self.serving
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .take(),
            );
        }
    }

    pub(super) fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(|err| err.into_inner())
    }

    pub(super) fn has_ended(&self) -> bool {
        *self.ended.borrow()
    }

    /// Returns once it has ended.
    pub(super) async fn over(&self) {
        let mut ended = self.ended.subscribe();
        if ended.wait_for(|ended| *ended).await.is_err() {
            // It's gone, and whoever waits with it.
            std::future::pending().await
        }
    }

    /// Whether a message is on its way to its server now.
    #[cfg(test)]
    pub(super) fn is_sending(&self) -> bool {
        self.stdin.try_lock().is_err()
    }

    /// Whether its server has ended or closed its input. Descendants can
    /// keep output open after the server died, so output's end alone
    /// cannot decide whether the next call may use this session.
    pub(super) fn ended(&self) -> bool {
        if self.has_ended() {
            return true;
        }
        let Ok(_input) = self.stdin.try_lock() else {
            return false;
        };
        // One it ended as this took its lock.
        if self.has_ended() {
            return true;
        }
        match self.input_ready() {
            Some(Err(_)) => {}
            Some(Ok(_)) | None => return false,
        }
        self.ended.send_replace(true);
        true
    }

    /// Whether its server's input takes a write now, where it has a
    /// descriptor to ask: an error once the server closed it. For who holds
    /// the input alone.
    pub(super) fn input_ready(&self) -> Option<std::io::Result<bool>> {
        let fd = self.input_fd?;
        let mut event = libc::pollfd {
            fd,
            events: libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: stdin's guard keeps its descriptor open for this poll.
        let checked = unsafe { libc::poll(&mut event, 1, 0) };
        if checked < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                return Some(Ok(false));
            }
            link_format::daemon::warn!("checking tool {}'s input: {err}", self.tool);
            return Some(Err(err));
        }
        if event.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Some(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
        Some(Ok(event.revents & libc::POLLOUT != 0))
    }

    pub(super) fn touch(&self) {
        self.activity
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .used = Instant::now();
    }

    pub(super) fn last_used(&self) -> Instant {
        self.activity
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .used
    }

    pub(super) fn idle_for(&self, idle: Duration) -> bool {
        let activity = self.activity.lock().unwrap_or_else(|err| err.into_inner());
        activity.active == 0 && activity.used.elapsed() >= idle
    }

    pub(super) fn in_flight(&self) -> InFlight<'_> {
        let mut activity = self.activity.lock().unwrap_or_else(|err| err.into_inner());
        activity.used = Instant::now();
        activity.active += 1;
        InFlight(self)
    }

    /// Keeps what `result` (a `tools/list` answer) says of each tool: in
    /// place of what was kept before when it's a `fresh` listing (its
    /// first page), else beside it, at most [`MOST_HINTS`] tools.
    pub(super) fn keep_hints(&self, result: &Value, fresh: bool) {
        let Some(tools) = result.pointer("/result/tools").and_then(Value::as_array) else {
            return;
        };
        if let Ok(mut hints) = self.hints.lock() {
            if fresh {
                hints.clear();
            }
            for tool in tools {
                if hints.len() >= MOST_HINTS {
                    break;
                }
                if let Some(name) = tool.get("name").and_then(Value::as_str) {
                    hints.insert(
                        name.into(),
                        tool.get("annotations").cloned().unwrap_or_default(),
                    );
                }
            }
        }
    }

    /// Keeps which calls its server can put in words, as `result`, its
    /// answer to `initialize`, says.
    pub(super) fn keep_describes(&self, result: &Value) {
        let calls = result["result"]["capabilities"]["experimental"][DESCRIBE]["calls"].as_array();
        let calls = calls.into_iter().flatten().take(MOST_HINTS);
        self.describes.get_or_init(|| {
            calls
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        });
    }

    pub(super) fn describes(&self, call: &str) -> bool {
        self.describes
            .get()
            .is_some_and(|calls| calls.iter().any(|each| each == call))
    }

    pub(super) fn hints_of(&self, call: &str) -> Value {
        self.hints
            .lock()
            .ok()
            .and_then(|h| h.get(call).cloned())
            .unwrap_or_default()
    }
}
