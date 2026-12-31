use super::*;
use link_interactions::stops::Change;

use super::work::{PARENT, change, stops_of};

impl WayIn {
    /// Sends `text`, the answer in `thread`, where `owed` says, and
    /// `for_chat`, if any, to the thread's chat too where that's elsewhere:
    /// kept until it went to each. Said where it couldn't.
    pub(super) async fn answer_received(
        &self,
        thread: &str,
        owed: &Owed,
        text: &str,
        receipts: &[String],
        for_chat: Option<&str>,
    ) -> anyhow::Result<()> {
        let kept = self.keep_received(thread, owed, text, receipts, for_chat, None)?;
        self.send_pending(&kept).await
    }
}

#[test]
fn a_child_result_survives_a_disconnected_parent_and_keeps_its_original_destination() {
    let mut fake = Fake::new("child-outbox", serde_json::json!([]));
    let endpoint = std::mem::take(&mut fake.way_in.endpoint.endpoint);
    let owed = Owed {
        from: "task:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Thread("telegram:42".into()),
        ..Owed::default()
    };
    assert!(
        fake.runtime
            .block_on(fake.way_in.answer_received(
                "task-a1b2c3d4e5f6",
                &owed,
                "A measured result",
                &["task-a1b2c3d4e5f6/3".into()],
                None
            ))
            .is_err()
    );
    assert!(fake.asked.lock().unwrap().is_empty());
    fake.way_in
        .owe(
            "task-a1b2c3d4e5f6",
            &Owed {
                answer: link_connection_contract::AnswerTo::Thread("telegram:99".into()),
                ..owed.clone()
            },
        )
        .unwrap();
    fake.way_in.endpoint.endpoint = endpoint;
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    link_test_kit::wait::eventually("parent answer delivered", Duration::from_secs(10), || {
        (fake.sent().len() == 1).then_some(())
    });
    assert_eq!(
        fake.asked.lock().unwrap().as_slice(),
        &[asked(
            "telegram:42",
            "task:a1b2c3d4e5f6",
            "1",
            "A measured result"
        )]
    );
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    assert_eq!(fake.asked.lock().unwrap().len(), 1);
    assert_eq!(fake.sent()[0].0, "42");
}

/// A subagent's answer waits while its conversation is paused, and goes
/// once it's resumed.
#[test]
fn a_paused_childs_result_waits_for_its_resume() {
    let fake = Fake::new("child-outbox-pause", serde_json::json!([]));
    let paused = change(&fake, CHILD, Change::Pause);
    let owed = owed(paused);
    let receipts = ["task/3".to_string()];
    let answered = fake
        .way_in
        .answer_received(CHILD, &owed, "A result", &receipts, None);
    fake.runtime.block_on(answered).unwrap();
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    assert_eq!(pending(&fake), 1);
    assert!(fake.asked.lock().unwrap().is_empty());
    change(&fake, CHILD, Change::Resume);
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    assert_eq!(fake.wait_sent(1)[0].1, "On A result");
    // Its parent's reply waits there too, until just after it's sent.
    link_test_kit::wait::eventually("no answer waits", Duration::from_secs(10), || {
        (pending(&fake) == 0).then_some(())
    });
}

/// A subagent deleted with its answer still waiting sends nothing, then or
/// when the answer comes again.
#[test]
fn a_deleted_childs_result_never_goes() {
    let fake = Fake::new("child-outbox-delete", serde_json::json!([]));
    let paused = change(&fake, CHILD, Change::Pause);
    let owed = owed(paused);
    fake.way_in.owe(CHILD, &owed).unwrap();
    let receipts = ["task/3".to_string()];
    let answer = || {
        fake.way_in
            .answer_received(CHILD, &owed, "Private result", &receipts, None)
    };
    fake.runtime.block_on(answer()).unwrap();
    assert_eq!(pending(&fake), 1);
    let asked = change(&fake, CHILD, Change::Delete);
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    assert_eq!(pending(&fake), 0);
    stops_of(&fake).deleted(CHILD, asked).unwrap();
    fake.runtime.block_on(answer()).unwrap();
    assert_eq!(pending(&fake), 0);
    assert!(fake.asked.lock().unwrap().is_empty());
    assert!(fake.sent().is_empty());
}

const CHILD: &str = "task-a1b2c3d4e5f6";

fn owed(number: link_connection_contract::Number) -> Owed {
    Owed {
        from: "task:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Thread("telegram:42".into()),
        number: Some(number),
        ..Owed::default()
    }
}

