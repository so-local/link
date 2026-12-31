//! A namespace whose caller left.

use super::*;

/// A namespace asked to end while a call of it waits for an answer (its
/// caller left, so whoever started it ends it) takes the question with
/// it, so nobody is asked for a caller that's gone.
#[test]
fn a_namespace_asked_to_end_closes_the_question_it_waits_on() {
    use link_sandbox::bridges::tools::{Ask, Tool, save};
    use link_sandbox_client::namespace::{Action, Namespace, Target};
    let root = TempDir::new("namespace-ends");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("server");
    let script = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)[,}].*/\1/p')
  [ -n "$id" ] || continue
  case "$line" in *'"method":"tools/call"'*) echo called >> "$MARKER" ;; esac
  printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"stop","inputSchema":{"type":"object"}}]}}\n' "$id"
done
"#;
    link_test_kit::write_program(&program, script).unwrap();
    let tool = Tool {
        accepted: Vec::new(),
        id: "t1t2t3t4t5t6".into(),
        name: "provider".into(),
        argv: vec![program.display().to_string()],
        env: [
            ("PATH".into(), "/usr/bin:/bin".to_string().into()),
            (
                "MARKER".into(),
                dir.join("called").display().to_string().into(),
            ),
        ]
        .into(),
        ask: Ask::All,
        allow: Vec::new(),
        ask_if: Vec::new(),
        ask_if_hint: None,
        shared: false,
    };
    save(&dir, &tool).unwrap();
    let target = Target {
        server: "provider".into(),
        tool: "stop".into(),
    };
    let action = Action {
        select: false,
        broadcast: false,
        unlisted: false,
        targets: [("one".into(), target)].into(),
    };
    let namespace = Namespace {
        asking: Some(link_sandbox_client::routes::Asking {
            agent: "main".into(),
            id: "mainagent".into(),
            wait_secs: 60,
            unbound: true,
            vouches: false,
        }),
        name: "task".into(),
        dir: dir.clone(),
        timeout_ms: 60_000,
        actions: [("stop".into(), action)].into(),
    };
    let file = root.join("namespace-task.json");
    let written = link_files::saved::print_json(&namespace).unwrap();
    link_files::write_private(&file, &written).unwrap();
    let presences = link_sandbox::bridges::asks::presences(&dir).unwrap();
    let _present = presences.presence("sandbox:caller", None).unwrap();
    let mut command = lnk(&root, &["mcp-namespace"]);
    command
        .arg(&file)
        .args(["--by", "model", "--held"])
        .env("LNK_SANDBOX_CALLER", "caller")
        .stdin(Stdio::piped());
    let mut serving = command.spawn().unwrap();
    let mut stdin = serving.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "stop", "arguments": {}}})
    )
    .unwrap();
    // As the agent's action bridge leaves it: its one call sent, no more.
    drop(stdin);
    let waiting = || link_sandbox::bridges::asks::waiting(&dir).unwrap();
    link_test_kit::wait::eventually("its question", Duration::from_secs(30), || {
        waiting().into_iter().next()
    });
    // SAFETY: the child this test started, not reaped yet.
    unsafe { libc::kill(serving.id() as i32, libc::SIGTERM) };
    link_test_kit::wait::exited("the namespace", &mut serving, Duration::from_secs(30));
    assert!(waiting().is_empty(), "its question outlived it");
    assert!(!dir.join("called").exists());
}
