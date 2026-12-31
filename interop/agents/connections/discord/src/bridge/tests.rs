use super::*;

/// Each reaction's name is an emoji, and goes in a path encoded.
#[test]
fn reactions_are_named_emoji() {
    assert_eq!(reaction("eyes"), Some("👀"));
    assert_eq!(reaction("no_such_reaction"), None);
    assert_eq!(encoded("👀"), "%F0%9F%91%80");
}

/// The owner's direct chat, as `owner` says it for Link to ask on.
#[test]
fn the_owners_chat_is_said() {
    let bridge = Bridge {
        settings:
            serde_json::json!({"bot_token": "x", "allowed_users": ["9"], "dm_channel": "551"})
                .into(),
        ..Bridge::default()
    };
    assert_eq!(owner(&bridge).unwrap(), ["551"]);
}

/// A message nobody asked for goes to the owner's direct messages with
/// the bot alone: a server's channel, another's, or any with a bot
/// connected before it was kept, is refused before Discord is asked.
#[tokio::test]
async fn send_refuses_a_chat_not_the_owners() {
    let bridge = |dm: Option<&str>| Bridge {
        settings: json!({"bot_token": "x", "allowed_users": ["2"], "dm_channel": dm}).into(),
        ..Bridge::default()
    };
    for (dm, chat) in [(Some("11"), "12"), (None, "11")] {
        let err = send(bridge(dm), chat.into(), "hi".into()).await;
        let err = format!("{:#}", err.unwrap_err());
        assert!(err.contains("not sending there"), "{chat}: {err}");
    }
}

/// An allowed user's ID names their direct message only on a bot that
/// pairs by code (`pairs`): on a bot of the owner's own, the user ID
/// is refused before Discord is asked to open a direct message.
#[tokio::test]
async fn send_to_a_user_id_needs_a_bot_that_pairs() {
    let bridge = Bridge {
        settings: json!({"bot_token": "x", "allowed_users": ["2"], "dm_channel": "11"}).into(),
        ..Bridge::default()
    };
    let err = send(bridge, "2".into(), "hi".into()).await.unwrap_err();
    assert!(format!("{err:#}").contains("not sending there"), "{err:#}");
}

/// Asked with nothing to send, it says whether it would, and asks Discord
/// nothing: not even to open the direct message of one it's paired with.
#[tokio::test]
async fn send_says_whether_it_would() {
    let asked = async |chat: &str| {
        let bridge = Bridge {
            settings: json!({"bot_token": "x", "allowed_users": ["2"], "pairs": true}).into(),
            ..Bridge::default()
        };
        send(bridge, chat.into(), String::new()).await
    };
    assert!(asked("2").await.unwrap().messages.is_empty());
    asked("3").await.unwrap_err();
}

#[test]
fn only_the_owners_direct_messages() {
    let allowed = ["200000000000000002".to_string()];
    let message = |user: &str| {
        json!({"id": "1300000000000000001", "channel_id": "1200000000000000001",
            "type": 0, "content": "hi", "attachments": [],
            "author": {"id": user, "username": "dana"}})
    };
    let owner = message("200000000000000002");
    let owners = |message: &Value| carried(message, &allowed, &[], BOT);
    assert_eq!(
        owners(&owner),
        Some(Message {
            question_reply: None,
            connection: "1200000000000000001".into(),
            id: "1300000000000000001".into(),
            text: Some("hi".into()),
            files: vec![],
            mention: false,
            from: None,
        })
    );
    // A stranger.
    assert!(owners(&message("999")).is_none());
    // The owner in a server, not mentioning the bot.
    let mut server = owner.clone();
    server["guild_id"] = json!("900000000000000001");
    assert!(owners(&server).is_none());
    // A bot, or Discord itself, with the owner's id.
    let mut bot = owner.clone();
    bot["author"]["bot"] = json!(true);
    assert!(owners(&bot).is_none());
    let mut system = owner.clone();
    system["author"]["system"] = json!(true);
    assert!(owners(&system).is_none());
    // A pinned message's notice.
    let mut pin = owner.clone();
    pin["type"] = json!(6);
    assert!(owners(&pin).is_none());
    // A reply is a message.
    let mut reply = owner.clone();
    reply["type"] = json!(19);
    assert!(owners(&reply).is_some());
    // An id that isn't one, which would go in a path.
    let mut odd = owner.clone();
    odd["channel_id"] = json!("../1");
    assert!(owners(&odd).is_none());
    // Nothing in it: skipped; files alone: no text.
    let mut empty = owner.clone();
    empty["content"] = json!(" ");
    assert!(owners(&empty).is_none());
    let mut file = empty.clone();
    file["attachments"] = json!([{"id": "1", "filename": "a.png",
        "content_type": "image/png", "size": 9,
        "url": "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1"},
        {"id": "2", "filename": "b.png", "url": "https://elsewhere.example/b.png"}]);
    let Some(file) = owners(&file) else {
        panic!("a file wasn't carried");
    };
    assert_eq!(file.text, None);
    // Only from Discord's CDN.
    assert_eq!(
        file.files,
        vec![connection::Held {
            media: "image/png".into(),
            name: Some("a.png".into()),
            size: Some(9),
            at: "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1".into(),
        }]
    );
    assert!(owners(&json!({})).is_none());
}

