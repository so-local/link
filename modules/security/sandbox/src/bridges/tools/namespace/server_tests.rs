use super::super::{Ask, Tool, save};
use super::*;
use link_sandbox_client::namespace::{Action, INCOMPLETE_META, Target};

#[tokio::test]
async fn keepalive_answers_without_starting_providers_or_dispatching_actions() {
    let (_root, dir, server) = fixture();
    for id in [1, 2, 3] {
        let answer = server
            .answer(&json!({"jsonrpc":"2.0","id":id,"method":"ping"}))
            .await
            .unwrap();
        assert_eq!(answer, json!({"jsonrpc":"2.0","id":id,"result":{}}));
        assert!(server.providers.open.read().await.is_empty());
    }
    assert!(!dir.join("run-one").exists());
    assert!(!dir.join("schedule-one").exists());
    assert!(
        server
            .answer(&json!({"id":4,"method":"unknown"}))
            .await
            .is_err()
    );
}

/// Two servers of a sandbox whose sandboxes folder is in the test's
/// own installation folder: its questions are kept in that folder's
/// interaction store, in the test's too.
fn fixture() -> (link_test_kit::TempDir, std::path::PathBuf, Server) {
    let root = link_test_kit::TempDir::new("namespace-servers");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("server");
    let script = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\)[,}].*/\1/p')
  [ -n "$id" ] || continue
  case "$line" in
    *'"method":"initialize"'*) result='{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"1"}'"${INSTRUCTIONS:+,\"instructions\":\"$INSTRUCTIONS\"}"'}' ;;
    *'"method":"tools/list"'*) result='{"tools":[{"name":"list","description":"List","inputSchema":{"type":"object","properties":{}},"annotations":{"readOnlyHint":true,"openWorldHint":false}},{"name":"stop","description":"Stop","inputSchema":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}}]}' ;;
    *) printf 'called\n' >> "$MARKER"; result='{"content":[{"type":"text","text":"called"}]}' ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$result"
done
"#;
    link_test_kit::write_program(&program, script).unwrap();
    for name in ["run-one", "schedule-one"] {
        save(
            &dir,
            &Tool {
                accepted: Vec::new(),
                id: "t1t2t3t4t5t6".into(),
                name: name.into(),
                argv: vec![program.display().to_string()],
                env: [
                    ("PATH".into(), "/usr/bin:/bin".to_string().into()),
                    ("MARKER".into(), dir.join(name).display().to_string().into()),
                    (
                        "INSTRUCTIONS".into(),
                        match name {
                            "run-one" => "Call list before stop.",
                            _ => "",
                        }
                        .to_string()
                        .into(),
                    ),
                ]
                .into(),
                ask: Ask::None,
                allow: Vec::new(),
                ask_if: Vec::new(),
                ask_if_hint: None,
                shared: false,
            },
        )
        .unwrap();
    }
    let targets = |native: &str| {
        [
            (
                "run".into(),
                Target {
                    server: "run-one".into(),
                    tool: native.into(),
                },
            ),
            (
                "schedule".into(),
                Target {
                    server: "schedule-one".into(),
                    tool: native.into(),
                },
            ),
        ]
        .into()
    };
    let namespace = Namespace {
        asking: None,
        name: "task".into(),
        dir: dir.clone(),
        timeout_ms: 5000,
        actions: [
            (
                "list".into(),
                Action {
                    select: false,
                    targets: targets("list"),
                    broadcast: true,
                    unlisted: false,
                },
            ),
            (
                "stop".into(),
                Action {
                    select: false,
                    targets: targets("stop"),
                    broadcast: false,
                    unlisted: false,
                },
            ),
        ]
        .into(),
    };
    let mut server = Server::new(namespace, super::super::By::Model, Some(CALLER.into())).unwrap();
    // As the bridge's tool route starts it.
    server.held = true;
    (root, dir, server)
}

/// The sandbox the fixture's namespace is called by.
const CALLER: &str = "caller-sandbox";

