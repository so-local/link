//! A confined scheduler has its own home and state, no approvals of the
//! machine's. Its work route stands in for the proved proxy: the host
//! fixes the caller's identity. Kernel confinement and the proxy's proof
//! are covered by the agent's launcher and route tests.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::Stdio;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use link_interactions::reached::{self, Approvals};
use link_interactions::stops::{Change, News, Stops};
use link_test_kit::{Deadline, TempDir, process::ChildGroup};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_lnk-scheduler-tool");
const AGENT: &str = "aaaaaaaaaaaa";
const CHAT: &str = "chat:mainmainmain";

/// The host side of the provider's route, with one fixed proved caller.
/// It reads each whole request and joins its server thread on drop.
struct Host {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    deny: Arc<AtomicBool>,
    served: Option<std::thread::JoinHandle<()>>,
}

impl Host {
    fn new(approvals: &Path, deadline: &Deadline) -> Self {
        let held = link_test_kit::net::Held::loopback();
        let address = held.address();
        let listener = held.listener();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let deny = Arc::new(AtomicBool::new(false));
        let denied = deny.clone();
        let approvals = approvals.to_path_buf();
        let deadline = deadline.clone();
        let served = std::thread::spawn(move || {
            while !stopping.load(Ordering::Acquire) {
                let (stream, _) = listener.accept().unwrap();
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                let wait = deadline.left().min(Duration::from_secs(2));
                stream.set_read_timeout(Some(wait)).unwrap();
                stream.set_write_timeout(Some(wait)).unwrap();
                let mut request = BufReader::new(stream);
                let mut line = String::new();
                request.read_line(&mut line).unwrap();
                assert_eq!(line.trim_end(), "POST /work/url-secret-canary HTTP/1.1");
                let mut length = None;
                loop {
                    line.clear();
                    assert_ne!(request.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = Some(value.trim().parse::<usize>().unwrap());
                    }
                }
                let length = length.expect("the whole call's length");
                assert!(length <= 1 << 20);
                let mut body = vec![0; length];
                request.read_exact(&mut body).unwrap();
                if denied.load(Ordering::Acquire) {
                    request.into_inner().write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                let answer = reached::serve(&approvals, AGENT, &body);
                let mut stream = request.into_inner();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                )
                .unwrap();
                stream.write_all(&answer).unwrap();
            }
        });
        Self {
            address,
            stop,
            deny,
            served: Some(served),
        }
    }

    fn url(&self) -> String {
        format!("http://{}/work/url-secret-canary", self.address)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _wake = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        if let Some(served) = self.served.take() {
            let result = served.join();
            if !std::thread::panicking() {
                result.expect("the host route completed");
            }
        }
    }
}

fn change(approvals: &Path, change: Change) -> News {
    let stops = Stops::of(approvals, AGENT).unwrap();
    stops.make().unwrap();
    let by = link_interactions::Ingress {
        actor: link_interactions::sources::owner(),
        route: CHAT.into(),
        surface: "terminal".into(),
        input_kind: link_interactions::InputKind::Typed,
    };
    stops.change(CHAT, change, by).unwrap()
}

/// A call of `name` in the chat, by a turn of the owner's under `number`.
fn message(id: u64, name: &str, arguments: Value, number: u64) -> String {
    json!({"jsonrpc":"2.0", "id":id, "method":"tools/call", "params":{
        "name":name, "arguments":arguments,
        "_meta":{"link.local/standing":"owner", "link.local/thread":CHAT,
            "link.local/number":number, "link.local/call":format!("log/{id}"),
            "link.local/tools":["memory__search","scheduler__task"]}}})
    .to_string()
}