fn pending(fake: &Fake) -> usize {
    std::fs::read_dir(fake.way_in.owed.join("pending"))
        .unwrap()
        .count()
}

/// How many answers wait in `owed`.
fn waiting(owed: &std::path::Path) -> usize {
    std::fs::read_dir(owed.join("pending")).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|e| e == "json"))
            .count()
    })
}

/// An answer that waits is sent on every harness, one that keeps no
/// finished turns to be asked for (`recover`) too.
#[test]
fn a_waiting_answer_goes_on_a_harness_that_recovers_nothing() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let mut agent = crate::settings::tests::blank("main");
    agent.save().unwrap();
    let plan = Plan {
        from: true,
        recover: false,
        ..Plan::default()
    };
    let way_in = WayIn::new(&agent, &plan);
    let owed = Owed {
        from: "schedule:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Connection("cli".into()),
        ..Owed::default()
    };
    way_in
        .keep_received("schedule-a1b2c3d4e5f6", &owed, "Done.", &[], None, None)
        .unwrap();
    assert_eq!(waiting(&way_in.owed), 1);
    let carrying = carry(&agent, &plan, None, true);
    let sent = link_test_kit::within("the answer to go", Duration::from_secs(20), || {
        (waiting(&way_in.owed) == 0).then_some(())
    });
    carrying.stop();
    sent.unwrap();
}

/// An answer another harness finished, with a receipt it kept, is sent too
/// once the agent runs on one that recovers nothing and knows no receipt.
#[test]
fn a_waiting_answer_with_a_receipt_goes_on_a_harness_that_recovers_nothing() {
    if !crate::settings::tests::own_config() {
        return;
    }
    let mut agent = crate::settings::tests::blank("main");
    agent.save().unwrap();
    let plan = Plan {
        from: true,
        recover: false,
        ..Plan::default()
    };
    let way_in = WayIn::new(&agent, &plan);
    let owed = Owed {
        from: "schedule:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Connection("cli".into()),
        ..Owed::default()
    };
    way_in
        .keep_received(
            "schedule-a1b2c3d4e5f6",
            &owed,
            "Done.",
            &["turn/1".into()],
            None,
            None,
        )
        .unwrap();
    let carrying = carry(&agent, &plan, None, true);
    let sent = link_test_kit::within("the answer to go", Duration::from_secs(20), || {
        (waiting(&way_in.owed) == 0).then_some(())
    });
    carrying.stop();
    sent.unwrap();
}

/// An answer whose chat can't be reached arrives once it can, asked for by
/// nobody.
#[test]
fn a_waiting_answer_arrives_once_its_chat_is_back() {
    let fake = Fake::new("outbox-back", serde_json::json!([]));
    let program = fake.dir.join("lnk-fake");
    let works = std::fs::read(&program).unwrap();
    link_test_kit::write_program(&program, "#!/bin/sh\ncat > /dev/null\nexit 1\n").unwrap();
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| fake.way_in.send_waiting(&stop));
        let owed = Owed {
            from: "schedule:a1b2c3d4e5f6".into(),
            answer: link_connection_contract::AnswerTo::Chat,
            ..Owed::default()
        };
        let kept = fake.runtime.block_on(fake.way_in.answer_kept(
            "telegram:42",
            &owed,
            "Done.",
            &[],
            None,
            None,
        ));
        let waits = waiting(&fake.way_in.owed);
        link_test_kit::write_program(&program, works).unwrap();
        let sent = link_test_kit::within("the answer to arrive", Duration::from_secs(20), || {
            (fake.sent().len() == 1).then_some(())
        });
        stop.store(true, Ordering::Relaxed);
        kept.unwrap();
        assert_eq!(waits, 1);
        sent.unwrap();
    });
    assert_eq!(waiting(&fake.way_in.owed), 0);
    assert_eq!(fake.sent()[0].0, "42");
}

/// Answers to one chat that wait go in the order they were kept.
#[test]
fn answers_that_wait_go_in_the_order_they_were_kept() {
    let fake = Fake::new("outbox-order", serde_json::json!([]));
    let owed = Owed {
        from: "schedule:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Chat,
        ..Owed::default()
    };
    let kept: Vec<String> = (0..8).map(|n| format!("Answer {n}.")).collect();
    for text in &kept {
        fake.way_in
            .keep_received("telegram:42", &owed, text, &[], None, None)
            .unwrap();
    }
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    let went: Vec<String> = fake.sent().into_iter().map(|(_, text)| text).collect();
    assert_eq!(went, kept);
}