/// A namespace's call is its caller's: pausing the sandbox that calls
/// stops it before it reaches a provider, and its question is asked
/// as that sandbox, under that sandbox's own lock.
#[tokio::test]
async fn a_namespace_call_is_its_callers() {
    let (_root, dir, server) = fixture();
    assert_eq!(server.tools.sandbox, CALLER);
    let call = json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"schedule","id":"one"}}});
    // The namespace's own name pauses nothing of the caller's.
    link_sandbox_proxy::wire::pause(&dir, "task", "test").unwrap();
    server.called(&call).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("schedule-one")).unwrap(),
        "called\n"
    );
    link_sandbox_proxy::wire::pause(&dir, CALLER, "test").unwrap();
    let refused = format!("{:#}", server.called(&call).await.unwrap_err());
    assert!(refused.contains("paused"), "{refused}");
    assert_eq!(
        std::fs::read_to_string(dir.join("schedule-one")).unwrap(),
        "called\n"
    );
}

/// A namespace, or the one call of it, taken from its caller while a
/// provider's question waits calls nothing on the yes; one still granted
/// does.
#[tokio::test]
async fn a_namespace_taken_while_its_question_waits_calls_nothing() {
    use crate::bridges::reach::tests::{agent, changed_while_asked};
    let without = |call: &str| {
        link_sandbox_client::grants::Authority::Agent(link_sandbox_client::grants::Current {
            tools: vec!["namespace-task".into()],
            without: vec![format!("namespace-task.{call}")],
            ..Default::default()
        })
    };
    for (left, calls) in [
        (agent(&["namespace-task"], &[]), true),
        (agent(&["run-one"], &[]), false),
        (without("list"), true),
        (without("stop"), false),
    ] {
        let (_root, dir, mut server) = fixture();
        let mut tool = load(&dir, "run-one").unwrap();
        tool.ask = Ask::All;
        save(&dir, &tool).unwrap();
        let granted = agent(&["namespace-task"], &[]);
        let (reach, answering) = changed_while_asked(&dir, CALLER, granted, left);
        server.reach = Some((reach, "namespace-task".into()));
        let call = json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"run","id":"one"}}});
        let answer = server.called(&call).await;
        answering.join().unwrap();
        match answer {
            Ok(_) => assert!(calls),
            Err(err) => assert!(
                !calls && format!("{err:#}").contains("taken from"),
                "{err:#}"
            ),
        }
        assert_eq!(dir.join("run-one").exists(), calls);
    }
}

/// A namespace not told its calls come held to their turns holds each
/// itself, and calls nothing where it can't tell whose they are.
#[tokio::test]
async fn a_namespace_holds_what_nothing_held_before_it() {
    let (_root, dir, mut server) = fixture();
    let call = json!({"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"run","id":"one"}}});
    server.held = false;
    let refused = format!("{:#}", server.called(&call).await.unwrap_err());
    assert!(refused.contains("held to their turns"), "{refused}");
    assert!(!dir.join("run-one").exists());
}

/// Started by a bridge, a namespace is told its caller; with none,
/// only the owner's own command line is served.
#[test]
fn a_namespace_without_its_caller_serves_only_the_owner() {
    let (_root, _dir, server) = fixture();
    let namespace = server.namespace;
    let by = super::super::By::Model;
    assert!(Server::new(namespace.clone(), by, None).is_err());
    assert!(Server::new(namespace.clone(), by, Some("../other".into())).is_err());
    let owner = Server::new(namespace, super::super::By::Owner, None).unwrap();
    assert_eq!(owner.tools.sandbox, "task");
}

/// What each provider tells a model reaches it through the
/// namespace's own `initialize`, under the kinds that reach it.
#[tokio::test]
async fn the_namespace_keeps_its_providers_instructions() {
    let (_root, _dir, server) = fixture();
    let answer = server
        .answer(&json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
        .await
        .unwrap();
    assert_eq!(
        answer["result"]["instructions"],
        "With kind \"run\", from run-one, whose tools are this server's actions:\nCall list before stop."
    );
}

#[tokio::test]
async fn lists_combine_but_stop_selects_one_original_server() {
    let (_root, dir, server) = fixture();
    let listed = server.listed().await.unwrap();
    assert_eq!(listed["tools"].as_array().unwrap().len(), 2);
    assert_eq!(listed["tools"][1]["name"], "stop");
    // A list only reads, as every original says; a stop never says so.
    assert_eq!(listed["tools"][0]["annotations"]["readOnlyHint"], true);
    assert!(listed["tools"][1].get("annotations").is_none());
    let mut call = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "stop", "arguments": {"id": "one"}}});
    assert!(server.called(&call).await.is_err());
    assert!(!dir.join("run-one").exists());
    assert!(!dir.join("schedule-one").exists());
    call["params"]["arguments"]["kind"] = json!("schedule");
    let answer = server.called(&call).await.unwrap();
    assert_eq!(answer["content"][0]["text"], "called");
    assert!(!dir.join("run-one").exists());
    assert_eq!(
        std::fs::read_to_string(dir.join("schedule-one")).unwrap(),
        "called\n"
    );
}

