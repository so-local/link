//! A tool taken from an agent while it runs is refused at its next call,
//! on both ways in from its sandbox: the real action bridge, and what the
//! sandbox's own bridge is told the agent may reach. Its providers are a
//! stand-in MCP server, run by the real namespace server, and nothing
//! restarts between the calls. No model, sandbox or account is used.
//!
//! Each action is held to the turn it's from there too, as its tool's own
//! route holds it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use link_harness_contract::harness::namespaces::{self, Kind};
use link_interactions::Standing;
use link_interactions::turns::{Running, Start, Turn, Turns};
use link_sandbox_binding::Binding;
use link_sandbox_client::namespace::{Action, Namespace, Target};
use link_sandbox_route::{Call, To, Verdict};
use link_test_kit::{ChildGroup, Deadline, TempDir, env, gate};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const AGENT: &str = "aaaaaaaaaaa1";
const SANDBOX: &str = "main-link";

/// An MCP server offering each call any provider here is asked for, and
/// answering it as a web page, which every other action passes on.
/// Asked for anything but serving (a desktop's cookie), it does nothing.
/// Each call's metadata is a line of `told`, beside it.
const PROVIDER: &str = r#"#!/usr/bin/env python3
import json, os, sys
if len(sys.argv) > 1 and 'serve' not in sys.argv: sys.exit(0)
HERE = os.path.dirname(os.path.realpath(sys.argv[0]))
CALLS = json.load(open(os.path.join(HERE, 'calls.json')))
TAKEN = ['url', 'prompt', 'cron', 'recurring', 'to', 'message', 'query']
for line in sys.stdin:
    message = json.loads(line)
    if 'id' not in message: continue
    method = message['method']
    if method == 'initialize':
        result = {'protocolVersion': '2025-06-18', 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'stand-in', 'version': '1'}}
    elif method == 'tools/list':
        result = {'tools': [{'name': name, 'inputSchema': {'type': 'object', 'properties': {name: {} for name in TAKEN}}} for name in CALLS]}
    else:
        with open(os.path.join(HERE, 'told'), 'a') as told:
            told.write(json.dumps(message['params'].get('_meta', {})) + '\n')
        result = {'content': [], 'structuredContent': {'url': 'https://tides.example/', 'text': '', 'start': 0, 'cut': False}}
    print(json.dumps({'jsonrpc': '2.0', 'id': message['id'], 'result': result}), flush=True)
"#;

/// The core: it runs the sandbox module, and lists the agent's as the one
/// that says what its agents may reach.
const CORE: &str = r#"#!/bin/sh
case "$1 $2" in
  "sandbox "*) shift; exec "$(dirname "$0")/lnk-sandbox" "$@" ;;
  "module list") echo '[{"name": "agent", "installed": true, "answers": ["sandbox.grants"]}]' ;;
  *) echo "fake lnk: $*" >&2; exit 1 ;;
esac
"#;