/// An answer that went goes once, though its harness can't be told so yet:
/// tried again, only that is.
#[test]
fn an_answer_that_went_is_never_sent_again() {
    let fake = Fake::new("outbox-once", serde_json::json!([]));
    // Its harness ended: nothing listens on its socket.
    let gone = fake.dir.join("gone.sock");
    let way_in = Fake::way_in_at(&fake.dir, &format!("unix:{}", gone.display()));
    let owed = Owed {
        from: "telegram:42".into(),
        answer: link_connection_contract::AnswerTo::Chat,
        ..Owed::default()
    };
    way_in
        .keep_received(
            "telegram:42",
            &owed,
            "Done.",
            &["turn/1".into()],
            None,
            None,
        )
        .unwrap();
    for _ in 0..3 {
        fake.runtime.block_on(way_in.retry_answers()).unwrap();
        assert_eq!(waiting(&way_in.owed), 1, "its harness isn't told yet");
    }
    assert_eq!(fake.sent().len(), 1, "{:?}", fake.sent());
}

/// A subagent's answer its parent took, what fails right after never
/// loses the parent's reply, on a harness that keeps none for later.
#[test]
fn a_parents_reply_survives_a_failure_after_the_send() {
    use link_connection_contract::acp::fake;
    let fake = Fake::new("outbox-parent", serde_json::json!([]));
    let mut way_in = Fake::way_in_at(&fake.dir, "");
    way_in.recovers = false;
    let owed = Owed {
        from: "task:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Thread("telegram:42".into()),
        ..Owed::default()
    };
    let kept = way_in
        .keep_received("task-a1b2c3d4e5f6", &owed, "Measured.", &[], None, None)
        .unwrap();
    // As the parent takes it, the answer can't be marked sent any more.
    let file = way_in
        .owed
        .join("pending")
        .join(crate::bridge::outbox::file_of(&kept));
    let harness = fake.runtime.block_on(fake::serve_seen(
        |text| format!("On {text}"),
        Vec::new(),
        move |seen| {
            if matches!(seen, fake::Seen::Prompted(_)) {
                std::fs::remove_file(&file).unwrap();
                std::fs::create_dir(&file).unwrap();
            }
        },
    ));
    way_in.endpoint.endpoint = harness.endpoint;
    fake.runtime.block_on(way_in.retry_answers()).unwrap();
    assert_eq!(
        fake.wait_sent(1),
        [("42".to_string(), "On Measured.".to_string())]
    );
}

/// An answer to a person kept while a schedule that answers elsewhere has
/// the conversation: it goes to the person's chat, and the schedule's own
/// destination stays for its own answer. One that read both goes to both.
#[test]
fn a_kept_answer_to_a_person_goes_to_their_chat_whatever_fires_since() {
    let schedule = "schedule:a1b2c3d4e5f6";
    let kept = |seq: u64, from: Option<&str>| {
        serde_json::json!({
            "thread": "telegram:42", "id": format!("telegram:42/{seq}"),
            "text": format!("Answer {seq}"), "for_chat": true, "from": from,
        })
    };
    let to = |chat: &str, text: &str| (chat.to_string(), text.to_string());
    for (from, sent) in [
        (None, vec![to("42", "Answer 3")]),
        (
            Some(schedule),
            vec![to("42", "Answer 3"), to("77", "Answer 3")],
        ),
    ] {
        let fake = Fake::new("kept-person", serde_json::json!([kept(3, from)]));
        let owed = Owed {
            from: schedule.into(),
            answer: link_connection_contract::AnswerTo::Thread("telegram:77".into()),
            ..Owed::default()
        };
        fake.way_in.owe("telegram:42", &owed).unwrap();
        fake.runtime.block_on(fake.way_in.recover()).unwrap();
        // The thread it goes to answers it in its own chat.
        link_test_kit::wait::eventually("each sent", Duration::from_secs(10), || {
            (fake.sent().len() == sent.len()).then_some(())
        });
        let now = fake.way_in.owed("telegram:42");
        match from {
            None => {
                assert_eq!(fake.sent(), sent);
                assert_eq!(now, owed, "the schedule's own is still owed");
            }
            Some(_) => {
                assert_eq!(fake.sent()[0], sent[0]);
                assert_eq!(fake.sent()[1].0, "77");
                assert_ne!(now, owed, "it went");
            }
        }
    }
}

