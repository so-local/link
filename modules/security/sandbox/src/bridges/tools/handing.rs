//! Handing a message to a tool's server, and a call at the moment it's made.
//!
//! A server may stop reading: one that hangs, or is busy with another call.
//! Whoever sends to it then waits, and a wait must hold nothing that anyone
//! else needs. So a call goes in two steps:
//!
//! 1. **On its way.** All of its line but the last [`END`] bytes is written,
//!    and the server's input has room for those, however long that takes.
//!    Only the session's own input is held. A server acts on a whole line,
//!    and what's there isn't JSON yet, so no call is made.
//! 2. **Made.** The locks are taken ([`Admission::admit`]), everything the
//!    call must pass is read once more under them, a yes is spent, and the
//!    end is written. Nothing here waits for the server: the room was there,
//!    and only the holder of the input fills it.
//!
//! What the locks are for holds as if they were kept all along:
//!
//! - **A stop, a grant or a tool taken away is never followed by a call it
//!   should have prevented.** Whoever changes one of what the locks keep
//!   (the tool and its rules, an agent's stops) holds that lock as
//!   they do. Either they come first, and the look under the locks finds the
//!   change, or the call's last byte was written before they began. What no
//!   lock keeps, a grant and a paused sandbox, is read as late as it can be:
//!   the pause under the locks, and the grant at most [`GRANT_FRESH`] before
//!   them. Where taking them took longer, they're let go, and it's asked
//!   again.
//!
//! [`GRANT_FRESH`]: crate::constants::GRANT_FRESH
//! - **One yes makes one call once.** The yes is spent under the locks and
//!   before the end is written, and no step between can be cancelled, so a
//!   caller that leaves either had its call made, and it's followed to its
//!   answer, or didn't, and its yes is settled as never used. If the end
//!   can't be written after all, nobody can say, and it's settled so.
//! - **Half a line is never completed by the next.** A message given up
//!   halfway ends its session: nothing more is sent, and a new session
//!   starts for the next call. The calls its server has are answered first.
//! - **A server that can't answer gets no call.** Once its output has ended,
//!   what's on its way is given up, and none is made.
//!
//! A server that takes nothing for [`Session::reads`], while nobody waits
//! for a call it has, has stopped reading, and its session is ended too.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{MutexGuard, oneshot};

use super::left::Follower;
use super::metadata::Admission;
use super::session::{Answered, Caller, Input, InputGone, MOST_PENDING, Session};
use crate::bridges::asks::Application;
use crate::constants::{CALL_LOOK, TOOL_LEFT};

/// How much of a call's line is written as it's made: what a pipe with any
/// room takes whole.
const END: usize = libc::PIPE_BUF;

/// Why a message wasn't handed over, or can't be said to be.
#[derive(Debug)]
pub(super) enum Unsent {
    /// It may not be, and its server has none of it.
    Refused(anyhow::Error),
    /// Its server couldn't take it.
    Failed(anyhow::Error),
}

impl Unsent {
    pub(super) fn into_inner(self) -> anyhow::Error {
        match self {
            Self::Refused(err) | Self::Failed(err) => err,
        }
    }
}

/// A request its server has, until it's answered.
pub(super) struct Handed {
    pub(super) id: String,
    pub(super) answer: oneshot::Receiver<Answered>,
    /// Whether it's a tool's call, which may have been done though it's
    /// never answered.
    pub(super) called: bool,
    pub(super) caller: Caller,
    /// What its outcome is reported to.
    pub(super) application: Option<Application>,
    /// Who follows it once its caller leaves.
    pub(super) follower: Option<Follower>,
}

impl Session {
    /// Hands over the request `message`, once `admission` lets it, where
    /// it's one that must pass. Dropped before it's done, no call is made.
    pub(super) async fn hand(
        self: &Arc<Self>,
        message: &Value,
        mut admission: Option<Admission<'_>>,
    ) -> Result<Handed, Unsent> {
        let handed = self.handed(message, admission.as_mut()).await;
        if let (Err(unsent), Some(admission)) = (&handed, admission) {
            let (Unsent::Refused(err) | Unsent::Failed(err)) = unsent;
            admission.never_made(&err.to_string());
        }
        handed
    }

