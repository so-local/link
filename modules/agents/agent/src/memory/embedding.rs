//! The embedding model an engine asks for, served for it outside its
//! sandbox ([`serve`]), and kept at one address until it comes up.

use std::sync::{Arc, Mutex};

use super::relaying::{Behind, Relay};
use super::*;
use link_format::WithinExt;

/// The argument [`serve`] gives the model's address: `LNK_MEMORY_MODEL=`.
pub(super) fn model_placeholder() -> String {
    format!("{MODEL_ENV}=")
}

/// The argument [`serve`] gives the model's port, after the sandbox's
/// [`super::engine::MODELS_FLAG`]: the two dropped when it has none.
pub(super) fn port_placeholder() -> String {
    format!("{MODEL_ENV}:port")
}

/// The port of a model's address on this machine's loopback
/// (`http://127.0.0.1:<port>`, as `lnk model serve` says it listens):
/// what a sandbox reaches it at. None for an empty address, or one
/// elsewhere.
pub(super) fn port_of(url: &str) -> Option<u16> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split('/').next()?;
    let (host, port) = authority.rsplit_once(':')?;
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
        .then(|| port.parse().ok())
        .flatten()
}

/// `argv` with the model's address `url` and its port filled in
/// ([`model_placeholder`], [`port_placeholder`]); the port's flag
/// dropped, with its placeholder, when the address has none.
fn filled(argv: &[String], url: &str) -> Vec<String> {
    let (address, port) = (model_placeholder(), port_placeholder());
    let mut filled = Vec::with_capacity(argv.len());
    let mut args = argv.iter().peekable();
    while let Some(arg) = args.next() {
        if *arg == super::engine::MODELS_FLAG && args.peek() == Some(&&port) {
            args.next();
            if let Some(at) = port_of(url) {
                filled.extend([arg.clone(), at.to_string()]);
            }
        } else if *arg == address {
            filled.push(format!("{address}{url}"));
        } else {
            filled.push(arg.clone());
        }
    }
    filled
}

/// How long `lnk model serve` may take to say where it listens, before
/// the engine starts without it (searching by words): well within the
/// time a harness gives a tool to start (Link Harness gives 30 s), so a
/// runtime that doesn't come up doesn't take memory away.
pub(super) const MODEL_START: Duration = Duration::from_secs(10);

