//! Where each answer goes: with a subagent's task, recovered, held for the next
//! chat, or left to its own.

use super::*;

/// Explicit messages fail closed for unsupported destinations and preserve
/// connection refusals. A successful call delivers once, without a turn.
#[test]
fn owner_messages_use_connection_delivery_and_never_retry_a_refusal() {
    let fake = Fake::new("owner-send", serde_json::json!([]));
    for thread in ["task-a1b2c3d4e5f6", "missing:42", "telegram:"] {
        assert!(fake.way_in.send_owner(thread, "Ready").is_err());
    }
    assert!(fake.sent().is_empty());
    assert!(fake.way_in.send_owner("telegram:99", "Refuse").is_err());
    assert!(fake.sent().is_empty());
    assert_eq!(
        std::fs::read_to_string(fake.dir.join("attempts"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    fake.way_in.send_owner("telegram:42", "Ready").unwrap();
    assert_eq!(fake.sent(), [("42".into(), "Ready".into())]);
    assert!(fake.asked.lock().unwrap().is_empty());
    fake.way_in.send_owner("chat:mainmainmain", "Held").unwrap();
    assert_eq!(fake.sent().len(), 1);
    assert_eq!(
        fake.way_in.held.take("chat:mainmainmain").unwrap(),
        ["Held"]
    );
}

/// A subagent's fewer tools reach its harness with its task, and its
/// answer, to the parent, carries none: the parent keeps its own. A
/// harness that can't keep them is sent nothing.
#[test]
fn a_subagents_tools_go_with_its_task() {
    use link_connection_contract::{AnswerTo, Firing};
    let mut fake = Fake::new("way-in-tools", serde_json::json!([]));
    let task = || Firing {
        thread: "task-a1b2c3d4e5f6".into(),
        from: "task:a1b2c3d4e5f6".into(),
        text: "Find a source.".into(),
        answer: AnswerTo::Thread("telegram:42".into()),
        hops: 1,
        tools: Some(vec!["memory__search".into(), "web__fetch".into()]),
        standing: link_connection_contract::access::Standing::Owner,
        ..Firing::default()
    };
    fake.runtime.block_on(fake.way_in.fire(task())).unwrap();
    // Its standing goes with it, the harness told the most it stands.
    assert_eq!(
        fake.stood.lock().unwrap()[0],
        (
            "task-a1b2c3d4e5f6".to_string(),
            Some(link_connection_contract::access::Standing::Owner)
        )
    );
    assert_eq!(
        fake.narrowed.lock().unwrap().clone(),
        [(
            "task-a1b2c3d4e5f6".to_string(),
            "memory__search,web__fetch".to_string()
        )]
    );
    assert_eq!(fake.asked.lock().unwrap().len(), 2);
    // None, for no tools at all.
    let none = Firing {
        tools: Some(Vec::new()),
        ..task()
    };
    fake.runtime.block_on(fake.way_in.fire(none)).unwrap();
    assert_eq!(fake.narrowed.lock().unwrap()[1].1, "");
    // A name no tool has: refused before the harness.
    let bad = Firing {
        tools: Some(vec!["web fetch".into()]),
        ..task()
    };
    assert!(fake.runtime.block_on(fake.way_in.fire(bad)).is_err());
    assert_eq!(fake.asked.lock().unwrap().len(), 4);
    // A harness that doesn't keep them: refused, never sent all.
    fake.way_in.terms.tools = false;
    let refused = fake.runtime.block_on(fake.way_in.fire(task()));
    assert!(
        format!("{:#}", refused.unwrap_err()).contains("fewer tools"),
        "refused for another reason"
    );
    assert_eq!(fake.asked.lock().unwrap().len(), 4);
    assert_eq!(fake.narrowed.lock().unwrap().len(), 2);
    // A schedule a member's conversation made stands as a member.
    let members = Firing {
        standing: link_connection_contract::access::Standing::Member,
        ..task()
    };
    fake.way_in.terms.tools = true;
    fake.runtime.block_on(fake.way_in.fire(members)).unwrap();
    let stood = fake.stood.lock().unwrap().clone();
    let task_said = stood
        .iter()
        .rev()
        .find(|(thread, _)| thread == "task-a1b2c3d4e5f6")
        .unwrap();
    assert_eq!(
        task_said.1,
        Some(link_connection_contract::access::Standing::Member),
        "{stood:?}"
    );
}

/// A stranger's message gets only what its spec gives strangers, and
/// none by default; a harness that can't narrow a conversation's tools
/// never takes one.
#[test]
fn a_stranger_gets_only_what_strangers_are_given() {
    use link_connection_contract::{AnswerTo, Firing};
    let given = vec!["web__fetch".to_string()];
    let terms = |strangers: &[String]| link_connection_contract::Terms {
        strangers: strangers.to_vec(),
        ..Default::default()
    };
    assert_eq!(terms(&given).strangers_tools(None), given);
    assert_eq!(terms(&[]).strangers_tools(None), Vec::<String>::new());
    assert_eq!(
        terms(&given).strangers_tools(Some(vec!["memory__search".into(), "web__fetch".into()])),
        given
    );
    let mut fake = Fake::new("way-in-strangers", serde_json::json!([]));
    let stranger = || Firing {
        thread: "webhook:github".into(),
        from: "webhook:github".into(),
        text: "A push.".into(),
        answer: AnswerTo::Nowhere,
        hops: 0,
        standing: link_connection_contract::access::Standing::Owner,
        ..Firing::default()
    };
    // None by default: its conversation is narrowed to nothing.
    fake.runtime.block_on(fake.way_in.fire(stranger())).unwrap();
    fake.way_in.terms.strangers = given.clone();
    let asked_more = Firing {
        tools: Some(vec!["memory__search".into(), "web__fetch".into()]),
        ..stranger()
    };
    fake.runtime.block_on(fake.way_in.fire(asked_more)).unwrap();
    assert_eq!(
        fake.narrowed.lock().unwrap().clone(),
        [
            ("webhook:github".to_string(), String::new()),
            ("webhook:github".to_string(), "web__fetch".to_string())
        ]
    );
    // Another conversation, or an answer anywhere: never asked.
    for elsewhere in [
        Firing {
            thread: "telegram:42".into(),
            ..stranger()
        },
        Firing {
            thread: "task-a1b2c3d4e5f6".into(),
            ..stranger()
        },
        Firing {
            answer: AnswerTo::Chat,
            ..stranger()
        },
        Firing {
            answer: AnswerTo::Thread("telegram:42".into()),
            ..stranger()
        },
    ] {
        assert!(fake.runtime.block_on(fake.way_in.fire(elsewhere)).is_err());
    }
    assert_eq!(fake.asked.lock().unwrap().len(), 2);
    // A harness that can't narrow them: never asked.
    fake.way_in.terms.tools = false;
    let refused = fake.runtime.block_on(fake.way_in.fire(stranger()));
    assert!(
        format!("{:#}", refused.unwrap_err()).contains("can't narrow"),
        "refused for another reason"
    );
    assert_eq!(fake.asked.lock().unwrap().len(), 2);
}

/// An answer its harness finished after a crash goes where its turn's
/// was to go: kept from the firing that asked it, else its chat; the
/// harness is told each one that went, and keeps the rest.
#[test]
fn a_recovered_answer_goes_where_its_turn_was_to_go() {
    use link_connection_contract::AnswerTo;
    let fake = Fake::new(
        "recovered",
        serde_json::json!([
            {"thread": "telegram:42", "text": "Owner's.", "id": "1"},
            {"thread": "telegram:43", "text": "Kept.", "id": "2"},
            {"thread": "task-a1b2c3d4e5f6", "text": "Found.", "id": "3"},
            {"thread": "task-bbbbbbbbbbbb", "text": "Lost.", "id": "4"},
            {"thread": "telegram:99", "text": "Unsent.", "id": "5"},
            {"thread": "telegram:42", "text": "Once."},
        ]),
    );
    let way_in = &fake.way_in;
    // What the firings that crashed said.
    let owed = |answer: AnswerTo| Owed {
        from: "schedule:abcdef123456".into(),
        hops: 1,
        answer,
        standing: link_connection_contract::access::Standing::Owner,
        sent: false,
        number: None,
    };
    way_in.owe("telegram:43", &owed(AnswerTo::Nowhere)).unwrap();
    way_in
        .owe(
            "task-a1b2c3d4e5f6",
            &owed(AnswerTo::Thread("telegram:42".into())),
        )
        .unwrap();
    fake.runtime.block_on(way_in.recover()).unwrap();
    let mut sent = fake.wait_sent(3);
    // Independent parent continuations finish separately; routing and content stay exact.
    sent.sort();
    let mut expected = vec![
        ("42".into(), "Owner's.".into()),
        ("42".into(), "On Found.".into()),
        ("42".into(), "Once.".into()),
    ];
    expected.sort();
    assert_eq!(sent, expected);
    assert_eq!(
        fake.asked.lock().unwrap().clone(),
        [asked("telegram:42", "schedule:abcdef123456", "2", "Found.")]
    );
    let done = fake.done.lock().unwrap().clone();
    assert_eq!(done[0], serde_json::json!({"two_phase": true}));
    assert!(done.contains(&serde_json::json!({"done": ["1", "2", "3", "4"]})));
    // Delivered, a chat's record goes; a subagent's stays for its own.
    assert!(!way_in.owed_path("telegram:43").exists());
    assert!(way_in.owed_path("task-a1b2c3d4e5f6").exists());
}

/// A chat on `link` thread `thread` of the fake's agent.
pub(super) fn chat_on(fake: &Fake, thread: &str) -> crate::chat::Chat {
    crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &fake.endpoint),
        thread.into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    )
}

/// What `chat` is handed, shown at once.
pub(super) fn handed(fake: &Fake, chat: &crate::chat::Chat) -> Vec<String> {
    fake.runtime.block_on(async {
        let handed = chat.handed().await.unwrap();
        let answers = handed.answers.clone();
        chat.shown(handed).await.unwrap();
        answers
    })
}

#[test]
fn owner_messages_and_scheduled_answers_choose_a_connection() {
    let mut fake = Fake::new("selected-connection", serde_json::json!([]));
    let output = fake.dir.join("selected.json");
    let program = fake.dir.join("lnk-selected");
    link_test_kit::write_program(&program, format!(
        "#!/bin/sh\ncase \"$1\" in\nowner) cat >/dev/null; printf '[\"42\"]\\n' ;;\nsend) cat > '{}'; printf '{{\"messages\":[\"one\"]}}\\n' ;;\n*) exit 1 ;;\nesac\n", output.display()
    )).unwrap();
    fake.way_in.connections.insert(
        "discord".into(),
        (program, link_connection_contract::Bridge::default()),
    );
    fake.way_in
        .send_connection("discord", "Hello there")
        .unwrap();
    let sent: serde_json::Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!(sent["chat"], "42");
    assert_eq!(sent["text"], "Hello there");
    assert!(
        fake.way_in
            .send_connection("missing", "Never sent")
            .is_err()
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&output).unwrap()).unwrap(),
        sent
    );
    fake.runtime
        .block_on(fake.way_in.fire(link_connection_contract::Firing {
            thread: "chat:schedulingsc".into(),
            from: "schedule:abcdef123456".into(),
            text: "a joke".into(),
            answer: link_connection_contract::AnswerTo::Connection("discord".into()),
            hops: 1,
            standing: link_connection_contract::access::Standing::Owner,
            ..link_connection_contract::Firing::default()
        }))
        .unwrap();
    let sent: serde_json::Value = serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!(sent["text"], "On a joke");
    fake.way_in
        .send_connection("cli", "Your name is Mika")
        .unwrap();
    let cli = chat_on(&fake, "chat:freshsession");
    assert_eq!(handed(&fake, &cli), ["Your name is Mika"]);
    assert!(handed(&fake, &cli).is_empty());
}

