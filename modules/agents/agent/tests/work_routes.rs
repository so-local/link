//! The real action bridge proves work callers against its binding and
//! identity records. A refusing keeper observes unwanted credential
//! lookups; no model, native sandbox, or external account runs here.

use std::path::Path;
use std::process::Stdio;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use link_sandbox_binding::Binding;
use link_sandbox_route::{Call, Outcome, To, Verdict};
use link_test_kit::{ChildGroup, Deadline, TempDir, env, gate};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

const AGENT: &str = "aaaaaaaaaaa1";
const OTHER: &str = "bbbbbbbbbbb2";
const ROUTE: &str = "agent-work";

#[derive(Debug)]
struct Answer {
    verdict: Verdict,
    status: String,
    body: Vec<u8>,
}

async fn call(
    socket: &Path,
    binding: &Binding,
    grant: &str,
    method: &str,
    request: &Value,
    deadline: &Deadline,
) -> Answer {
    tokio::time::timeout(deadline.left(), async {
        let body = serde_json::to_vec(request).unwrap();
        let action = Call {
            route: ROUTE.into(),
            sandbox: "work-route-fixture".into(),
            upstream: "direct".into(),
            listed: true,
            given: json!({"agent":"main", "action":grant}).to_string().into(),
            to: To::Request {
                head: format!(
                    "{method} /_link/work HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                ),
            },
            inbound: None,
        };
        let mut stream = tokio::net::UnixStream::connect(socket).await.unwrap();
        link_sandbox_binding::stream::open(&mut stream, binding, &action)
            .await
            .unwrap();
        stream.write_all(&body).await.unwrap();
        let verdict = link_sandbox_binding::stream::verdict(&mut stream)
            .await
            .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        Answer {
            verdict,
            status: String::from_utf8(response[..split].to_vec()).unwrap(),
            body: response[split + 4..].to_vec(),
        }
    })
    .await
    .expect("the action bridge answered the work call within the test's deadline")
}

/// The work route needs the proved agent's identity, never its
/// model or connection credentials. An unavailable keeper cannot block
/// its calls, and removing that dependency must preserve caller scope.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_work_route_uses_identity_records_without_calling_the_keeper() {
    let home = TempDir::short_out_of_tmp("route");
    let settings = link_files::layout::Hidden::Agents.in_home(&home);
    if !gate::settings(&settings.join("main/identity.toml")) {
        return;
    }
    let deadline = Deadline::new(
        "a work route without keeper lookups",
        Duration::from_secs(15),
    );
    let keys = home.join("keys");
    let own = link_store_contract::testing::bound(&keys, AGENT);
    let other = link_store_contract::testing::bound(&keys, OTHER);
    let keeper = home.join("keeper.sock");
    let listener = tokio::net::UnixListener::bind(&keeper).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let waited = deadline.clone();
    let mut servers = tokio::task::JoinSet::new();
    servers.spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = stream.into_split();
            let mut request = String::new();
            tokio::time::timeout(
                waited.left(),
                tokio::io::BufReader::new(read).read_line(&mut request),
            )
            .await
            .unwrap()
            .unwrap();
            let request: Value = serde_json::from_str(&request).unwrap();
            assert_eq!(request["request"]["call"], "for_service");
            counted.fetch_add(1, Ordering::SeqCst);
            let refused = json!({
                "protocol":link_secret_contract::keeper::PROTOCOL.current,
                "reply":{"reply":"refused", "error":"the fixture keeper refuses credential lookups"}
            });
            let line = format!("{refused}\n");
            tokio::time::timeout(waited.left(), write.write_all(line.as_bytes()))
                .await
                .unwrap()
                .unwrap();
        }
    });
    let socket = home.join("actions.sock");
    let errors = home.join("bridge.err");
    let mut command = env::command(env!("CARGO_BIN_EXE_lnk-agent"), &home);
    command
        .arg("action-bridge")
        .arg("--socket")
        .arg(&socket)
        .arg("--keys")
        .arg(&keys)
        .arg("--settings")
        .arg(home.join(".lnk"))
        .arg("--runtime")
        .arg(env::made_runtime(&home))
        .env("LNK_TEST_KEEPER", &keeper)
        .env("LNK_SERVICES", "off")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&errors).unwrap());
    let bridge = ChildGroup::spawn(&mut command).unwrap();
    deadline.eventually("the action bridge's socket", Duration::from_secs(5), || {
        assert!(
            bridge.try_status().unwrap().is_none(),
            "the action bridge exited: {}",
            std::fs::read_to_string(&errors).unwrap()
        );
        socket.exists()
    });
    // The bridge command also looks up the default agent before serving.
    // Install this agent only after readiness so the spy isolates work
    // requests from that separate startup lookup.
    crate::common::write_agent(
        &home,
        "main",
        &format!("id = 'agent:{AGENT}'\nharness = 'link'\n"),
    );
    let protocol = link_interactions::reached::PROTOCOL.current;
    let conversations = ["chat:mainmainmain"];
    let request =
        json!({"protocol": protocol, "ask": {"ask": "news", "conversations": conversations}});
    let answer = call(&socket, &own, ROUTE, "POST", &request, &deadline).await;
    let foreign = call(&socket, &other, ROUTE, "POST", &request, &deadline).await;
    let wrong_grant = call(&socket, &own, "agent show", "POST", &request, &deadline).await;
    // Told so though its body is more than comes with the call.
    let long = json!({"pad": "x".repeat(128 << 10)});
    let wrong_method = call(&socket, &own, ROUTE, "PUT", &long, &deadline).await;
    for refused in [foreign, wrong_grant, wrong_method] {
        assert_eq!(refused.verdict.outcome, Outcome::Refused, "{refused:?}");
        assert!(refused.status.starts_with("HTTP/1.1 403"), "{refused:?}");
    }
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the work route read credentials to identify its proved caller: {answer:?}"
    );
    assert_eq!(answer.verdict.outcome, Outcome::Allowed, "{answer:?}");
    assert!(answer.status.starts_with("HTTP/1.1 200"), "{answer:?}");
    let body: Value = serde_json::from_slice(&answer.body).unwrap();
    assert_eq!(body["protocol"], protocol);
    let told = &body["told"];
    assert_eq!(told["told"], "news", "{told}");
    assert_eq!(told["news"].as_array().unwrap().len(), 1, "{told}");
    drop(bridge);
    servers.abort_all();
    while let Some(ended) = servers.join_next().await {
        assert!(ended.unwrap_err().is_cancelled(), "the keeper spy failed");
    }
}