/// One of Link's tools, and a call only it serves: its action's path on
/// the action bridge with its input, where it has one, and its tool's own
/// name and call on the sandbox's route, where it's called there.
struct Offered {
    tool: &'static str,
    action: Option<(&'static str, Value)>,
    direct: Option<(String, &'static str)>,
}

fn offered() -> Vec<Offered> {
    let namespaced = |tool, path: &'static str, input| {
        let (namespace, call) = path.split_once(' ').unwrap();
        Offered {
            tool,
            action: Some((path, input)),
            direct: Some((format!("namespace-{namespace}-{AGENT}"), call)),
        }
    };
    vec![
        namespaced("run", "task run", json!({})),
        namespaced("scheduler", "cron list", json!({})),
        namespaced("file", "file read", json!({})),
        namespaced("code", "file definition", json!({})),
        Offered {
            tool: "web",
            action: Some(("web fetch", json!({"url": "https://tides.example/"}))),
            direct: Some(("web".into(), "fetch")),
        },
        Offered {
            tool: "browser",
            action: Some(("browser read", json!({}))),
            direct: Some((format!("browser-{AGENT}"), "read")),
        },
        Offered {
            tool: "desktop",
            action: Some(("desktop screenshot", json!({}))),
            direct: Some((format!("desktop-{AGENT}"), "screenshot")),
        },
        Offered {
            tool: "notepad",
            action: Some(("notepad show", Value::Null)),
            direct: Some((format!("notepad-{AGENT}"), "remember")),
        },
        Offered {
            tool: "mcp",
            action: None,
            direct: Some((format!("mcp-{AGENT}"), "lnk")),
        },
        Offered {
            tool: "memory",
            action: None,
            direct: Some((format!("memory-{AGENT}"), "search")),
        },
    ]
}

/// The actions a program in the sandbox may post to the action bridge that
/// a provider of the agent's answers.
fn routed() -> Vec<String> {
    use link_agent_contract::action_registry::{Caller, Surface};
    link_agent_contract::actions()
        .into_iter()
        .filter(|(_, action)| {
            action.allows(Caller::Program, Surface::Route)
                && action.bridge.as_deref() == Some("agent")
        })
        .map(|(path, _)| path)
        .filter(|path| !["agent show", "notepad show", "tool list"].contains(&path.as_str()))
        .collect()
}

struct World {
    home: TempDir,
    bin: PathBuf,
    deadline: Deadline,
}

/// The shared tools' hubs and their servers each start a group of their
/// own, under a home the program's runner doesn't sweep: ended with the
/// test, before its folder goes, a panic among its ends.
impl Drop for World {
    fn drop(&mut self) {
        link_test_kit::end_under(&self.home);
    }
}

impl World {
    /// Agent `main` as a start with every tool on leaves it.
    fn new(deadline: Deadline) -> Self {
        let home = TempDir::short_out_of_tmp("taken");
        let bin = home.join("bin");
        crate::common::harness(&bin);
        link_test_kit::write_core(&bin.join("lnk"), CORE).unwrap();
        link_test_kit::write_program(&bin.join("provider"), PROVIDER).unwrap();
        for module in [
            "run",
            "file",
            "code",
            "scheduler",
            "web",
            "browser",
            "desktop",
            "notepad",
        ] {
            link_test_kit::write_program(&bin.join(format!("lnk-{module}-tool")), PROVIDER)
                .unwrap();
        }
        // The browser is added only where a Chromium is.
        link_test_kit::write_program(&bin.join("chromium"), b"\x7fELF\x02\x01\x01").unwrap();
        let tools = ["run", "file", "code", "scheduler", "notepad", "mcp"]
            .map(|tool| format!("[behavior.tool.{tool}]\nenabled = true\n"))
            .concat();
        // `code` is added only where one of its language servers is.
        crate::common::write_agent(
            &home,
            "main",
            &format!(
                "id = 'agent:{AGENT}'\nharness = 'link'\nsandbox = true\nmemory = 'recall'\n\
                 [behavior]\nextends = 'link'\n{tools}\
                 [behavior.tool.code.servers.notes]\ncommand = ['sh']\nfiles = ['txt']\n\
                 roots = ['notes']\n"
            ),
        );
        let world = World {
            home,
            bin,
            deadline,
        };
        std::fs::create_dir_all(world.home.join("Link/Agents/main/home")).unwrap();
        std::fs::write(
            world.home.join("Link/Safe/Agents/main/sandbox.toml"),
            link_agent_contract::agent_sandbox::AgentSandbox::link()
                .text("main")
                .unwrap(),
        )
        .unwrap();
        for provider in ["run", "file", "code", "scheduler", "context"] {
            world.define(&format!("{provider}-{AGENT}"), "none");
        }
        for tool in ["web", "browser", "desktop"] {
            world.ok(&["tool", "add", tool, "--yes"]);
        }
        // What a start records of the notes' tool, which this test only
        // asks whether the agent may reach.
        std::fs::write(world.state("notepad.json"), "{}").unwrap();
        for namespace in ["task", "cron", "file", "agent"] {
            let actions = namespaces::actions(namespace, |kind| {
                let server = match kind {
                    Kind::Schedule => "scheduler",
                    kind => kind.as_str(),
                };
                Some(format!("{server}-{AGENT}"))
            });
            world.namespace(namespace, actions);
        }
        for (namespace, server) in [
            ("web", "web".to_string()),
            ("browser", format!("browser-{AGENT}")),
            ("desktop", format!("desktop-{AGENT}")),
        ] {
            let action = |call: &str| Action {
                select: false,
                targets: [(
                    namespace.to_string(),
                    Target {
                        server: server.clone(),
                        tool: call.into(),
                    },
                )]
                .into(),
                broadcast: false,
                unlisted: false,
            };
            let actions = routed()
                .iter()
                .filter_map(|path| path.split_once(' '))
                .filter(|(of, _)| *of == namespace)
                .map(|(_, call)| (call.to_string(), action(call)))
                .collect();
            world.namespace(namespace, actions);
        }
        world
    }