#[test]
fn a_schedule_that_already_sent_its_message_does_not_send_its_acknowledgement() {
    use link_connection_contract::{AnswerTo, Firing};
    let mut fake = Fake::new("schedule-sent-once", serde_json::json!([]));
    let output = fake.dir.join("messages.jsonl");
    let program = fake.dir.join("lnk-discord");
    link_test_kit::write_program(&program, format!(
        "#!/bin/sh\ncase \"$1\" in\nowner) cat >/dev/null; printf '[\"42\"]\\n' ;;\nsend) cat >> '{}'; printf '{{\"messages\":[\"one\"]}}\\n' ;;\n*) exit 1 ;;\nesac\n", output.display()
    )).unwrap();
    fake.way_in
        .connections
        .insert("discord".into(), (program.clone(), Default::default()));
    let firing = || Firing {
        thread: "chat:reminderremi".into(),
        from: "schedule:abcdef123456".into(),
        text: "I sent the joke.".into(),
        answer: AnswerTo::Connection("discord".into()),
        ..Default::default()
    };
    let taken = fake.runtime.block_on(fake.way_in.take(firing())).unwrap();
    fake.way_in
        .send_connection("discord", "A penguin joke.")
        .unwrap();
    // Neither another schedule nor another destination can mark this firing.
    for (from, connection) in [
        ("schedule:bbbbbbbbbbbb", "discord"),
        ("schedule:abcdef123456", "telegram"),
    ] {
        fake.way_in
            .sent_in_schedule("chat:reminderremi", from, connection)
            .unwrap();
        assert!(!fake.way_in.owed("chat:reminderremi").sent);
    }
    fake.way_in
        .sent_in_schedule("chat:reminderremi", "schedule:abcdef123456", "discord")
        .unwrap();
    // The marker survives rebuilding the bridge while the turn finishes.
    let mut rebuilt = Fake::way_in_at(&fake.dir, &fake.endpoint);
    rebuilt
        .connections
        .insert("discord".into(), (program, Default::default()));
    fake.runtime.block_on(rebuilt.finish(taken)).unwrap();
    let messages = || {
        std::fs::read_to_string(&output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(messages().len(), 1);
    assert_eq!(messages()[0]["text"], "A penguin joke.");
    // The next firing of the same recurring schedule owes a fresh answer.
    fake.runtime.block_on(fake.way_in.fire(firing())).unwrap();
    assert_eq!(messages().len(), 2);
    assert_eq!(messages()[1]["text"], "On I sent the joke.");
}

/// A reminder set in a chat of Link's that sent its words to the terminal
/// is shown once: what its turn then says of it stays in its conversation.
#[test]
fn a_reminder_sent_to_the_terminal_is_shown_once() {
    use link_connection_contract::{AnswerTo, Firing};
    let fake = Fake::new("reminder-once", serde_json::json!([]));
    let firing = Firing {
        thread: "chat:mainmainmain".into(),
        from: "schedule:abcdef123456".into(),
        text: "I sent it to your owner chat.".into(),
        answer: AnswerTo::Chat,
        ..Default::default()
    };
    let taken = fake.runtime.block_on(fake.way_in.take(firing)).unwrap();
    fake.way_in
        .send_connection("cli", "Feed your sourdough starter.")
        .unwrap();
    fake.way_in
        .sent_in_schedule("chat:mainmainmain", "schedule:abcdef123456", "cli")
        .unwrap();
    fake.runtime.block_on(fake.way_in.finish(taken)).unwrap();
    let chat = chat_on(&fake, "chat:mainmainmain");
    assert_eq!(handed(&fake, &chat), ["Feed your sourdough starter."]);
}

/// A chat says as it opens that a message waits in another of its owner's
/// chats, and which: a reminder is never seen only by who opens the chat
/// it was set in. One that comes while a chat is open isn't said to have
/// come while its owner was away.
#[test]
fn a_chat_says_what_waits_in_another_and_not_that_its_owner_was_away() {
    let fake = Fake::new("chat-elsewhere", serde_json::json!([]));
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    held.keep("chat:reminderremi", "Stretch and fold.").unwrap();
    held.keep("hook:a1b2c3d4e5f6", "A webhook's own.").unwrap();
    let mut chat = chat_on(&fake, "chat:mainmainmain");
    let (typing, mut lines) = tokio::sync::mpsc::channel(1);
    let (_interrupt, mut interrupts) = tokio::sync::mpsc::channel(1);
    let mut out = link_test_kit::io::ObservedOutput::default();
    let written = out.written();
    let talking = async {
        let mut prompt = crate::chat::Plain;
        let talk = crate::chat::converse(
            &mut chat,
            None,
            &mut lines,
            &mut interrupts,
            &mut prompt,
            &mut out,
        );
        let comes = async {
            let wait = Duration::from_secs(10);
            link_test_kit::eventually_async("the prompt", wait, || *written.borrow() > 0).await;
            let before = *written.borrow();
            held.keep("chat:mainmainmain", "Feed your starter.")
                .unwrap();
            link_test_kit::eventually_async("the reminder", wait, || {
                *written.borrow() > before + 20
            })
            .await;
            drop(typing);
        };
        tokio::join!(talk, comes).0
    };
    fake.runtime.block_on(talking).unwrap();
    let said = String::from_utf8(out.into_bytes()).unwrap();
    assert_eq!(
        said.matches("lnk agent chat --agent main --chat chat:reminderremi")
            .count(),
        1,
        "{said}"
    );
    assert!(said.contains("Feed your starter."), "{said}");
    assert!(!said.contains("While you were away"), "{said}");
    assert!(!said.contains("hook:"), "{said}");
}

/// A firing its harness took before, and may have acted on, is refused for
/// good, and the owner told where its answer was to go. A subagent's answer
/// its parent took before is delivered, not queued for good.
#[test]
fn a_firing_that_may_have_run_is_said_and_never_run_again() {
    use link_connection_contract::acp::fake;
    use link_connection_contract::{AnswerTo, Firing};
    let fake = Fake::new("may-have-run", serde_json::json!([]));
    let harness = fake.runtime.block_on(fake::serve_script(
        |asked| match asked.thread.starts_with("task-") {
            true => fake::Turn::Answer(Box::pin(futures_util::stream::once(std::future::ready(
                "Found.".to_string(),
            )))),
            false => fake::Turn::Repeated,
        },
        |_| Vec::new(),
        |_| {},
    ));
    let way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    let firing = Firing {
        thread: "schedule-a1b2c3d4e5f6-60".into(),
        from: "schedule:a1b2c3d4e5f6".into(),
        text: "Send the invoice.\nThen file it.".into(),
        answer: AnswerTo::OwnerThread("telegram:42".into()),
        ..Default::default()
    };
    let err = fake.runtime.block_on(way_in.fire(firing)).unwrap_err();
    let failure = err
        .downcast_ref::<link_sandbox_binding::Failure>()
        .unwrap_or_else(|| panic!("{err:#}"));
    assert_eq!(failure.why, link_sandbox_binding::Why::Refused);
    let sent = fake.wait_sent(1);
    assert_eq!(sent[0].0, "42");
    assert!(
        sent[0].1.contains("isn't known to have finished"),
        "{sent:?}"
    );
    assert!(sent[0].1.contains("Send the invoice."), "{sent:?}");

    let answer = fake.runtime.block_on(way_in.fire(Firing {
        thread: "task-a1b2c3d4e5f6".into(),
        from: "task:a1b2c3d4e5f6".into(),
        text: "Find it.".into(),
        answer: AnswerTo::Thread("telegram:42".into()),
        ..Default::default()
    }));
    assert_eq!(answer.unwrap().answer, "Found.");
    let queued = std::fs::read_dir(fake.dir.join("owed/pending"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name.to_string_lossy().ends_with(".json"))
        .count();
    assert_eq!(queued, 0);
    assert_eq!(fake.sent().len(), 1, "a parent's repeat is no schedule's");
}

/// A schedule's answer in a `link` thread goes to no connection: it's
/// held, and handed over at the next chat on that thread alone.
#[test]
fn a_link_answer_nobody_waits_for_is_held_for_the_next_chat() {
    use link_connection_contract::{AnswerTo, Firing};
    let fake = Fake::new("chat-held", serde_json::json!([]));
    let answer = fake
        .runtime
        .block_on(fake.way_in.fire(Firing {
            thread: "chat:mainmainmain".into(),
            from: "schedule:abcdef123456".into(),
            text: "Remind me to stretch.".into(),
            answer: AnswerTo::Chat,
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(answer.answer, "On Remind me to stretch.");
    assert!(fake.sent().is_empty());
    let other = chat_on(&fake, "chat:qaqaqaqaqaqa");
    assert!(handed(&fake, &other).is_empty());
    let chat = chat_on(&fake, "chat:mainmainmain");
    assert_eq!(handed(&fake, &chat), ["On Remind me to stretch."]);
    assert!(handed(&fake, &chat).is_empty());
}

/// A background command's ending, a firing from `run:<id>` answered to its
/// chat, is held for the next chat on its thread like a schedule's.
#[test]
fn a_background_commands_ending_is_held_for_the_next_chat() {
    use link_connection_contract::{AnswerTo, Firing};
    let fake = Fake::new("run-held", serde_json::json!([]));
    fake.runtime
        .block_on(fake.way_in.fire(Firing {
            thread: "chat:mainmainmain".into(),
            from: "run:abcdef123456".into(),
            text: "The command ended.".into(),
            answer: AnswerTo::Chat,
            hops: 1,
            standing: link_connection_contract::access::standing_from(Some("run:abcdef123456")),
            ..Default::default()
        }))
        .unwrap();
    let chat = chat_on(&fake, "chat:mainmainmain");
    assert_eq!(handed(&fake, &chat), ["On The command ended."]);
}

/// The bridge sends a connection's answer its harness kept to its chat,
/// leaves a `link` thread's kept, and holds one the harness doesn't
/// keep. A chat is handed its own thread's alone, leaving the rest
/// kept for the bridge, but for one the harness doesn't keep.
#[test]
fn a_chat_takes_its_threads_kept_answers_and_leaves_the_rest() {
    let fake = Fake::new(
        "chat-recovered",
        serde_json::json!([
            {"thread": "chat:mainmainmain", "text": "Mine.", "id": "1"},
            {"thread": "chat:qaqaqaqaqaqa", "text": "Theirs.", "id": "2"},
            {"thread": "telegram:42", "text": "Owner's.", "id": "3"},
            {"thread": "chat:otherotherot", "text": "Once."},
        ]),
    );
    fake.runtime.block_on(fake.way_in.recover()).unwrap();
    let done = fake.done.lock().unwrap().clone();
    assert!(done.contains(&serde_json::json!({"done": ["3"]})));
    let chat = chat_on(&fake, "chat:mainmainmain");
    assert_eq!(handed(&fake, &chat), ["Mine."]);
    let done = fake.done.lock().unwrap().clone();
    assert!(done.contains(&serde_json::json!({"done": ["1"]})));
    // The connection's answer went once, by the bridge.
    assert_eq!(fake.sent(), [("42".into(), "Owner's.".into())]);
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    assert_eq!(held.take("chat:otherotherot").unwrap(), ["Once.", "Once."]);
}

/// "While you were away" shows only what the owner hasn't seen: what a
/// turn sent to the terminal in the words a chat then printed never shows,
/// what shows once never shows again, and an answer held after, in the
/// same words (a background command's ending answered as the turn was),
/// is another answer, and shows.
#[test]
fn while_away_shows_only_answers_the_owner_has_not_seen() {
    let fake = Fake::new("chat-seen", serde_json::json!([]));
    let chat = chat_on(&fake, "link:main");
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    let send = |text: &str| {
        let mut out = Vec::new();
        fake.runtime
            .block_on(crate::chat::once(
                &chat,
                text,
                Some(&mut out),
                &mut tokio::sync::mpsc::channel(1).1,
            ))
            .unwrap()
            .unwrap();
        String::from_utf8(out).unwrap()
    };
    // The turn sends its answer to `cli` as it runs.
    held.keep(crate::chat::CONNECTION, "On Hello").unwrap();
    assert!(send("Hello").contains("On Hello"));
    held.keep("link:main", "Stretch!").unwrap();
    let next = send("Thanks");
    assert!(
        next.starts_with("While you were away:\nStretch!\n\n"),
        "{next}"
    );
    assert!(!next.contains("On Hello"), "{next}");
    let last = send("Bye");
    assert!(!last.contains("While you were away:"), "{last}");
    held.keep("link:main", "On Bye").unwrap();
    let again = send("Hello again");
    assert!(
        again.starts_with("While you were away:\nOn Bye\n\n"),
        "{again}"
    );
}

/// What's held for a chat stays held until the chat has shown it: a harness
/// that can't be reached, or a chat that ends before it prints, loses none.
#[test]
fn an_answer_is_held_until_a_chat_has_shown_it() {
    let fake = Fake::new(
        "chat-kept-unshown",
        serde_json::json!([{"thread": "chat:mainmainmain", "text": "Finished.", "id": "1"}]),
    );
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    held.keep("chat:mainmainmain", "Stretch!").unwrap();
    // Nothing answers there: a harness restarting.
    let gone = link_test_kit::net::HeldNumber::port();
    let endpoint = format!("http://127.0.0.1:{}", gone.port_number());
    let down = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &endpoint),
        "chat:mainmainmain".into(),
        held,
        true,
    );
    assert!(fake.runtime.block_on(down.handed()).is_err());
    let chat = chat_on(&fake, "chat:mainmainmain");
    // Handed over, and ended before it was shown.
    drop(fake.runtime.block_on(chat.handed()).unwrap());
    let done = fake.done.lock().unwrap().clone();
    assert!(!done.contains(&serde_json::json!({"done": ["1"]})));
    assert_eq!(handed(&fake, &chat), ["Stretch!", "Finished."]);
    let done = fake.done.lock().unwrap().clone();
    assert!(done.contains(&serde_json::json!({"done": ["1"]})));
    assert!(
        crate::chat::Held::at(&fake.dir.join("held.jsonl"))
            .take("chat:mainmainmain")
            .unwrap()
            .is_empty()
    );
}

/// A conversation says once that its harness can't be asked for what came
/// while its owner was away.
#[test]
fn a_harness_that_cant_be_asked_is_said_once() {
    let mut out = Vec::new();
    let mut said = None;
    let down = anyhow::anyhow!("nothing answers");
    for _ in 0..3 {
        crate::chat::say_unasked(&mut out, &down, &mut said).unwrap();
    }
    let out = String::from_utf8(out).unwrap();
    assert_eq!(out.matches("nothing answers").count(), 1, "{out}");
}

/// A `link` thread's answer kept for somewhere other than its chat (a
/// firing whose answer went nowhere) is the bridge's to send, never a
/// chat's to show.
#[test]
fn a_chat_leaves_an_answer_not_owed_to_it() {
    use link_connection_contract::AnswerTo;
    let fake = Fake::new(
        "chat-not-owed",
        serde_json::json!([{"thread": "chat:mainmainmain", "text": "Nobody's.", "id": "1"}]),
    );
    let owed = Owed {
        from: "schedule:abcdef123456".into(),
        hops: 1,
        answer: AnswerTo::Nowhere,
        standing: link_connection_contract::access::Standing::Owner,
        sent: false,
        number: None,
    };
    fake.way_in.owe("chat:mainmainmain", &owed).unwrap();
    let chat = chat_on(&fake, "chat:mainmainmain");
    assert!(handed(&fake, &chat).is_empty());
    fake.runtime.block_on(fake.way_in.recover()).unwrap();
    let done = fake.done.lock().unwrap().clone();
    assert_eq!(done.last().unwrap(), &serde_json::json!({"done": ["1"]}));
}

/// A harness that calls one tool, `run command ls`, then answers `test-ok`.
#[expect(
    clippy::disallowed_methods,
    reason = "the answer comes after the call is seen, as a model's does"
)]
fn calling_harness(runtime: &tokio::runtime::Runtime) -> String {
    use link_connection_contract::acp::fake::{self, Turn};
    runtime
        .block_on(fake::serve_script(
            |_| {
                Turn::Working(
                    vec![("task__run".into(), "run command ls".into())],
                    // The answer comes after the call is seen, as a model's does.
                    Box::pin(futures_util::stream::once(async {
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        "test-ok".to_string()
                    })),
                )
            },
            |_| Vec::new(),
            |_| {},
        ))
        .endpoint
}

/// Has a chat take one turn, with one tool call, under `activity`, its
/// words written to `screen`.
fn written_for_a_call(
    activity: link_connection_contract::policy::Activity,
    screen: &mut dyn crate::chat::Screen,
) {
    let fake = Fake::new("chat-call", serde_json::json!([]));
    let endpoint = calling_harness(&fake.runtime);
    let mut way_in = Fake::way_in_at(&fake.dir, &endpoint);
    way_in.endpoint.spec = Some(link_connection_contract::policy::Connection {
        activity: Some(activity),
        activity_mark: Some("›".into()),
        activity_separator: Some(": ".into()),
        ..Default::default()
    });
    let chat = crate::chat::Chat::with(
        way_in,
        "link:main".into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let said = fake
        .runtime
        .block_on(chat.turn("hello", screen, std::future::pending()))
        .unwrap();
    let crate::chat::Said::Answered(answer) = said else {
        panic!("{said:?}");
    };
    assert!(answer.ends_with("test-ok"), "{answer:?}");
}

/// `lnk agent chat send` piped to a program prints the answer alone under
/// Link's default activity (`replace`): a pipe can't take back a line
/// once it's written, so the call's line never goes to it. Kept lines
/// are the answer's log.
#[test]
fn a_piped_answer_is_the_answer_alone_where_calls_are_replaced() {
    use link_connection_contract::policy::Activity;
    let mut piped = Vec::new();
    written_for_a_call(Activity::Replace, &mut piped);
    assert_eq!(String::from_utf8(piped).unwrap(), "test-ok\n");
    let mut kept = Vec::new();
    written_for_a_call(Activity::Keep, &mut kept);
    assert_eq!(
        String::from_utf8(kept).unwrap(),
        "› run command ls\n\ntest-ok\n"
    );
}

/// A terminal shows each call above the answer as it's made, and the
/// finished answer then stands alone: what it wrote of the call is its
/// own to take back.
#[test]
fn a_terminal_shows_a_replaced_call_above_the_answer() {
    use link_connection_contract::policy::Activity;
    struct Terminal(Vec<u8>);
    impl std::io::Write for Terminal {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl crate::chat::Screen for Terminal {
        fn takes_back(&self) -> bool {
            true
        }
    }
    let mut terminal = Terminal(Vec::new());
    written_for_a_call(Activity::Replace, &mut terminal);
    assert_eq!(
        String::from_utf8(terminal.0).unwrap(),
        "› run command ls\n\ntest-ok\n"
    );
}

/// A script's `lnk agent chat send` reads nothing typed, so a question of
/// its turn is shown beside the answer with the command that answers it.
/// What else is held stays for a chat someone reads.
#[test]
fn a_scripts_message_shows_its_turns_question() {
    use link_interactions::{DomainId, approval::Effect, sources};
    struct Script(Vec<String>, tokio::sync::watch::Sender<usize>);
    impl std::io::Write for Script {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl crate::chat::Screen for Script {
        fn ask(&mut self, asked: &crate::chat::Asked) -> std::io::Result<()> {
            self.0.push(asked.text.clone());
            self.1.send_replace(self.0.len());
            Ok(())
        }
    }
    let fake = Fake::new("chat-script-asks", serde_json::json!([]));
    let mut way_in = Fake::way_in_at(
        &fake.dir,
        &super::stopping::slow_harness(&fake.runtime, Vec::new()),
    );
    way_in.endpoint.identity.agent = AGENT.into();
    let approvals = fake.dir.join("approvals");
    let questions = link_interactions::questions::Questions::of(&approvals, AGENT).unwrap();
    let minutes = std::time::Duration::from_secs(600);
    let question = sources::question(
        sources::requester("webhook", "service:m1a2i3n4s5v6", "deploys").unwrap(),
        sources::owner(),
        DomainId::new("external.consent").unwrap(),
        sources::confirmation("send".into(), "Send it?".into(), "send".into(), minutes),
        Effect::ReplyOnly,
        None,
        link_interactions::now(),
    );
    let code = questions.post(question.unwrap()).unwrap();
    let thread = "chat:mainmainmain";
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    held.keep(thread, "Stretch now.").unwrap();
    held.keep(thread, &format!("Send it?\nReply {code}"))
        .unwrap();
    let chat = crate::chat::Chat::with(way_in, thread.into(), held, true);
    let (shown, seen) = tokio::sync::watch::channel(0);
    let mut script = Script(Vec::new(), shown);
    let said = fake.runtime.block_on(async {
        let stop = link_test_kit::eventually_async(
            "the question is shown",
            std::time::Duration::from_secs(5),
            || *seen.borrow() > 0,
        );
        chat.turn("slow", &mut script, stop).await
    });
    let said = said.unwrap();
    assert!(matches!(said, crate::chat::Said::Stopped(_)), "{said:?}");
    let [question, ..] = &script.0[..] else {
        panic!("{:?}", script.0);
    };
    assert!(question.contains(&code), "{question}");
    let command = format!("lnk agent question list {code} --agent main --reply yes");
    assert!(question.contains(&command), "{question}");
    assert_eq!(handed(&fake, &chat), ["Stretch now."]);
}
