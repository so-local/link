//! A shared tool's hub: its one server, started and initialized once,
//! and each session's messages passed on with ids of its own.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::bail;
use link_format::WithinExt;
use serde_json::{Value, json};

use super::{MAX_LOG, key, socket};
use crate::bridges::tools::Tool;

mod server;
mod waiting;
use server::{Output, start_server};

/// The largest message passed on, each way, as the proxy's.
const MAX_MESSAGE: u64 = link_sandbox_client::routes::TOOL_MESSAGE_MAX as u64;

/// The most answers a session may have waiting for it to read: past
/// them it has stopped reading, and is ended, as if it had left.
const UNREAD_ANSWERS: usize = 64;

/// The protocol version the hub asks its server for.
const VERSION: &str = "2025-06-18";

/// Passes `from` on to `to`, at most `max` bytes of it, then a line
/// saying the rest is left out; reads it all, so its writer never waits,
/// and gives `each` every piece read, past `max` too.
fn copy_capped(
    mut from: impl std::io::Read,
    mut to: impl Write,
    max: u64,
    mut each: impl FnMut(&[u8]),
) {
    let mut written = 0u64;
    let mut buf = [0u8; 8192];
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        each(&buf[..n]);
        if written < max {
            let keep = n.min((max - written) as usize);
            link_format::Reported::reported(to.write_all(&buf[..keep]), "write to a stream");
            written += keep as u64;
            if written >= max {
                link_format::Reported::reported(
                    writeln!(
                        to,
                        "\n(the rest of the server's output is left out of this log)"
                    ),
                    "note in the server's log that its output was cut",
                );
                link_format::Reported::reported(to.flush(), "flush a stream");
            }
        }
    }
}

/// The end of what a server wrote on its errors, at most
/// [`crate::constants::SERVER_ERRORS_KEPT`] bytes, and whether they've
/// closed.
#[derive(Default)]
struct Kept {
    end: Mutex<(std::collections::VecDeque<u8>, bool)>,
    closed: std::sync::Condvar,
}

impl Kept {
    fn keep(&self, bytes: &[u8]) {
        let mut end = self.end.lock().unwrap_or_else(|e| e.into_inner());
        end.0.extend(bytes);
        let over = end
            .0
            .len()
            .saturating_sub(crate::constants::SERVER_ERRORS_KEPT);
        end.0.drain(..over);
    }

    fn close(&self) {
        self.end.lock().unwrap_or_else(|e| e.into_inner()).1 = true;
        self.closed.notify_all();
    }

    /// What it kept, once its errors have closed: a process the server
    /// left behind can hold them open, so waited for no longer than
    /// [`crate::constants::SERVER_ERRORS_WAIT`].
    fn end(&self) -> String {
        let end = self.end.lock().unwrap_or_else(|e| e.into_inner());
        let (mut end, _) = self
            .closed
            .wait_timeout_while(end, crate::constants::SERVER_ERRORS_WAIT, |end| !end.1)
            .unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(end.0.make_contiguous())
            .trim()
            .to_string()
    }
}

/// The notification that opens a session, naming the agent it's for.
pub(super) const CALLER: &str = "link/caller";

/// The hub's state: its server's input, the requests it waits on, and
/// the sessions connected.
struct Hub {
    /// Its server's input, until the hub stops and closes it.
    input: Mutex<Option<std::process::ChildStdin>>,
    /// The hub's id of each request passed on: the session that asked,
    /// and its own id.
    pending: Mutex<HashMap<u64, (u64, Value)>>,
    /// Each session's connection, to answer it on.
    sessions: Mutex<HashMap<u64, UnixStream>>,
    /// Each answered session's answers, waiting for its own thread to
    /// write them ([`Hub::answer`]).
    writers: Mutex<HashMap<u64, std::sync::mpsc::SyncSender<Vec<u8>>>>,
    next: AtomicU64,
    /// What the server answered `initialize` with, every session's.
    initialized: Value,
    /// When the last session ended, while none is open.
    idle_since: Mutex<Option<Instant>>,
    /// Told as that changes.
    idle_changed: std::sync::Condvar,
    /// Whose its sessions have been.
    callers: Mutex<waiting::Callers>,
}