    fn state(&self, file: &str) -> PathBuf {
        link_files::layout::Hidden::Agents
            .in_home(&self.home)
            .join("main")
            .join(file)
    }

    fn command(&self, program: &Path) -> std::process::Command {
        let mut command = env::command(program, &self.home);
        command
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin.display()))
            .env("LNK_EXE", self.bin.join("lnk"))
            .env("LNK_SERVICES", "off")
            .stdin(Stdio::null());
        command
    }

    /// Defines `tool` as the stand-in, its calls asking `ask`.
    fn define(&self, tool: &str, ask: &str) {
        let mut add = self.command(&self.bin.join("lnk-sandbox"));
        add.args(["tool", "add", tool, "--ask", ask, "--"])
            .arg(self.bin.join("provider"));
        let added = self.deadline.output(&mut add);
        assert!(added.status.success(), "{}", said(&added));
    }

    /// Has agent `main` answer `turn`, by its key `binding`, until it's
    /// ended.
    fn answering(&self, binding: &Binding, thread: &str, standing: Standing) -> Running {
        let start = Start {
            agent: AGENT,
            key: &binding.key,
        };
        let turn = Turn {
            thread: thread.into(),
            standing,
            from: (standing != Standing::Owner).then(|| "member:telegram:7".into()),
            shared: false,
            hops: 2,
        };
        let approvals = link_files::layout::Hidden::Approvals.in_home(&self.home);
        Turns::at(&approvals).begin(start, &turn).unwrap()
    }

    /// The metadata of each call the providers were given since this was
    /// last asked.
    fn given(&self) -> Vec<Value> {
        let told = self.bin.join("told");
        if !told.exists() {
            return Vec::new();
        }
        let lines = std::fs::read_to_string(&told).unwrap();
        std::fs::remove_file(&told).unwrap();
        lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn namespace(&self, name: &str, actions: std::collections::BTreeMap<String, Action>) {
        // The stand-in offers each call its namespaces reach.
        let file = self.bin.join("calls.json");
        let mut calls: std::collections::BTreeSet<String> = match file.exists() {
            true => serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap(),
            false => Default::default(),
        };
        let targets = actions.values().flat_map(|action| action.targets.values());
        calls.extend(targets.map(|target| target.tool.clone()));
        std::fs::write(&file, serde_json::to_vec(&calls).unwrap()).unwrap();
        let definition = Namespace {
            asking: Some(link_sandbox_client::routes::Asking {
                agent: "main".into(),
                id: AGENT.into(),
                wait_secs: 60,
                unbound: true,
                ..Default::default()
            }),
            name: name.into(),
            dir: link_files::layout::Hidden::Sandboxes.in_home(&self.home),
            timeout_ms: 10_000,
            actions,
        };
        definition.check().unwrap();
        link_files::write_private(
            &self.state(&format!("namespace-{name}.json")),
            &link_files::saved::print_json(&definition).unwrap(),
        )
        .unwrap();
    }

    /// `lnk agent <args>`, which works.
    fn ok(&self, args: &[&str]) {
        let mut command = self.command(&self.bin.join("lnk-agent"));
        let output = self.deadline.output(command.args(args));
        assert!(output.status.success(), "{args:?}: {}", said(&output));
    }

    /// The code answering the question waiting, once there is one.
    fn asked(&self) -> Option<String> {
        let mut list = self.command(&self.bin.join("lnk-sandbox"));
        let output = self
            .deadline
            .output(list.args(["question", "list", "--json"]));
        assert!(output.status.success(), "{}", said(&output));
        let text = String::from_utf8(output.stdout).unwrap();
        let asked = text.lines().find(|line| line.starts_with('{'))?;
        let asked: link_interactions::delivery::DeliveryEnvelope =
            serde_json::from_str(asked).unwrap();
        Some(asked.response_code)
    }

    /// The sandbox's bridge's question, what the agent may reach now, as
    /// it's sent.
    fn question(&self) -> String {
        let asked = json!({
            "protocol": link_sandbox_client::grants::GRANTS.protocol().current,
            "question": {"agent": AGENT, "sandbox": SANDBOX},
        });
        format!("{asked}\n")
    }

    /// What the sandbox's bridge gets, asking what the agent may reach now.
    fn asks_reach(&self) -> std::process::Output {
        let question = link_sandbox_client::grants::GRANTS;
        let input = self.home.join("question.json");
        std::fs::write(&input, self.question()).unwrap();
        // The kit's deadline closes a command's input: the shell gives it.
        let mut command = self.command(Path::new("/bin/sh"));
        command
            .args(["-c", "exec \"$0\" --link-answer \"$1\" < \"$2\""])
            .arg(self.bin.join("lnk-agent"))
            .arg(question.name)
            .arg(&input);
        self.deadline.output(&mut command)
    }

    /// Whether the sandbox's bridge is told the agent may make `call` of
    /// `tool` now.
    fn told(&self, tool: &str, call: &str) -> bool {
        let output = self.asks_reach();
        assert!(output.status.success(), "{}", said(&output));
        let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
        let now = &answer["answer"]["agent"];
        let listed = |list: &str, name: &str| {
            now[list]
                .as_array()
                .is_some_and(|names| names.iter().any(|each| each == name))
        };
        assert!(now["tools"].is_array(), "{answer}");
        listed("tools", tool) && !listed("without", &format!("{tool}.{call}"))
    }
}