#[tokio::test]
async fn a_namespace_cannot_bypass_a_changed_provider_approval_policy() {
    let (_root, dir, server) = fixture();
    server.listed().await.unwrap();
    let mut tool = load(&dir, "run-one").unwrap();
    tool.ask = Ask::All;
    save(&dir, &tool).unwrap();
    let call = json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "stop", "arguments": {"kind": "run", "id": "one"}}});
    assert!(server.called(&call).await.is_err());
    assert!(!dir.join("run-one").exists());
}
#[tokio::test]
async fn a_single_provider_keeps_the_selector_and_rejects_extra_arguments() {
    let (_root, dir, mut server) = fixture();
    for action in server.namespace.actions.values_mut() {
        action.select = true;
        action.targets.retain(|kind, _| kind == "schedule");
    }
    let listed = server.listed().await.unwrap();
    assert_eq!(
        listed["tools"][1]["inputSchema"]["properties"]["kind"]["enum"],
        json!(["schedule"])
    );
    let mut call = json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"schedule","id":"one","server":"run-one"}}});
    assert!(server.called(&call).await.is_err());
    assert!(!dir.join("schedule-one").exists());
    call["params"]["arguments"]
        .as_object_mut()
        .unwrap()
        .remove("server");
    server.called(&call).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("schedule-one")).unwrap(),
        "called\n"
    );
}

/// A provider not there at the first listing is tried again at the
/// next, the list saying it's incomplete meanwhile, and a call meanwhile says which provider is missing and why.
#[tokio::test]
async fn an_unavailable_provider_is_tried_again_and_named() {
    let (_root, dir, mut server) = fixture();
    for action in server.namespace.actions.values_mut() {
        action.targets.get_mut("run").unwrap().server = "late".into();
    }
    let listed = server.listed().await.unwrap();
    assert_eq!(
        listed["tools"][1]["inputSchema"]["properties"]["kind"]["enum"],
        json!(["schedule"])
    );
    assert_eq!(listed["_meta"][INCOMPLETE_META], true);
    let call = json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"run","id":"one"}}});
    let refused = format!("{:#}", server.called(&call).await.unwrap_err());
    assert!(
        refused.contains("the namespace provider late is unavailable"),
        "{refused}"
    );
    let mut late = load(&dir, "run-one").unwrap();
    late.name = "late".into();
    save(&dir, &late).unwrap();
    let listed = server.listed().await.unwrap();
    assert_eq!(
        listed["tools"][1]["inputSchema"]["properties"]["kind"]["enum"],
        json!(["run", "schedule"])
    );
    assert_eq!(listed["_meta"], Value::Null);
    server.called(&call).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("run-one")).unwrap(),
        "called\n"
    );
}

/// An unlisted action is never offered, yet a call to it by name is
/// checked against its provider's schema and approval policy as any
/// other.
#[tokio::test]
async fn an_unlisted_action_is_still_checked_and_gated() {
    let (_root, dir, mut server) = fixture();
    let stop = server.namespace.actions.get_mut("stop").unwrap();
    stop.unlisted = true;
    stop.targets.retain(|kind, _| kind == "schedule");
    let listed = server.listed().await.unwrap();
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["list"]);
    let call = |arguments: Value| json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"stop","arguments":arguments}});
    // An argument its provider doesn't take is refused.
    assert!(
        server
            .called(&call(json!({"id": "one", "server": "run-one"})))
            .await
            .is_err()
    );
    assert!(!dir.join("schedule-one").exists());
    server.called(&call(json!({"id": "one"}))).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("schedule-one")).unwrap(),
        "called\n"
    );
    // Its provider now asks first: refused, with no one to ask.
    let mut tool = load(&dir, "schedule-one").unwrap();
    tool.ask = Ask::All;
    save(&dir, &tool).unwrap();
    assert!(server.called(&call(json!({"id": "one"}))).await.is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join("schedule-one")).unwrap(),
        "called\n"
    );
}

