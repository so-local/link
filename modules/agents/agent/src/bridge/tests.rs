use super::*;
use holding::paired;
use way_in::Failing;
mod answers;
mod carried;
mod conversing;
mod failing;
mod holding_on;
mod hooks;
mod joining;
mod numbers;
mod outbox;
mod stopping;
mod taking;
mod telling;
mod turns;
mod work;

const AGENT: &str = "f0e1d2c3b4a5";

/// A request the harness was asked: its thread, sender, hops, text.
type Asked = (String, String, String, String);

/// Each prompt's thread and the standing its `Said` carried.
type Stood = Vec<(String, Option<link_connection_contract::access::Standing>)>;

/// A fake harness and connection: what the harness was asked (thread,
/// sender, hops, text), each answered "On <text>", and the tools each
/// message narrowed its conversation to (thread, `Said::tools`); what
/// the connection sent, one file per chat; what it was told went after a
/// crash.
struct Fake {
    _root: link_test_kit::TempDir,
    dir: PathBuf,
    endpoint: String,
    runtime: tokio::runtime::Runtime,
    way_in: WayIn,
    asked: std::sync::Arc<std::sync::Mutex<Vec<Asked>>>,
    narrowed: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    /// The standing each prompt's `Said` carried, by its thread.
    stood: std::sync::Arc<std::sync::Mutex<Stood>>,
    done: std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
    /// Each prompt's thread and number.
    numbers: std::sync::Arc<std::sync::Mutex<Vec<(String, link_connection_contract::Number)>>>,
    /// What it was told of its owner's stops.
    stopped: std::sync::Arc<std::sync::Mutex<Vec<link_connection_contract::acp::Stopping>>>,
}

impl Fake {
    /// `recovered`: what its harness finished after a crash.
    fn new(name: &str, recovered: serde_json::Value) -> Self {
        let root = link_test_kit::TempDir::new(name);
        let dir = root.to_path_buf();
        // A connection module whose `send` keeps what it's handed, by
        // chat, and fails for chat 99, which it can't reach now, as 97,
        // which refuses it for good, and 96 at first, the first part of
        // what it's handed there by then. It says it
        // would send to any but 98, whose person it lets in no more. The
        // owner's chats are those in the file `owner`.
        let program = dir.join("lnk-fake");
        link_test_kit::write_program(
            &program,
            format!(
                "#!/bin/sh\n[ \"$1\" = owner ] && [ -f '{dir}'/owner ] && {{ cat >/dev/null; exec cat '{dir}'/owner; }}\n\
                     [ \"$1\" = send ] || exit 0\nline=$(cat)\n\
                     case \"$line\" in *'\"text\":\"\"'*) case \"$line\" in *'\"chat\":\"98\"'*) exit 1 ;; esac; echo '{{\"messages\":[]}}'; exit 0 ;; esac\n\
                     echo attempt >> '{dir}'/attempts\n\
                     case \"$line\" in *'\"chat\":\"99\"'*) exit 1 ;; *'\"chat\":\"97\"'*) exit 12 ;; esac\n\
                     case \"$line\" in *'\"chat\":\"96\"'*) [ $(grep -c . '{dir}'/attempts) -gt 1 ] || {{ echo '{{\"parts\":1}}'; exit 1; }} ;; esac\n\
                     n=$(ls '{dir}' | grep -c sent)\nprintf '%s\\n' \"$line\" > '{dir}'/part-$.json\nmv '{dir}'/part-$.json '{dir}'/sent-$n.json\nprintf '{{\"messages\":[\"fake-%s\"]}}\\n' \"$n\"\n",
                dir = dir.display()
            ),
        )
        .unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let done = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let narrowed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (kept, told, tooled) = (asked.clone(), done.clone(), narrowed.clone());
        let stood = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let standing = stood.clone();
        let numbers = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let numbered = numbers.clone();
        let recovered = serde_json::from_value(recovered).unwrap();
        // The harness, on ACP: each prompt kept as its thread, sender,
        // hops and text, as a bridge said them, its tools beside.
        let harness = runtime.block_on(link_connection_contract::acp::fake::serve_seen(
            |text| format!("On {text}"),
            recovered,
            move |seen| match seen {
                link_connection_contract::acp::fake::Seen::Prompted(asked) => {
                    let said = &asked.said;
                    numbered
                        .lock()
                        .unwrap()
                        .push((asked.thread.clone(), said.number));
                    standing
                        .lock()
                        .unwrap()
                        .push((asked.thread.clone(), said.standing));
                    if let Some(tools) = &said.tools {
                        tooled
                            .lock()
                            .unwrap()
                            .push((asked.thread.clone(), tools.join(",")));
                    }
                    let hops = match said.from {
                        Some(_) => said.hops.to_string(),
                        None => String::new(),
                    };
                    kept.lock().unwrap().push((
                        asked.thread.clone(),
                        said.from.clone().unwrap_or_default(),
                        hops,
                        asked.text.clone(),
                    ));
                }
                link_connection_contract::acp::fake::Seen::Stopping(_) => {}
                link_connection_contract::acp::fake::Seen::Recover(asked) => {
                    told.lock()
                        .unwrap()
                        .push(serde_json::to_value(asked).unwrap());
                }
            },
        ));
        let endpoint = harness.endpoint;
        let way_in = Self::way_in_at(&dir, &endpoint);
        Self {
            _root: root,
            dir,
            endpoint,
            runtime,
            way_in,
            asked,
            narrowed,
            stood,
            done,
            numbers,
            stopped: harness.stopped,
        }
    }