/// An answer its chat is shown as a person's goes nowhere where the
/// schedule it answers too goes to that chat, and to the schedule's own
/// place alone where that's elsewhere: let go of either way.
#[test]
fn a_kept_answer_its_chat_is_shown_already_never_goes_there() {
    use link_connection_contract::AnswerTo;
    let schedule = "schedule:a1b2c3d4e5f6";
    let kept = serde_json::json!([{
        "thread": "telegram:42", "id": "telegram:42/3/firing",
        "text": "Answer 3", "along": true, "from": schedule,
    }]);
    for (answer, sent) in [
        (AnswerTo::Chat, vec![]),
        (AnswerTo::Thread("telegram:77".into()), vec!["77"]),
    ] {
        let fake = Fake::new("kept-along", kept.clone());
        let owed = Owed {
            from: schedule.into(),
            answer,
            ..Owed::default()
        };
        fake.way_in.owe("telegram:42", &owed).unwrap();
        fake.runtime.block_on(fake.way_in.recover()).unwrap();
        // The thread it goes to answers it in its own chat.
        link_test_kit::wait::eventually("each sent", Duration::from_secs(10), || {
            (fake.sent().len() >= sent.len()).then_some(())
        });
        let chats: Vec<String> = fake.sent().into_iter().map(|(chat, _)| chat).collect();
        assert_eq!(chats, sent);
        let done = serde_json::json!({"done": ["telegram:42/3/firing"]});
        assert!(fake.done.lock().unwrap().contains(&done));
        assert_ne!(fake.way_in.owed("telegram:42"), owed, "it's paid");
    }
}

/// An answer owed to a chat and to a place that keeps failing goes to the
/// chat once, however often the bridge looks.
#[test]
fn an_answer_whose_other_place_fails_goes_to_its_chat_once() {
    let schedule = "schedule:a1b2c3d4e5f6";
    let kept = serde_json::json!([{
        "thread": "telegram:42", "id": "telegram:42/3",
        "text": "Answer 3", "for_chat": true, "from": schedule,
    }]);
    let fake = Fake::new("kept-failing", kept);
    let owed = Owed {
        from: schedule.into(),
        answer: link_connection_contract::AnswerTo::OwnerThread("telegram:99".into()),
        ..Owed::default()
    };
    fake.way_in.owe("telegram:42", &owed).unwrap();
    for _ in 0..4 {
        fake.runtime.block_on(fake.way_in.recover()).unwrap();
    }
    let to_chat = fake.sent().iter().filter(|(chat, _)| chat == "42").count();
    assert_eq!(to_chat, 1, "{:?}", fake.sent());
    let done = fake.done.lock().unwrap().clone();
    assert!(done.iter().all(|asked| asked["done"].is_null()), "{done:?}");
}

/// A schedule's two answers, its own and one its chat is shown already,
/// kept while its bridge was away: both go where it answers, though the
/// first to go is what's owed there.
#[test]
fn each_kept_answer_goes_where_its_schedule_answers() {
    let schedule = "schedule:a1b2c3d4e5f6";
    let kept = serde_json::json!([
        {"thread": "telegram:42", "id": "telegram:42/3", "text": "Answer 1", "from": schedule},
        {"thread": "telegram:42", "id": "telegram:42/6/firing", "text": "Answer 2",
         "along": true, "from": schedule},
    ]);
    let fake = Fake::new("kept-both", kept);
    let owed = Owed {
        from: schedule.into(),
        answer: link_connection_contract::AnswerTo::Thread("telegram:77".into()),
        ..Owed::default()
    };
    fake.way_in.owe("telegram:42", &owed).unwrap();
    fake.runtime.block_on(fake.way_in.recover()).unwrap();
    link_test_kit::wait::eventually("both sent", Duration::from_secs(10), || {
        (fake.asked.lock().unwrap().len() == 2).then_some(())
    });
    let to = |text: &str| asked("telegram:77", schedule, "1", text);
    assert_eq!(
        *fake.asked.lock().unwrap(),
        [to("Answer 1"), to("Answer 2")]
    );
}

