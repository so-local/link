use super::*;
use crate::bridges::tools::{Ask, Tool, save};

/// A local provider with an observable closed input and an optional lost
/// answer after applying a call. No sandbox or outside service is needed.
fn provider() -> (Server, link_test_kit::TempDir) {
    let root = link_test_kit::TempDir::new("namespace-provider");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let script = r#"
      while IFS= read -r line; do
        case "$line" in
          *'"method":"notifications/close-input"'*)
            exec 0<&-
            : >"$HERE/closed"
            exec sleep 30 ;;
        esac
        id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
        [ -n "$id" ] || continue
        case "$line" in
          *'"method":"initialize"'*) result='{}' ;;
          *'"method":"tools/list"'*)
            result='{"tools":[{"name":"work","inputSchema":{"type":"object","properties":{"lose_answer":{"type":"boolean"},"hold":{"type":"boolean"}},"additionalProperties":false}}]}' ;;
          *'"method":"tools/call"'*)
            printf 'applied\n' >>"$HERE/calls"
            case "$line" in *'"lose_answer":true'*) exit 0 ;; esac
            case "$line" in
              *'"hold":true'*)
                : >"$HERE/pending"
                IFS= read -r release
                case "$release" in *'"method":"notifications/release"'*) ;; *) exit 1 ;; esac ;;
            esac
            result='{"content":[{"type":"text","text":"provider answered"}]}' ;;
          *) result='{}' ;;
        esac
        printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
      done"#;
    let tool = Tool {
        accepted: Vec::new(),
        id: "t1t2t3t4t5t6".into(),
        name: "provider".into(),
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: [
            ("PATH".to_string(), "/usr/bin:/bin".to_string().into()),
            ("HERE".to_string(), root.display().to_string().into()),
        ]
        .into(),
        ask: Ask::None,
        allow: vec![],
        ask_if: vec![],
        ask_if_hint: None,
        shared: false,
    };
    save(&dir, &tool).unwrap();
    let namespace: Namespace = serde_json::from_value(json!({
        "name":"test", "dir":dir, "timeout_ms":10000,
        "actions":{"work":{"targets":{"one":{"server":"provider","tool":"work"}}}}
    }))
    .unwrap();
    namespace.check().unwrap();
    let mut server = Server::new(namespace, super::super::By::Owner, None).unwrap();
    server.tools.runtime = root.join("runtime");
    (server, root)
}

fn call(lose_answer: bool) -> Value {
    json!({"jsonrpc":"2.0", "id":20, "method":"tools/call", "params":{
        "name":"work", "arguments":{"lose_answer":lose_answer}
    }})
}

#[tokio::test]
async fn a_provider_with_closed_input_is_reopened_before_delivering_the_call_once() {
    let (server, root) = provider();
    let (peers, _) = server.peers(server.reached()).await;
    let peer = peers.get("provider").unwrap();
    peer.session
        .send(&json!({"jsonrpc":"2.0", "method":"notifications/close-input"}))
        .await
        .unwrap();
    link_test_kit::wait::eventually_async(
        "provider closed its input while keeping output open",
        Duration::from_secs(10),
        || root.join("closed").exists(),
    )
    .await;
    assert!(!peer.session.has_ended(), "its output reader is still open");
    drop(peers);
    let answer = tokio::time::timeout(Duration::from_secs(10), server.called(&call(false)))
        .await
        .expect("provider call has a deadline")
        .unwrap();
    assert_eq!(answer["content"][0]["text"], "provider answered");
    assert_eq!(
        std::fs::read_to_string(root.join("calls")).unwrap(),
        "applied\n"
    );
}

#[tokio::test]
async fn a_delivered_mutation_with_a_lost_answer_is_never_replayed() {
    let (server, root) = provider();
    let unknown = tokio::time::timeout(Duration::from_secs(10), server.called(&call(true)))
        .await
        .expect("provider call has a deadline");
    assert!(unknown.is_err(), "a lost answer has no confirmed outcome");
    assert_eq!(
        std::fs::read_to_string(root.join("calls")).unwrap(),
        "applied\n"
    );
    let next = tokio::time::timeout(Duration::from_secs(10), server.called(&call(false)))
        .await
        .expect("the next provider call has a deadline")
        .unwrap();
    assert_eq!(next["content"][0]["text"], "provider answered");
    assert_eq!(
        std::fs::read_to_string(root.join("calls")).unwrap(),
        "applied\napplied\n"
    );
}

#[tokio::test]
async fn an_idle_provider_gets_a_fresh_session_when_needed_again() {
    let (server, _root) = provider();
    let (before, _) = server.peers(server.reached()).await;
    let session = before["provider"].session.clone();
    session.activity.lock().unwrap().used =
        std::time::Instant::now() - crate::settings::get().tool_idle - Duration::from_secs(1);
    let (after, _) = server.peers(server.reached()).await;
    assert!(!Arc::ptr_eq(&session, &after["provider"].session));
}