    async fn handed(
        self: &Arc<Self>,
        message: &Value,
        admission: Option<&mut Admission<'_>>,
    ) -> Result<Handed, Unsent> {
        let id = match message.get("id") {
            Some(id) => id.to_string(),
            None => return Err(Unsent::Refused(anyhow::anyhow!("a request without an id"))),
        };
        let called = message["method"] == "tools/call";
        // Written out only once it's sent: those before it may take long.
        let (mut sending, line) = self.sending(message).await.map_err(Unsent::Failed)?;
        // Added to only by who holds the input, so there's room until this
        // one is.
        if self.pending().len() >= MOST_PENDING {
            return Err(Unsent::Refused(anyhow::anyhow!(
                "tool {} has {MOST_PENDING} calls waiting on it already: try again once one is answered",
                self.tool
            )));
        }
        let Some(admission) = admission else {
            // Before it's sent, as its answer may come at once.
            let answer = self.awaits(&id);
            let (answer, caller) = answer.ok_or_else(|| Unsent::Failed(sending.over()))?;
            sending.own = Some(id.clone());
            sending.write(&line).await.map_err(Unsent::Failed)?;
            return Ok(Handed {
                id,
                answer,
                called,
                caller,
                application: None,
                follower: None,
            });
        };
        let (start, end) = line.split_at(line.len().saturating_sub(END));
        if !start.is_empty() {
            // Refused here, its session goes on.
            admission.look().map_err(Unsent::Refused)?;
            sending.write(start).await.map_err(Unsent::Failed)?;
        }
        sending.room().await.map_err(Unsent::Failed)?;
        let admitted = admission.admit(self).await;
        // Nothing waits from here on.
        let (locks, application) = match admitted {
            Ok(admitted) => admitted,
            Err(_) if self.has_ended() => return Err(Unsent::Failed(sending.over())),
            Err(err) => return Err(Unsent::Refused(err)),
        };
        // Its output may have ended since, as nothing keeps that.
        let answer = self.awaits(&id);
        let (answer, caller) = answer.ok_or_else(|| Unsent::Failed(sending.over()))?;
        sending.end(end).map_err(Unsent::Failed)?;
        drop(locks);
        Ok(Handed {
            id,
            answer,
            called,
            caller,
            application,
            follower: Some(admission.tools.follower()),
        })
    }

    /// Sends `message` without waiting for an answer (a notification). A
    /// server whose input is gone (killed, its output's end not yet seen) is
    /// ended here. Only a write that delivered zero bytes says
    /// [`InputGone`], which permits a fresh session; a partial write or
    /// failed flush has an uncertain outcome and must never authorize
    /// replay.
    pub async fn send(&self, message: &Value) -> anyhow::Result<()> {
        let (mut sending, line) = self.sending(message).await?;
        sending.write(&line).await
    }

    /// Tells its server the call it was given as `id` is cancelled, and
    /// `why`: one that doesn't read it in time isn't waited for, since the
    /// call is given up either way.
    pub(super) async fn cancel(&self, id: &Value, why: &str) {
        let message = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": id, "reason": why}});
        let failed = match tokio::time::timeout(TOOL_LEFT, self.send(&message)).await {
            Ok(Ok(())) => return,
            Ok(Err(err)) => format!("{err:#}"),
            Err(_) => "it doesn't read what it's sent".into(),
        };
        link_format::daemon::warn!("telling tool {} a call is cancelled: {failed}", self.tool);
    }

    /// Its input, for `message`, once those before it are sent, and its line.
    async fn sending(&self, message: &Value) -> anyhow::Result<(Sending<'_>, Vec<u8>)> {
        let input = self.stdin.lock().await;
        if self.has_ended() {
            anyhow::bail!(self.gone("its session ended"));
        }
        let line = line(message)?;
        let sending = Sending {
            session: self,
            input,
            own: None,
            len: line.len(),
            sent: 0,
            stuck: false,
        };
        Ok((sending, line))
    }

    pub(super) fn gone(&self, why: impl ToString) -> InputGone {
        InputGone {
            tool: self.tool.clone(),
            why: why.to_string(),
        }
    }
}

fn line(message: &Value) -> anyhow::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    Ok(line)
}

/// A message of `len` bytes on its way, `sent` of them so far. Dropped
/// halfway, it ends its session.
struct Sending<'a> {
    session: &'a Session,
    input: MutexGuard<'a, Input>,
    /// Its ID, where it waits for its answer already.
    own: Option<String>,
    len: usize,
    sent: usize,
    /// Whether its server stopped reading.
    stuck: bool,
}