/// An answer its chat is said to be shown already, once another message has
/// the conversation's place: where it was to go isn't known, so it's sent
/// to the chat rather than nowhere.
#[test]
fn an_answer_whose_place_is_gone_goes_to_its_chat() {
    let kept = serde_json::json!([{
        "thread": "telegram:42", "id": "telegram:42/3/firing",
        "text": "Answer 3", "along": true, "from": "schedule:a1b2c3d4e5f6",
    }]);
    let fake = Fake::new("kept-replaced", kept);
    let owed = Owed {
        from: "schedule:0f0f0f0f0f0f".into(),
        ..Owed::default()
    };
    fake.way_in.owe("telegram:42", &owed).unwrap();
    fake.runtime.block_on(fake.way_in.recover()).unwrap();
    assert_eq!(fake.sent(), [("42".to_string(), "Answer 3".to_string())]);
    assert_eq!(fake.way_in.owed("telegram:42"), owed, "the other's is owed");
}

/// A reply that held two answers waits for a place that fails: the harness
/// still keeps each, and neither is sent by itself meanwhile.
#[test]
fn a_reply_that_waits_is_never_sent_in_parts() {
    let schedule = "schedule:a1b2c3d4e5f6";
    let (own, along) = ("telegram:42/3", "telegram:42/6/firing");
    let kept = serde_json::json!([
        {"thread": "telegram:42", "id": own, "text": "Answer 1", "from": schedule},
        {"thread": "telegram:42", "id": along, "text": "Answer 2", "along": true, "from": schedule},
    ]);
    let fake = Fake::new("kept-reply", kept);
    let owed = Owed {
        from: schedule.into(),
        answer: link_connection_contract::AnswerTo::OwnerThread("telegram:99".into()),
        ..Owed::default()
    };
    fake.way_in.owe("telegram:42", &owed).unwrap();
    let receipts = [own.to_string(), along.to_string()];
    let reply = "Answer 1\n\nAnswer 2";
    let sending = fake
        .way_in
        .answer_received("telegram:42", &owed, reply, &receipts, None);
    assert!(fake.runtime.block_on(sending).is_err());
    let waiting = || {
        std::fs::read_dir(fake.way_in.owed.join("pending"))
            .unwrap()
            .count()
    };
    let files = waiting();
    for _ in 0..3 {
        fake.runtime.block_on(fake.way_in.recover()).unwrap();
    }
    assert!(fake.sent().is_empty(), "{:?}", fake.sent());
    assert_eq!(waiting(), files);
    assert_eq!(fake.way_in.owed("telegram:42"), owed);
}

