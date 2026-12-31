//! An idle agent asleep behind its own bridge, for real, on Linux, with
//! this machine's settings as they come (no `shared_bridge`): `lnk agent
//! start --foreground` carries the agent's bot on the connection fixture
//! itself, stops its harness once it's been idle for `idle_after`, and
//! starts it at the owner's next message, which is answered once. While
//! it's paused, nothing starts it.
//!
//! It needs bubblewrap and `link-core` beside this folder (`LNK_CORE` for
//! another place), and skips without them as `shared_bridge` does.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use link_harness_conformance::fixture_connection::{self, ConnectionFixture};

const ID: &str = "a51ee9000001";
const NAME: &str = "nap";
const OWNER: &str = "42";

fn core(program: &str) -> PathBuf {
    let core = std::env::var_os("LNK_CORE")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.."));
    link_test_kit::programs_in(&core).join(program)
}

/// The agent, running in a terminal, with what it's asked and answers.
struct Napping {
    // Declared first, so it's stopped before what it uses goes.
    _start: Start,
    root: link_test_kit::TempDir,
    home: PathBuf,
    chat: ConnectionFixture,
    model: crate::common::Model,
    _block: link_test_kit::HeldNumber,
}

/// How it was started, which stops it when dropped.
enum Start {
    /// `lnk agent start --foreground`.
    Terminal { _group: link_test_kit::ChildGroup },
    /// `lnk agent start`, its services this user's own processes where
    /// this machine has no service manager for it.
    /// The second stops the watcher its start starts with it.
    Services(Box<[std::process::Command; 2]>),
}

impl Drop for Start {
    fn drop(&mut self) {
        if let Self::Services(stops) = self {
            for stopped in stops.each_mut().map(|stop| stop.output()) {
                if !std::thread::panicking() {
                    let stopped = stopped.unwrap();
                    assert!(stopped.status.success(), "stopping it: {stopped:?}");
                }
            }
        }
    }
}

/// What it answers every message with.
const HERE: &str = "I'm here.";

impl Napping {
    /// Starts it in a terminal, idle after `idle_after`; none where it
    /// can't run.
    fn start(name: &str, idle_after: &str, runtime: &tokio::runtime::Runtime) -> Option<Self> {
        Self::started(name, idle_after, runtime, false)
    }

    /// [`Self::start`], or in the background as its `services`.
    fn started(
        name: &str,
        idle_after: &str,
        runtime: &tokio::runtime::Runtime,
        services: bool,
    ) -> Option<Self> {
        for program in ["lnk-agent", "lnk-connection-fixture"] {
            link_test_kit::programs::require(&core(program), link_test_kit::programs::BUILD);
        }
        if !link_test_kit::gate::sandbox_with_landlock() {
            return None;
        }
        link_fetch::install_crypto_provider();
        let root = link_test_kit::TempDir::short(name);
        let home = root.join("home");
        let model = crate::common::saying(HERE);
        let chat = runtime.block_on(ConnectionFixture::serve());
        let block = crate::common::free_block();
        let files = home.join(format!("Link/Agents/{NAME}/home"));
        std::fs::create_dir_all(&files).unwrap();
        // In the background it's given none of this test's variables.
        std::fs::write(home.join("connection-fixture"), &chat.url).unwrap();
        link_agent_contract::testing::write_agent(
            &home,
            NAME,
            &format!(
                "id = \"agent:{ID}\"\nharness = \"link\"\nfiles = \"{}\"\nport = {}\nblock = {}\n\
                 [model]\nprovider = \"local\"\nname = \"stand-in\"\n\
                 base_url = \"{}/v1\"\napi_key = \"\"\n{}\n[behavior.run]\nidle_after = \"{idle_after}\"\n",
                files.display(),
                block.number(),
                crate::common::BLOCK,
                model.url(),
                fixture_connection::section(&token(), OWNER),
            ),
        );
        let agent = core("lnk-agent");
        let adapter = PathBuf::from(env!("CARGO_BIN_EXE_lnk-harness"));
        let log = std::fs::File::create(root.join("start.log")).unwrap();
        let command = |args: &[&str]| {
            let mut command = link_test_kit::env::command(&agent, &home);
            command
                .args(args)
                .args(["--agent", NAME])
                .env(
                    "PATH",
                    format!(
                        "{}:{}:/usr/bin:/bin",
                        agent.parent().unwrap().display(),
                        adapter.parent().unwrap().display()
                    ),
                )
                .env("LNK_EXE", core("lnk"))
                .envs(link_test_kit::keychain::isolated(&home))
                .env(fixture_connection::SERVICE, &chat.url)
                .env("NO_PROXY", "127.0.0.1,localhost")
                .stdin(Stdio::null())
                .stdout(log.try_clone().unwrap())
                .stderr(Stdio::from(log.try_clone().unwrap()));
            command
        };
        let start = match services {
            false => Start::Terminal {
                _group: link_test_kit::ChildGroup::spawn(&mut command(&["start", "--foreground"]))
                    .unwrap(),
            },
            true => {
                let mut stop = command(&["stop"]);
                stop.env("LNK_SERVICES", "on")
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                let mut measures = link_test_kit::env::command(core("lnk-measure"), &home);
                measures.arg("stop").env("LNK_SERVICES", "on");
                let start = Start::Services(Box::new([stop, measures]));
                let begun = command(&["start", "--yes"])
                    .env("LNK_SERVICES", "on")
                    .status()
                    .unwrap();
                let said = std::fs::read_to_string(root.join("start.log")).unwrap();
                assert!(begun.success(), "{said}");
                start
            }
        };
        Some(Self {
            root,
            home,
            chat,
            model,
            _start: start,
            _block: block,
        })
    }

