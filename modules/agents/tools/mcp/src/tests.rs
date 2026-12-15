use super::*;

#[tokio::test]
async fn protocol_errors_are_distinct_from_command_errors_and_notifications_have_no_reply() {
    assert_eq!(answer("{").await.unwrap()["error"]["code"], -32700);
    assert_eq!(answer("[]").await.unwrap()["error"]["code"], -32600);
    assert!(
        answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .await
            .is_none()
    );
    for request in [
        json!({"jsonrpc":"2.0","id":[],"method":"tools/call","params":{"name":"lnk"}}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":[]}),
    ] {
        assert_eq!(
            answer(&request.to_string()).await.unwrap()["error"]["code"],
            -32600
        );
    }
    for params in [
        json!({"name":"agent__list","arguments":{"command":"agent list"}}),
        json!({"name":"lnk","arguments":{}}),
        json!({"name":"lnk","arguments":{"command":"agent list","stdin":3}}),
        json!({"name":"lnk","arguments":{"command":"agent 'list"}}),
        json!({"name":"lnk","arguments":{"command":"lnk"}}),
    ] {
        let message = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":params});
        assert_eq!(
            answer(&message.to_string()).await.unwrap()["error"]["code"],
            -32602,
            "{params}"
        );
    }
}

#[tokio::test]
async fn the_server_offers_one_function_named_lnk() {
    let listed = answer(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .await
        .unwrap();
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "lnk");
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["command"]));
}

#[test]
fn a_command_line_splits_as_a_shell_splits_words_with_no_shell() {
    assert_eq!(
        words(r#"lnk agent create "my helper" --from vibe-coder"#).unwrap(),
        ["agent", "create", "my helper", "--from", "vibe-coder"]
    );
    assert_eq!(
        words("agent list; rm -rf ~").unwrap(),
        ["agent", "list;", "rm", "-rf", "~"]
    );
    assert!(words("  ").is_err());
}

#[test]
fn an_answer_holds_what_the_command_printed_and_marks_a_failure() {
    let ok = content("listed\n", "", Some(0));
    assert_eq!(ok["isError"], false);
    assert_eq!(ok["content"][0]["text"], "listed\n");
    let failed = content("", "no agent named x\n", Some(2));
    assert_eq!(failed["isError"], true);
    assert_eq!(
        failed["content"][0]["text"],
        "no agent named x\n(exit status 2)"
    );
    assert_eq!(content("", "", None)["isError"], true);
}

#[test]
fn settings_have_positive_bounds_a_protocol_and_a_short_tool() {
    assert!(SETTINGS.message_max > 0 && SETTINGS.answer_max > 0 && SETTINGS.calls > 0);
    assert!(SETTINGS.time_ms > 0 && !SETTINGS.protocol_version.is_empty());
    assert!(!SETTINGS.instructions.is_empty());
}
