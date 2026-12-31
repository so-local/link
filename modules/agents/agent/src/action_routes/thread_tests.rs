//! What an action's call is told of its caller, and how it says a failure.

use super::*;

/// A work route's call acts as the agent its grant names only when the
/// proxy proved that agent: proved as another, or on another route's
/// grant, it's refused.
#[test]
fn a_work_call_is_its_proved_agents_alone() {
    let grant = Grant {
        agent: "main".into(),
        action: WORK_ROUTE.into(),
        vouches: false,
    };
    let key = |name: &str| -> anyhow::Result<String> {
        Ok(match name {
            "main" => "aaaaaaaaaaa1",
            _ => "bbbbbbbbbbb2",
        }
        .into())
    };
    let agent = worker_of(&grant, "aaaaaaaaaaa1", key).unwrap();
    assert_eq!(agent, "aaaaaaaaaaa1");
    let other = worker_of(&grant, "bbbbbbbbbbb2", key).unwrap_err();
    assert!(other.to_string().contains("another agent"), "{other:#}");
    let action = Grant {
        agent: "main".into(),
        action: "agent show".into(),
        vouches: false,
    };
    assert!(worker_of(&action, "aaaaaaaaaaa1", key).is_err());
}

#[test]
fn the_action_bridge_starts_as_lnk_agent_reads_it() {
    use clap::Parser;
    let at = Path::new("/run/test");
    let bridge = actions(Bridge::at(
        at,
        at,
        Path::new("lnk-agent"),
        "agent",
        None,
        at,
    ));
    let parsed = link_agent::cli::Cli::try_parse_from(&bridge.start)
        .unwrap_or_else(|err| panic!("{:?}: {err}", bridge.start));
    let link_agent::cli::Command::AgentActionBridge(given) = parsed.command else {
        panic!("{:?} isn't the action bridge", bridge.start);
    };
    assert_eq!(Path::new(&given.socket), bridge.socket);
    assert!(bridge.socket.ends_with("agent-actions.sock"));
}

#[test]
fn a_terminal_actions_thread_is_its_conversation() {
    for path in ["browser open", "task list", "cron delete"] {
        let namespace = path.split_once(' ').unwrap().0;
        let mut input = json!({"url": "https://example.com", "thread": "chat:mainmainmain"});
        let mut meta = json!({});
        thread_given(namespace, path, &mut input, &mut meta).unwrap();
        assert_eq!(meta["link.local/thread"], "chat:mainmainmain", "{path}");
        assert!(input.get("thread").is_none(), "{path}");
    }
    let mut input = json!({"query": "x", "thread": "chat:mainmainmain"});
    let mut meta = json!({});
    thread_given("web", "web search", &mut input, &mut meta).unwrap();
    assert!(meta.get("link.local/thread").is_none() && input.get("thread").is_some());
    let mut bad = json!({"thread": 7});
    assert!(thread_given("browser", "browser read", &mut bad, &mut json!({})).is_err());
}

/// A chat's command says the number of the message it is, the owner's own,
/// for each action it reaches; no other action takes one.
#[test]
fn a_chats_command_says_its_number() {
    for path in ["task list", "task stop", "cron create", "agent send"] {
        let namespace = path.split_once(' ').unwrap().0;
        let (mut input, mut meta) = (json!({"number": 7, "id": "r1"}), json!({}));
        number_given(namespace, path, &mut input, &mut meta).unwrap();
        let said = json!({"link.local/number": 7, "link.local/owners": true});
        assert_eq!((input, meta), (json!({"id": "r1"}), said), "{path}");
        let mut bad = json!({"number": "7"});
        assert!(number_given(namespace, path, &mut bad, &mut json!({})).is_err());
    }
    let (mut input, mut meta) = (json!({"number": 7}), json!({}));
    number_given("web", "web search", &mut input, &mut meta).unwrap();
    assert_eq!((input, meta), (json!({"number": 7}), json!({})));
}

/// The owner's own delegation says its number, whose it is and a name no
/// other call has, whatever stood there. It needs its conversation.
#[test]
fn the_owners_own_delegation_says_what_a_harness_would() {
    let root = link_test_kit::TempDir::new("owner-delegation");
    let agent = "aaaaaaaaaaa1";
    let number = link_interactions::stops::Stops::of(&root, agent)
        .unwrap()
        .make()
        .unwrap()
        .number;
    let said = |tools| {
        let mut meta = json!({"link.local/thread": "chat:mainmainmain"});
        owner_delegation(&root, agent, tools, &mut meta).unwrap();
        meta
    };
    let first = said(None);
    assert_eq!(first["link.local/number"], json!(number));
    assert_eq!(first["link.local/standing"], "owner");
    assert!(first.get("link.local/tools").is_none());
    let second = said(Some(vec!["memory__search".into()]));
    assert_eq!(second["link.local/tools"], json!(["memory__search"]));
    assert_ne!(first["link.local/call"], second["link.local/call"]);
    assert!(owner_delegation(&root, agent, None, &mut json!({})).is_err());
}

#[test]
fn a_failed_namespace_says_its_own_headline() {
    let said = "\u{2717} a namespace serves a sandbox only as its bridge starts it.\n  Next\n";
    assert_eq!(
        failed(said),
        "namespace failed: a namespace serves a sandbox only as its bridge starts it"
    );
    assert_eq!(failed("\n \n"), "namespace failed");
}

#[test]
fn a_refusal_keeps_the_reason_the_namespace_gave() {
    let cap = "Not sent: 9 messages in a chain, past the cap of 8";
    let provider = answer(&json!({"id": 1, "result": {
        "content": [{"type": "text", "text": cap}], "isError": true}}))
    .unwrap_err();
    let refused = provider.downcast_ref::<Refused>().expect("a refusal");
    assert_eq!((refused.by, refused.reason.as_str()), ("provider", cap));
    assert_eq!(
        provider.to_string(),
        format!("provider refused action: {cap}")
    );
    let namespace = answer(&json!({"id": 1, "error": {"code": -32602,
        "message": "you may read only"}}))
    .unwrap_err();
    assert_eq!(
        namespace.to_string(),
        "namespace refused action: you may read only"
    );
    let bare = answer(&json!({"id": 1, "error": {"code": -32602}})).unwrap_err();
    assert_eq!(bare.to_string(), "namespace refused action");
    let ok = json!({"structuredContent": {"sent": []}});
    assert_eq!(answer(&json!({"id": 1, "result": ok})).unwrap(), ok);
}

/// An action's owner has as long to allow it as they're told, and it has its
/// whole time after.
#[test]
fn an_action_has_its_time_beside_its_owners() {
    let agent = Settings::new("action-time-fixture");
    let spec = agent.spec().unwrap().spec;
    let told = spec.connections.unwrap().ask_wait.unwrap().get();
    let working = Duration::from_secs(600);
    assert_eq!(action_time(&agent, 600_000).unwrap(), told + working);
}
