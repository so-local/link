//! A model's address, held by Link for as long as its engine has it: a
//! port this process listens on ahead of the engine being given it, and
//! passes on to the model's server while the one it started runs. So no
//! other program can listen where memory sends what it embeds, whether
//! the server is slow, starting again, or was never there.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use link_memory_tool_contract::MODEL_GONE;

/// How long an engine told there's no server has to close its side.
const CLOSE_WITHIN: Duration = Duration::from_secs(2);

/// How long the model's server may take to take a connection: it's this
/// machine's.
const CONNECT_WITHIN: Duration = Duration::from_secs(5);

/// How many connections are passed on at once. An engine keeps one or two
/// for each agent it serves; any program here may open one.
const CONNECTIONS: usize = 128;

/// How long a connection passed on lasts.
#[derive(Clone, Copy)]
struct Lasts {
    /// How long it may ask nothing before it's ended.
    idle: Duration,
    /// How long either side may take none of what it's sent.
    taking: Duration,
    /// How long it's passed on at most, whatever it does.
    life: Duration,
}

/// Longer than an engine waits for an answer, or keeps a connection it
/// doesn't use; one ended while it's used is opened again.
const LASTS: Lasts = Lasts {
    idle: Duration::from_secs(600),
    taking: Duration::from_secs(60),
    life: Duration::from_secs(3600),
};

/// How often a connection that failed is logged, with how many did since.
const LOG_EVERY: Duration = Duration::from_secs(60);

/// What's behind a held address now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Behind {
    /// No server yet, or one starting again.
    Starting,
    /// The server this process started as `pid`, listening at `port`.
    Server { pid: u32, port: u16 },
    /// No runtime has the model.
    Missing,
}

/// A held address, let go when dropped.
pub(super) struct Relay {
    port: u16,
    behind: Arc<Mutex<Behind>>,
    stopped: Arc<AtomicBool>,
    /// The connections passed on now.
    #[cfg(test)]
    held: Arc<AtomicUsize>,
    taking: Option<std::thread::JoinHandle<()>>,
}

impl Relay {
    /// A free port of this machine's loopback, held from now.
    pub(super) fn start() -> std::io::Result<Self> {
        Self::lasting(LASTS)
    }

    /// [`Relay::start`], its connections lasting as `lasts` says.
    fn lasting(lasts: Lasts) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let behind = Arc::new(Mutex::new(Behind::Starting));
        let stopped = Arc::new(AtomicBool::new(false));
        let held = Arc::new(AtomicUsize::new(0));
        let (serving, stop, holding) = (behind.clone(), stopped.clone(), held.clone());
        let failed = Arc::new(Failed::default());
        let taking = std::thread::Builder::new()
            .name("memory-model".into())
            .spawn(move || {
                for engine in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let taken = engine.and_then(|engine| {
                        let Some(one) = Held::one(&holding) else {
                            return busy(engine);
                        };
                        let (behind, failed) = (serving.clone(), failed.clone());
                        std::thread::Builder::new()
                            .spawn(move || {
                                // The engine sees its connection end, and
                                // asks again.
                                if let Err(err) = pass(engine, &behind, lasts) {
                                    failed.said("pass memory's request to its model", &err);
                                }
                                drop(one);
                            })
                            .map(|_| ())
                    });
                    if let Err(err) = taken {
                        failed.said("take a request for memory's model", &err);
                        wait();
                    }
                }
            })?;
        Ok(Self {
            port,
            behind,
            stopped,
            #[cfg(test)]
            held,
            taking: Some(taking),
        })
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }

    /// Where what's behind it is said.
    pub(super) fn behind(&self) -> Arc<Mutex<Behind>> {
        self.behind.clone()
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Its thread waits for a connection: this is one.
        let woken = TcpStream::connect(("127.0.0.1", self.port));
        if let (Ok(_), Some(taking)) = (&woken, self.taking.take())
            && taking.join().is_err()
        {
            link_format::aside_failed("wait for a thread in drop", &"it panicked");
        }
        link_format::Reported::reported(woken, "let a model's address go");
    }
}

