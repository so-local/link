//! What the bridge reads, whom it answers and where it sends.

use super::*;

/// The owner's direct chat, as `owner` says it for Link to ask on.
#[test]
fn the_owners_chat_is_said() {
    let bridge = Bridge {
        settings: serde_json::json!({"account": "+15554445555", "allowed_users": ["+15556667777"]})
            .into(),
        ..Bridge::default()
    };
    assert_eq!(owner(&bridge).unwrap(), ["15556667777"]);
}

const AGENT: &str = "+15557654321";
const OWNER: &str = "+15551234567";

fn settings() -> Signal {
    Signal {
        account: AGENT.into(),
        allowed_users: vec![OWNER.into()],
        program: None,
    }
}

fn envelope(from: &str, data: Value) -> Value {
    json!({"source": from, "sourceNumber": from, "sourceUuid": "a-b", "sourceDevice": 1,
        "timestamp": 1700000000123u64, "dataMessage": data})
}

#[test]
fn only_the_owners_direct_text() {
    let hello = json!({"timestamp": 1700000000123u64, "message": "Hello"});
    assert_eq!(
        owners(&envelope(OWNER, hello.clone()), &settings()),
        Some(Message {
            from: OWNER.into(),
            timestamp: 1700000000123,
            text: Some("Hello".into()),
            files: vec![],
            group: None,
        })
    );
    // A stranger, and the agent's own number.
    assert!(owners(&envelope("+15550000000", hello.clone()), &settings()).is_none());
    assert!(owners(&envelope(AGENT, hello.clone()), &settings()).is_none());
    // In a group.
    let mut group = hello.clone();
    group["groupInfo"] = json!({"groupId": "abc=", "type": "DELIVER"});
    assert!(owners(&envelope(OWNER, group), &settings()).is_none());
    // What the agent sent from another of its devices.
    let sync = json!({"sourceNumber": AGENT, "timestamp": 1,
        "syncMessage": {"sentMessage": {"destinationNumber": OWNER, "message": "Hi"}}});
    assert!(owners(&sync, &settings()).is_none());
    // A receipt, "typing", a reaction: no message.
    let receipt = json!({"sourceNumber": OWNER, "timestamp": 1,
        "receiptMessage": {"isRead": true}});
    assert!(owners(&receipt, &settings()).is_none());
    let reaction = json!({"timestamp": 1, "reaction": {"emoji": "👍"}});
    assert!(owners(&envelope(OWNER, reaction), &settings()).is_none());
    // A picture: carried by its id, without text; an id naming
    // another file is left out.
    let picture = json!({"timestamp": 1, "message": null,
        "attachments": [{"contentType": "image/jpeg", "id": "a1b2.jpg", "size": 9},
            {"contentType": "image/jpeg", "id": "../accounts.json"}]});
    let Some(picture) = owners(&envelope(OWNER, picture), &settings()) else {
        panic!("a picture wasn't carried");
    };
    assert_eq!(picture.text, None);
    assert_eq!(
        picture.files,
        vec![connection::Held {
            media: "image/jpeg".into(),
            name: None,
            size: Some(9),
            at: "a1b2.jpg".into(),
        }]
    );
    // A number hidden (only a uuid) is no one allowed.
    let mut hidden = envelope(OWNER, hello);
    hidden.as_object_mut().unwrap().remove("sourceNumber");
    assert!(owners(&hidden, &settings()).is_none());
    assert!(owners(&json!({}), &settings()).is_none());
}

#[test]
fn the_owners_mention_in_a_group_is_carried_without_it() {
    let mention = |from: &str, mentioned: &str| {
        let data = json!({"timestamp": 1700000000123u64, "message": "\u{fffc} hi",
            "groupInfo": {"groupId": "Z3JvdXA=", "groupName": "Friends", "revision": 2,
                "type": "DELIVER"},
            "mentions": [{"name": mentioned, "number": mentioned, "uuid": "c-d",
                "start": 0, "length": 1}]});
        envelope(from, data)
    };
    assert_eq!(
        owners(&mention(OWNER, AGENT), &settings()),
        Some(Message {
            from: OWNER.into(),
            timestamp: 1700000000123,
            text: Some("hi".into()),
            files: vec![],
            group: Some("Z3JvdXA=".into()),
        })
    );
    // Nothing left once the mention is out: skipped.
    let mut alone = mention(OWNER, AGENT);
    alone["dataMessage"]["message"] = json!("\u{fffc} ");
    assert!(owners(&alone, &settings()).is_none());
    // Someone else mentioned, a stranger's mention, the agent's own.
    assert!(owners(&mention(OWNER, "+15550000000"), &settings()).is_none());
    assert!(owners(&mention("+15550000000", AGENT), &settings()).is_none());
    assert!(owners(&mention(AGENT, AGENT), &settings()).is_none());
    // A group with no id to answer in.
    let mut nameless = mention(OWNER, AGENT);
    nameless["dataMessage"]["groupInfo"]["groupId"] = json!("");
    assert!(owners(&nameless, &settings()).is_none());
}

/// The owner's answer to a question, by its code, is one with a file
/// too.
#[test]
fn a_code_with_a_file_is_the_owners_answer() {
    let said = envelope(
        OWNER,
        json!({"timestamp": 1, "message": "k7m2qx yes",
            "attachments": [{"contentType": "image/jpeg", "id": "a.jpg", "size": 9}]}),
    );
    let message = owners(&said, &settings()).unwrap();
    assert_eq!(message.files.len(), 1);
    assert!(connection::questions::urgent(
        message.text.as_deref(),
        false
    ));
}