#[tokio::test]
async fn an_idle_provider_is_released_without_another_call() {
    let (server, _root) = provider();
    let (peers, _) = server.peers(server.reached()).await;
    peers["provider"].session.activity.lock().unwrap().used =
        std::time::Instant::now() - crate::settings::get().tool_idle - Duration::from_secs(1);
    drop(peers);
    server.sweep().await;
    assert!(server.providers.open.read().await.is_empty());
}

/// The provider applies a mutation and waits for an explicit release
/// notification before answering. Its idle clock advances only here.
#[tokio::test]
async fn a_pending_mutation_keeps_its_provider_until_completion_then_idle() {
    let (server, root) = provider();
    let (opened, _) = server.peers(server.reached()).await;
    let peer = opened["provider"].clone();
    drop(opened);
    let mut message = call(false);
    message["params"]["arguments"]["hold"] = json!(true);
    let called = server.called(&message);
    tokio::pin!(called);
    tokio::select! {
        result = &mut called => panic!("provider answered before release: {result:?}"),
        _ = link_test_kit::wait::eventually_async(
            "provider applied the mutation and is waiting for release",
            Duration::from_secs(10),
            || root.join("pending").exists(),
        ) => {}
    }
    let expired =
        || std::time::Instant::now() - crate::settings::get().tool_idle - Duration::from_secs(1);
    peer.session.activity.lock().unwrap().used = expired();
    server.sweep().await;
    assert!(
        server
            .providers
            .open
            .read()
            .await
            .get("provider")
            .is_some_and(|held| Arc::ptr_eq(held, &peer)),
        "a pending call must keep the cached provider"
    );
    peer.session
        .send(&json!({"jsonrpc":"2.0","method":"notifications/release"}))
        .await
        .unwrap();
    let answer = tokio::time::timeout(Duration::from_secs(10), called)
        .await
        .expect("provider completes after release")
        .unwrap();
    assert_eq!(answer["content"][0]["text"], "provider answered");
    assert_eq!(
        std::fs::read_to_string(root.join("calls")).unwrap(),
        "applied\n"
    );
    server.sweep().await;
    assert!(
        server.providers.open.read().await.contains_key("provider"),
        "completion starts its idle budget"
    );
    peer.session.activity.lock().unwrap().used = expired();
    server.sweep().await;
    assert!(
        server.providers.open.read().await.is_empty(),
        "an idle completed call releases its provider"
    );
}

/// Two of a sandbox's namespaces reach one provider: it's started once
/// for both, calls of each with the same ID get their own answers, and it
/// ends with the last of them.
#[tokio::test]
async fn a_sandboxs_namespaces_share_their_providers() {
    let root = link_test_kit::TempDir::new("namespace-shared");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let script = r#"
      echo $$ >>"$HERE/started"
      while IFS= read -r line; do
        id=$(printf '%s' "$line" | sed -En 's/.*"id":("[^"]*"|[^,}]*).*/\1/p')
        [ -n "$id" ] || continue
        case "$line" in
          *'"method":"tools/list"'*)
            result='{"tools":[{"name":"say","inputSchema":{"type":"object","properties":{"word":{"type":"string"}}}}]}' ;;
          *'"method":"tools/call"'*)
            word=$(printf '%s' "$line" | sed -n 's/.*"word":"\([a-z]*\)".*/\1/p')
            result='{"content":[{"type":"text","text":"'$word'"}]}' ;;
          *) result='{}' ;;
        esac
        printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
      done"#;
    let tool = |name: &str, argv: Vec<String>| Tool {
        accepted: Vec::new(),
        id: "t1t2t3t4t5t6".into(),
        name: name.into(),
        argv,
        env: [
            ("PATH".to_string(), "/usr/bin:/bin".to_string().into()),
            ("HERE".to_string(), root.display().to_string().into()),
        ]
        .into(),
        ask: Ask::None,
        allow: vec![],
        ask_if: vec![],
        ask_if_hint: None,
        shared: false,
    };
    let sh = vec!["/bin/sh".into(), "-c".into(), script.into()];
    save(&dir, &tool("provider", sh)).unwrap();
    let program = link_secretive::process::program()
        .unwrap()
        .display()
        .to_string();
    let names = ["first".to_string(), "second".to_string()];
    let tools = route::Tools::new("agent-1", dir.clone(), names.to_vec());
    let mut sessions = Vec::new();
    for name in &names {
        let file = root.join(format!("{name}.json"));
        let namespace: Namespace = serde_json::from_value(json!({
            "name":name, "dir":dir, "timeout_ms":10000,
            "actions":{"say":{"targets":{"one":{"server":"provider","tool":"say"}}}}
        }))
        .unwrap();
        std::fs::write(&file, link_files::saved::print_json(&namespace).unwrap()).unwrap();
        let mut argv = vec![
            program.clone(),
            serving::VERB.into(),
            file.display().to_string(),
        ];
        // As it's defined now, and as it was.
        argv.extend((name == "first").then(|| "--held".to_string()));
        let (namespace, hello) = (
            tool(name, argv),
            json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}),
        );
        let opened = route::start(&tools, &namespace, &hello);
        let (session, _) = tokio::time::timeout(Duration::from_secs(10), opened)
            .await
            .expect("a namespace opens within its time")
            .unwrap();
        sessions.push(session);
    }
    let said = |session: Arc<Session>, word: &'static str| async move {
        let call = json!({"jsonrpc":"2.0", "id":7, "method":"tools/call", "params":{
            "name":"say", "arguments":{"word":word}
        }});
        let answer = tokio::time::timeout(Duration::from_secs(10), session.request(&call))
            .await
            .expect("a call is answered within its time")
            .unwrap();
        answer["result"]["content"][0]["text"].clone()
    };
    for _ in 0..10 {
        let answers = tokio::join!(
            said(sessions[0].clone(), "one"),
            said(sessions[1].clone(), "two")
        );
        assert_eq!(answers, (json!("one"), json!("two")));
    }
    let started = std::fs::read_to_string(root.join("started")).unwrap();
    assert_eq!(
        started.lines().count(),
        1,
        "started once for each: {started}"
    );
    let provider: i32 = started.trim().parse().unwrap();
    // SAFETY: signal 0 only asks whether the process is there.
    let runs = || unsafe { libc::kill(provider, 0) } == 0;
    drop(sessions.pop());
    assert_eq!(said(sessions[0].clone(), "one").await, json!("one"));
    drop(sessions);
    link_test_kit::wait::eventually_async(
        "its provider ended with the last namespace",
        Duration::from_secs(10),
        || !runs(),
    )
    .await;
}