    /// A way in to the harness at `endpoint`, its files in `dir`: its
    /// keyring `dir/keys`, its teams' files `dir/teams`.
    fn way_in_at(dir: &std::path::Path, endpoint: &str) -> WayIn {
        let request = link_connection_contract::Bridge {
            agent: "main".into(),
            settings: serde_json::json!({"bot_token": "123:secret", "allowed_users": [42]}).into(),
            ..Default::default()
        };
        WayIn {
            interaction_agent: "main".into(),
            presences: Some(link_interactions::presence::Presences::at(
                dir.join("interactions"),
            )),
            terms: link_connection_contract::Terms {
                name: "main".into(),
                me: link_sandbox_binding::Identity {
                    agent: AGENT.into(),
                    service: String::new(),
                    owner: "local-link-aaaaaaaaaaaa".into(),
                    teams: Vec::new(),
                },
                tools: true,
                ..Default::default()
            },
            keys: Arc::new(link_sandbox_binding::Keyring::at(&dir.join("keys"))),
            owed: dir.join("owed"),
            recovers: true,
            endpoint: link_connection_contract::Bridge {
                agent: "main".into(),
                identity: link_sandbox_binding::Identity {
                    agent: AGENT.into(),
                    ..Default::default()
                },
                approvals: Some(dir.join("approvals")),
                endpoint: endpoint.to_string(),
                ..Default::default()
            },
            connections: BTreeMap::from([(
                "telegram".into(),
                (
                    link_test_kit::recording::program(
                        &dir.join("lnk-fake"),
                        &dir.join("recorded-connections"),
                    )
                    .unwrap(),
                    request,
                ),
            )]),
            teams: dir.join("teams"),
            held: crate::chat::Held::at(&dir.join("held.jsonl")),
            received: dir.join("received"),
            unheard: dir.join("schedules-held"),
            unread: false,
            per_day: Some(100),
            hops: Some(3),
            chains: Some(link_interactions::chains::Chains::at(
                &dir.join("interactions"),
            )),
            counting: Arc::new(std::sync::Mutex::new(())),
            expected: Arc::default(),
        }
    }