    /// What its terminal and its bridge said, and what its bot sent.
    fn said(&self) -> String {
        let logs = [
            self.root.join("start.log"),
            self.home
                .join(".lnk/data/agents")
                .join(NAME)
                .join("logs/bridge.log"),
        ];
        format!(
            "{}\nsent: {:?}",
            logs.map(|log| std::fs::read_to_string(log).unwrap_or_default())
                .join("\n"),
            self.chat.sent(&token())
        )
    }

    fn wait(&self, what: &str, done: impl FnMut() -> bool) {
        if let Err(late) = link_test_kit::within(what, Duration::from_secs(60), done) {
            panic!("{late}: {}", self.said());
        }
    }

    fn say(&self, text: &str) {
        self.chat.message(&token(), OWNER, text);
    }

    /// How many answers its owner was sent.
    fn answers(&self) -> usize {
        let sent = self.chat.sent_to(&token(), OWNER);
        sent.iter().filter(|said| said.ends_with(HERE)).count()
    }

    /// How many times the model was asked with `text` the last said.
    fn asked(&self, text: &str) -> usize {
        let last = |body: &serde_json::Value| {
            let said = body["messages"].as_array()?.last()?.to_string();
            Some(said.contains(text))
        };
        self.model
            .asked()
            .iter()
            .filter(|body| last(body) == Some(true))
            .count()
    }

    /// Whether its harness runs: one whose sandbox, a parent of it, was
    /// started with this home. Its own environment names the home too, but
    /// it's closed to an ordinary user, who'd find it asleep whatever it
    /// did.
    fn awake(&self) -> bool {
        let read = |pid: &str, file: &str| {
            let read = std::fs::read(Path::new("/proc").join(pid).join(file));
            String::from_utf8_lossy(&read.unwrap_or_default()).into_owned()
        };
        let home = self.home.to_str().unwrap();
        let started_here = |pid: &str| {
            let parent = |pid: &String| {
                let status = read(pid, "status");
                let parent = status.lines().find_map(|l| l.strip_prefix("PPid:"))?;
                Some(parent.trim().to_string())
            };
            std::iter::successors(Some(pid.to_string()), parent)
                .any(|pid| read(&pid, "cmdline").contains(home))
        };
        std::fs::read_dir("/proc").unwrap().flatten().any(|entry| {
            let pid = entry.file_name().to_string_lossy().into_owned();
            let line = read(&pid, "cmdline");
            let mut args = line.split('\0');
            args.next().is_some_and(|a| a.ends_with("/lnk-harness"))
                && args.any(|a| a == "serve")
                && started_here(&pid)
        })
    }

    /// Whether it's marked asleep, as `lnk agent status` reads it.
    fn marked(&self) -> bool {
        self.home
            .join(".lnk/safe/agents/bridges/asleep")
            .join(ID)
            .exists()
    }
}

