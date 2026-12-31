//! `lnk agent harness set` while the agent answers: what's said to it as
//! the switch asks its questions goes along, and messages wait only once
//! nobody is asked anything.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use link_connection_contract::acp::fake::{self, Fake};
use link_harness_contract::asp::{Kind, State};
use link_harness_contract::harness::Contract;
use link_test_kit::terminal::Terminal;
use link_test_kit::{ChildGroup, TempDir, env, gate};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(30);

/// Holds an agent's run in a terminal as `lnk agent start --foreground`
/// does, its process said in its lock, until it's stopped.
const HOLDER: &str = "import fcntl,os,sys,signal\nf=open(sys.argv[1],'w')\n\
    fcntl.flock(f,fcntl.LOCK_EX)\nf.write(str(os.getpid())+'\\n');f.flush()\n\
    open(sys.argv[2],'w').close()\nsignal.pause()\n";

struct World {
    home: TempDir,
    old: Fake,
    /// Whether messages waited, and the new harness was installed, at each
    /// time the old one was read.
    waited: Arc<Mutex<Vec<(bool, bool)>>>,
    running: ChildGroup,
}

/// One conversation limited to some tools, so a harness that keeps no such
/// limit is asked about, holding each of `said`.
fn holds(said: &[&str], limited: bool) -> State {
    let updates: Vec<Value> = said
        .iter()
        .map(|text| {
            json!({"sessionUpdate": "user_message_chunk",
                "content": {"type": "text", "text": text}})
        })
        .collect();
    let mut session = json!({"sessionId": "chat:mainmainmain", "updates": updates});
    if limited {
        session["tools"] = json!(["read"]);
    }
    serde_json::from_value(json!({"sessions": [session]})).unwrap()
}

/// An adapter `lnk-<name>` whose harness ends at once.
fn adapter(bin: &Path, name: &str, contract: &Contract) {
    let contract = serde_json::to_string(contract).unwrap();
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  contract) printf '%s\\n' '{contract}' ;;\n  \
         command) printf '{{\"argv\":[\"/bin/true\"],\"ports\":[]}}' ;;\n  \
         install) : > '{}' ;;\n  *) exit 0 ;;\nesac\n",
        bin.join(format!("{name}-installed")).display()
    );
    link_test_kit::write_program(&bin.join(format!("lnk-{name}")), script).unwrap();
}

impl World {
    /// An agent answering on harness `old`, a fake that holds `state`, with
    /// harness `new` beside it.
    async fn new(state: State) -> Option<World> {
        if !gate::program("python3", &["-c", "import fcntl"]) {
            return None;
        }
        let home = TempDir::new("switching");
        if !gate::settings(&link_files::layout::Hidden::AgentPolicy.in_home(&home)) {
            return None;
        }
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        link_test_kit::write_core(&bin.join("lnk"), "#!/bin/sh\nexit 1\n").unwrap();
        let mut contract = Contract::new(false);
        contract.state.export = vec![Kind::Sessions];
        adapter(&bin, "old", &contract);
        let mut contract = Contract::new(false);
        contract.state.import = vec![Kind::Sessions];
        adapter(&bin, "new", &contract);
        crate::common::write_agent(
            &home,
            "main",
            &format!(
                "id = 'agent:m1a2i3n4i5d6'\nharness = 'old'\nsandbox = false\nfiles = '{}'\n\n\
                 [model]\nprovider = 'anthropic'\napi_key = 'sk-ant-test'\n",
                home.join("Link/Agents/main/home").display()
            ),
        );
        for folder in ["agent", "home"] {
            std::fs::create_dir_all(home.join("Link/Agents/main").join(folder)).unwrap();
        }
        let old = fake::serve(|_| String::new(), Vec::new()).await;
        let plan: link_agent::bridge::Plan = serde_json::from_value(json!({
            "endpoint": old.endpoint, "key": "fixture-key", "proof": false,
            "connections": [], "from": false, "recover": false,
            "tools": false, "parts": false,
        }))
        .unwrap();
        let data = link_files::layout::Hidden::Agents
            .in_home(&home)
            .join("main");
        link_files::write_private(
            &data.join("bridge.json"),
            &link_files::saved::print_json(&plan).unwrap(),
        )
        .unwrap();
        let running = crate::common::foreground_lock(&home, "main");
        let leaving = {
            let runtime = env::runtime(&home).join(&link_files::layout::LAYOUT.runtime_root.folder);
            link_files::lock_path_in(&runtime, &data.join("leaving")).unwrap()
        };
        let waited = Arc::new(Mutex::new(Vec::new()));
        {
            let mut harness = old.harness.lock().unwrap();
            harness.holds = Some(state);
            let waited = waited.clone();
            let installed = bin.join("new-installed");
            harness.exporting = Some(Arc::new(move || {
                let held =
                    std::fs::File::open(&leaving).is_ok_and(|lock| lock.try_lock_shared().is_err());
                waited.lock().unwrap().push((held, installed.exists()));
            }));
        }
        let ready = home.join("held");
        let mut holder = env::command("python3", &home);
        holder.args(["-c", HOLDER]).arg(running).arg(&ready);
        let running = ChildGroup::spawn(&mut holder).unwrap();
        link_test_kit::wait::eventually("the agent running", WAIT, || ready.exists());
        Some(World {
            home,
            old,
            waited,
            running,
        })
    }