/// One of the [`CONNECTIONS`] passed on, let go when dropped.
struct Held(Arc<AtomicUsize>);

impl Held {
    /// One more of `held`, or none when it has as many as it may.
    fn one(held: &Arc<AtomicUsize>) -> Option<Self> {
        let one = Self(held.clone());
        (held.fetch_add(1, Ordering::SeqCst) < CONNECTIONS).then_some(one)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The connections that failed since one was logged, and when it was: a
/// program that keeps failing never fills the log.
#[derive(Default)]
struct Failed(Mutex<(usize, Option<Instant>)>);

impl Failed {
    /// Logs that `what` failed with `err`, unless one was logged less than
    /// [`LOG_EVERY`] ago: then it's counted in the next. Whether it was.
    fn said(&self, what: &str, err: &std::io::Error) -> bool {
        let mut since = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if since.1.is_some_and(|at| at.elapsed() < LOG_EVERY) {
            since.0 += 1;
            return false;
        }
        match std::mem::take(&mut since.0) {
            0 => link_format::aside_failed(what, err),
            more => link_format::aside_failed(what, &format!("{err} (and {more} more since)")),
        }
        since.1 = Some(Instant::now());
        true
    }
}

/// `engine` turned away, with as many connections as are passed on at
/// once: told so if it takes it now, and closed without waiting.
fn busy(mut engine: TcpStream) -> std::io::Result<()> {
    engine.set_nonblocking(true)?;
    ended(answer(&mut engine, 503, "too many ask the model at once"))
}

/// A moment, before another connection is taken: out of files or threads
/// for now.
#[expect(clippy::disallowed_methods, reason = "nothing says a file is free")]
fn wait() {
    std::thread::sleep(Duration::from_millis(100));
}

/// One connection of the engine's, passed on to the server behind it, or
/// answered that there's none.
fn pass(engine: TcpStream, behind: &Mutex<Behind>, lasts: Lasts) -> std::io::Result<()> {
    let now = *behind.lock().unwrap_or_else(|e| e.into_inner());
    let (pid, port) = match now {
        Behind::Server { pid, port } => (pid, port),
        Behind::Starting => return refuse(engine, 503, "the model is starting"),
        Behind::Missing => return refuse(engine, MODEL_GONE, "no runtime here has the model"),
    };
    let server = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), CONNECT_WITHIN);
    // Running still, now that the port took a connection, it held the
    // port when it did: nothing is sent to whoever takes it after.
    let server = match server {
        Ok(server) if running(pid) => server,
        _ => return refuse(engine, 503, "the model is starting again"),
    };
    // Passed on as it comes: a small write would wait for the other side to
    // say it has the last one.
    engine.set_nodelay(true)?;
    server.set_nodelay(true)?;
    engine.set_write_timeout(Some(lasts.taking))?;
    server.set_write_timeout(Some(lasts.taking))?;
    let until = Instant::now() + lasts.life;
    let (mut asks, mut takes) = (engine.try_clone()?, server.try_clone()?);
    let asking = std::thread::Builder::new().spawn(move || {
        let asked = passed(&mut asks, &mut takes, lasts.idle, until);
        ended(takes.shutdown(Shutdown::Write))?;
        asked
    })?;
    let (mut answers, mut engine) = (server, engine);
    let answered = passed(&mut answers, &mut engine, lasts.life, until);
    ended(engine.shutdown(Shutdown::Both))?;
    ended(answers.shutdown(Shutdown::Both))?;
    let asked = asking
        .join()
        .map_err(|_| std::io::Error::other("it panicked"))?;
    ended(answered)?;
    ended(asked)
}