#[tokio::test]
async fn an_unavailable_provider_does_not_hide_another_providers_actions() {
    let (_root, _dir, mut server) = fixture();
    for action in server.namespace.actions.values_mut() {
        action.targets.get_mut("run").unwrap().server = "missing".into();
    }
    let listed = server.listed().await.unwrap();
    assert_eq!(listed["tools"].as_array().unwrap().len(), 2);
    let call = json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"schedule","id":"one"}}});
    server.called(&call).await.unwrap();
}

/// The fixture's namespace, its schedule provider asking before each call,
/// for a caller that may reach what `reach` says once it's asked again.
fn asking(reach: Reach) -> (link_test_kit::TempDir, std::path::PathBuf, Arc<Server>) {
    let (root, dir, mut server) = fixture();
    server.reach = Some((reach, "namespace-task".into()));
    // Longer than the test waits: only its caller or an answer ends it.
    server.tools.asking = Some(link_sandbox_client::routes::Asking {
        agent: "main".into(),
        id: "mainagent".into(),
        wait_secs: 60,
        unbound: true,
        vouches: false,
    });
    let mut tool = load(&dir, "schedule-one").unwrap();
    tool.ask = Ask::All;
    save(&dir, &tool).unwrap();
    (root, dir, Arc::new(server))
}

/// The code of the one question waiting in `dir`, once it's out.
async fn asked(dir: &std::path::Path) -> String {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("the call's question", Duration::from_secs(10), || {
            crate::bridges::asks::waiting(&dir)
                .unwrap()
                .into_iter()
                .next()
        })
        .response_code
    })
    .await
    .unwrap()
}