/// The program as its sandbox runs it keeps a subagent whole in its own
/// state, refuses one its owner already stopped, as its route says, and
/// makes no approvals of its own.
#[test]
fn a_confined_provider_asks_its_route_what_is_stopped() {
    let deadline = Deadline::new("confined scheduler", Duration::from_secs(15));
    let root = TempDir::new("scheduler-work-route");
    let approvals = root.join("host");
    let number = change(&approvals, Change::Stop).number.0;
    let route = Host::new(&approvals, &deadline);
    let home = root.join("provider");
    std::fs::create_dir(&home).unwrap();
    let (input, output, errors) = (
        home.join("input.jsonl"),
        home.join("output.jsonl"),
        home.join("errors"),
    );
    let task = json!({"prompt":"Keep the source's qualification", "tools":["memory__search"]});
    let lines = [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#.to_string(),
        message(1, "task", task.clone(), number),
        message(2, "task", task, number - 1),
    ];
    std::fs::write(&input, lines.join("\n")).unwrap();
    let mut command = link_test_kit::env::command(PROGRAM, &home);
    command
        .args(["serve", "--work", "bridge", "--as", AGENT])
        .args(["--floor", "owner", "--per-day", "100", "--subagents", "5"])
        .args(["--hops", "8", "--late", "run", "--time-zone", "local"])
        .arg("--state")
        .arg(home.join("state"))
        .env("LNK_WORK_URL", route.url())
        .stdin(Stdio::from(std::fs::File::open(&input).unwrap()))
        .stdout(Stdio::from(std::fs::File::create(&output).unwrap()))
        .stderr(Stdio::from(std::fs::File::create(&errors).unwrap()));
    let child = ChildGroup::spawn(&mut command).unwrap();
    let status = deadline.eventually(
        "the confined provider's replies",
        Duration::from_secs(10),
        || child.try_status().unwrap(),
    );
    assert!(
        status.success(),
        "{}",
        std::fs::read_to_string(&errors).unwrap()
    );
    let replies: Vec<Value> = std::fs::read_to_string(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let made = &replies[1]["result"];
    assert_ne!(made["isError"], true, "{made}");
    let id = made["structuredContent"]["id"].as_str().unwrap();
    let file = home.join("state/schedule/jobs").join(format!("{id}.json"));
    let kept: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(kept["spec"]["number"], number);
    assert_eq!(kept["spec"]["owners"], true);
    assert_eq!(
        kept["spec"]["made"],
        json!({"thread":CHAT, "call":"log/1", "job":id})
    );
    assert_eq!(kept["spec"]["tools"], json!(["memory__search"]));
    let refused = &replies[2]["result"];
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(refused.to_string().contains("stopped"), "{refused}");
    assert!(
        !link_files::layout::Hidden::Approvals
            .in_home(&home)
            .exists()
    );
}

fn tool(root: &Path, route: &Host) -> link_scheduler_tool::mcp::Tool {
    let url = route.url();
    let approvals = Approvals::of(
        |name| (name == link_interactions::WORK_URL_VAR).then(|| url.clone()),
        AGENT,
    )
    .unwrap();
    assert!(approvals.is_some());
    link_scheduler_tool::mcp::Tool {
        store: link_scheduler_tool::Store::new(&root.join("provider-state"))
            .unwrap()
            .with_approvals(approvals),
        caps: link_scheduler_tool::Caps {
            per_day: 100,
            subagents: 1,
            hops: 10,
            late_runs: true,
            timeout: None,
            interval: None,
        },
        teams: link_scheduler_tool::Teams::default(),
        address: None,
        floor: link_connection_contract::access::Standing::Owner,
        connections: Vec::new(),
        wait: Duration::ZERO,
    }
}

fn call(tool: &link_scheduler_tool::mcp::Tool, name: &str, arguments: Value, number: u64) -> Value {
    link_scheduler_tool::mcp::answer(tool, &message(1, name, arguments, number)).unwrap()["result"]
        .clone()
}

/// The confined provider and the runner outside share the jobs, and each
/// asks the same stops: what's paused waits, whole, through a restart, and
/// a subagent counts toward the cap until its answer lands.
#[test]
fn a_confined_providers_jobs_wait_for_the_machines_stops() {
    use link_scheduler_tool::{Driver, InProcess, Store, look, now};
    let deadline = Deadline::new("confined jobs", Duration::from_secs(15));
    let root = TempDir::new("scheduler-confined-jobs");
    let approvals = root.join("host");
    let number = change(&approvals, Change::Pause).number.0;
    let route = Host::new(&approvals, &deadline);
    let tool = tool(&root, &route);
    let task = json!({"prompt":"Keep the qualification", "tools":["memory__search"]});
    let made = call(&tool, "task", task, number);
    assert_ne!(made["isError"], true, "{made}");
    let id = made["structuredContent"]["id"].as_str().unwrap();
    let job = tool.store.get(id).unwrap();

    let runner = Store::new(tool.store.dir())
        .unwrap()
        .with_approvals(Some(Approvals::Folder {
            approvals: approvals.clone(),
            agent: AGENT.into(),
        }));
    let driver: Arc<dyn Driver> =
        Arc::new(InProcess(|firing: &link_connection_contract::Firing| {
            assert_eq!(firing.tools, Some(vec!["memory__search".into()]));
            Ok(link_connection_contract::Fired {
                answer: "Done".into(),
                ..Default::default()
            })
        }));
    let looked = look(&runner, &driver, &tool.caps, now(), true);
    assert_eq!(looked.held, [id]);
    runner.recover();
    assert_eq!(runner.get(id), Some(job));
    let capped = call(&tool, "task", json!({"prompt":"Another"}), number);
    assert!(capped.to_string().contains("subagents at work"), "{capped}");

    change(&approvals, Change::Resume);
    assert_eq!(look(&runner, &driver, &tool.caps, now(), true).fired, [id]);
    let wider = json!({"prompt":"Wider", "tools":["shell__run"]});
    let wider = call(&tool, "task", wider, number);
    assert_eq!(wider["isError"], true, "{wider}");
    let next = call(&tool, "task", json!({"prompt":"After it"}), number);
    assert_ne!(next["isError"], true, "{next}");
}

/// Where the route refuses, no subagent is made and its URL's secret isn't
/// said. What asks nothing of the stops, listing and cancelling, still
/// works.
#[test]
fn a_refused_route_makes_no_subagent_and_still_cancels() {
    let deadline = Deadline::new("a refused route", Duration::from_secs(15));
    let root = TempDir::new("scheduler-refused-route");
    let approvals = root.join("host");
    let number = change(&approvals, Change::Resume).number.0;
    let route = Host::new(&approvals, &deadline);
    let tool = tool(&root, &route);
    let made = call(&tool, "task", json!({"prompt":"Go."}), number);
    let id = made["structuredContent"]["id"].as_str().unwrap();
    route.deny.store(true, Ordering::Release);
    let cancelled = call(&tool, "cancel", json!({"id":id}), number);
    assert_ne!(cancelled["isError"], true, "{cancelled}");
    let refused = call(&tool, "task", json!({"prompt":"Go."}), number);
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(!refused.to_string().contains("url-secret-canary"));
    assert!(tool.store.jobs().is_empty());
}