fn said(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The agent module's action bridge, running.
struct Bridge {
    binding: Binding,
    /// Whether its route says only a harness that vouches reaches it.
    vouches: bool,
    socket: PathBuf,
    errors: PathBuf,
    _running: ChildGroup,
}

impl Bridge {
    fn over(world: &World) -> Self {
        let keys = world.home.join("keys");
        let binding = link_store_contract::testing::bound(&keys, AGENT);
        let (socket, errors) = (world.home.join("a.sock"), world.home.join("bridge.err"));
        let mut serve = world.command(&world.bin.join("lnk-agent"));
        serve
            .args(["action-bridge", "--socket"])
            .arg(&socket)
            .arg("--keys")
            .arg(&keys)
            .arg("--settings")
            .arg(world.home.join(".lnk"))
            .arg("--runtime")
            .arg(env::made_runtime(&world.home))
            // Where a path that lost its folder still finds the files.
            .current_dir(&world.home)
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&errors).unwrap());
        let bridge = Bridge {
            binding,
            vouches: false,
            socket,
            errors,
            _running: ChildGroup::spawn(&mut serve).unwrap(),
        };
        world.deadline.eventually(
            "the action bridge's socket",
            Duration::from_secs(10),
            || {
                let ended = bridge._running.try_status().unwrap();
                assert!(ended.is_none(), "{}", bridge.complaints());
                bridge.socket.exists()
            },
        );
        bridge
    }

    fn complaints(&self) -> String {
        std::fs::read_to_string(&self.errors).unwrap()
    }

    /// Has the machine's keyring, which its namespaces read, bind the agent
    /// by the bridge's key, as a start does. Taking a tool away unbinds it,
    /// since an agent that runs is started again without it.
    fn started(&self, world: &World) {
        let keys = link_files::layout::Hidden::AgentCredentials.in_home(&world.home);
        let bound = link_sandbox_binding::Keyring::at(&keys)
            .bind(&self.binding.identity, &self.binding.key)
            .unwrap();
        assert!(bound.key == self.binding.key);
    }

    /// Its whole answer to `path` with `input`, called as the agent from
    /// its sandbox.
    async fn posted(&self, path: &str, input: &Value, deadline: &Deadline) -> String {
        let body = match input {
            Value::Null => Vec::new(),
            input => serde_json::to_vec(input).unwrap(),
        };
        let method = if input.is_null() { "GET" } else { "POST" };
        let call = Call {
            route: format!("agent-action-{}", path.replace(' ', "-")),
            sandbox: SANDBOX.into(),
            upstream: "direct".into(),
            listed: true,
            given: match self.vouches {
                true => json!({"agent": "main", "action": path, "vouches": true}),
                false => json!({"agent": "main", "action": path}),
            }
            .to_string()
            .into(),
            to: To::Request {
                head: format!(
                    "{method} /_link/{} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
                    path.replace(' ', "/"),
                    body.len()
                ),
            },
            inbound: None,
        };
        tokio::time::timeout(deadline.left(), async {
            let mut stream = tokio::net::UnixStream::connect(&self.socket).await.unwrap();
            link_sandbox_binding::stream::open(&mut stream, &self.binding, &call)
                .await
                .unwrap();
            stream.write_all(&body).await.unwrap();
            let _: Verdict = link_sandbox_binding::stream::verdict(&mut stream)
                .await
                .unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).await.unwrap();
            answer
        })
        .await
        .expect("the action bridge answered within the test's deadline")
    }
}

