//! What each session is given as it's made, taken up or loaded.

use super::*;

/// Link's tools go with each session the harness makes or takes up, and
/// what `configure` kept is what `serve` gives.
#[tokio::test]
async fn each_session_is_given_link_s_tools_as_its_mcp_servers() {
    let dir = temp("hub-tools");
    let kept = dir.join("tools.json");
    link_tools().keep(&dir, &kept).unwrap();
    let tools = Tools::kept(&kept).unwrap();
    assert_eq!(tools, link_tools());
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, tools.clone(), true).0).await;
    say(&at, "telegram:42", "Hello", Said::default())
        .await
        .1
        .unwrap();
    // At addresses of its own, and at others after a restart.
    let word = |given: &str| given.split('/').nth(4).unwrap().to_string();
    let with = |at: &str, word: &str| {
        format!(
            " with kit at http://{at}/tools/{word}/kit, memory at http://{at}/tools/{word}/memory"
        )
    };
    let new = asked.lock().unwrap()[0].clone();
    let first = word(&new);
    assert_eq!(new, format!("new{}", with(&at, &first)));

    asked.lock().unwrap().clear();
    let at = served(hub_with(&dir, &asked, 10, tools, true).0).await;
    say(&at, "telegram:42", "Back", Said::default())
        .await
        .1
        .unwrap();
    let resumed = asked.lock().unwrap()[0].clone();
    let second = word(&resumed);
    assert_ne!(first, second);
    assert_eq!(resumed, format!("resume s1{}", with(&at, &second)));
    assert_eq!(
        Tools::kept(&dir.join("none.json")).unwrap(),
        Tools::default()
    );
}

/// What a harness is told of each session goes with every request that
/// makes, takes up or loads one, so none is without it.
#[tokio::test]
async fn each_session_is_told_what_holds_for_it() {
    let dir = temp("hub-session-meta");
    let meta = || Meta::from_iter([("fake".to_string(), serde_json::json!({"guard": true}))]);
    let with = " carrying fake: {\"guard\":true}";
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, 1).0.with_session_meta(meta())).await;
    say(&at, "telegram:42", "Hello", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(asked.lock().unwrap()[0], format!("new{with}"));

    asked.lock().unwrap().clear();
    let at = served(hub(&dir, &asked, 2).0.with_session_meta(meta())).await;
    say(&at, "telegram:42", "Back", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(asked.lock().unwrap()[0], format!("resume s1{with}"));

    // One the harness lists, loaded for what it holds, is open from then on.
    asked.lock().unwrap().clear();
    let (hub, _) = hub(&dir, &asked, 1);
    let hub = hub.with_session_meta(meta());
    let up = hub.up().await.unwrap();
    up.cx
        .send_request(agent_client_protocol::schema::v1::NewSessionRequest::new(
            "/agent",
        ))
        .block_task()
        .await
        .unwrap();
    asked.lock().unwrap().clear();
    let at = served(hub).await;
    asking(&at, async |cx| {
        cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
            .block_task()
            .await?;
        let asked = asp::methods::Export {
            kinds: vec![asp::Kind::Sessions],
            cursor: None,
        };
        cx.send_request(asked).block_task().await
    })
    .await
    .unwrap();
    assert_eq!(*asked.lock().unwrap(), [format!("load s1{with}")]);
}

/// A harness that takes no MCP server over HTTP is given none.
#[tokio::test]
async fn a_harness_without_http_mcp_is_given_no_servers() {
    let dir = temp("hub-no-tools");
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, link_tools(), false).0).await;
    say(&at, "telegram:42", "Hello", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(*asked.lock().unwrap(), ["new", "s1: Hello"]);
}