/// The namespace taken back from its caller while a provider's question
/// waits: a yes given after reaches no provider. With it kept, the same
/// yes reaches the provider once.
#[tokio::test]
async fn a_namespace_taken_back_while_a_call_asks_reaches_no_provider() {
    for (granted, called) in [
        (vec![], ""),
        (vec!["namespace-task".to_string()], "called\n"),
    ] {
        let current = link_sandbox_client::grants::Current {
            tools: granted,
            ..Default::default()
        };
        let now = link_sandbox_client::grants::Authority::Agent(current);
        let (_root, dir, server) = asking(Reach::asking(move || Ok(now.clone())));
        let store = crate::bridges::asks::presences(&dir).unwrap();
        let _present = store.presence(&format!("sandbox:{CALLER}"), None).unwrap();
        let call = json!({"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"schedule","id":"one"}}});
        let calling = tokio::spawn(async move { server.called(&call).await });
        let code = asked(&dir).await;
        let said = crate::bridges::asks::answer(&dir, &code, true).unwrap();
        assert!(crate::bridges::asks::counts(&said));
        let answer = calling.await.unwrap();
        let ran = std::fs::read_to_string(dir.join("schedule-one")).unwrap_or_default();
        assert_eq!(ran, called, "{answer:?}");
        assert_eq!(answer.is_ok(), !called.is_empty(), "{answer:?}");
        if let Err(why) = answer {
            assert!(
                format!("{why:#}").contains("taken from this sandbox"),
                "{why:#}"
            );
        }
        assert!(crate::bridges::asks::waiting(&dir).unwrap().is_empty());
    }
}

/// A call its caller cancels while it asks takes its question with it.
#[tokio::test]
async fn a_call_cancelled_while_it_asks_takes_its_question() {
    let (_root, dir, server) = asking(Reach::asking(|| {
        Ok(link_sandbox_client::grants::Authority::Run)
    }));
    let store = crate::bridges::asks::presences(&dir).unwrap();
    let _present = store.presence(&format!("sandbox:{CALLER}"), None).unwrap();
    let call = json!({"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"stop","arguments":{"kind":"schedule","id":"one"}}});
    let mut message = call.clone();
    let call = Arc::new(Call::of(&mut message, None));
    let calling = tokio::spawn({
        let (server, call) = (server.clone(), call.clone());
        async move { server.dispatch(message, &call).await }
    });
    asked(&dir).await;
    call.unwanted(Caller::Cancelled);
    let ended = tokio::time::timeout(Duration::from_secs(10), calling)
        .await
        .expect("let go once cancelled")
        .unwrap();
    assert!(ended.is_err());
    tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("its question closed", Duration::from_secs(10), || {
            crate::bridges::asks::waiting(&dir)
                .unwrap()
                .is_empty()
                .then_some(())
        });
        assert!(!dir.join("schedule-one").exists());
    })
    .await
    .unwrap();
}

/// Makes each provider of `dir` one of Link's modules, installed where
/// `server` looks for them.
fn links_own(dir: &std::path::Path, server: &mut Server) {
    let program = dir.join("lnk-file-tool");
    std::fs::copy(dir.join("server"), &program).unwrap();
    for name in ["run-one", "schedule-one"] {
        let mut tool = super::super::load(dir, name).unwrap();
        tool.argv = vec![program.display().to_string(), "serve".into()];
        save(dir, &tool).unwrap();
    }
    server.tools.programs = dir.to_path_buf();
}

/// An action is marked as only reading, by Link's word, when every tool it
/// reaches is.
#[tokio::test]
async fn links_word_on_reading_goes_on_through_a_namespace() {
    let (_root, dir, mut server) = fixture();
    let marks = |listed: &Value| -> Vec<String> {
        let tools = listed["tools"].as_array().unwrap().iter();
        tools
            .filter(|tool| tool["_meta"]["link.local/reads"] == true)
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(marks(&server.listed().await.unwrap()), Vec::<String>::new());
    server.providers.open.write().await.clear();
    links_own(&dir, &mut server);
    assert_eq!(marks(&server.listed().await.unwrap()), ["list"]);
}

/// A call of a stopped conversation is refused by the namespace itself,
/// which says what holds, and reaches no provider.
#[tokio::test]
async fn a_held_conversation_reaches_no_provider() {
    use link_interactions::stops::{Change, Stops};
    use link_interactions::{Ingress, InputKind, sources};
    let (root, dir, mut server) = fixture();
    server.tools.asking = Some(link_sandbox_client::routes::Asking {
        agent: "main".into(),
        id: "mainagent".into(),
        wait_secs: 30,
        unbound: false,
        vouches: false,
    });
    let approvals = link_files::layout::Hidden::Approvals.at(&root);
    let stops = Stops::of(&approvals, "mainagent").unwrap();
    let number = stops.make().unwrap().number;
    let by = Ingress {
        actor: sources::owner(),
        route: "telegram:42".into(),
        surface: "telegram".into(),
        input_kind: InputKind::Typed,
    };
    stops.change("telegram:42", Change::Stop, by).unwrap();
    for (name, arguments) in [
        ("list", json!({})),
        ("stop", json!({"kind": "run", "id": "r1"})),
    ] {
        let answer = server
            .answer(
                &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
                "name": name, "arguments": arguments, "_meta": {
                    "link.local/thread": "telegram:42", "link.local/number": number}}}),
            )
            .await
            .unwrap();
        let result = &answer["result"];
        assert_eq!(result["isError"], true, "{answer}");
        assert!(result["_meta"]["link.local/stops"].is_object(), "{answer}");
        assert!(result.to_string().contains("nothing ran"), "{answer}");
    }
    assert!(!dir.join("run-one").exists() && !dir.join("schedule-one").exists());
}

/// A provider reached through a namespace puts its call in words too: one
/// it can't is refused with its reason, unasked and unmade.
#[tokio::test]
async fn a_providers_call_is_put_in_words_through_a_namespace() {
    let (_root, dir, server) = fixture();
    let program = dir.join("server");
    let script = std::fs::read_to_string(&program)
        .unwrap()
        .replace(
            r#""capabilities":{"tools":{}}"#,
            r#""capabilities":{"tools":{},"experimental":{"link.local/describe":{"calls":["stop"]}}}"#,
        )
        .replace(
            "  id=$(",
            r#"  case "$line" in *'"method":"link.local/describe"'*)
    id=$(printf '%s' "$line" | sed -n 's/.*"id":\("link-[^"]*"\).*/\1/p')
    printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-1,"message":"no such run"}}\n' "$id"
    continue ;;
  esac
  id=$("#,
        );
    link_test_kit::write_program(&program, &script).unwrap();
    let mut tool = load(&dir, "run-one").unwrap();
    tool.ask = Ask::All;
    save(&dir, &tool).unwrap();
    let call = json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "stop", "arguments": {"kind": "run", "id": "one"}}});
    server.listed().await.unwrap();
    let refused = format!("{:#}", server.called(&call).await.unwrap_err());
    assert!(refused.contains("no such run"), "{refused}");
    assert!(!dir.join("run-one").exists());
}
