//! Real owner CLI dispatch through its namespace into the real confined
//! scheduler CLI. Only namespace transport and the proved route are
//! stand-ins; no model, kernel sandbox or external account is started.

use link_interactions::stops::{Change, Stops};
use link_interactions::{Ingress, InputKind, reached};
use link_test_kit::{Deadline, TempDir, env, gate};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

const AGENT: &str = "aaaaaaaaaaa1";
const CHAT: &str = "chat:mainmainmain";

fn namespace(home: &Path, name: &str) {
    let actions = link_harness_contract::harness::namespaces::actions(name, |kind| {
        matches!(
            kind,
            link_harness_contract::harness::namespaces::Kind::Schedule
        )
        .then(|| "scheduler-fixture".into())
    });
    let definition = link_sandbox_client::namespace::Namespace {
        asking: None,
        name: name.into(),
        dir: link_files::layout::Hidden::Sandboxes.in_home(home),
        timeout_ms: 10_000,
        actions,
    };
    definition.check().unwrap();
    link_files::write_private(
        &link_files::layout::Hidden::Agents
            .in_home(home)
            .join("main")
            .join(format!("namespace-{name}.json")),
        &link_files::saved::print_json(&definition).unwrap(),
    )
    .unwrap();
}

/// What the owner stopped in the chat, before the command.
fn stopped(approvals: &Path) -> u64 {
    let stops = Stops::of(approvals, AGENT).unwrap();
    stops.make().unwrap();
    let by = Ingress {
        actor: link_interactions::sources::owner(),
        route: CHAT.into(),
        surface: "terminal".into(),
        input_kind: InputKind::Typed,
    };
    stops.change(CHAT, Change::Stop, by).unwrap().number.0
}