/// What `from` sends, passed on to `to` as it comes, until it ends, sends
/// nothing for `idle`, or it's `until`.
fn passed(
    from: &mut TcpStream,
    to: &mut TcpStream,
    idle: Duration,
    until: Instant,
) -> std::io::Result<()> {
    let mut held = [0; 16 << 10];
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        from.set_read_timeout(Some(left.min(idle)))?;
        match from.read(&mut held) {
            Ok(0) => return Ok(()),
            Ok(read) => to.write_all(&held[..read])?,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
}

/// `result`, but for a side that closed its connection first, or left it
/// idle, as each may at any time.
fn ended(result: std::io::Result<()>) -> std::io::Result<()> {
    use std::io::ErrorKind::{BrokenPipe, ConnectionReset, NotConnected, TimedOut, WouldBlock};
    match result {
        Err(err)
            if matches!(
                err.kind(),
                BrokenPipe | ConnectionReset | NotConnected | TimedOut | WouldBlock
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

/// `status` and `why`, written to `engine` as HTTP.
fn answer(engine: &mut TcpStream, status: u16, why: &str) -> std::io::Result<()> {
    let answer = format!(
        "HTTP/1.1 {status} {why}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{why}",
        why.len()
    );
    engine.write_all(answer.as_bytes())
}

/// `status` and `why`, as HTTP, and the connection closed once the engine
/// has read it.
fn refuse(mut engine: TcpStream, status: u16, why: &str) -> std::io::Result<()> {
    engine.set_read_timeout(Some(CLOSE_WITHIN))?;
    answer(&mut engine, status, why)?;
    engine.shutdown(Shutdown::Write)?;
    // Its request read, or closing would take the answer back.
    let mut rest = [0; 16 << 10];
    let until = Instant::now() + CLOSE_WITHIN;
    while Instant::now() < until {
        match engine.read(&mut rest) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    Ok(())
}

/// Whether this process's child `pid` runs: one that ended isn't, whether
/// or not it was waited for.
fn running(pid: u32) -> bool {
    loop {
        // SAFETY: zeroed is a valid siginfo_t, which waitid writes; it
        // leaves the child to be waited for.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let said = unsafe {
            libc::waitid(
                libc::P_PID,
                pid as libc::id_t,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if said == 0 {
            // SAFETY: waitid filled it, or left it zeroed.
            return unsafe { info.si_pid() } == 0;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::mpsc;

    /// A relay to a stand-in model that answers each request, of 64 bytes,
    /// with a head and then, once its asker says it has that, a body, as a
    /// model's server does once it's made.
    fn relayed() -> (Relay, std::process::Child, mpsc::Sender<()>) {
        relayed_lasting(LASTS)
    }

    /// [`relayed`], its connections lasting as `lasts` says.
    fn relayed_lasting(lasts: Lasts) -> (Relay, std::process::Child, mpsc::Sender<()>) {
        let (had, heads) = mpsc::channel();
        let heads = Arc::new(Mutex::new(heads));
        let model = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = model.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut taken in model.incoming().flatten() {
                let heads = heads.clone();
                std::thread::spawn(move || {
                    taken.set_nodelay(true).unwrap();
                    let mut request = [0; 64];
                    while taken.read_exact(&mut request).is_ok() {
                        taken.write_all(&[b'h'; 32]).unwrap();
                        heads.lock().unwrap().recv().unwrap();
                        taken.write_all(&[b'b'; 32]).unwrap();
                    }
                });
            }
        });
        let home = link_test_kit::TempDir::new("relaying");
        // The program Link started, as the relay asks whether it runs.
        let started = link_test_kit::env::command("cat", &home)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let relay = Relay::lasting(lasts).unwrap();
        *relay.behind().lock().unwrap() = Behind::Server {
            pid: started.id(),
            port,
        };
        (relay, started, had)
    }

    /// A request and its answer are passed on as they come. Held for the
    /// other side to say it has what came before, each would take 40 ms.
    #[test]
    fn what_comes_is_passed_on_at_once() {
        let (relay, mut started, had) = relayed();
        let mut engine = TcpStream::connect(("127.0.0.1", relay.port())).unwrap();
        engine.set_nodelay(true).unwrap();
        // The first few are acknowledged at once whatever they are.
        let mut took: Vec<Duration> = (0..40)
            .map(|_| {
                let began = std::time::Instant::now();
                engine.write_all(&[b'h'; 32]).unwrap();
                engine.write_all(&[b'b'; 32]).unwrap();
                engine.read_exact(&mut [0; 32]).unwrap();
                had.send(()).unwrap();
                engine.read_exact(&mut [0; 32]).unwrap();
                began.elapsed()
            })
            .collect();
        took.sort();
        println!("the median ask took {:?}", took[20]);
        drop(started.stdin.take());
        started.wait().unwrap();
        // A quarter of them, so a busy machine's slow ones don't count.
        assert!(took[10] < Duration::from_millis(20), "{took:?}");
    }

    /// Another program that opens connections and leaves them is turned
    /// away past a number, and one that ends makes room for another.
    #[test]
    fn only_so_many_connections_are_held() {
        let (relay, mut started, had) = relayed();
        let ask = |engine: &mut TcpStream| {
            engine.write_all(&[b'h'; 64]).unwrap();
            let mut said = [0; 32];
            engine.read_exact(&mut said)?;
            had.send(()).unwrap();
            engine.read_exact(&mut [0; 32])?;
            std::io::Result::Ok(said[0])
        };
        let open = || TcpStream::connect(("127.0.0.1", relay.port())).unwrap();
        let mut held: Vec<TcpStream> = (0..CONNECTIONS)
            .map(|_| {
                let mut engine = open();
                assert_eq!(ask(&mut engine).unwrap(), b'h');
                engine
            })
            .collect();
        let mut line = String::new();
        BufReader::new(open()).read_line(&mut line).unwrap();
        assert!(line.starts_with("HTTP/1.1 503"), "{line}");
        held.pop();
        link_test_kit::eventually("room for another", Duration::from_secs(10), || {
            relay.held.load(Ordering::SeqCst) < CONNECTIONS
        });
        assert_eq!(ask(&mut open()).unwrap(), b'h');
        drop(held);
        // A failure a moment after one logged is counted, not logged.
        let failed = Failed::default();
        let err = std::io::Error::other("a stand-in's");
        assert!(failed.said("test", &err));
        assert!(!failed.said("test", &err));
        assert_eq!(failed.0.lock().unwrap().0, 1);
        drop(started.stdin.take());
        started.wait().unwrap();
    }

    /// A program that keeps asking, or never takes its answers, holds a
    /// connection only so long.
    #[test]
    fn no_connection_is_held_for_good() {
        let brief = Duration::from_millis(300);
        let long = Duration::from_secs(600);
        // One that asks a byte at a time, never idle, past its life.
        let (relay, mut started, _had) = relayed_lasting(Lasts {
            life: brief,
            ..LASTS
        });
        let mut engine = TcpStream::connect(("127.0.0.1", relay.port())).unwrap();
        link_test_kit::eventually("its life's end", Duration::from_secs(10), || {
            engine.write_all(b"h").is_err()
        });
        link_test_kit::eventually("its place freed", Duration::from_secs(10), || {
            relay.held.load(Ordering::SeqCst) == 0
        });
        drop(started.stdin.take());
        started.wait().unwrap();
        // One that asks and takes no answer, its buffers full.
        let model = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = model.local_addr().unwrap().port();
        let (full, filled) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut taken, _) = model.accept().unwrap();
            taken.set_write_timeout(Some(long)).unwrap();
            // Until the relay ends it.
            while taken.write_all(&[b'a'; 1 << 16]).is_ok() {}
            full.send(()).unwrap();
        });
        let home = link_test_kit::TempDir::new("relaying");
        let mut started = link_test_kit::env::command("cat", &home)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let relay = Relay::lasting(Lasts {
            taking: brief,
            ..LASTS
        })
        .unwrap();
        *relay.behind().lock().unwrap() = Behind::Server {
            pid: started.id(),
            port,
        };
        let engine = TcpStream::connect(("127.0.0.1", relay.port())).unwrap();
        filled.recv_timeout(Duration::from_secs(20)).unwrap();
        link_test_kit::eventually("its end", Duration::from_secs(10), || {
            relay.held.load(Ordering::SeqCst) == 0
        });
        drop(engine);
        drop(started.stdin.take());
        started.wait().unwrap();
    }
}