    fn set(&self, state: State) {
        self.old.harness.lock().unwrap().holds = Some(state);
    }

    /// What has messages wait for conversations still to come.
    fn mark(&self) -> std::path::PathBuf {
        link_files::layout::Hidden::Agents
            .in_home(&self.home)
            .join("main/arriving")
    }

    /// `lnk agent harness set new` in `terminal`.
    fn switch(&self, terminal: &Terminal) -> ChildGroup {
        let bin = self.home.join("bin");
        let mut command = env::command(env!("CARGO_BIN_EXE_lnk-agent"), &self.home);
        command
            .args(["harness", "set", "new", "--foreground"])
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("LNK_EXE", bin.join("lnk"))
            .env("LNK_SERVICES", "off")
            .stdin(terminal.stdio().unwrap())
            .stdout(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap());
        ChildGroup::spawn(&mut command).unwrap()
    }

    /// Waits for `switch` to end, the agent it stops reaped meanwhile.
    fn ends(&self, switch: ChildGroup, terminal: &mut Terminal) -> String {
        link_test_kit::wait::eventually("the switch to end", WAIT, || {
            self.running.try_status().unwrap();
            switch.try_status().unwrap().is_some()
        });
        drop(switch);
        terminal.said(WAIT)
    }

    /// What the agent's own folder keeps of the old harness, which the new
    /// one is given.
    fn carried(&self) -> String {
        std::fs::read_to_string(self.home.join("Link/Agents/main/agent/harnesses/old.json"))
            .unwrap_or_default()
    }
}

const ASKED: &str = "with these omissions?";

/// What's said to the old harness while a question stands is in what the
/// new one gets, and messages wait only as the old one is read again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_said_while_a_switch_asks_goes_along() {
    let Some(world) = World::new(holds(&["before"], true)).await else {
        return;
    };
    let mut terminal = Terminal::open().unwrap();
    let switch = world.switch(&terminal);
    terminal.shows(ASKED, WAIT);
    world.set(holds(&["before", "while it asked"], true));
    terminal.types(&["yes"]).unwrap();
    let said = world.ends(switch, &mut terminal);
    let carried = world.carried();
    assert!(carried.contains("while it asked"), "{said}\n{carried}");
    let read = [(false, false), (true, true)];
    assert_eq!(*world.waited.lock().unwrap(), read, "{said}");
    // Its start fails here, and it goes back: nothing has messages wait.
    assert!(said.contains("Still on old"), "{said}");
    assert!(!world.mark().exists(), "{said}");
}

/// A switch that fails leaves an earlier one's mark as it was: the harness
/// it goes back to still hasn't the conversations that one was to bring.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_failed_switch_goes_back_to_still_waits_for_an_earlier_one() {
    let Some(world) = World::new(holds(&["before"], false)).await else {
        return;
    };
    link_files::write_private(&world.mark(), b"").unwrap();
    let mut terminal = Terminal::open().unwrap();
    let switch = world.switch(&terminal);
    let said = world.ends(switch, &mut terminal);
    assert!(said.contains("Still on old"), "{said}");
    assert!(world.carried().contains("before"), "{said}");
    assert!(world.mark().exists(), "{said}");
}

