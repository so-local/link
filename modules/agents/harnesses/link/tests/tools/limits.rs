//! What a server offers past what a request takes: as much as providers
//! take is offered, and the model is told what isn't.

use super::*;
use crate::common;
use link_model_contract::{Facts, Known};

/// An MCP server listing `count` tools, the first with a schema of
/// `large` bytes.
async fn many(count: usize, large: usize, each: usize) -> String {
    let tools: Vec<Value> = (0..count)
        .map(|n| {
            let about = if n == 0 {
                "x".repeat(large)
            } else {
                "x".repeat(each)
            };
            json!({"name": format!("t{n:03}"), "description": "A tool.",
                   "inputSchema": {"type": "object", "description": about}})
        })
        .collect();
    let app = Router::new().route(
        "/mcp",
        post(move |Json(message): Json<Value>| {
            let tools = tools.clone();
            async move {
                let id = message["id"].clone();
                let result = match message["method"].as_str().unwrap_or_default() {
                    "initialize" => {
                        let answer = json!({"jsonrpc": "2.0", "id": id,
                            "result": {"protocolVersion": "2025-06-18",
                            "capabilities": {"tools": {}},
                            "serverInfo": {"name": "kv", "version": "1"}}});
                        return ([("mcp-session-id", "s1")], Json(answer)).into_response();
                    }
                    "tools/list" => json!({"tools": tools}),
                    _ => return axum::http::StatusCode::ACCEPTED.into_response(),
                };
                Json(json!({"jsonrpc": "2.0", "id": id, "result": result})).into_response()
            }
        }),
    );
    let port = common::serve(app).await;
    format!("http://127.0.0.1:{port}/mcp")
}

/// A tool with a schema past 16 KiB is offered, and a server's tools past
/// the most a request takes are named to the model, not dropped unsaid.
#[tokio::test]
async fn the_model_is_told_which_tools_are_left_out() {
    let root = TempDir::new("limits-many");
    let url = many(130, 32 << 10, 1).await;
    let asked = common::model(serde_json::from_value(json!({"otherwise": "Done."})).unwrap());
    let model_url = asked.url();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(root.join("files")).unwrap();
    keep_config(
        &home,
        &root.join("files"),
        Config {
            model: Model {
                provider: "local".into(),
                name: Some("fake".into()),
                base_url: Some(model_url),
                ..Model::default()
            },
            endpoint_key: Some("test-key".to_string().into()),
            ..Config::default()
        },
    );
    let endpoint = serve(&root, vec![("LNK_TOOL_KV".into(), url)]).await;
    assert_eq!(ask(&endpoint, "telegram:42", "Go.").await, "Done.");
    let request = asked.asked()[0].clone();
    let offered: Vec<&str> = request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .collect();
    assert_eq!(offered.len(), 128);
    assert!(offered.contains(&"kv__t000"), "the large one");
    let system = request["messages"][0]["content"].to_string();
    assert!(
        system.contains("kv__t128") && system.contains("kv__t129"),
        "{system}"
    );
}

/// A small model's window isn't filled by tools: what's past its share is
/// left out and named, and the turn runs.
#[tokio::test]
async fn a_small_window_is_left_room_for_the_conversation() {
    let root = TempDir::new("limits-window");
    let url = many(40, 5 << 10, 5 << 10).await;
    let asked = common::model(serde_json::from_value(json!({"otherwise": "Done."})).unwrap());
    let model_url = asked.url();
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(root.join("files")).unwrap();
    keep_config(
        &home,
        &root.join("files"),
        Config {
            model: Model {
                provider: "local".into(),
                name: Some("fake".into()),
                base_url: Some(model_url),
                ..Model::default()
            },
            endpoint_key: Some("test-key".to_string().into()),
            model_facts: Some(Known {
                name: "fake".into(),
                facts: Facts {
                    window: Some(64_000),
                    answer: Some(256),
                    ..Facts::default()
                },
                yours: vec!["window".into()],
            }),
            ..Config::default()
        },
    );
    let endpoint = serve(&root, vec![("LNK_TOOL_KV".into(), url)]).await;
    assert_eq!(ask(&endpoint, "telegram:42", "Go.").await, "Done.");
    let request = asked.asked()[0].clone();
    let tools: usize = request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|tool| tool.to_string().contains("kv__"))
        .map(|tool| tool.to_string().len())
        .sum();
    assert!(tools <= 140 << 10, "{tools} bytes of tools");
    let system = request["messages"][0]["content"].to_string();
    assert!(system.contains("kv__t039"), "{system}");
}
