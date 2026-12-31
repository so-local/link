//! JSON nested deeper than a conversation can be read back: from a tool,
//! and from the model. Its turn is answered, and the conversation reads,
//! resets and exports after.

use super::*;

/// An object nested `levels` deep.
fn nested(levels: usize) -> Value {
    (1..levels).fold(json!({}), |inner, _| json!({ "a": inner }))
}

/// Each conversation of `world`'s agent as another harness would read
/// the export: written out and parsed again.
fn exported(world: &World) -> link_agent_state_protocol::State {
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(
        agent.clone(),
        world.root.join("home"),
        common::flat(world.root.join("files")),
    );
    let state = link_harness::acp::exported_state(
        &Files::new(agents),
        &agent,
        &[link_agent_state_protocol::Kind::Sessions],
    )
    .unwrap();
    serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap()
}

/// A world whose agent keeps its conversations `way`, asking `asked`.
async fn kept(way: &str, name: &str, asked: common::Model, url: &str) -> World {
    let mut spec = link_agent_spec::link();
    spec.storage = Some(link_agent_spec::Storage {
        conversations: Some(way.into()),
        ..Default::default()
    });
    world_asking(&format!("{name}-{way}"), asked, Some(spec), memory(url)).await
}

/// After an answer that nested too deep, the conversation goes on: its
/// next message is answered, it's reset, another one starts, and both
/// are in what's exported.
async fn goes_on(world: &World) {
    let answer = ask(&world.endpoint, "telegram:42", "And then?").await;
    assert!(answer.starts_with("Let me look."), "{answer}");
    ask(&world.endpoint, "telegram:42", "/chat:reset").await;
    ask(&world.endpoint, "telegram:43", "Hello.").await;
    let sessions = exported(world).sessions.unwrap();
    let mut names: Vec<_> = sessions
        .iter()
        .map(|s| s.session_id.0.to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["telegram:42", "telegram:43"]);
}

/// A tool's reply nested as deep as the harness can just read, in what
/// it answers with and in an error's data.
#[tokio::test]
async fn a_tools_deep_reply_never_ends_its_conversation() {
    for way in ["log", "compact"] {
        for (kind, reply) in [
            (
                "result",
                json!({"content": [{"type": "text", "text": "Found."}],
                    "structuredContent": nested(120)}),
            ),
            (
                "error",
                json!({"code": -32000, "message": "no", "data": nested(123)}),
            ),
        ] {
            let (url, seen) = fake_tool(false).await;
            seen.lock().unwrap().reply = Some((kind, reply));
            let world = kept(way, kind, fake_model_calling(false, 1), &url).await;
            let answer = ask(&world.endpoint, "telegram:42", "Look.").await;
            assert!(answer.contains("Found it."), "{answer}");
            goes_on(&world).await;
        }
    }
}

/// A call whose arguments nest too deep is refused, as one whose
/// arguments aren't an object is, and never reaches its tool.
#[tokio::test]
async fn a_call_nested_too_deep_is_refused_and_the_conversation_goes_on() {
    for way in ["log", "compact"] {
        let (url, seen) = fake_tool(false).await;
        let mut script = common::scripted(
            r#"
otherwise = "No tools here."

[[rules]]
when = ""
tool = "^memory__search$"
before = "Let me look."
say = "Found it. {result}"
"#,
        );
        script.rules[0].arguments = Some(nested(122));
        let world = kept(way, "arguments", common::model(script), &url).await;
        let answer = ask(&world.endpoint, "telegram:42", "Look.").await;
        assert!(answer.contains("nested at most"), "{answer}");
        assert_eq!(seen.lock().unwrap().calls.len(), 0);
        goes_on(&world).await;
    }
}

/// A conversation limited to some of the agent's tools is exported with
/// them, and one that has them all with none named.
#[tokio::test]
async fn an_export_carries_the_tools_a_conversation_is_limited_to() {
    let (url, _seen) = fake_tool(false).await;
    let world = world("limited-export", false, memory(&url)).await;
    ask(&world.endpoint, "telegram:42", "Hello.").await;
    let (task, limited) = ("task:aaaaaaaaaaaa", ["memory__search".to_string()]);
    ask_with(&world.endpoint, task, task, "Hi.", Some(&limited)).await;
    let state = exported(&world);
    assert!(state.omissions.is_empty(), "{:?}", state.omissions);
    let sessions = state.sessions.unwrap();
    let tools = |name: &str| {
        let session = sessions.iter().find(|s| &*s.session_id.0 == name);
        session.unwrap().tools.clone()
    };
    assert_eq!(tools("telegram:42"), None);
    assert_eq!(tools(task), Some(limited.to_vec()));
}