const BOT: &str = "123456789012345678";

#[test]
fn the_owners_mention_in_a_server_is_carried_without_it() {
    let allowed = ["200000000000000002".to_string()];
    let mention = |user: &str, mentioned: &str| {
        json!({"id": "1300000000000000002", "channel_id": "1200000000000000003",
            "guild_id": "900000000000000001", "type": 0, "content": "<@123456789012345678> hi",
            "author": {"id": user, "username": "dana"},
            "mentions": [{"id": mentioned, "username": "link-main", "bot": true}]})
    };
    let expected = |text: &str| {
        Some(Message {
            question_reply: None,
            connection: "1200000000000000003".into(),
            id: "1300000000000000002".into(),
            text: Some(text.into()),
            files: vec![],
            mention: true,
            from: None,
        })
    };
    assert_eq!(
        carried(&mention("200000000000000002", BOT), &allowed, &[], BOT),
        expected("hi")
    );
    // The older form of a mention, and another user's left in.
    let mut nick = mention("200000000000000002", BOT);
    nick["content"] = json!("ask <@555> <@!123456789012345678>");
    assert_eq!(carried(&nick, &allowed, &[], BOT), expected("ask <@555>"));
    // Nothing left once the mention is out: skipped.
    let mut empty = mention("200000000000000002", BOT);
    empty["content"] = json!(" <@123456789012345678> ");
    assert!(carried(&empty, &allowed, &[], BOT).is_none());
    // Someone else mentioned, a stranger's mention, a bot's.
    let other = mention("200000000000000002", "555555555555555555");
    assert!(carried(&other, &allowed, &[], BOT).is_none());
    assert!(carried(&mention("999", BOT), &allowed, &[], BOT).is_none());
    let mut bot = mention("200000000000000002", BOT);
    bot["author"]["bot"] = json!(true);
    assert!(carried(&bot, &allowed, &[], BOT).is_none());
    // Before READY says who the bot is, nothing is its mention.
    assert!(carried(&mention("200000000000000002", BOT), &allowed, &[], "").is_none());
}

/// In a channel the agent is shared with, anyone's mention of the bot
/// is carried as theirs, named as the server names them; nowhere else,
/// never in a direct message, and never a bot's or a webhook's.
#[test]
fn a_members_mention_in_a_shared_channel_is_carried_as_theirs() {
    let allowed = ["200000000000000002".to_string()];
    let shared = ["1200000000000000003".to_string()];
    let mention = |user: &str, connection: &str| {
        json!({"id": "1300000000000000002", "channel_id": connection,
            "guild_id": "900000000000000001", "type": 0, "content": "<@123456789012345678> hi",
            "author": {"id": user, "username": "ali_k", "global_name": "Ali K"},
            "member": {"nick": "Ali"},
            "mentions": [{"id": BOT, "username": "link-main", "bot": true}]})
    };
    let member = "300000000000000003";
    let carried_as = |message: &Value| {
        carried(message, &allowed, &shared, BOT).map(|m| {
            let from = m.from.map(|f| (f.person.to_string(), f.name));
            (m.text, m.mention, from)
        })
    };
    let theirs = |name: &str| {
        Some((
            Some("hi".to_string()),
            true,
            Some((format!("member:discord:{member}"), Some(name.to_string()))),
        ))
    };
    let message = mention(member, "1200000000000000003");
    assert_eq!(carried_as(&message), theirs("Ali"));
    // Named by their display name, else their username.
    let mut plain = message.clone();
    plain["member"] = json!({"nick": null});
    assert_eq!(carried_as(&plain), theirs("Ali K"));
    plain["author"]["global_name"] = json!(null);
    assert_eq!(carried_as(&plain), theirs("ali_k"));
    // The owner, there too, is the owner.
    let owner = mention("200000000000000002", "1200000000000000003");
    assert_eq!(carried(&owner, &allowed, &shared, BOT).unwrap().from, None);
    // A channel not shared; a member's direct message.
    assert!(carried_as(&mention(member, "1200000000000000004")).is_none());
    let mut direct = message.clone();
    direct["guild_id"] = json!(null);
    assert!(carried_as(&direct).is_none());
    // Not mentioning the bot, or nothing left once it's out.
    let mut quiet = message.clone();
    quiet["mentions"] = json!([]);
    assert!(carried_as(&quiet).is_none());
    let mut empty = message.clone();
    empty["content"] = json!("<@123456789012345678>");
    assert!(carried_as(&empty).is_none());
    // A bot, a webhook, Discord itself, the bot's own.
    for (key, value) in [("bot", json!(true)), ("system", json!(true))] {
        let mut other = message.clone();
        other["author"][key] = value;
        assert!(carried_as(&other).is_none(), "{key}");
    }
    let mut hooked = message.clone();
    hooked["webhook_id"] = json!("1400000000000000001");
    assert!(carried_as(&hooked).is_none());
    assert!(carried_as(&mention(BOT, "1200000000000000003")).is_none());
    // An id that isn't one.
    assert!(carried_as(&mention("../1", "1200000000000000003")).is_none());
    // A member's reply to the bot is a message; a pin's or a thread's
    // notice isn't, nor is a message in a thread of the channel, which
    // has an id of its own.
    let mut reply = message.clone();
    reply["type"] = json!(19);
    assert_eq!(carried_as(&reply), theirs("Ali"));
    for kind in [6, 7, 18] {
        let mut notice = message.clone();
        notice["type"] = json!(kind);
        assert!(carried_as(&notice).is_none(), "type {kind}");
    }
    assert!(carried_as(&mention(member, "1300000000000000099")).is_none());
}