/// Another harness running under the old one's name, as a switch killed or
/// failed halfway may leave, is never read as the old one: what's kept of
/// that one stays.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_harness_that_runs_is_not_read_as_the_old_one() {
    let Some(world) = World::new(holds(&["another's"], false)).await else {
        return;
    };
    let ports = json!({"schema": 1, "harness": "new", "ports": []}).to_string();
    let runtime = env::runtime(&world.home).join(&link_files::layout::LAYOUT.runtime_root.folder);
    let ports_at = runtime.join("agent/running/main/ports.json");
    link_files::write_private(&ports_at, ports.as_bytes()).unwrap();
    let mut terminal = Terminal::open().unwrap();
    let switch = world.switch(&terminal);
    let said = world.ends(switch, &mut terminal);
    assert!(!world.carried().contains("another's"), "{said}");
    assert_eq!(*world.waited.lock().unwrap(), [], "{said}");
}

/// What the old harness came to hold since, that nobody was asked about, is
/// asked about too, messages going on meanwhile, and a no leaves the agent
/// where it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_came_since_the_question_is_asked_about_too() {
    let Some(world) = World::new(holds(&["before"], false)).await else {
        return;
    };
    // Nothing to ask of at first: it's limited as it's read again.
    let harness = world.old.harness.clone();
    let count = world.waited.clone();
    let before = harness.lock().unwrap().exporting.clone().unwrap();
    let changing = harness.clone();
    harness.lock().unwrap().exporting = Some(Arc::new(move || {
        before();
        if count.lock().unwrap().len() == 2 {
            changing.lock().unwrap().holds = Some(holds(&["before", "since"], true));
        }
    }));
    let mut terminal = Terminal::open().unwrap();
    let switch = world.switch(&terminal);
    terminal.shows(ASKED, WAIT);
    let lock = link_files::layout::Hidden::Agents
        .in_home(&world.home)
        .join("main/leaving");
    let runtime = env::runtime(&world.home).join(&link_files::layout::LAYOUT.runtime_root.folder);
    let lock = link_files::lock_path_in(&runtime, &lock).unwrap();
    let free = || {
        std::fs::File::open(&lock)
            .unwrap()
            .try_lock_shared()
            .is_ok()
    };
    assert!(free(), "messages wait while a question stands");
    terminal.types(&["no"]).unwrap();
    let said = world.ends(switch, &mut terminal);
    assert!(said.contains("Still on old"), "{said}");
    assert!(free(), "messages wait after a no");
    assert_eq!(world.carried(), "", "{said}");
    assert_eq!(world.running.try_status().unwrap(), None, "{said}");
}

/// A schedule made while a switch reads the harness again is shown before
/// any comes, and once: a no to it brings none, and the switch goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_schedule_made_since_the_question_is_shown_once() {
    use link_harness_contract::asp::schedules::*;
    let schedule = |name: &str| Schedule {
        id: ScheduleId(name.into()),
        name: name.into(),
        when: When::Every(WhenEvery {
            seconds: 3600,
            anchor: 0,
        }),
        message: format!("the {name} words"),
        to: Destination::Thread(DestinationThread {
            thread: "chat:mainmainmain".into(),
        }),
        enabled: true,
        revision: 1,
        origin: None,
    };
    let held = |names: &[&str]| State {
        schedules: Some(Schedules {
            carried: names.iter().map(|name| schedule(name)).collect(),
            ..Schedules::default()
        }),
        ..holds(&["before"], false)
    };
    let Some(world) = World::new(held(&["early"])).await else {
        return;
    };
    let mut terminal = Terminal::open().unwrap();
    let switch = world.switch(&terminal);
    terminal.shows("Bring this schedule in?", WAIT);
    world.set(held(&["early", "late"]));
    terminal.types(&["no"]).unwrap();
    terminal.shows("Bring these schedules in?", WAIT);
    terminal.types(&["no"]).unwrap();
    let said = world.ends(switch, &mut terminal);
    assert_eq!(said.matches("the late words").count(), 1, "{said}");
    assert_eq!(
        *world.waited.lock().unwrap(),
        [(false, false), (true, true), (true, true)],
        "{said}"
    );
    assert!(world.carried().contains("the late words"), "{said}");
}