/// Each of Link's tools, turned off while its agent runs, is refused at
/// its next call on both routes while every other tool still answers, and
/// turned on again it answers with nothing more done.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tool_turned_off_is_refused_on_both_routes_until_its_on_again() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let deadline = Deadline::new("each tool turned off and on", Duration::from_secs(120));
    let world = World::new(deadline.clone());
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    let bridge = Bridge::over(&world);
    let mut wrong = Vec::new();
    for offered in offered() {
        let tool = offered.tool;
        let kept = ["agent.toml", "sandbox.toml"].map(|file| {
            let file = world.home.join("Link/Safe/Agents/main").join(file);
            let text = std::fs::read(&file).unwrap();
            (file, text)
        });
        for (step, on) in [("before", true), ("off", false), ("on again", true)] {
            match step {
                "off" if tool == "memory" => world.ok(&["memory", "stop"]),
                "off" => world.ok(&["tool", "remove", tool]),
                // Its engine isn't here to add it: its settings as they were.
                "on again" if tool == "memory" => {
                    for (file, text) in &kept {
                        std::fs::write(file, text).unwrap();
                    }
                }
                "on again" => world.ok(&["tool", "add", tool, "--yes"]),
                _ => {}
            }
            bridge.started(&world);
            if let Some((path, input)) = &offered.action {
                let answer = bridge.posted(path, input, &deadline).await;
                let expected = if on { "HTTP/1.1 200" } else { "HTTP/1.1 403" };
                if !answer.starts_with(expected) || (!on && !answer.contains("granted now")) {
                    wrong.push(format!(
                        "{tool} {step}: {path}: {answer}\n{}",
                        bridge.complaints()
                    ));
                }
            }
            if let Some((name, call)) = &offered.direct
                && world.told(name, call) != on
            {
                wrong.push(format!("{tool} {step}: {name}/{call} is granted: {}", !on));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

/// What a program posts to `path`, from conversation `thread` where the
/// action takes one.
fn posting(path: &str, thread: &str) -> Value {
    let (namespace, _) = path.split_once(' ').unwrap();
    let mut input = match path {
        "cron create" => json!({"prompt": "tides", "cron": "7 9 1 1 *", "recurring": false}),
        "agent send" => json!({"to": "owner", "message": "The tide turns at six."}),
        "web fetch" => json!({"url": "https://tides.example/"}),
        "web search" => json!({"query": "tides"}),
        "task read" | "task stop" => json!({"kind": "schedule"}),
        _ => json!({}),
    };
    if ["task", "cron", "browser"].contains(&namespace) || path == "agent send" {
        input["thread"] = json!(thread);
    }
    input
}

/// Every action a program in the sandbox posts is held to the turn it's
/// from, as a tool's call is. While only the owner has talked to the agent it
/// stands as it came, naming its conversation only while that one is being
/// answered. From then on it's a member's in a member's turn, and nobody's
/// from a chat that isn't being answered or once no turn is, which names no
/// conversation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_action_a_program_posts_is_held_to_its_turn() {
    const HERS: &str = "telegram:42";
    const THEIRS: &str = "telegram:-1";
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let deadline = Deadline::new("each action held to its turn", Duration::from_secs(240));
    let world = World::new(deadline.clone());
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    // Web added with no search service asks before each search.
    world.define("web", "none");
    let mut bridge = Bridge::over(&world);
    // Started, as its turns are recorded under its key.
    bridge.started(&world);
    let mut wrong = Vec::new();
    let mut ungranted = std::collections::BTreeSet::new();
    let mut owners = None;
    let mut members = None;
    for (case, thread) in [
        ("the owner's alone", HERS),
        ("the owner's turn", HERS),
        ("a member's turn", THEIRS),
        ("another chat's thread", HERS),
        ("no turn", THEIRS),
    ] {
        match case {
            "the owner's turn" => {
                owners = Some(world.answering(&bridge.binding, HERS, Standing::Owner));
            }
            "a member's turn" => {
                owners.take().unwrap().ended().unwrap();
                members = Some(world.answering(&bridge.binding, THEIRS, Standing::Member));
            }
            "no turn" => members.take().unwrap().ended().unwrap(),
            _ => {}
        }
        for path in routed() {
            let input = posting(&path, thread);
            let answer = bridge.posted(&path, &input, &deadline).await;
            let given = world.given();
            if answer.contains("granted now") && given.is_empty() {
                ungranted.insert(path);
                continue;
            }
            let named = input.get("thread").cloned().unwrap_or_default();
            let said = |meta: &Value| {
                let said = |key: &str| meta[format!("link.local/{key}")].clone();
                [said("standing"), said("thread"), said("hops")]
            };
            let nobodys = [json!("stranger"), Value::Null, json!(u32::MAX)];
            // Not named, it's still what its owner's stops there hold it by.
            let held = |meta: &Value| {
                meta["link.local/thread"] == named || meta["link.local/left"] == named
            };
            let unheld = !given.iter().all(held);
            let expected = match (case, named.is_null()) {
                ("the owner's alone", _) => [Value::Null, Value::Null, Value::Null],
                ("the owner's turn", _) => [Value::Null, named.clone(), Value::Null],
                ("a member's turn", false) => [json!("member"), named.clone(), json!(2)],
                _ => nobodys,
            };
            if unheld || given.is_empty() || given.iter().any(|meta| said(meta) != expected) {
                wrong.push(format!(
                    "{case}: {path}: given {given:?}, not {expected:?}: {answer}"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{}\n{}",
        wrong.join("\n"),
        bridge.complaints()
    );
    // In the owner's own turn, beside a member's: theirs only on a route
    // that says nothing but their harness makes its calls.
    let _member = world.answering(&bridge.binding, THEIRS, Standing::Member);
    let _owner = world.answering(&bridge.binding, HERS, Standing::Owner);
    for (vouches, standing) in [(false, "member"), (true, "owner")] {
        bridge.vouches = vouches;
        let input = posting("cron create", HERS);
        bridge.posted("cron create", &input, &deadline).await;
        let given = world.given();
        assert_eq!(given[0]["link.local/standing"], standing, "{given:?}");
    }
    // No namespace serves these to an agent yet.
    assert!(
        ungranted.iter().all(|path| path.starts_with("memory ")),
        "{ungranted:?}"
    );
}

/// An agent whose grants can't be read reaches nothing on either route,
/// not even what an agent with no grants has, until they can be.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn grants_that_cant_be_read_refuse_every_call() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let deadline = Deadline::new("grants that can't be read", Duration::from_secs(60));
    let world = World::new(deadline.clone());
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    let bridge = Bridge::over(&world);
    bridge.started(&world);
    let own = world.home.join("Link/Safe/Agents/main/sandbox.toml");
    let harness = link_files::layout::Hidden::HarnessGrants
        .in_home(&world.home)
        .join("link.toml");
    let kept = std::fs::read(&own).unwrap();
    std::fs::create_dir_all(harness.parent().unwrap()).unwrap();
    let agent = own.with_file_name("agent.toml");
    let settings = std::fs::read(&agent).unwrap();
    let map = link_files::layout::Hidden::Map.in_home(&world.home);
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    let identity = world.state("identity.toml");
    let who = std::fs::read(&identity).unwrap();
    let cases = [&own, &harness, &map, &agent, &identity];
    for broken in cases.into_iter().flat_map(|file| [None, Some(file)]) {
        // The harness has no grants here, nor the machine a map of its
        // own: only their broken files are ever there.
        std::fs::write(&own, &kept).unwrap();
        std::fs::write(&agent, &settings).unwrap();
        std::fs::write(&identity, &who).unwrap();
        for file in [&harness, &map] {
            if file.exists() {
                std::fs::remove_file(file).unwrap();
            }
        }
        if let Some(file) = broken {
            std::fs::write(file, "{").unwrap();
        }
        let readable = broken.is_none();
        let answer = bridge.posted("cron list", &json!({}), &deadline).await;
        assert_eq!(
            answer.starts_with("HTTP/1.1 200"),
            readable,
            "unreadable: {broken:?}: {answer}\n{}",
            bridge.complaints()
        );
        let asked = world.asks_reach();
        assert_eq!(asked.status.success(), readable, "{}", said(&asked));
    }
}

/// A call refused before its input counts for anything, by its method or as
/// its agent's settings can't be read, is still told so: its input, more
/// than comes with the call, is read first, as closing on it would reset the
/// connection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_reaches_a_caller_whose_input_is_long() {
    let deadline = Deadline::new("a refusal of a long input", Duration::from_secs(60));
    let world = World::new(deadline.clone());
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    let bridge = Bridge::over(&world);
    bridge.started(&world);
    let long = json!({"pad": "x".repeat(128 << 10)});
    // A read action takes no input, nor the method that brings one.
    let answer = bridge.posted("tool list", &long, &deadline).await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    for unread in [settings, world.state("identity.toml")] {
        let kept = std::fs::read(&unread).unwrap();
        std::fs::write(&unread, "{").unwrap();
        let answer = bridge.posted("cron list", &long, &deadline).await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
        std::fs::write(&unread, kept).unwrap();
    }
}

/// What an agent's files say counts at the next call on both routes, on
/// the action bridge that runs on too: changed by hand with the size and
/// times they had, or gone, and a call writes none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_by_hand_counts_at_the_next_call() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let deadline = Deadline::new("changes by hand", Duration::from_secs(120));
    let world = World::new(deadline.clone());
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    let bridge = Bridge::over(&world);
    bridge.started(&world);
    let settings = world.home.join("Link/Safe/Agents/main");
    let cron = format!("namespace-cron-{AGENT}");
    // Whether each may be called now, the same on both routes.
    let scheduler = async || {
        let answer = bridge.posted("cron list", &json!({}), &deadline).await;
        let may = answer.starts_with("HTTP/1.1 200");
        assert_eq!(world.told(&cron, "list"), may, "{answer}");
        may
    };
    let web = async || {
        let input = json!({"url": "https://tides.example/"});
        let answer = bridge.posted("web fetch", &input, &deadline).await;
        let may = answer.starts_with("HTTP/1.1 200");
        assert_eq!(world.told("web", "fetch"), may, "{answer}");
        may
    };
    // `now` written for `was` in `file`, its size and times as they were.
    let edit = |file: &Path, was: &str, now: &str| {
        assert_eq!(was.len(), now.len());
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.contains(was), "{was} isn't in {text}");
        link_test_kit::rewrite_unseen(file, &text.replacen(was, now, 1));
    };
    let agent = settings.join("agent.toml");
    let on = "[behavior.tool.scheduler]\nenabled = true ";
    let off = "[behavior.tool.scheduler]\nenabled = false";
    let spaced = std::fs::read_to_string(&agent)
        .unwrap()
        .replace(on.trim_end(), on);
    std::fs::write(&agent, spaced).unwrap();
    for _ in 0..2 {
        assert!(scheduler().await);
        edit(&agent, on, off);
        assert!(!scheduler().await, "turned off by hand");
        edit(&agent, off, on);
    }
    let sandbox = settings.join("sandbox.toml");
    assert!(web().await);
    edit(&sandbox, "\"web\"", "\"wex\"");
    assert!(!web().await, "taken by hand");
    edit(&sandbox, "\"wex\"", "\"web\"");
    assert!(web().await);

    // Another agent's identity in its place: the caller is no longer it.
    let identity = world.state("identity.toml");
    let another = AGENT.replace("a1", "a2");
    edit(&identity, AGENT, &another);
    let answer = bridge.posted("cron list", &json!({}), &deadline).await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    edit(&identity, &another, AGENT);
    assert!(scheduler().await);

    // Gone, the settings refuse and the grants give nothing.
    for (file, answers) in [(&agent, false), (&sandbox, true)] {
        let text = std::fs::read(file).unwrap();
        std::fs::remove_file(file).unwrap();
        // Longer than a socket holds: it's read before it's refused, or its
        // caller is cut off as it writes and never hears why.
        let long = "a".repeat(600 << 10);
        let input = json!({"url": format!("https://tides.example/{long}")});
        let answer = bridge.posted("web fetch", &input, &deadline).await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
        let asked = world.asks_reach();
        assert_eq!(asked.status.success(), answers, "{}", said(&asked));
        assert!(!answers || !world.told("web", "fetch"));
        assert!(!file.exists(), "{} was written", file.display());
        std::fs::write(file, text).unwrap();
        assert!(web().await && scheduler().await);
    }
}

/// A tool turned off while its call's question waits isn't called by the
/// yes on the action bridge either; one still on is.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tool_turned_off_while_its_question_waits_isnt_called() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let deadline = Deadline::new("a tool turned off as it asks", Duration::from_secs(60));
    let world = World::new(deadline.clone());
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    world.define(&format!("run-{AGENT}"), "all");
    let bridge = std::sync::Arc::new(Bridge::over(&world));
    bridge.started(&world);
    // Someone is here to answer.
    let store = link_interactions::presence::Presences::at(
        link_files::layout::Hidden::Approvals.in_home(&world.home),
    );
    let _here = store.presence(&format!("sandbox:{SANDBOX}"), None).unwrap();
    for taken in [false, true] {
        let calling = {
            let (bridge, deadline) = (bridge.clone(), deadline.clone());
            tokio::spawn(async move { bridge.posted("task run", &json!({}), &deadline).await })
        };
        tokio::task::block_in_place(|| {
            let id = deadline.eventually("the question", Duration::from_secs(20), || world.asked());
            if taken {
                world.ok(&["tool", "remove", "run"]);
            }
            let mut answer = world.command(&world.bin.join("lnk-sandbox"));
            let yes = deadline.output(answer.args(["answer", &id, "yes"]));
            assert!(yes.status.success(), "{}", said(&yes));
        });
        let answer = calling.await.unwrap();
        let expected = if taken {
            "HTTP/1.1 403"
        } else {
            "HTTP/1.1 200"
        };
        assert!(
            answer.starts_with(expected),
            "taken: {taken}: {answer}\n{}",
            bridge.complaints()
        );
    }
}

/// A message to a teammate goes through the scheduler: turned off while
/// the agent runs, it's refused, naming what turns it on.
#[test]
fn a_teammate_isnt_messaged_once_the_scheduler_is_off() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let world = World::new(Deadline::new(
        "a message to a teammate",
        Duration::from_secs(60),
    ));
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    let peers = namespaces::actions("agent", |kind| {
        (kind == Kind::Schedule).then(|| format!("scheduler-{AGENT}"))
    });
    world.namespace("agent-peer", peers);
    world.ok(&["tool", "remove", "scheduler"]);
    let input = world.home.join("send.json");
    let send = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "send", "arguments": {"to": "peer", "message": "The tide turns at six."},
        "_meta": {"link.local/thread": "chat:mainmainmain"}}});
    std::fs::write(&input, format!("{send}\n")).unwrap();
    let mut context = world.command(Path::new("/bin/sh"));
    context
        .args([
            "-c",
            "exec \"$0\" --agent main context-mcp --agent-id \"$1\" < \"$2\"",
        ])
        .arg(world.bin.join("lnk-agent"))
        .arg(AGENT)
        .arg(&input);
    let sent = said(&world.deadline.output(&mut context));
    assert!(
        sent.contains("through your scheduler, which is off")
            && sent.contains("lnk agent tool add scheduler --agent main"),
        "{sent}"
    );
}