/// A message nobody asked for goes to a member's channel only while
/// it's shared: refused before Discord is asked once it isn't.
#[tokio::test]
async fn send_reaches_a_shared_channel_only_while_shared() {
    let state = link_test_kit::TempDir::new("discord-send-shared");
    let bridge = Bridge {
        settings: json!({"bot_token": "x", "allowed_users": ["2"], "dm_channel": "11"}).into(),
        state: state.to_path_buf(),
        shared: vec!["13".into()],
        ..Bridge::default()
    };
    let err = send(bridge, "14".into(), "hi".into()).await.unwrap_err();
    assert!(format!("{err:#}").contains("not sending there"), "{err:#}");
}

#[test]
fn a_thread_is_the_channels_id() {
    assert_eq!(thread("1200000000000000003"), "discord:1200000000000000003");
}

#[test]
fn a_rate_limit_says_how_long_to_wait() {
    let limited = anyhow::Error::from(Limited(Duration::from_millis(2500)));
    assert_eq!(waited(&limited), Duration::from_millis(2500));
    assert_eq!(waited(&anyhow::anyhow!("refused")), RETRY);
}

/// A forward names the message it forwards as a reply names the one it
/// answers: only a reply answers a question.
#[test]
fn a_forward_is_not_a_reply() {
    let allowed = ["200000000000000002".to_string()];
    let mut message = json!({"id": "1300000000000000001",
        "channel_id": "1200000000000000001", "type": 0, "content": "hi",
        "author": {"id": "200000000000000002", "username": "dana"},
        "message_reference": {"message_id": "1300000000000000000"}});
    let reply = |message: &Value| carried(message, &allowed, &[], BOT).unwrap().question_reply;
    assert_eq!(reply(&message).as_deref(), Some("1300000000000000000"));
    message["message_reference"]["type"] = json!(0);
    assert_eq!(reply(&message).as_deref(), Some("1300000000000000000"));
    message["message_reference"]["type"] = json!(1);
    assert_eq!(reply(&message), None);
}

/// The owner's reply with a file is still a reply, to what it replies to.
#[test]
fn a_reply_with_a_file_is_a_reply() {
    let allowed = ["200000000000000002".to_string()];
    let message = json!({"id": "1300000000000000001",
        "channel_id": "1200000000000000001", "type": 19, "content": "yes",
        "author": {"id": "200000000000000002", "username": "dana"},
        "message_reference": {"message_id": "1300000000000000000"},
        "attachments": [{"id": "1", "filename": "a.png", "content_type": "image/png",
            "size": 9, "url": "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1"}]});
    let message = carried(&message, &allowed, &[], BOT).unwrap();
    let reply = connection::Carried::replies(&message).unwrap();
    let asked = ("discord:1200000000000000001", "1300000000000000000");
    assert_eq!((&*reply.route, reply.to), asked);
    assert_eq!(
        (message.text.as_deref(), message.files.len()),
        (Some("yes"), 1)
    );
}