impl Hub {
    /// Closes the server's input: its sign to end, closing what it
    /// started, such as a browser.
    fn close(&self) {
        if let Ok(mut input) = self.input.lock() {
            input.take();
        }
    }

    fn write(&self, message: &Value) -> anyhow::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        let mut input = self
            .input
            .lock()
            .map_err(|_| anyhow::anyhow!("the server's input"))?;
        let input = input
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("the server's input is closed"))?;
        input.write_all(&line)?;
        input.flush()?;
        Ok(())
    }

    /// Passes `message` to `session`'s own thread, which writes it, in
    /// order, never waiting: a session that stops reading holds no other's
    /// answers, nor the thread that reads the server. One with
    /// [`UNREAD_ANSWERS`] unread is ended.
    fn answer(&self, session: u64, message: &Value) {
        use std::collections::hash_map::Entry;
        let mut line = serde_json::to_vec(message).unwrap_or_default();
        line.push(b'\n');
        let (Ok(sessions), Ok(mut writers)) = (self.sessions.lock(), self.writers.lock()) else {
            return;
        };
        // Those of sessions gone end, once they've written what they had.
        writers.retain(|s, _| sessions.contains_key(s));
        let Some(stream) = sessions.get(&session) else {
            return;
        };
        let writer = match writers.entry(session) {
            Entry::Occupied(writer) => writer.into_mut(),
            Entry::Vacant(vacant) => {
                let Ok(mut out) = stream.try_clone() else {
                    return;
                };
                let (writer, lines) = std::sync::mpsc::sync_channel::<Vec<u8>>(UNREAD_ANSWERS);
                let spawned = std::thread::Builder::new().spawn(move || {
                    for line in lines {
                        if out.write_all(&line).is_err() {
                            // Gone, or ended: the rest dropped.
                            link_format::Reported::reported(
                                out.shutdown(std::net::Shutdown::Both),
                                "shut a stream down",
                            );
                            return;
                        }
                    }
                });
                if spawned.is_err() {
                    return;
                }
                vacant.insert(writer)
            }
        };
        if let Err(std::sync::mpsc::TrySendError::Full(_)) = writer.try_send(line) {
            // It stopped reading: ended, so its session ends too.
            link_format::Reported::reported(
                stream.shutdown(std::net::Shutdown::Both),
                "shut a stream down",
            );
        }
    }
}

