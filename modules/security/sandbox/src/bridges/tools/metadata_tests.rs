use super::metadata::Admission;
use super::route::{self, Tools};
use super::{Ask, Tool, save};
use link_interactions::stops::{Change, Stops};
use link_interactions::{Ingress, InputKind, sources};
use serde_json::json;

const CHAT: &str = "telegram:42";

/// A command that stops the conversation can't say so while a call of it is
/// on its way: the call holds that back until it's handed over.
#[tokio::test]
async fn a_call_holds_back_a_stop_until_its_handed_over() {
    let root = link_test_kit::TempDir::new("admission-held-back");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    std::fs::create_dir_all(&dir).unwrap();
    let script = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
done
"#;
    let program = dir.join("server");
    link_test_kit::write_program(&program, script).unwrap();
    let tool = Tool {
        accepted: Vec::new(),
        id: "t1t2t3t4t5t6".into(),
        name: "mail".into(),
        argv: vec![program.display().to_string()],
        env: [("PATH".into(), "/usr/bin:/bin".to_string().into())].into(),
        ask: Ask::None,
        allow: vec![],
        ask_if: Vec::new(),
        ask_if_hint: None,
        shared: false,
    };
    save(&dir, &tool).unwrap();
    let mut tools = Tools::new("t", dir, vec!["mail".into()]);
    tools.asking = Some(link_sandbox_client::routes::Asking {
        agent: "main".into(),
        id: "mainagent".into(),
        wait_secs: 30,
        unbound: false,
        vouches: false,
    });
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    let (session, _) = route::start(&tools, &tool, &initialize).await.unwrap();
    let approvals = link_files::layout::Hidden::Approvals.at(&root);
    let stops = Stops::of(&approvals, "mainagent").unwrap();
    let number = stops.make().unwrap().number;
    let call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {
        "name": "send", "arguments": {},
        "_meta": {"link.local/thread": CHAT, "link.local/number": number}}});
    let mut admission = Admission {
        tools: &tools,
        tool: &tool,
        started: &session.started,
        asked: Some("send"),
        others: false,
        message: &call,
        reviewed: None,
        granted: Box::new(|| Box::pin(async { Ok(()) })),
        since: std::time::Instant::now(),
    };
    let (locks, _) = admission.admit(&session).await.unwrap();
    let by = Ingress {
        actor: sources::owner(),
        route: CHAT.into(),
        surface: "telegram".into(),
        input_kind: InputKind::Typed,
    };
    stops.change(CHAT, Change::Stop, by).unwrap();
    assert!(!stops.none_going_out().unwrap(), "it's halfway");
    drop(locks);
    assert!(stops.none_going_out().unwrap());
}