/// A file among the answers waiting that isn't one is put aside, once: the
/// rest still go, and so does what the harness keeps.
#[test]
fn an_answer_that_cant_be_read_holds_up_no_other() {
    let kept = serde_json::json!([{
        "thread": "telegram:42", "id": "telegram:42/3", "text": "Kept", "for_chat": true,
    }]);
    let fake = Fake::new("kept-unreadable", kept);
    let owed = WayIn::owed_to_chat("telegram:43");
    let receipts = ["telegram:43/3".to_string()];
    fake.way_in
        .keep_received("telegram:43", &owed, "Waiting", &receipts, None, None)
        .unwrap();
    let pending = fake.way_in.owed.join("pending");
    std::fs::write(pending.join("0.json"), r#"{"receipt": "telegram:41/3"}"#).unwrap();
    fake.runtime.block_on(fake.way_in.recover()).unwrap();
    let to = |chat: &str, text: &str| (chat.to_string(), text.to_string());
    assert_eq!(fake.sent(), [to("43", "Waiting"), to("42", "Kept")]);
    let left = || -> Vec<_> {
        let entries = std::fs::read_dir(&pending).unwrap();
        entries.map(|e| e.unwrap().file_name()).collect()
    };
    assert_eq!(left(), ["0.json.unreadable"]);
}

/// Deleting a conversation takes every answer of it waiting to go, one that
/// can't be read too, put aside or not yet; another conversation's stay.
#[test]
fn deleting_a_conversation_takes_its_answers_that_cant_be_read() {
    let fake = Fake::new("delete-unreadable", serde_json::json!([]));
    let pending = fake.way_in.owed.join("pending");
    let files = || -> std::collections::BTreeSet<std::path::PathBuf> {
        let entries = std::fs::read_dir(&pending).unwrap();
        entries.map(|e| e.unwrap().path()).collect()
    };
    let keep = |thread: &str, receipt: &str| {
        let before = files();
        let owed = WayIn::owed_to_chat(thread);
        let receipts = [receipt.to_string()];
        fake.way_in
            .keep_received(thread, &owed, "What was said", &receipts, None, None)
            .unwrap();
        files().difference(&before).next().unwrap().clone()
    };
    std::fs::create_dir_all(&pending).unwrap();
    let spoil =
        |file: &std::path::Path| std::fs::write(file, "{\"text\": \"What was said").unwrap();
    spoil(&keep("telegram:42", "telegram:42/3"));
    let others = keep("telegram:43", "telegram:43/3");
    spoil(&others);
    fake.way_in.waiting_receipts().unwrap();
    assert!(
        files()
            .iter()
            .all(|f| f.extension().unwrap() == "unreadable")
    );
    spoil(&keep("telegram:42", "telegram:42/6"));
    keep("telegram:42", "telegram:42/9");
    let asked = change(&fake, "telegram:42", Change::Delete);
    stops_of(&fake).deleted("telegram:42", asked).unwrap();
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    let mut aside = others.into_os_string();
    aside.push(".unreadable");
    let mut stays = std::collections::BTreeSet::from([std::path::PathBuf::from(aside)]);
    assert_eq!(files(), stays);
    // One of the conversation begun again since stays.
    let since = keep("telegram:42", "telegram:42/12");
    spoil(&since);
    fake.way_in.waiting_receipts().unwrap();
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
    let mut since = since.into_os_string();
    since.push(".unreadable");
    stays.insert(since.into());
    assert_eq!(files(), stays);
}

/// A reply owed to a place and to its chat is written down whole at once,
/// so a bridge that stops there has all of it or none, and its harness's
/// copies of it are never sent beside.
#[test]
fn a_reply_for_two_places_is_written_down_at_once() {
    let schedule = "schedule:a1b2c3d4e5f6";
    let kept = |seq: u64| {
        serde_json::json!({
            "thread": "telegram:42", "id": format!("telegram:42/{seq}"),
            "text": format!("Answer {seq}"), "for_chat": true, "from": schedule,
        })
    };
    let fake = Fake::new("kept-at-once", serde_json::json!([kept(3), kept(6)]));
    let owed = Owed {
        from: schedule.into(),
        answer: link_connection_contract::AnswerTo::OwnerThread("telegram:99".into()),
        ..Owed::default()
    };
    fake.way_in.owe("telegram:42", &owed).unwrap();
    let receipts = ["telegram:42/3".to_string(), "telegram:42/6".to_string()];
    let reply = "Answer 3\n\nAnswer 6";
    fake.way_in
        .keep_received("telegram:42", &owed, reply, &receipts, Some(reply), None)
        .unwrap();
    let pending = std::fs::read_dir(fake.way_in.owed.join("pending")).unwrap();
    assert_eq!(pending.count(), 1);
    for _ in 0..3 {
        fake.runtime.block_on(fake.way_in.recover()).unwrap();
    }
    assert_eq!(fake.sent(), [("42".to_string(), reply.to_string())]);
}

/// A reply whose chat can't be reached goes to its other place, once, and
/// waits for the chat alone.
#[test]
fn an_answer_whose_chat_fails_goes_to_its_other_place_once() {
    let schedule = "schedule:a1b2c3d4e5f6";
    let fake = Fake::new("kept-chat-down", serde_json::json!([]));
    let owed = Owed {
        from: schedule.into(),
        answer: link_connection_contract::AnswerTo::OwnerThread("telegram:77".into()),
        ..Owed::default()
    };
    fake.way_in.owe("telegram:99", &owed).unwrap();
    let receipts = ["telegram:99/3".to_string()];
    let sending =
        fake.way_in
            .answer_received("telegram:99", &owed, "Answer", &receipts, Some("Answer"));
    assert!(fake.runtime.block_on(sending).is_err());
    for _ in 0..3 {
        fake.runtime.block_on(fake.way_in.recover()).unwrap();
    }
    assert_eq!(fake.sent(), [("77".to_string(), "Answer".to_string())]);
    let pending = std::fs::read_dir(fake.way_in.owed.join("pending")).unwrap();
    assert_eq!(pending.count(), 1);
}

/// What a harness keeps of a reply its bridge waits for is that reply's to
/// send: a look by another of the bridge's threads leaves it.
#[test]
fn a_look_leaves_the_answers_of_a_reply_waited_for() {
    let kept = serde_json::json!([{
        "thread": "telegram:42", "id": "telegram:42/3", "text": "Kept", "for_chat": true,
    }]);
    let fake = Fake::new("kept-waited", kept);
    let looking = fake.way_in.sharing();
    let firing = link_connection_contract::Firing {
        parent: None,
        delivery: None,
        occurrence: None,
        model: None,
        thread: "telegram:42".into(),
        from: "schedule:a1b2c3d4e5f6".into(),
        text: "Report".into(),
        answer: link_connection_contract::AnswerTo::Chat,
        hops: 0,
        tools: None,
        standing: link_connection_contract::access::Standing::Owner,
        ..Default::default()
    };
    let taken = fake.runtime.block_on(fake.way_in.take(firing)).unwrap();
    fake.runtime.block_on(looking.recover()).unwrap();
    assert!(fake.sent().is_empty(), "{:?}", fake.sent());
    fake.runtime.block_on(fake.way_in.finish(taken)).unwrap();
    let to = |text: &str| ("42".to_string(), text.to_string());
    assert_eq!(fake.sent(), [to("On Report")]);
    // One still kept once the reply went is nobody's else.
    fake.runtime.block_on(looking.recover()).unwrap();
    assert_eq!(fake.sent(), [to("On Report"), to("Kept")]);
}

/// What `fake` handed its chats: how often, and what waits of it.
fn tries(fake: &Fake) -> (usize, Vec<serde_json::Value>) {
    let attempts = std::fs::read_to_string(fake.dir.join("attempts")).unwrap_or_default();
    let waits = std::fs::read_dir(fake.way_in.owed.join("pending")).unwrap();
    let waits = waits.map(|file| std::fs::read(file.unwrap().path()).unwrap());
    let waits = waits.map(|kept| serde_json::from_slice(&kept).unwrap());
    (attempts.lines().count(), waits.collect())
}

/// Sends an answer to telegram's `chat`, or tries to.
fn answers(fake: &Fake, chat: &str) {
    let thread = format!("telegram:{chat}");
    let owed = WayIn::owed_to_chat(&thread);
    let answer = (fake.way_in).answer_kept(&thread, &owed, "Long", &[], None, None);
    fake.runtime.block_on(answer).unwrap();
}

fn retry(fake: &Fake) {
    fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
}

/// An answer its chat refuses for good is let go of, not tried for ever, and
/// its owner is told.
#[test]
fn an_answer_refused_for_good_ends() {
    let fake = Fake::new("outbox-refused", serde_json::json!([]));
    std::fs::write(fake.dir.join("owner"), r#"["42"]"#).unwrap();
    answers(&fake, "97");
    retry(&fake);
    assert_eq!(tries(&fake).1, [""; 0]);
    let sent = fake.sent();
    let [(chat, said)] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(chat, "42");
    assert!(said.contains("telegram:97"), "{said}");
}

/// An answer of several messages goes on from the first that isn't there.
#[test]
fn a_long_answer_goes_on_from_the_part_that_did_not_go() {
    let fake = Fake::new("outbox-parts", serde_json::json!([]));
    answers(&fake, "96");
    assert_eq!(tries(&fake).1.len(), 1);
    retry(&fake);
    assert_eq!(tries(&fake), (2, Vec::new()));
    let sent = std::fs::read(fake.dir.join("sent-0.json")).unwrap();
    let sent: serde_json::Value = serde_json::from_slice(&sent).unwrap();
    assert_eq!(sent["sent"], 1, "{sent}");
}

/// An answer that can't go is tried for a week of hours: those nothing ran
/// in aren't counted.
#[test]
fn an_answer_that_can_not_go_ends_after_a_week() {
    let fake = Fake::new("outbox-week", serde_json::json!([]));
    answers(&fake, "99");
    let waits = std::fs::read_dir(fake.way_in.owed.join("pending")).unwrap();
    let path = waits.map(|file| file.unwrap().path()).next().unwrap();
    let mut kept = tries(&fake).1.remove(0);
    assert_eq!(kept["unsent"]["hours"], 1);
    let week = link_connection_contract::constants::UNSENT_HOURS;
    for (hours, waits) in [(1, 1), (week - 1, 1), (week, 0)] {
        kept["unsent"] = serde_json::json!({"hours": hours, "last": 0});
        std::fs::write(&path, kept.to_string()).unwrap();
        retry(&fake);
        assert_eq!(tries(&fake).1.len(), waits, "{hours}");
    }
}

/// One of the owner's chats that can't be reached keeps an answer from none
/// of the others, which have it once.
#[test]
fn a_chat_that_is_down_holds_up_no_other() {
    let fake = Fake::new("outbox-several", serde_json::json!([]));
    std::fs::write(fake.dir.join("owner"), r#"["99", "42"]"#).unwrap();
    let owed = Owed {
        answer: link_connection_contract::AnswerTo::Connection("telegram".into()),
        ..Owed::default()
    };
    let answer = (fake.way_in).answer_kept("daily", &owed, "The news", &[], None, None);
    fake.runtime.block_on(answer).unwrap();
    retry(&fake);
    assert_eq!(fake.sent(), [("42".to_string(), "The news".to_string())]);
    assert_eq!(tries(&fake).1.len(), 1, "the other still waits");
}

/// A subagent's answer whose parent then can't answer isn't lost in
/// silence: the parent's chat hears that it couldn't.
#[test]
fn a_parent_that_fails_on_a_childs_result_says_so() {
    use link_connection_contract::acp::fake;
    let mut fake = Fake::new("outbox-parent", serde_json::json!([]));
    let failed: link_connection_contract::acp::Failed =
        serde_json::from_value(serde_json::json!({"why": "402", "refusal": {"kind": "no_credit"}}))
            .unwrap();
    let refused =
        move |_: &fake::Prompted| fake::Turn::Refused(Vec::new(), "402".into(), failed.clone());
    let said = parents(&mut fake, refused);
    assert!(
        said.contains("couldn't") || said.contains("can't"),
        "{said}"
    );
}

/// Nor is one whose parent's harness only keeps it, until its owner writes.
#[test]
fn a_parent_whose_turn_waits_on_a_childs_result_says_so() {
    use link_connection_contract::acp::{NotStarted, fake};
    use link_interactions::stops::Holds;
    for (why, says) in [
        (NotStarted::Unsettled, "waits until the owner writes here"),
        (NotStarted::Kept(Holds::Paused), "/work resume"),
    ] {
        let mut fake = Fake::new("outbox-parent-waits", serde_json::json!([]));
        let waits = move |_: &fake::Prompted| fake::Turn::NotStarted(why.clone());
        let said = parents(&mut fake, waits);
        assert!(said.contains(says), "{said}");
    }
}

/// What the chat of a child's parent is told once its result came, whose
/// harness answers it as `turn` says.
fn parents(
    fake: &mut Fake,
    turn: impl Fn(
        &link_connection_contract::acp::fake::Prompted,
    ) -> link_connection_contract::acp::fake::Turn
    + Send
    + Sync
    + 'static,
) -> String {
    use link_connection_contract::acp::fake::serve_script;
    let harness = serve_script(turn, |_| Vec::new(), |_| {});
    let harness = fake.runtime.block_on(harness);
    fake.way_in.endpoint.endpoint = harness.endpoint.clone();
    let owed = Owed {
        from: "task:a1b2c3d4e5f6".into(),
        answer: link_connection_contract::AnswerTo::Thread("telegram:42".into()),
        ..Owed::default()
    };
    let answer = (fake.way_in).answer_kept(CHILD, &owed, "A result", &[], None, None);
    fake.runtime.block_on(answer).unwrap();
    let said = fake.wait_sent(1);
    assert_eq!(said[0].0, "42");
    said[0].1.clone()
}

/// An answer its harness hands over once is kept here before anything else
/// is looked at: neither a pause nor stops that can't be read lose it.
#[test]
fn an_answer_handed_over_once_is_kept_whatever_holds_it() {
    for broken in [false, true] {
        let name = format!("handed-once-{broken}");
        let once = serde_json::json!([{"thread": PARENT, "text": "Done."}]);
        let fake = Fake::new(&name, once);
        change(&fake, PARENT, Change::Pause);
        let stops = fake.dir.join("approvals").join(AGENT).join("stops");
        let away = fake.dir.join("away");
        if broken {
            std::fs::rename(&stops, &away).unwrap();
            std::fs::write(&stops, "no folder").unwrap();
        }
        // What can't be read is said, and the rest goes on.
        let looked = fake.runtime.block_on(fake.way_in.recover());
        assert!(looked.is_ok(), "{looked:?}");
        assert_eq!((pending(&fake), fake.sent().len()), (1, 0), "{broken}");
        if broken {
            std::fs::remove_file(&stops).unwrap();
            std::fs::rename(&away, &stops).unwrap();
        }
        change(&fake, PARENT, Change::Resume);
        fake.runtime.block_on(fake.way_in.retry_answers()).unwrap();
        assert_eq!(fake.wait_sent(1)[0].1, "Done.");
        assert_eq!(pending(&fake), 0);
    }
}