impl Sending<'_> {
    /// Writes `bytes`, for as long as the server takes some.
    async fn write(&mut self, bytes: &[u8]) -> anyhow::Result<()> {
        let mut left = bytes;
        let mut since = Instant::now();
        while !left.is_empty() {
            let more = self.waits(since)?;
            let write = tokio::select! {
                biased;
                () = self.session.over() => return Err(self.over()),
                write = tokio::time::timeout(more, self.input.write(left)) => write,
            };
            match write {
                // Still at work, or it's said as the next wait begins.
                Err(_) => {}
                Ok(Ok(0)) => return Err(self.lost(std::io::ErrorKind::WriteZero.into())),
                Ok(Ok(n)) => {
                    self.sent += n;
                    left = &left[n..];
                    since = Instant::now();
                }
                Ok(Err(err)) => return Err(self.lost(err)),
            }
        }
        match self.input.flush().await {
            Ok(()) => Ok(()),
            Err(err) => Err(self.lost(err)),
        }
    }

    /// Waits until the server's input takes [`END`] bytes at once.
    #[expect(
        clippy::disallowed_methods,
        reason = "Tokio says when an input takes a byte, not when it takes this many"
    )]
    async fn room(&mut self) -> anyhow::Result<()> {
        let since = Instant::now();
        while let Some(ready) = self.session.input_ready() {
            match ready {
                Ok(true) => break,
                Ok(false) if self.session.has_ended() => return Err(self.over()),
                Ok(false) => {
                    self.waits(since)?;
                    tokio::time::sleep(CALL_LOOK).await;
                }
                Err(err) => return Err(self.lost(err)),
            }
        }
        Ok(())
    }

    /// Writes `end`, the last of it, at once or not at all.
    fn end(&mut self, end: &[u8]) -> anyhow::Result<()> {
        let written = match self.session.input_fd {
            Some(fd) => write_now(fd, end),
            // Not a descriptor's: one try all the same.
            None => {
                let mut now = std::task::Context::from_waker(std::task::Waker::noop());
                match std::pin::Pin::new(&mut *self.input).poll_write(&mut now, end) {
                    std::task::Poll::Ready(written) => written,
                    std::task::Poll::Pending => Err(std::io::ErrorKind::WouldBlock.into()),
                }
            }
        };
        match written {
            Ok(n) => {
                self.sent += n;
                match n == end.len() {
                    true => Ok(()),
                    false => Err(self.lost(std::io::ErrorKind::WriteZero.into())),
                }
            }
            Err(err) => Err(self.lost(err)),
        }
    }

    /// How much longer it waits for a server that has taken nothing since
    /// `since`, unless that has stopped reading.
    fn waits(&mut self, since: Instant) -> anyhow::Result<std::time::Duration> {
        let unread = self.session.unread(since, self.own.as_deref());
        match self.session.reads.checked_sub(unread) {
            Some(more) if !more.is_zero() => Ok(more),
            _ => Err(self.stopped_reading()),
        }
    }

    /// The session ended with this on its way, so it's given up.
    fn over(&self) -> anyhow::Error {
        let why = "it closed its output";
        match self.sent {
            0 => self.session.gone(why).into(),
            _ => anyhow::anyhow!(
                "tool {} ended before it had this whole: {why}",
                self.session.tool
            ),
        }
    }

    fn stopped_reading(&mut self) -> anyhow::Error {
        self.stuck = true;
        anyhow::anyhow!(
            "tool {} read nothing for {} seconds, so its session is ended and this never \
             reached it whole",
            self.session.tool,
            self.session.reads.as_secs()
        )
    }

    /// The input failed with `err`, so its session is over.
    fn lost(&self, err: std::io::Error) -> anyhow::Error {
        self.session.ended.send_replace(true);
        let tool = &self.session.tool;
        match self.sent {
            0 => self.session.gone(err).into(),
            sent => anyhow::Error::new(err).context(format!(
                "tool {tool} lost its input after {sent} of {} bytes; the call may have been delivered",
                self.len
            )),
        }
    }
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        if self.stuck || (self.sent > 0 && self.sent < self.len) {
            self.session.cut(&mut self.input);
        }
    }
}

/// Writes `bytes` to `fd` without waiting: how many it took.
fn write_now(fd: std::os::fd::RawFd, bytes: &[u8]) -> std::io::Result<usize> {
    loop {
        // SAFETY: the session's input, open while its lock is held, and
        // non-blocking as Tokio made it; `bytes` is read alone.
        let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
        if let Ok(n) = usize::try_from(n) {
            return Ok(n);
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}
