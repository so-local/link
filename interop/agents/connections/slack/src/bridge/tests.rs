use super::*;
use serde_json::json;

/// The owner's direct chat, as `owner` says it for Link to ask on.
#[test]
fn the_owners_chat_is_said() {
    let bridge = Bridge {
        settings: serde_json::json!({"bot_token": "xoxb", "app_token": "xapp", "allowed_users": ["U1"], "dm_channel": "D1"}).into(),
        ..Bridge::default()
    };
    assert_eq!(owner(&bridge).unwrap(), ["D1"]);
}

/// A message nobody asked for goes to the owner's direct conversation
/// with the bot alone: another member's, a channel, or any with an app
/// connected before it was kept, is refused before Slack is asked.
#[tokio::test]
async fn send_refuses_a_chat_not_the_owners() {
    let bridge = |dm: Option<&str>| Bridge {
        settings: json!({"bot_token": "xoxb-x", "allowed_users": ["U0DANA"], "dm_channel": dm})
            .into(),
        ..Bridge::default()
    };
    for (dm, chat) in [
        (Some("D0DANA"), "D0OTHER"),
        (Some("D0DANA"), "C0GENERAL"),
        (Some("D0DANA"), "U0EVE"),
        (None, "D0DANA"),
    ] {
        let err = send(bridge(dm), chat.into(), "hi".into()).await;
        let err = format!("{:#}", err.unwrap_err());
        assert!(err.contains("not sending there"), "{chat}: {err}");
    }
    // Asked with nothing to send, it says as much, and asks Slack nothing.
    let asked = async |chat: &str| {
        let bridge = bridge(Some("D0DANA"));
        send(bridge, chat.into(), String::new()).await
    };
    assert!(asked("D0DANA").await.unwrap().messages.is_empty());
    asked("D0OTHER").await.unwrap_err();
}

const BOT: &str = "U0BOT";

#[test]
fn shared_mentions_keep_the_sender_and_refuse_outsiders() {
    let owners = ["U0DANA".into()];
    let shared = ["C0TEAM".into()];
    let event = json!({"type": "app_mention", "user": "U0ALICE", "channel": "C0TEAM",
        "user_team": "T0ACME", "ts": "1.2", "text": "<@U0BOT> hello"});
    let read = |event: &Value, shared: &[String]| carried(event, &owners, shared, BOT, "T0ACME");
    let member = read(&event, &shared).unwrap();
    assert_eq!(member.from.unwrap().as_str(), "member:slack:T0ACME/U0ALICE");
    assert_eq!(member.text.as_deref(), Some("hello"));
    assert!(read(&event, &[]).is_none());
    for (field, value) in [
        ("user_team", json!("T0OTHER")),
        ("user_team", Value::Null),
        ("bot_id", json!("B01")),
        ("subtype", json!("message_changed")),
        ("channel", json!("C0OTHER")),
        ("user", json!("../bad")),
        ("type", json!("message")),
    ] {
        let mut refused = event.clone();
        refused[field] = value;
        assert!(read(&refused, &shared).is_none(), "{field}: {refused}");
    }
    let mut direct = event;
    direct["type"] = json!("message");
    direct["channel_type"] = json!("im");
    assert!(read(&direct, &shared).is_none());
}

/// What Slack marks as edited was said before: never carried again,
/// whether it comes as a mention or a direct message.
#[test]
fn an_edited_message_is_not_carried() {
    let owners = ["U0DANA".into()];
    let shared = ["C0TEAM".into()];
    for (user, kind, channel) in [
        ("U0DANA", "app_mention", "C0TEAM"),
        ("U0ALICE", "app_mention", "C0TEAM"),
        ("U0DANA", "message", "D0DANA"),
    ] {
        let mut event = json!({"type": kind, "user": user, "channel": channel,
            "channel_type": "im", "user_team": "T0ACME", "ts": "1.2",
            "text": "<@U0BOT> hello"});
        assert!(carried(&event, &owners, &shared, BOT, "T0ACME").is_some());
        event["edited"] = json!({"user": user, "ts": "1.3"});
        assert_eq!(
            carried(&event, &owners, &shared, BOT, "T0ACME"),
            None,
            "{user} {kind}"
        );
    }
}