#[test]
fn only_the_agents_own_mentions_are_taken_out() {
    let at = |start: u64, length: u64| json!({"start": start, "length": length});
    let (first, last) = (at(0, 1), at(10, 1));
    // Another's placeholder stays; an emoji is two units.
    let text = "\u{fffc} ask \u{fffc} 😀\u{fffc}";
    assert_eq!(without_mentions(text, &[&first, &last]), "ask \u{fffc} 😀");
    // A span past the text: left as it is.
    let past = at(40, 1);
    assert_eq!(without_mentions(" \u{fffc} hi", &[&past]), "\u{fffc} hi");
}

#[test]
fn a_groups_thread_is_its_id_in_base64url() {
    assert_eq!(
        group_thread("AbC+d/e=").as_deref(),
        Some("signal:g-AbC-d_e")
    );
    // A group's id is 32 bytes: 44 characters in base64.
    let id = format!("{}=", "a+/".repeat(14) + "b");
    let thread = group_thread(&id).unwrap();
    assert_eq!(thread.len(), "signal:g-".len() + 43);
    assert!(!thread.contains(['+', '/', '=']));
    assert_eq!(group_thread(""), None);
    assert_eq!(group_thread("../x"), None);
    assert_eq!(group_thread(&"a".repeat(120)), None);
}

/// Asked with nothing to send, `send` says whether it would, with no
/// bridge running to send it.
#[tokio::test]
async fn send_says_whether_it_would() {
    let state = link_test_kit::TempDir::new("signal-asked");
    let asked = async |chat: &str| {
        let bridge = Bridge {
            state: state.to_path_buf(),
            settings: json!({"account": "+15554445555", "allowed_users": [OWNER]}).into(),
            ..Default::default()
        };
        send(bridge, chat.into(), String::new()).await
    };
    assert!(asked("15551234567").await.unwrap().messages.is_empty());
    asked("15550000000").await.unwrap_err();
}

/// `send` sends only to an allowed number's chat, or a group an
/// allowed number talked to the agent in, as signal-cli names each.
#[test]
fn send_goes_only_to_the_owner_or_their_groups() {
    let state = link_test_kit::TempDir::new("signal-send");
    let bridge = Bridge {
        state: state.to_path_buf(),
        ..Default::default()
    };
    let group = group_thread("AbC+d/e=").unwrap();
    let chat = group.strip_prefix("signal:").unwrap();
    assert!(may_send(&settings(), &bridge, "15551234567").unwrap());
    assert!(!may_send(&settings(), &bridge, "15550000000").unwrap());
    assert!(!may_send(&settings(), &bridge, chat).unwrap());
    connection::remember_group(&state, chat).unwrap();
    assert!(may_send(&settings(), &bridge, chat).unwrap());
    assert_eq!(recipient(chat), Some(json!({"groupId": "AbC+d/e="})));
    assert_eq!(
        recipient("15551234567"),
        Some(json!({"recipient": [OWNER]}))
    );
    for bad in ["", "g-", "g-../x", "x"] {
        assert_eq!(recipient(bad), None, "{bad}");
    }
}

#[test]
fn a_thread_is_the_numbers_digits() {
    assert_eq!(thread(OWNER), "signal:15551234567");
}

/// An answer that comes while signal-cli starts again, which may take a
/// minute, waits for it, and is given back where it never does.
#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "the test's own clock, paused: nothing waits"
)]
async fn an_answer_waits_for_signal_cli_to_run_again() {
    let rpc = Rpc::default();
    let starts = async {
        tokio::time::sleep(Duration::from_secs(60)).await;
        rpc.1.send_replace(true);
    };
    let (ran, ()) = tokio::join!(rpc.running(), starts);
    ran.unwrap();
    rpc.close().await;
    let to = json!({"recipient": ["+15551234567"]});
    let err = rpc.answer(&to, "Hi.").await.unwrap_err();
    assert!(format!("{err:#}").contains("isn't running"), "{err:#}");
    assert!(!connection::reply_refused(&err));
}

/// `signal-cli` answers a send once the file is up, which for a big one on
/// a slow line is long after any other answer.
#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "a stand-in for signal-cli's stdin, and the test's own clock, paused"
)]
async fn a_big_file_is_waited_for_while_it_goes_up() {
    let folder = link_test_kit::TempDir::new("signal-upload");
    let file = folder.join("big.bin");
    std::fs::File::create(&file)
        .unwrap()
        .set_len(100 << 20)
        .unwrap();
    let mut reads = tokio::process::Command::from(link_secretive::process::command("cat"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let rpc = Rpc::default();
    rpc.open(reads.stdin.take().unwrap()).await;
    let replies = async {
        tokio::time::sleep(Duration::from_secs(600)).await;
        rpc.answered(json!({"id": 1, "result": {}})).await;
    };
    let to = json!({"recipient": ["+15551234567"]});
    let (sent, ()) = tokio::join!(rpc.send_file(to, &file), replies);
    sent.unwrap();
}

/// Given up on, a file may still be on its way, which the agent is told.
#[tokio::test(start_paused = true)]
async fn a_file_given_up_on_may_still_arrive() {
    let folder = link_test_kit::TempDir::new("signal-given-up");
    let file = folder.join("a.txt");
    std::fs::write(&file, "a").unwrap();
    let mut reads = tokio::process::Command::from(link_secretive::process::command("cat"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let rpc = Rpc::default();
    rpc.open(reads.stdin.take().unwrap()).await;
    let to = json!({"recipient": ["+15551234567"]});
    let err = rpc.send_file(to, &file).await.unwrap_err();
    assert!(format!("{err:#}").contains("may still arrive"), "{err:#}");
}