async fn owner_delegation(teammate: bool) {
    if !gate::program("python3", &["-I", "-c", "import json,subprocess"]) {
        return;
    }
    let home = TempDir::new("owner-scheduler-join");
    if !gate::settings(&link_files::layout::Hidden::AgentPolicy.in_home(&home)) {
        return;
    }
    let deadline = Deadline::new("owner scheduler namespace join", Duration::from_secs(15));
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let program = bin.join("lnk-agent");
    link_test_kit::copy_program(Path::new(env!("CARGO_BIN_EXE_lnk-agent")), &program).unwrap();
    link_test_kit::write_core(&bin.join("lnk"), "#!/bin/sh\nexit 1\n").unwrap();
    crate::common::write_agent(
        &home,
        "main",
        &format!("id = 'agent:{AGENT}'\nharness = 'link'\nsandbox = true\n"),
    );
    namespace(&home, "task");
    namespace(&home, "agent");
    let approvals = link_files::layout::Hidden::Approvals.in_home(&home);
    let number = stopped(&approvals);
    let held = link_test_kit::net::Held::loopback();
    let address = held.address();
    let listener = held.listener();
    listener.set_nonblocking(true).unwrap();
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let app = axum::Router::new().route(
        "/work",
        axum::routing::post(move |body: axum::body::Bytes| {
            let approvals = approvals.clone();
            async move { reached::serve(&approvals, AGENT, &body) }
        }),
    );
    let mut servers = tokio::task::JoinSet::new();
    servers.spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let scheduler = link_test_kit::programs().join("lnk-scheduler-tool");
    link_test_kit::programs::require(&scheduler, "cargo build --bin lnk-scheduler-tool");
    // This adapter reads the complete real MCP request and its declared
    // namespace target, then forwards metadata unchanged to the provider.
    link_test_kit::write_program(&bin.join("lnk-sandbox"), r#"#!/usr/bin/env python3
import json, os, pathlib, subprocess, sys
assert sys.argv[1] == 'mcp-namespace'
assert sys.argv[3:] == ['--by', 'owner']
definition = json.load(open(sys.argv[2]))
messages = [json.loads(line) for line in sys.stdin if line.strip()]
call = next(message for message in messages if message.get('method') == 'tools/call')
target = next(iter(definition['actions'][call['params']['name']]['targets'].values()))
call['params']['name'] = target['tool']
provider = pathlib.Path(os.environ['HOME']) / 'provider'
provider.mkdir(exist_ok=True)
environment = os.environ.copy()
environment['HOME'] = str(provider)
command = [os.environ['SCHEDULER_PROGRAM'], 'serve', '--state', str(provider / 'state'),
 '--work', 'bridge', '--as', 'aaaaaaaaaaa1', '--floor', 'owner', '--per-day', '100',
 '--subagents', '5', '--hops', '10', '--late', 'run', '--time-zone', 'local', '--wait', '0s',
 '--agent-id', 'aaaaaaaaaaa1', '--team-id', 'crew=ccccccccccc3', '--teammate', 'crew/peer=bbbbbbbbbbb2']
init = {'jsonrpc':'2.0','id':0,'method':'initialize','params':{}}
result = subprocess.run(command, input=json.dumps(init)+'\n'+json.dumps(call)+'\n', text=True,
 stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment)
sys.stdout.write(result.stdout)
sys.stderr.write(result.stderr)
sys.exit(result.returncode)
"#).unwrap();
    let request = home.join("request.json");
    std::fs::write(
        &request,
        json!({"thread":CHAT,"prompt":"Keep the owner's exact qualification"}).to_string(),
    )
    .unwrap();
    let mut command = env::command(&program, &home);
    if teammate {
        command.args([
            "chat",
            "send",
            "--to",
            "teammate:peer",
            "--chat",
            CHAT,
            "--message",
            "Keep the owner's exact qualification",
            "--json",
        ]);
    } else {
        command
            .args(["task", "agent", "--request"])
            .arg(&request)
            .arg("--json");
    }
    command
        .env(
            "PATH",
            format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
        )
        .env("LNK_EXE", bin.join("lnk"))
        .env("LNK_SERVICES", "off")
        .env("SCHEDULER_PROGRAM", scheduler)
        .env(
            link_interactions::WORK_URL_VAR,
            format!("http://{address}/work"),
        );
    let output = deadline.output(&mut command);
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // The provider kept one job, the owner's, made after their stop.
    let jobs: Vec<Value> = std::fs::read_dir(home.join("provider/state/schedule/jobs"))
        .unwrap()
        .map(|file| {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            serde_json::from_slice(&bytes).unwrap()
        })
        .collect();
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    let job = &jobs[0]["spec"];
    assert_eq!(job["number"], number, "{job}");
    assert_eq!(job["owners"], true, "{job}");
    // No log holds the owner's command, so no harness looks for it.
    assert_eq!(job["made"], Value::Null, "{job}");
    assert_eq!(job["to"].is_object(), teammate, "{job}");
    servers.abort_all();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_owners_task_agent_reaches_a_confined_provider() {
    owner_delegation(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_owners_teammate_send_reaches_a_confined_provider() {
    owner_delegation(true).await;
}

/// A message to the owner delegates nothing, so the namespace is told the
/// chat `--chat` names, where the owner reads it.
#[test]
fn owner_message_reaches_the_namespace_in_the_chat_it_names() {
    if !gate::program("python3", &["-I", "-c", "import json"]) {
        return;
    }
    let home = TempDir::new("owner-message-chat");
    if !gate::settings(&link_files::layout::Hidden::AgentPolicy.in_home(&home)) {
        return;
    }
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let program = bin.join("lnk-agent");
    link_test_kit::copy_program(Path::new(env!("CARGO_BIN_EXE_lnk-agent")), &program).unwrap();
    link_test_kit::write_core(&bin.join("lnk"), "#!/bin/sh\nexit 1\n").unwrap();
    crate::common::write_agent(
        &home,
        "main",
        &format!("id = 'agent:{AGENT}'\nharness = 'link'\nsandbox = true\n"),
    );
    namespace(&home, "agent");
    link_test_kit::write_program(
        &bin.join("lnk-sandbox"),
        r#"#!/usr/bin/env python3
import json, os, pathlib, sys
messages = [json.loads(line) for line in sys.stdin if line.strip()]
for message in messages:
    if message.get('method') == 'initialize':
        print(json.dumps({'jsonrpc': '2.0', 'id': message['id'], 'result': {}}))
    if message.get('method') == 'tools/call':
        asked = pathlib.Path(os.environ['HOME']) / 'asked.json'
        asked.write_text(json.dumps(message['params']))
        sent = {'sent': [{'to': 'owner', 'id': 'fixture', 'held': True}]}
        print(json.dumps({'jsonrpc': '2.0', 'id': message['id'], 'result': {
            'content': [{'type': 'text', 'text': json.dumps(sent)}], 'structuredContent': sent}}))
"#,
    )
    .unwrap();
    let deadline = Deadline::new("an owner's message", Duration::from_secs(15));
    let output = deadline.output(
        env::command(&program, &home)
            .args(["chat", "send", "--to", "owner", "--chat", CHAT])
            .args(["--message", "The build finished", "--json"])
            .env(
                "PATH",
                format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
            )
            .env("LNK_EXE", bin.join("lnk"))
            .env("LNK_SERVICES", "off"),
    );
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let asked: serde_json::Value =
        serde_json::from_slice(&std::fs::read(home.join("asked.json")).unwrap()).unwrap();
    assert_eq!(asked["_meta"]["link.local/thread"], CHAT, "{asked}");
    assert_eq!(asked["arguments"]["to"], "owner", "{asked}");
}
