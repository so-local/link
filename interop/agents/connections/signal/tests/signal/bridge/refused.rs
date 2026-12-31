//! Who hears why the agent was refused its model.

use super::*;

/// A model refused, its allowance used: the owner's own chat hears why, and
/// a group, the owner's mention too, only that the agent can't answer now.
#[tokio::test]
async fn a_group_hears_nothing_of_the_owners_account() {
    let tomorrow = std::time::SystemTime::now() + Duration::from_secs(20 * 60 * 60);
    let tomorrow = tomorrow.duration_since(std::time::UNIX_EPOCH).unwrap();
    let failed: link_connection_contract::acp::Failed = serde_json::from_value(json!({
        "why": "402: pay at https://pay.example",
        "refusal": {"kind": "no_credit", "limited":
            {"kind": "week", "again_at": tomorrow.as_secs(), "more": true}},
    }))
    .unwrap();
    let harness = link_connection_contract::acp::fake::serve_script(
        move |_| {
            let failed = failed.clone();
            link_connection_contract::acp::fake::Turn::Refused(Vec::new(), "402".into(), failed)
        },
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let fake: Shared<Fake> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(accept(fake.clone(), listener));
    let dir = TempDir::new("signal-refused");
    let program = dir.join("signal-cli");
    link_test_kit::write_program(&program, passed_to(port)).unwrap();
    let settings = json!({"account": AGENT, "allowed_users": [OWNER]});
    let bridge = json!({"agent": "main", "endpoint": harness.endpoint,
        "settings": settings, "state": dir.join("state")});
    let mut mention = text(OWNER, 1, "\u{fffc} hello");
    let data = &mut mention["params"]["envelope"]["dataMessage"];
    data["groupInfo"] = json!({"groupId": GROUP, "type": "DELIVER"});
    data["mentions"] = json!([{"number": AGENT, "start": 0, "length": 1}]);
    (fake.lock().unwrap().notifications).extend([mention, text(OWNER, 2, "Hello")]);
    let _running = bridge_alone(&dir, &program, bridge);
    let to = |group: bool| {
        let fake = fake.lock().unwrap();
        let sent = fake
            .requests
            .iter()
            .find(|(method, params)| method == "send" && (params["groupId"] == GROUP) == group);
        sent.map(|(_, params)| params["message"].as_str().unwrap().to_string())
    };
    link_test_kit::eventually_async("both answers", Duration::from_secs(20), || {
        to(true).is_some() && to(false).is_some()
    })
    .await;
    let (group, owner) = (to(true).unwrap(), to(false).unwrap());
    assert!(owner.contains("limit for the week"), "{owner}");
    assert!(group.contains("can't answer now"), "{group}");
    assert!(!group.contains("week"), "{group}");
}