/// `lnk sandbox mcp-shared <name> <key>`: tool `name`'s hub, as it's
/// defined with that key ([`key`]), for as long as a session uses it;
/// nothing when another hub already runs it. With no session open, it
/// ends after `idle`, or at once once `keys` binds none of the agents it
/// served (each stopped), or once the tool is removed or defined otherwise:
/// its next session is another hub's then.
#[expect(clippy::disallowed_methods, reason = "polls its lock")]
pub fn serve(
    runtime: &Path,
    dir: &Path,
    name: &str,
    defined: &str,
    idle: Duration,
    keys: Option<link_sandbox_binding::Keyring>,
) -> anyhow::Result<()> {
    let tool = crate::bridges::tools::load(dir, name)?;
    anyhow::ensure!(tool.shared, "tool {name} isn't shared: its proxy runs it");
    anyhow::ensure!(
        key(dir, &tool)? == defined,
        "tool {name} was defined again: its next session starts its new server"
    );
    let socket = socket(runtime, dir, &tool)?;
    link_files::create_private_dir(socket.parent().expect("a shared tool has a runtime folder"))?;
    let lock_path = socket.with_extension("lock");
    let lock_file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .within(format!("opening {}", lock_path.display()))?;
    // Another hub runs it, or one going idle is about to stop: waited
    // for a moment, then this one runs it.
    let tried = Instant::now();
    loop {
        // SAFETY: flock on a descriptor this process holds open.
        let locked = unsafe {
            libc::flock(
                std::os::fd::AsRawFd::as_raw_fd(&lock_file),
                libc::LOCK_EX | libc::LOCK_NB,
            )
        };
        if locked == 0 {
            break;
        }
        if link_files::nofollow::connect(&socket).is_ok()
            || tried.elapsed() > Duration::from_secs(5)
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let listener = link_sandbox_bridge::socket::listen_private(&socket)?;
    listener.set_nonblocking(true)?;
    let (stop, finished, stopped) = waiting::Stop::pair()?;
    let ended = || {
        link_format::aside_unless_missing(&socket, std::fs::remove_file(&socket));
        // The lock's inode stays: unlinking a held lock would let the
        // next hub lock another file and overlap this one's shutdown.
    };
    // What its server leaves is the hub's, never the run's that started it.
    link_secretive::process::adopt_children()?;
    let started = start_server(&tool);
    let (child, hub, output) = match started {
        Ok(started) => started,
        Err(err) => {
            ended();
            return Err(err);
        }
    };
    let hub = Arc::new(hub);
    // Its server's answers, each to the session that asked.
    let reading = hub.clone();
    std::thread::spawn(move || {
        read_server(&reading, output);
        // The server ended: so does the hub, and every session with it.
        finished.stop();
    });
    // Gone idle: stopped, its socket first, so no session reaches a hub
    // that's going.
    let watching = hub.clone();
    let idle_socket = socket.clone();
    let (dir, name, key) = (dir.to_path_buf(), name.to_string(), defined.to_string());
    std::thread::spawn(move || {
        watching.unused(
            idle,
            link_sandbox_binding::LOOK_EVERY,
            |callers| keys.as_ref().map(|keys| callers.bound(keys)),
            || !is_still(&dir, &name, &key),
        );
        link_format::aside_unless_missing(&idle_socket, std::fs::remove_file(&idle_socket));
        stop.stop();
    });
    while let Some(stream) = waiting::session(&listener, &stopped) {
        let Ok(answers) = stream.try_clone() else {
            continue;
        };
        let id = hub.next.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut sessions) = hub.sessions.lock() {
            sessions.insert(id, answers);
            hub.idle_from(None);
        }
        let hub = hub.clone();
        std::thread::spawn(move || {
            read_session(&hub, id, BufReader::new(stream));
            if let Ok(mut sessions) = hub.sessions.lock() {
                sessions.remove(&id);
                if sessions.is_empty() {
                    hub.idle_from(Some(Instant::now()));
                }
            }
            if let Ok(mut pending) = hub.pending.lock() {
                pending.retain(|_, (session, _)| *session != id);
            }
        });
    }
    // Its input closed first, so it ends on its own if it can.
    hub.close();
    drop(child);
    ended();
    Ok(())
}

/// Whether tool `name` in `dir` is still defined as its hub of `key` runs
/// it. One that can't be read may be: the next call to it says why it can't.
fn is_still(dir: &Path, name: &str, defined: &str) -> bool {
    let now = match crate::bridges::tools::defined(dir, name) {
        Ok(Some(tool)) => key(dir, &tool),
        Ok(None) => return false,
        Err(why) => Err(why),
    };
    match now {
        Ok(now) => now == defined,
        Err(why) => {
            link_format::daemon::warn!("couldn't tell whether tool {name} changed: {why:#}");
            true
        }
    }
}

/// One session's messages, until it ends: whose it is, first; `initialize` answered with the
/// server's own, once; requests passed on with ids of the hub's; of its
/// notifications, a cancel, its request's id made the hub's. The rest
/// the server already had once.
fn read_session(hub: &Hub, session: u64, mut input: BufReader<UnixStream>) {
    let mut first = true;
    while let Ok(Some(line)) = read_line(&mut input) {
        let Ok(mut message) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        // Its first line alone, which the proxy or bridge that opened it
        // writes: what a sandbox sends comes after.
        if std::mem::take(&mut first) {
            let caller = (message["method"] == CALLER)
                .then(|| message["params"]["id"].as_str())
                .flatten();
            hub.serves(caller);
        }
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match (message.get("id").cloned(), method.as_str()) {
            (Some(id), "initialize") => {
                hub.answer(
                    session,
                    &json!({"jsonrpc": "2.0", "id": id, "result": hub.initialized}),
                );
            }
            (Some(id), method) if !method.is_empty() => {
                let ours = hub.next.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut pending) = hub.pending.lock() {
                    pending.insert(ours, (session, id.clone()));
                }
                message["id"] = json!(ours);
                if hub.write(&message).is_err() {
                    hub.answer(
                        session,
                        &json!({"jsonrpc": "2.0", "id": id, "error": {
                            "code": -32603, "message": "the shared tool's server is gone"}}),
                    );
                }
            }
            (None, "notifications/cancelled") => {
                let asked = message.pointer("/params/requestId").cloned();
                let ours = hub.pending.lock().ok().and_then(|pending| {
                    pending
                        .iter()
                        .find(|(_, (s, id))| *s == session && Some(id) == asked.as_ref())
                        .map(|(ours, _)| *ours)
                });
                if let Some(ours) = ours {
                    message["params"]["requestId"] = json!(ours);
                    link_format::Reported::reported(
                        hub.write(&message),
                        "pass a session's message to the shared server",
                    );
                }
            }
            _ => {}
        }
    }
}