#[test]
fn only_the_owners_direct_messages() {
    let allowed = ["U0DANA".to_string()];
    let event = |user: &str, channel_type: &str| {
        json!({"type": "message", "user": user, "channel": "D0DANA",
            "channel_type": channel_type, "ts": "1.2", "text": "a &lt;b&gt; &amp;"})
    };
    let owners = |event: &Value| carried(event, &allowed, &[], BOT, "T0ACME");
    assert_eq!(
        owners(&event("U0DANA", "im")),
        Some(Message {
            group: false,
            connection: "D0DANA".into(),
            ts: "1.2".into(),
            text: Some("a <b> &".into()),
            files: vec![],
            thread: None,
            from: None,
        })
    );
    assert!(owners(&event("U0EVE", "im")).is_none());
    assert!(owners(&event("U0DANA", "channel")).is_none());
    assert!(owners(&event("U0DANA", "mpim")).is_none());
    let mut threaded = event("U0DANA", "im");
    threaded["thread_ts"] = json!("1.1");
    let first = owners(&threaded).unwrap();
    assert_eq!(first.conversation(), "slack:D0DANA.1.1");
    threaded["ts"] = json!("1.3");
    assert_eq!(
        owners(&threaded).unwrap().conversation(),
        first.conversation()
    );
    threaded["thread_ts"] = json!("2.1");
    assert_ne!(
        owners(&threaded).unwrap().conversation(),
        first.conversation()
    );
    threaded["thread_ts"] = json!("../1");
    assert!(owners(&threaded).is_none());
    let mut bot = event("U0DANA", "im");
    bot["bot_id"] = json!("B01");
    assert!(owners(&bot).is_none());
    let mut edit = event("U0DANA", "im");
    edit["subtype"] = json!("message_changed");
    assert!(owners(&edit).is_none());
    let mut odd = event("U0DANA", "im");
    odd["channel"] = json!("../D0");
    assert!(owners(&odd).is_none());
    let mut file = event("U0DANA", "im");
    file["subtype"] = json!("file_share");
    file["text"] = json!("");
    file["files"] = json!([
        {"name": "a.pdf", "mimetype": "application/pdf", "size": 9,
            "url_private_download": "https://files.slack.com/files-pri/T0-F0/download/a.pdf"},
        {"name": "b.pdf", "url_private_download": "https://elsewhere.example/b.pdf"}]);
    let file = owners(&file).unwrap();
    assert_eq!(file.text, None);
    // Only from Slack, where its token goes.
    assert_eq!(
        file.files,
        vec![connection::Held {
            media: "application/pdf".into(),
            name: Some("a.pdf".into()),
            size: Some(9),
            at: "https://files.slack.com/files-pri/T0-F0/download/a.pdf".into(),
        }]
    );
    assert!(owners(&json!({})).is_none());
}