/// `lnk agent memory serve`, the start of an agent's memory tool, outside
/// its sandbox: `model` served (`lnk model serve --model <model> --json`), then
/// the engine's command `argv`, its argument `LNK_MEMORY_MODEL=` given the
/// model's address, or left empty if it couldn't be served, and its
/// sandbox given the model's port alone ([`filled`]). The model
/// is stopped when the engine ends ([`Kept::stop`]). On Linux the engine
/// gets a SIGTERM if this process ends first.
pub fn serve(model: &str, argv: &[String]) -> anyhow::Result<()> {
    link_format::daemon::keeps_running();
    let server = Served::model(model);
    let url = server
        .as_ref()
        .and_then(|s| s.ready(std::time::Instant::now() + MODEL_START))
        .unwrap_or_default();
    let argv = filled(argv, &url);
    let mut engine = link_secretive::process::command(&argv[0]);
    engine.args(&argv[1..]);
    // Its session can end with this process killed rather than its stdin
    // closed (the sandbox kills its tool's process): the engine is told
    // to stop then too, whether or not it reads its input.
    link_secretive::process::ends_with_parent(&mut engine, libc::SIGTERM);
    let status = engine.status().within(format!("running {}", argv[0]));
    drop(server);
    let status = status?;
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

/// When a model's server that ended is started again, while memory is
/// served: a runtime that comes up late, or comes back, is found.
const RESTART: Restart = Restart {
    after: Duration::from_secs(30),
    at_most: Duration::from_secs(30),
};

use link_memory_tool_contract::NO_SUCH_MODEL;

/// A model served for memory outside its sandbox, at one address for as
/// long as it's kept, which this process holds ([`Relay`]):
/// `lnk model serve --model <model> --json`, kept running ([`Kept`]) and
/// reached through that address, so the engine, given it once, finds the
/// model whenever it's there, and never another program in its place.
/// Stopped when dropped.
pub(super) struct Served {
    kept: Kept,
    relay: Relay,
    /// Whether its first start came to a server, once: false when no
    /// runtime has the model.
    first: std::sync::mpsc::Receiver<bool>,
}

/// What each of a served model's starts comes to, told to its address:
/// the port its server says it listens on, or, as it ends, that there's
/// none, for now or for good (no runtime has the model). The first is
/// told `first` too.
struct Starts {
    behind: Arc<Mutex<Behind>>,
    first: std::sync::mpsc::Sender<bool>,
}

impl Starts {
    fn told(first: &std::sync::mpsc::Sender<bool>, served: bool) {
        if first.send(served).is_err() {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
    }
}

impl Watch for Starts {
    fn started(&mut self, child: &mut Child) {
        let Some(stdout) = child.stdout.take() else {
            return;
        };
        let (behind, first, pid) = (self.behind.clone(), self.first.clone(), child.id());
        std::thread::spawn(move || {
            let mut line = String::new();
            link_format::Reported::reported(
                std::io::BufReader::new(stdout).read_line(&mut line),
                "read where the embedding server listens",
            );
            let port = serde_json::from_str::<serde_json::Value>(&line)
                .ok()
                .and_then(|v| port_of(v.get("url")?.as_str()?));
            if let Some(port) = port {
                let mut behind = behind.lock().unwrap_or_else(|e| e.into_inner());
                // One that ended before it was read is passed nothing: its
                // address checks that it runs.
                *behind = Behind::Server { pid, port };
                drop(behind);
                Self::told(&first, true);
            }
        });
    }

    fn ended(&mut self, how: &std::io::Result<std::process::ExitStatus>) -> bool {
        let missing = how.as_ref().ok().and_then(|s| s.code()) == Some(NO_SUCH_MODEL);
        *self.behind.lock().unwrap_or_else(|e| e.into_inner()) = match missing {
            true => Behind::Missing,
            false => Behind::Starting,
        };
        Self::told(&self.first, !missing);
        !missing
    }
}

impl Served {
    /// `model` served, by `lnk model serve`.
    pub(super) fn model(model: &str) -> Option<Self> {
        let model = model.to_string();
        Self::start(move || {
            let mut serve = link_core::lnk();
            serve.args(["model", "serve", "--model", &model, "--json"]);
            serve
        })
    }

    /// Served by the command `serve` makes, at a port of its own, which
    /// it says on its output's first line.
    pub(super) fn start(serve: impl Fn() -> Command + Send + 'static) -> Option<Self> {
        let relay = match Relay::start() {
            Ok(relay) => relay,
            Err(err) => {
                link_format::aside_failed("hold an address for memory's model", &err);
                return None;
            }
        };
        let (said, first) = std::sync::mpsc::channel();
        let kept = Kept::start(
            move || {
                let mut command = serve();
                command.stderr(Stdio::null()).stdout(Stdio::piped());
                command
            },
            RESTART,
            Starts {
                behind: relay.behind(),
                first: said,
            },
        );
        Some(Self { kept, relay, first })
    }

    /// The address held for it, whether or not its server answers yet.
    pub(super) fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.relay.port())
    }

    /// Its address once its first start came to something, or `until`
    /// came: it's started again until it comes up. None when no runtime
    /// here has the model.
    pub(super) fn ready(&self, until: std::time::Instant) -> Option<String> {
        let wait = until.saturating_duration_since(std::time::Instant::now());
        match self.first.recv_timeout(wait) {
            Ok(false) => None,
            Ok(true) | Err(_) => Some(self.url()),
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.kept.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model's port on this machine is what its sandbox reaches; one
    /// elsewhere, or none, gives it no port.
    #[test]
    fn a_models_port_is_read_from_its_loopback_address() {
        assert_eq!(port_of("http://127.0.0.1:41234"), Some(41234));
        assert_eq!(port_of("http://localhost:11434/"), Some(11434));
        assert_eq!(port_of("http://[::1]:8080/v1"), Some(8080));
        for none in [
            "",
            "http://192.168.1.5:11434",
            "https://127.0.0.1:1",
            "http://127.0.0.1",
        ] {
            assert_eq!(port_of(none), None, "{none}");
        }
    }

    /// The engine's address and its sandbox's port are filled in from
    /// where the model listens; with no model there, the port's flag goes
    /// and the address is empty.
    #[test]
    fn the_served_models_address_and_port_are_filled_in() {
        let argv: Vec<String> = [
            "sandbox",
            "run",
            super::super::engine::MODELS_FLAG,
            &port_placeholder(),
            "--network.macos.mode",
            "host",
            "--",
            "/usr/bin/env",
            &model_placeholder(),
            "lnk-memory-tool",
        ]
        .map(String::from)
        .to_vec();
        let served = filled(&argv, "http://127.0.0.1:41234");
        assert_eq!(served[2..4], [super::super::engine::MODELS_FLAG, "41234"]);
        assert_eq!(served[8], "LNK_MEMORY_MODEL=http://127.0.0.1:41234");
        let missing = filled(&argv, "");
        assert_eq!(missing.len(), argv.len() - 2);
        assert!(
            !missing
                .iter()
                .any(|a| a == super::super::engine::MODELS_FLAG)
        );
        assert!(missing.contains(&"LNK_MEMORY_MODEL=".to_string()));
    }

    /// A model's server is waited for no longer than it takes to say
    /// where it listens, and well before a harness gives up on the tool;
    /// slow, or failed, its address is the engine's anyway, and it's
    /// started again there until it comes up; one that says no runtime
    /// has the model is given up on.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn a_model_server_is_kept_at_one_address_until_it_comes_up() {
        assert!(MODEL_START * 2 < Duration::from_secs(30));
        let dir = std::env::temp_dir().join(format!("lnk-memory-served-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let soon = || std::time::Instant::now() + Duration::from_secs(10);
        // Says where it listens: known as soon as it does.
        let says = Served::start(|| {
            let mut says = Command::new("sh");
            says.args(["-c", r#"echo '{"url":"http://127.0.0.1:9"}'; cat"#]);
            says
        })
        .unwrap();
        let started = std::time::Instant::now();
        assert_eq!(says.ready(soon()), Some(says.url()));
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(says);
        // Fails at first (a runtime not up yet): its address anyway, at
        // once.
        let log = dir.join("starts");
        let fails = {
            let log = log.clone();
            Served::start(move || {
                let mut fails = Command::new("sh");
                fails.args([
                    "-c",
                    &format!("echo started >> '{}'; exit 1", log.display()),
                ]);
                fails
            })
            .unwrap()
        };
        let started = std::time::Instant::now();
        let url = fails.ready(soon());
        assert_eq!(url, Some(fails.url()));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(std::fs::read_to_string(&log).unwrap().trim(), "started");
        drop(fails);
        // No runtime has the model: given up on, as it says, at once, so
        // a session waits on none of it.
        let started = std::time::Instant::now();
        let missing = Served::start(|| {
            let mut missing = Command::new("sh");
            missing.args(["-c", &format!("exit {NO_SUCH_MODEL}")]);
            missing
        })
        .unwrap();
        assert_eq!(missing.ready(soon()), None);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "{:?}",
            started.elapsed()
        );
        // Stopped when dropped: its stdin closed, it ends.
        let hangs = Served::start(|| {
            let mut hangs = Command::new("sh");
            hangs.args(["-c", "cat"]);
            hangs
        })
        .unwrap();
        let until = std::time::Instant::now() + Duration::from_millis(300);
        assert_eq!(hangs.ready(until), Some(hangs.url()));
        let child = hangs.kept.pid().unwrap();
        drop(hangs);
        if cfg!(target_os = "linux") {
            assert!(!Path::new(&format!("/proc/{child}")).exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An address given to an engine is Link's for as long as it's kept,
    /// even once no runtime has the model: another program can't listen
    /// there, and read what memory embeds.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::disallowed_methods, reason = "a stand-in model server")]
    fn no_other_program_takes_a_models_address() {
        let missing = Served::start(|| {
            let mut missing = Command::new("sh");
            missing.args(["-c", &format!("exit {NO_SUCH_MODEL}")]);
            missing
        })
        .unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        assert_eq!(missing.ready(until), None);
        let port = port_of(&missing.url()).unwrap();
        let taken = std::net::TcpListener::bind(("127.0.0.1", port));
        assert!(taken.is_err(), "another program listens on {port}");
        // Asked, it says there's no model, for good.
        let mut engine = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        engine.write_all(b"POST / HTTP/1.1\r\n\r\n").unwrap();
        let mut answer = String::new();
        std::io::Read::read_to_string(&mut engine, &mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 410 "), "{answer}");
    }

    /// What's asked at a model's address goes to the server Link started,
    /// while it runs: once that ends, whoever listens where it did is
    /// passed nothing.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::disallowed_methods, reason = "a stand-in model server")]
    fn only_the_server_link_started_is_asked() {
        use std::io::Read;
        // Listens where the stand-in server says it does, before and
        // after it ends.
        let model = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let line = format!(r#"{{"url":"http://{}"}}"#, model.local_addr().unwrap());
        let (heard, asked) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut taken in model.incoming().flatten() {
                // All of it, as a model reads one before it answers.
                let mut request = String::new();
                taken.read_to_string(&mut request).unwrap();
                if !request.is_empty() {
                    heard.send(request).unwrap();
                    write!(taken, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
                }
            }
        });
        let served = Served::start(move || {
            let mut says = Command::new("sh");
            says.args(["-c", &format!("echo '{line}'; exec cat")]);
            says
        })
        .unwrap();
        let url = served
            .ready(std::time::Instant::now() + Duration::from_secs(10))
            .unwrap();
        let ask = |passage: &str| {
            let at = ("127.0.0.1", port_of(&url).unwrap());
            let mut engine = std::net::TcpStream::connect(at).unwrap();
            write!(engine, "POST / HTTP/1.1\r\n\r\n{passage}").unwrap();
            engine.shutdown(std::net::Shutdown::Write).unwrap();
            let mut answer = String::new();
            engine.read_to_string(&mut answer).unwrap();
            answer
        };
        assert!(ask("first").ends_with("ok"));
        assert!(asked.recv().unwrap().ends_with("first"));
        let pid = served.kept.pid().unwrap() as libc::pid_t;
        // SAFETY: a signal to this test's own child.
        assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
        // A signal sent isn't an end: it's waited for before it's asked.
        link_test_kit::eventually("the server's end", Duration::from_secs(10), || {
            // SAFETY: signal 0 only asks whether the test's child is there.
            (unsafe { libc::kill(pid, 0) }) != 0
        });
        assert!(ask("second").starts_with("HTTP/1.1 503"));
        let since: Vec<String> = asked.try_iter().collect();
        assert!(since.is_empty(), "{since:?}");
    }
}