fn token() -> String {
    fixture_connection::token(7)
}

/// With no setting changed but how soon it's idle, its harness ends once
/// it's idle, and its owner's next message is answered, once.
#[test]
fn an_agent_with_its_own_bridge_sleeps_and_wakes_at_its_next_message() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let Some(nap) = Napping::start("asleep-wakes", "2s", &runtime) else {
        return;
    };
    nap.say("hello there");
    nap.wait("its first answer", || nap.answers() == 1);
    assert!(nap.awake(), "{}", nap.said());
    nap.wait("its harness ended for being idle", || {
        nap.marked() && !nap.awake()
    });
    nap.say("still there?");
    nap.wait("its answer once woken", || nap.answers() == 2);
    nap.wait("asleep again", || nap.marked() && !nap.awake());
    // What its start itself wrote is no change of its access.
    assert!(!nap.said().contains("may reach changed"), "{}", nap.said());
    // Asleep again: nothing more is on its way.
    assert_eq!(nap.answers(), 2, "{}", nap.said());
    assert_eq!(nap.asked("still there?"), 1, "{}", nap.said());
}

/// Paused while it's asleep, a connection to its endpoint doesn't start
/// it; no longer paused, the next does.
#[test]
fn a_paused_agent_stays_asleep() {
    use std::io::{Read, Write};
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let Some(nap) = Napping::start("asleep-paused", "2s", &runtime) else {
        return;
    };
    // Its start itself wakes it, marked asleep until then.
    nap.wait("asleep once it's been idle", || {
        nap.said().contains("idle, stopped") && nap.marked() && !nap.awake()
    });
    let port = u16::try_from(nap._block.number()).unwrap();
    let knock = || {
        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        client
            .set_read_timeout(Some(link_test_kit::wait::scaled(Duration::from_secs(60))))
            .unwrap();
        client
            .write_all(b"HEAD / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .unwrap();
        matches!(client.read(&mut [0u8; 1]), Ok(1))
    };
    let mark = nap.home.join(format!(".lnk/safe/agents/{NAME}/paused"));
    std::fs::write(&mark, b"").unwrap();
    assert!(!knock(), "answered while paused: {}", nap.said());
    assert!(nap.marked() && !nap.awake(), "{}", nap.said());
    std::fs::remove_file(&mark).unwrap();
    assert!(
        knock(),
        "not woken once it's no longer paused: {}",
        nap.said()
    );
}

/// In the background, asleep behind its bridge's own service, it's on
/// duty: it answers its owner's next message, once. What this machine
/// allows changed while it sleeps, so it's started anew with that, and
/// answers the message after.
#[test]
fn an_agent_in_the_background_sleeps_and_is_started_anew_once_its_access_changes() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let Some(nap) = Napping::started("asleep-service", "2s", &runtime, true) else {
        return;
    };
    nap.wait("asleep", || nap.marked() && !nap.awake());
    nap.say("hello there");
    nap.wait("its first answer", || nap.answers() == 1);
    nap.wait("asleep again", || nap.marked() && !nap.awake());
    assert!(!nap.said().contains("may reach changed"), "{}", nap.said());

    let plan = nap
        .home
        .join(format!(".lnk/safe/agents/{NAME}/bridge.json"));
    let access = || {
        let plan = std::fs::read(&plan).ok()?;
        let plan: serde_json::Value = serde_json::from_slice(&plan).ok()?;
        Some(plan["sleep"]["access"].as_str()?.to_string())
    };
    let before = access().expect("its access, kept as it started");
    let policy = nap.home.join(".lnk/safe/agents/policy.toml");
    std::fs::write(&policy, "schema = 1\nkeep_moved = \"3d\"\n").unwrap();
    nap.wait("started anew with its access now", || {
        access().is_some_and(|now| now != before)
    });
    nap.say("still there?");
    nap.wait("its answer once started anew", || nap.answers() == 2);
    nap.wait("asleep after that", || nap.marked() && !nap.awake());
    assert_eq!(nap.asked("still there?"), 1, "{}", nap.said());
    let anew = nap.said().matches("starting it anew").count();
    assert_eq!(anew, 1, "started anew again and again: {}", nap.said());
}