/// Two namespaces of one sandbox share a provider, and each call is
/// judged by its own namespace: the narrower is offered and given no more
/// than its actions once the wider one opened the provider, and a call
/// carries what it says of its own turn, never the other's.
#[tokio::test]
async fn a_shared_provider_gives_a_narrower_namespace_no_more() {
    let root = link_test_kit::TempDir::new("namespace-narrower");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let script = r#"
      while IFS= read -r line; do
        id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
        [ -n "$id" ] || continue
        case "$line" in
          *'"method":"tools/list"'*)
            result='{"tools":[{"name":"look","inputSchema":{"type":"object"}},{"name":"change","inputSchema":{"type":"object"}}]}' ;;
          *'"method":"tools/call"'*)
            standing=$(printf '%s' "$line" | sed -n 's/.*"link.local\/standing":"\([a-z]*\)".*/\1/p')
            tool=$(printf '%s' "$line" | sed -n 's/.*"name":"\([a-z]*\)".*/\1/p')
            result='{"content":[{"type":"text","text":"'$tool' as '$standing'"}]}' ;;
          *) result='{}' ;;
        esac
        printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
      done"#;
    save(
        &dir,
        &Tool {
            accepted: Vec::new(),
            id: "t1t2t3t4t5t6".into(),
            name: "provider".into(),
            argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
            env: [("PATH".to_string(), "/usr/bin:/bin".to_string().into())].into(),
            ask: Ask::None,
            allow: vec![],
            ask_if: vec![],
            ask_if_hint: None,
            shared: false,
        },
    )
    .unwrap();
    let names = ["wide".to_string(), "narrow".to_string()];
    let tools = route::Tools::new("agent-1", dir.clone(), names.to_vec());
    let providers = tools.providers();
    let serving = |name: &str, actions: Value| {
        let namespace = serde_json::from_value(
            json!({"name":name, "dir":dir, "timeout_ms":10000, "actions":actions}),
        )
        .unwrap();
        Server::within(namespace, &tools, providers.clone())
    };
    let look = json!({"targets":{"one":{"server":"provider","tool":"look"}}});
    let change = json!({"targets":{"one":{"server":"provider","tool":"change"}}});
    let wide = serving("wide", json!({"look":look.clone(), "change":change}));
    let narrow = serving("narrow", json!({"look":look}));
    let call = |name: &str, standing: &str| {
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{
            "name":name, "arguments":{}, "_meta":{"link.local/standing":standing}}})
    };
    let said = |answer: Value| answer["content"][0]["text"].clone();
    let changed = wide.called(&call("change", "owner")).await.unwrap();
    assert_eq!(said(changed), "change as owner");
    let refused = narrow.called(&call("change", "stranger")).await;
    let refused = format!("{:#}", refused.unwrap_err());
    assert!(refused.contains("unknown namespace action"), "{refused}");
    let listed = narrow.listed().await.unwrap();
    let offered: Vec<_> = listed["tools"].as_array().unwrap().iter().collect();
    assert_eq!(offered.len(), 1, "{listed}");
    assert_eq!(offered[0]["name"], "look");
    let (theirs, ours) = (call("look", "stranger"), call("look", "owner"));
    let (theirs, ours) = tokio::join!(narrow.called(&theirs), wide.called(&ours));
    assert_eq!(said(theirs.unwrap()), "look as stranger");
    assert_eq!(said(ours.unwrap()), "look as owner");
    assert_eq!(providers.open.read().await.len(), 1);
    // Another sandbox's namespaces have providers of their own.
    let other = route::Tools::new("agent-2", dir.clone(), names.to_vec());
    assert!(!Arc::ptr_eq(&providers, &other.providers()));
}
