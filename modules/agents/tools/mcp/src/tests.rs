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
    let printed = |text: &str| Printed {
        text: text.into(),
        total: text.len() as u64,
    };
    let text = |answer: &Value| answer["content"][0]["text"].as_str().unwrap().to_string();
    let none = || printed("");
    let ok = content(printed("listed\n"), none(), Some(0), false).unwrap();
    assert_eq!(ok["isError"], false);
    // Whoever's words it printed are marked as no one's instructions.
    let said = text(&ok);
    let fenced = link_untrusted::fenced(&said).unwrap();
    assert_eq!((fenced.kind, fenced.text), ("output", "listed"), "{said}");
    let failed = content(printed("half"), printed("no agent x\n"), Some(2), false).unwrap();
    assert_eq!(failed["isError"], true);
    let said = text(&failed);
    assert_eq!(said.matches("<untrusted ").count(), 2, "{said}");
    assert!(said.ends_with(">\n(exit status 2)"), "{said}");
    // The manual and a command's help are Link's own words.
    let own = content(printed("the manual\n"), none(), Some(0), true).unwrap();
    assert_eq!(text(&own), "the manual");
    assert_eq!(
        content(none(), none(), None, false).unwrap()["isError"],
        true
    );
}

#[test]
fn only_the_manual_and_a_commands_help_are_links_own_words() {
    let declared = ["agent", "agent create", "box ssh", "storage rclone"];
    let own = |command: &str| {
        let words = words(command).unwrap();
        is_manual(&words)
            || helped(&words)
                .is_some_and(|command| command.is_empty() || declared.contains(&command.as_str()))
    };
    for command in [
        "man",
        "man agent",
        "agent create --help",
        "agent --help",
        "box ssh --help",
        "--help",
    ] {
        assert!(own(command), "{command}");
    }
    for command in [
        "agent list",
        "agent log show man",
        "run -- cat --help",
        "agent --help list",
        // Passed along: another program's help, or whatever it prints.
        "box ssh spare ls --help",
        "box --json ssh spare ls --help",
        "storage rclone lsd aws: --help",
        "unknown ssh --help",
    ] {
        assert!(!own(command), "{command}");
    }
}

#[test]
fn a_cut_message_is_known_by_its_id_where_it_came_first() {
    assert_eq!(
        transport::id_of(br#"{"id":7,"params":{"command":"x"#),
        json!(7)
    );
    assert_eq!(
        transport::id_of(br#"{"params":{"id":9,"command":"x"#),
        Value::Null
    );
}

#[test]
fn settings_have_positive_bounds_a_protocol_and_a_short_tool() {
    assert!(SETTINGS.message_max > 0 && SETTINGS.answer_max > 0 && SETTINGS.calls > 0);
    assert!(SETTINGS.time_ms > 0 && !SETTINGS.protocol_version.is_empty());
}

/// A `lnk` that never names its commands is waited on only so long, and
/// ended.
#[tokio::test]
async fn commands_never_named_are_waited_on_only_so_long() {
    // `sleep` refuses the flag it's asked with, so a shell waits.
    let mut lnk = link_secretive::process::command("/bin/sh");
    lnk.args(["-c", "exec sleep 600", "lnk"]);
    let said = declared(lnk, Duration::from_millis(100)).await.unwrap_err();
    assert!(format!("{said:#}").contains("in time"), "{said:#}");
}

/// What it says to a model keeps to `tool-texts.toml`.
#[test]
fn it_says_only_how_its_call_is_used() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    link_test_kit::tool_texts::check("mcp", |line| runtime.block_on(answer(line)));
}