/// The server's messages: each answer to the session that asked, with
/// its own id; a ping answered here; its other requests refused, as the
/// proxy refuses them; its notifications dropped. What it says to the
/// server is written on a thread of its own: this one alone reads the
/// server, which may be blocked writing to it meanwhile, and the server
/// blocked on a full input with it.
fn read_server(hub: &Hub, mut output: Output) {
    std::thread::scope(|scope| {
        let (to_server, said) = std::sync::mpsc::channel::<Value>();
        scope.spawn(move || {
            for message in said {
                link_format::Reported::reported(
                    hub.write(&message),
                    "pass the shared server's reply on",
                );
            }
        });
        read_server_lines(hub, &mut output, &to_server);
        // Its writer ends with what it had.
        drop(to_server);
    });
}

/// [`read_server`]'s lines, until the server's output ends; what it says
/// to the server sent to `to_server`.
fn read_server_lines(hub: &Hub, output: &mut Output, to_server: &std::sync::mpsc::Sender<Value>) {
    while let Ok(Some(line)) = read_line(output) {
        let Ok(mut message) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        match (message.get("id").cloned(), message.get("method").cloned()) {
            (Some(id), Some(method)) => {
                let answer = match method.as_str() {
                    Some("ping") => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
                    _ => json!({"jsonrpc": "2.0", "id": id, "error": {
                        "code": -32601,
                        "message": "Link's sandbox doesn't pass a tool's requests to the client"
                    }}),
                };
                if to_server.send(answer).is_err() {
                    link_format::aside_failed("send to a listener", &"nothing is listening");
                }
            }
            (Some(id), None) => {
                let asked = id
                    .as_u64()
                    .and_then(|ours| hub.pending.lock().ok()?.remove(&ours));
                if let Some((session, theirs)) = asked {
                    message["id"] = theirs;
                    hub.answer(session, &message);
                }
            }
            _ => {}
        }
    }
}