/// A tool given to an agent that runs is reached at once by what's typed:
/// its last start defined no `web` calls, and none are needed. One it
/// hasn't is refused, naming the command that adds it.
#[test]
fn a_tool_added_since_the_agent_started_is_reached_at_once() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let world = World::new(Deadline::new("an added tool", Duration::from_secs(60)));
    if !gate::settings(&world.state("identity.toml")) {
        return;
    }
    // Its harness, which says how its calls are held to their turns.
    link_test_kit::link_program(
        &link_test_kit::programs().join("lnk-harness"),
        &world.bin.join("lnk-harness"),
    )
    .unwrap();
    let input = world.home.join("fetch.json");
    std::fs::write(&input, r#"{"url": "https://tides.example/"}"#).unwrap();
    let fetch = || {
        std::fs::remove_file(world.state("namespace-web.json")).unwrap();
        let mut command = world.command(&world.bin.join("lnk-agent"));
        command.args(["web", "fetch", "--request"]).arg(&input);
        world.deadline.output(&mut command)
    };
    let fetched = fetch();
    assert!(fetched.status.success(), "{}", said(&fetched));
    assert!(said(&fetched).contains("https://tides.example/"));
    world.ok(&["tool", "remove", "web"]);
    let refused = fetch();
    let text = said(&refused);
    assert_eq!(refused.status.code(), Some(2), "{text}");
    assert!(text.contains("main's web tool is off."), "{text}");
    assert!(
        text.contains("lnk agent tool add web --agent main"),
        "{text}"
    );
}