    /// What the connection sent, in order: (chat, text).
    fn sent(&self) -> Vec<(String, String)> {
        (0..)
            .map(|n| self.dir.join(format!("sent-{n}.json")))
            .take_while(|path| path.exists())
            .map(|path| {
                let sent: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
                (
                    sent["chat"].as_str().unwrap().to_string(),
                    sent["text"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    fn wait_sent(&self, count: usize) -> Vec<(String, String)> {
        link_test_kit::wait::eventually(
            "the original destination accepted the answers",
            Duration::from_secs(10),
            || {
                let sent = self.sent();
                (sent.len() >= count).then_some(sent)
            },
        )
    }
}

fn asked(thread: &str, from: &str, hops: &str, text: &str) -> Asked {
    (thread.into(), from.into(), hops.into(), text.into())
}

/// A way in reads its agent's spec once, for its terms and its
/// scheduler's caps alike: each `lnk agent chat send` makes one, and
/// each read parses the agent's settings file.
#[test]
fn a_way_in_parses_its_agents_spec_once() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let mut agent = crate::settings::tests::blank("main");
    agent.save().unwrap();
    let parses = || crate::settings::configuration::PARSES.with(std::cell::Cell::get);
    let before = parses();
    let _way_in = WayIn::new(&agent, &Plan::default());
    assert_eq!(parses() - before, 1);
}

/// An agent whose spec can't be read still answers its owner, and a
/// teammate's message is refused as its spec can't be read, never as
/// one that sets no cap.
#[test]
fn an_unread_spec_is_why_a_teammates_message_isnt_taken() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let mut agent = crate::settings::tests::blank("main");
    agent.save().unwrap();
    let path = crate::settings::Settings::path_of("main");
    link_files::write_private(&path, b"owner = \"x\" kept-here").unwrap();
    agent.spec().unwrap_err();
    let way_in = WayIn::new(&agent, &Plan::default());
    let firing = link_connection_contract::Firing {
        thread: "agent-aaaaaaaaaaa2".into(),
        ..Default::default()
    };
    for refused in [way_in.receive("aaaaaaaaaaa2"), way_in.chain(&firing)] {
        let why = format!("{:#}", refused.unwrap_err());
        assert!(why.contains("its spec can't be read"), "{why}");
        // Its cause quotes the file, which is this agent's own.
        assert!(!why.contains("kept-here"), "{why}");
        assert!(!why.contains("agent.toml"), "{why}");
    }
}

/// `lnk agent chat`'s way in is the `link` connection's, as its agent's
/// spec says it: Link's base spec shows each tool call as it's made, so a
/// new terminal chat shows them with nothing set, never a bare prompt for
/// half a minute.
#[test]
fn a_way_in_shows_tool_calls_as_its_spec_says() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let mut agent = crate::settings::tests::blank("main");
    agent.save().unwrap();
    let way_in = WayIn::new(&agent, &Plan::default());
    let spec = way_in
        .endpoint()
        .spec
        .as_ref()
        .expect("the link connection's spec");
    assert!(
        spec.activity.is_some_and(|activity| activity.shows()),
        "{spec:?}"
    );
}

/// Bridges running `script`, each kept until it's stopped.
fn kept_bridges(dir: &std::path::Path, script: &str) -> Carrying {
    let program = dir.join("lnk-telegram");
    link_test_kit::programs::write_program(&program, script).unwrap();
    let running = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let (slot, stopped) = (running.clone(), stop.clone());
    let thread = std::thread::spawn(move || {
        let request = link_connection_contract::Bridge::default();
        bridging::keep("telegram", &program, &request, &slot, &stopped)
    });
    link_test_kit::eventually("it to run", Duration::from_secs(10), || {
        dir.join("begun").exists() && running.lock().unwrap().is_some()
    });
    Carrying {
        quiet: stop,
        connections: vec![running],
        threads: vec![thread].into(),
        ..Carrying::none()
    }
}

/// An agent that stops waits for its bridges, which tell whoever waits.
#[test]
fn a_stop_waits_for_its_bridges() {
    let dir = link_test_kit::TempDir::new("carrying-stop");
    let at = dir.display();
    let carrying = kept_bridges(
        &dir,
        &format!(
            "#!/bin/sh\nread line\ntouch '{at}/begun'\ncat >'{at}/how'\nsleep 1\ntouch '{at}/told'\n"
        ),
    );
    carrying.stop();
    assert!(dir.join("told").exists(), "it didn't wait");
    assert_eq!(std::fs::read_to_string(dir.join("how")).unwrap(), "");
    carrying.wait();
}

/// A pause tells its bridges so, and one that never ends holds up no stop.
#[test]
fn a_pause_is_said_and_a_stuck_bridge_is_left() {
    let dir = link_test_kit::TempDir::new("carrying-pause");
    let at = dir.display();
    let begun = format!("#!/bin/sh\nread line\ntouch '{at}/begun'\ncat >'{at}/how'\n");
    let carrying = kept_bridges(&dir, &format!("{begun}exec sleep 6\n"));
    let how = link_connection_contract::Ending { pausing: true };
    carrying::quiet(&carrying.quiet, &carrying.connections, [].iter(), how);
    // Still running once that's given up on.
    carrying::ended(&carrying.connections);
    assert!(carrying.connections[0].lock().unwrap().is_some());
    let said = std::fs::read(dir.join("how")).unwrap();
    let said: link_connection_contract::Ending =
        link_connection_contract::read("the agent", &said).unwrap();
    assert_eq!(said, how);
    carrying.wait();
}