#[test]
fn the_owners_mention_in_a_channel_is_carried_without_it() {
    let allowed = ["U0DANA".to_string()];
    let mention = |user: &str, text: &str| {
        json!({"type": "app_mention", "user": user, "channel": "C0123ABC", "ts": "1.3",
            "text": text})
    };
    let owners = |event: &Value| carried(event, &allowed, &[], BOT, "T0ACME");
    let carried = |text: &str, thread: &str| {
        Some(Message {
            group: true,
            connection: "C0123ABC".into(),
            ts: "1.3".into(),
            text: Some(text.into()),
            files: vec![],
            thread: Some(thread.into()),
            from: None,
        })
    };
    let hi = "<@U0BOT> hi &lt;there&gt;";
    assert_eq!(owners(&mention("U0DANA", hi)), carried("hi <there>", "1.3"));
    // In a thread: answered in it.
    let mut threaded = mention("U0DANA", hi);
    threaded["thread_ts"] = json!("1.1");
    assert_eq!(owners(&threaded), carried("hi <there>", "1.1"));
    // Each Slack thread is a conversation of its own: the mention's
    // own, or the one it's in.
    assert_eq!(
        owners(&mention("U0DANA", hi)).unwrap().conversation(),
        "slack:C0123ABC.1.3"
    );
    assert_eq!(
        owners(&threaded).unwrap().conversation(),
        "slack:C0123ABC.1.1"
    );
    // A thread that isn't a timestamp isn't carried.
    threaded["thread_ts"] = json!("../1");
    assert!(owners(&threaded).is_none());
    // The mention alone leaves nothing to carry.
    assert!(owners(&mention("U0DANA", " <@U0BOT> ")).is_none());
    // A stranger's, a bot's, an odd channel.
    assert!(owners(&mention("U0EVE", hi)).is_none());
    let mut bot = mention("U0DANA", hi);
    bot["bot_id"] = json!("B01");
    assert!(owners(&bot).is_none());
    let mut odd = mention("U0DANA", hi);
    odd["channel"] = json!("../C0");
    assert!(owners(&odd).is_none());
}

#[test]
fn only_the_apps_own_mentions_are_taken_out() {
    assert_eq!(
        without_mention("<@U0BOT> ask <@U0EVE> and <@U0BOT|link>", BOT),
        "ask <@U0EVE> and"
    );
    // Another member whose id starts with the app's.
    assert_eq!(without_mention("<@U0BOTX> hi", BOT), "<@U0BOTX> hi");
    // An unclosed mention stays.
    assert_eq!(without_mention("hi <@U0BOT|link", BOT), "hi <@U0BOT|link");
    // Without the app's id, the text as it is.
    assert_eq!(without_mention(" <@U0BOT> hi", ""), "<@U0BOT> hi");
}

#[test]
fn a_thread_is_the_channels_id() {
    assert_eq!(thread("D0DANA", None), "slack:D0DANA");
    assert_eq!(thread("C0123ABC", None), "slack:C0123ABC");
    // A Slack thread in a channel is a conversation of its own, as
    // send takes it.
    assert_eq!(
        thread("C0123ABC", Some("1700000000.000200")),
        "slack:C0123ABC.1700000000.000200"
    );
    assert_eq!(
        place("C0123ABC.1700000000.000200"),
        Some(("C0123ABC", Some("1700000000.000200")))
    );
    assert_eq!(place("D0DANA"), Some(("D0DANA", None)));
    for bad in [
        "",
        "C0-1",
        "C01.",
        "C01.17",
        "C01.17.x",
        ".17.1",
        "C01.17.1.2",
    ] {
        assert_eq!(place(bad), None, "{bad}");
    }
}

#[test]
fn a_message_reads_as_typed() {
    let escape = crate::format::escape;
    assert_eq!(unescape(&escape("a <b> & &amp;")), "a <b> & &amp;");
}

/// The owner's reply with a file is still a reply, to what it replies to.
#[test]
fn a_reply_with_a_file_is_a_reply() {
    let allowed = ["U0DANA".to_string()];
    let event = json!({"type": "message", "subtype": "file_share", "user": "U0DANA",
        "channel": "D0DANA", "channel_type": "im", "ts": "1.2", "thread_ts": "1.1",
        "text": "yes", "files": [{"id": "F1", "mimetype": "image/png", "name": "a.png",
            "size": 9, "url_private_download": "https://files.slack.com/a.png"}]});
    let message = carried(&event, &allowed, &[], BOT, "T0ACME").unwrap();
    let reply = connection::Carried::replies(&message).unwrap();
    assert_eq!((&*reply.route, reply.to), ("slack:D0DANA", "1.1"));
    assert_eq!(
        (message.text.as_deref(), message.files.len()),
        (Some("yes"), 1)
    );
}
