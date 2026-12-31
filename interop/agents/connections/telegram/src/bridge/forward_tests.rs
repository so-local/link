use super::*;

/// A message the owner forwards is quoted as forwarded: another's
/// words, so a command or code in it never skips the queue.
#[test]
fn a_telegram_forward_is_quoted_as_forwarded() {
    let me = Me {
        id: 123456,
        username: "link_main_bot".into(),
        reads_groups: false,
    };
    let forwarded = serde_json::json!({"from": {"id": 42, "is_bot": false},
        "chat": {"id": 42, "type": "private"}, "text": "/stop\nnow",
        "forward_origin": {"type": "user"}});
    let carried = owners(&forwarded, &[42], &me).unwrap();
    assert_eq!(carried.text.as_deref(), Some("Forwarded:\n> /stop\n> now"));
    assert!(!connection::questions::urgent(
        carried.text.as_deref(),
        false
    ));
    // Nor does it answer the question it's a reply to.
    let mut replying = forwarded.clone();
    replying["reply_to_message"] = serde_json::json!({"message_id": 7});
    assert_eq!(owners(&replying, &[42], &me).unwrap().question_reply, None);
    let own = serde_json::json!({"from": {"id": 42, "is_bot": false},
        "chat": {"id": 42, "type": "private"}, "text": "hi"});
    assert_eq!(
        owners(&own, &[42], &me).unwrap().text.as_deref(),
        Some("hi")
    );
}

/// In a group too, once the mention is out, whichever of the owner's
/// messages there it carries: never a command, nor a team's address.
#[test]
fn a_forward_into_a_group_is_quoted_as_in_a_direct_chat() {
    let me = Me {
        id: 123456,
        username: "link_main_bot".into(),
        reads_groups: true,
    };
    let forwarded = |text: &str, groups: Groups| {
        let mention = serde_json::json!([{"type": "mention", "offset": 0, "length": 14}]);
        let message = serde_json::json!({"message_id": 5,
            "from": {"id": 42, "is_bot": false},
            "chat": {"id": -1001, "type": "supergroup"}, "text": text,
            "entities": if text.starts_with("@link_main_bot") { mention } else { Value::Null },
            "forward_origin": {"type": "user"}});
        let carried = carried(&message, &[42], &[], &me, groups).unwrap();
        assert!(!connection::questions::urgent(
            carried.text.as_deref(),
            carried.question_reply.is_some()
        ));
        carried.text.unwrap()
    };
    for (text, groups, quoted) in [
        (
            "@link_main_bot /stop",
            Groups::Mention,
            "Forwarded:\n> /stop",
        ),
        (
            "@link_main_bot @research do X",
            Groups::Mention,
            "Forwarded:\n> @research do X",
        ),
        ("/stop", Groups::All, "Forwarded:\n> /stop"),
    ] {
        assert_eq!(forwarded(text, groups), quoted);
    }
}

/// A forwarded file with no words says it's forwarded, in a direct chat
/// and in a group, where the agent reads it; one it can't read is answered
/// by Link. The owner's own file says nothing.
#[tokio::test]
async fn a_forwarded_file_says_so() {
    let me = Me {
        id: 123456,
        username: "link_main_bot".into(),
        reads_groups: true,
    };
    let state = link_test_kit::TempDir::new("telegram-forwarded-file");
    let holding = async |message: &Value, parts: bool| {
        let bridge = Bridge {
            parts,
            state: state.to_path_buf(),
            ..Default::default()
        };
        let carried = carried(message, &[42], &[], &me, Groups::All).unwrap();
        connection::holding(
            &bridge,
            &carried,
            &carried.files,
            |_, mut into| async move {
                into.write(b"\xff\xd8\xff\xe0")?;
                Ok(into)
            },
        )
        .await
    };
    for (chat, kind) in [(42, "private"), (-1001, "group")] {
        let mut message = serde_json::json!({"message_id": 5,
            "from": {"id": 42, "is_bot": false}, "chat": {"id": chat, "type": kind},
            "photo": [{"file_id": "a"}]});
        for (origin, said) in [
            (Value::Null, ""),
            (serde_json::json!({"type": "user"}), "Forwarded:"),
        ] {
            message["forward_origin"] = origin;
            let read = holding(&message, true).await;
            let connection::Holding::Ask { text, parts, .. } = read else {
                panic!("not asked");
            };
            assert_eq!((text.as_str(), parts.len()), (said, 1));
            let unread = holding(&message, false).await;
            assert!(
                matches!(&unread, connection::Holding::Answer(text) if text.contains("text only")),
                "{unread:?}"
            );
        }
    }
}

/// A share code in a forward shares nothing.
#[test]
fn a_forwarded_share_code_shares_nothing() {
    let me = Me {
        id: 123456,
        username: "link_main_bot".into(),
        reads_groups: false,
    };
    let code = link_secretive::Secret::from("K7Q2M9XA".to_string());
    let mut message = serde_json::json!({"message_id": 5,
        "from": {"id": 42, "is_bot": false}, "chat": {"id": -1001, "type": "group"},
        "text": "@link_main_bot K7Q2M9XA",
        "entities": [{"type": "mention", "offset": 0, "length": 14}]});
    assert!(shared_code(&message, &[42], &me, &code).is_some());
    message["forward_date"] = serde_json::json!(1_700_000_000);
    assert!(shared_code(&message, &[42], &me, &code).is_none());
}

/// What an inline bot wrote is quoted too, though the owner sent it.
#[test]
fn an_inline_bots_words_are_quoted() {
    let me = Me {
        id: 123456,
        username: "link_main_bot".into(),
        reads_groups: true,
    };
    for (chat, kind) in [(42, "private"), (-1001, "supergroup")] {
        let message = serde_json::json!({"message_id": 5,
            "from": {"id": 42, "is_bot": false}, "chat": {"id": chat, "type": kind},
            "via_bot": {"id": 7, "is_bot": true, "username": "gifbot"},
            "reply_to_message": {"message_id": 3}, "text": "/stop"});
        let carried = carried(&message, &[42], &[], &me, Groups::All).unwrap();
        assert_eq!(carried.text.as_deref(), Some("Forwarded:\n> /stop"));
        assert_eq!(carried.question_reply, None);
    }
}

/// The owner's reply with a file is still a reply, to what it replies to.
#[test]
fn a_reply_with_a_file_is_a_reply() {
    let me = Me {
        id: 123456,
        username: "link_main_bot".into(),
        reads_groups: true,
    };
    let message = serde_json::json!({"message_id": 5,
        "from": {"id": 42, "is_bot": false}, "chat": {"id": 42, "type": "private"},
        "reply_to_message": {"message_id": 3}, "caption": "yes",
        "photo": [{"file_id": "a"}]});
    let message = owners(&message, &[42], &me).unwrap();
    let reply = connection::Carried::replies(&message).unwrap();
    assert_eq!((&*reply.route, reply.to), ("telegram:42", "3"));
    assert_eq!(
        (message.text.as_deref(), message.files.len()),
        (Some("yes"), 1)
    );
}