/// One line of at most [`MAX_MESSAGE`], without its end; none at the end.
fn read_line(reader: &mut impl BufRead) -> anyhow::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = std::io::Read::take(&mut *reader, MAX_MESSAGE + 1).read_until(b'\n', &mut line)?;
    if n == 0 {
        return Ok(None);
    }
    anyhow::ensure!(
        line.len() as u64 <= MAX_MESSAGE,
        "a message over {} MB",
        MAX_MESSAGE >> 20
    );
    while line.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        line.pop();
    }
    Ok(Some(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server's output is kept up to the most, then said to be cut,
    /// and read to its end all the same.
    #[test]
    fn the_log_is_capped() {
        let from = [b'x'; 100];
        let mut to = Vec::new();
        copy_capped(&from[..], &mut to, 10, |_| {});
        let text = String::from_utf8(to).unwrap();
        assert!(text.starts_with("xxxxxxxxxx\n(the rest"), "{text}");
        assert_eq!(text.matches('x').count(), 10);
        let mut to = Vec::new();
        copy_capped(&b"short"[..], &mut to, 10, |_| {});
        assert_eq!(to, b"short");
    }

    use std::io::Read;

    /// A hub for a server running `script` (`sh -c`), initialized, with
    /// what reads the server.
    fn hub(script: &str) -> (server::Server, Arc<Hub>, Output) {
        let argv = ["sh", "-c", script].map(String::from).to_vec();
        let tool = Tool::here("fake", argv, &[], Default::default(), vec![]).unwrap();
        let (child, hub, output) = start_server(&tool).unwrap();
        (child, Arc::new(hub), output)
    }

    /// A server that ends before it answers `initialize` is reported with
    /// the end of what it wrote on its errors, which its hub's log alone
    /// held before. On a Mac, a sign-in once said only "tool browser
    /// ended before it started".
    #[test]
    fn a_server_that_ends_before_it_starts_says_why() {
        let script = "read -r l; echo 'no profile folder here' >&2; exit 3";
        let argv = ["sh", "-c", script].map(String::from).to_vec();
        let tool = Tool::here("fake", argv, &[], Default::default(), vec![]).unwrap();
        let Err(err) = start_server(&tool) else {
            panic!("a server that ended started");
        };
        let said = format!("{err:#}");
        assert!(
            said.contains("ended before it started") && said.contains("no profile folder here"),
            "{said}"
        );
    }

    /// Answers the server's `initialize`, and takes its notification.
    const STARTED: &str = r#"read -r l; printf '{"jsonrpc":"2.0","id":0,"result":{"capabilities":{}}}\n'; read -r l;"#;

    /// A session of `hub`'s: the hub's side kept, the session's given.
    fn session(hub: &Hub, id: u64) -> UnixStream {
        let (ours, theirs) = UnixStream::pair().unwrap();
        hub.sessions.lock().unwrap().insert(id, ours);
        theirs
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        theirs
    }

    fn line(stream: &UnixStream) -> String {
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    }

    /// A session that stops reading holds no other's answers: answering
    /// it never waits, and past its unread answers it's ended.
    #[test]
    fn a_session_that_stops_reading_holds_no_others_answers() {
        let (mut child, hub, _output) = hub(&format!("{STARTED} cat >/dev/null"));
        let (stuck, other) = (session(&hub, 1), session(&hub, 2));
        let big = json!({"jsonrpc": "2.0", "id": 1, "result": "x".repeat(64 * 1024)});
        let started = Instant::now();
        for _ in 0..200 {
            hub.answer(1, &big);
        }
        hub.answer(2, &json!({"jsonrpc": "2.0", "id": 9, "result": "yours"}));
        assert!(started.elapsed() < Duration::from_secs(5));
        let answered = line(&other);
        assert!(answered.contains(r#""id":9"#), "{answered}");
        // Ended: what it was sent, then the end.
        let mut rest = Vec::new();
        (&stuck).read_to_end(&mut rest).unwrap();
        assert!(rest.len() < 200 * 64 * 1024);
        let _ = child.kill();
        let _ = child.wait();
    }

    /// A server that sends pings without reading their answers until it's
    /// done never stops the hub reading it: its answers wait for it.
    #[test]
    fn a_server_pinging_with_its_input_full_is_still_read() {
        let script = format!(
            r#"{STARTED} i=0; while [ $i -lt 5000 ]; do printf '{{"jsonrpc":"2.0","id":"p%s","method":"ping"}}\n' $i; i=$((i+1)); done; printf '{{"jsonrpc":"2.0","id":7,"result":"done"}}\n'; i=0; while [ $i -lt 5000 ]; do read -r reply || exit 2; i=$((i+1)); done; printf '{{"jsonrpc":"2.0","id":8,"result":"drained"}}\n'"#
        );
        let (child, hub, output) = hub(&script);
        let asking = session(&hub, 1);
        hub.pending.lock().unwrap().insert(7, (1, json!(41)));
        hub.pending.lock().unwrap().insert(8, (1, json!(42)));
        let reading = hub.clone();
        let reader = std::thread::spawn(move || read_server(&reading, output));
        let mut answers = BufReader::new(&asking);
        let mut answered = String::new();
        answers.read_line(&mut answered).unwrap();
        assert!(
            answered.contains(r#""id":41"#) && answered.contains("done"),
            "{answered}"
        );
        // The server reads every queued reply before ending. Its reader
        // and scoped writer finish before libtest reports this test, so
        // no detached writer logs through the completion line.
        let mut drained = String::new();
        answers.read_line(&mut drained).unwrap();
        assert!(
            drained.contains(r#""id":42"#) && drained.contains("drained"),
            "{drained}"
        );
        reader.join().unwrap();
        drop(child);
    }
}
