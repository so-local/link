//! A summary after an answer, with a message sent while the model writes
//! it.

use super::*;
use link_harness::turn::{Asked, Telling};

/// A message sent while the turn summarizes after its answer: the summary
/// the model answered is kept, asked once, and the message is answered
/// next.
#[tokio::test(flavor = "multi_thread")]
async fn a_summary_answered_while_a_message_is_steered_in_is_kept() {
    let world = world_paused("steered", "", vec![], 600, common::Hold::Until).await;
    let let_go = &world.asked.stand_in;
    let thread = Thread::new("telegram:42").unwrap();
    let folder = world.folder("telegram-42");
    let say = |n: usize| event::Event::user(&format!("Message {n}: {}", "word ".repeat(80)));
    let_go.let_go();
    // Message 5 is the first whose turn compacts.
    for n in 1..=4 {
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        world
            .harness
            .ask(&world.agent, &thread, say(n), pieces, None)
            .await
            .unwrap();
    }
    assert!(summaries(&folder).is_empty());
    // Its answer let go, its summary held.
    let before = world.asked().len();
    let_go.let_go_only(before + 1);
    let (pieces, _heard) = tokio::sync::mpsc::channel(64);
    let turn = world
        .harness
        .ask(&world.agent, &thread, say(5), pieces, None);
    let steer = async {
        link_test_kit::wait::eventually_async(
            "message 5's summary asked",
            std::time::Duration::from_secs(10),
            || world.asked().get(before + 1).is_some_and(summarizing),
        )
        .await;
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let steered = world
            .harness
            .ask(&world.agent, &thread, say(6), pieces, None);
        let admitted = async {
            link_test_kit::wait::eventually_async(
                "message 6 kept",
                std::time::Duration::from_secs(10),
                || {
                    let events = world.harness.events(&world.agent, &thread).unwrap();
                    events.iter().any(|e| e.text.starts_with("Message 6:"))
                },
            )
            .await;
            let_go.let_go();
        };
        let (steered, ()) = tokio::join!(steered, admitted);
        steered.unwrap()
    };
    let (answered, steered) = tokio::join!(turn, steer);
    // It waits for a turn of its own, which answers it.
    let Asked::Answered(steered) = steered else {
        panic!("message 6 wasn't answered: {steered:?}");
    };
    assert_eq!(steered.role, event::ASSISTANT, "{steered:?}");
    assert!(steered.text.starts_with("Answer "), "{}", steered.text);
    let Asked::Answered(answered) = answered.unwrap() else {
        panic!("message 5's turn joined another");
    };
    assert!(answered.text.starts_with("Answer "), "{}", answered.text);
    assert_eq!(summaries(&folder).len(), 1, "the summary wasn't kept");
    let since = &world.asked()[before..];
    assert_eq!(
        since.iter().filter(|r| summarizing(r)).count(),
        1,
        "the summary was asked again, of {} requests",
        since.len()
    );
    // Answered next, after the summary.
    let answering_six = since
        .iter()
        .position(|r| answering(r) && last_text(r).contains("Message 6:"))
        .expect("message 6 answered");
    assert!(answering_six > 1, "message 6 answered at {answering_six}");
}

/// A message steered into a turn's last round, which then summarizes
/// after its answer and tells it: its sender left it to that turn, so
/// the turn goes on to answer it, though its caller already went with
/// the answer it told, and that later answer is kept for the chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_steered_into_a_told_turns_last_round_is_answered() {
    let world = world_paused(
        "told",
        "[turns]\nrounds = 1\n",
        vec![],
        600,
        common::Hold::Until,
    )
    .await;
    let let_go = &world.asked.stand_in;
    let world = &world;
    let thread = Thread::new("telegram:42").unwrap();
    let say = |n: usize| event::Event::user(&format!("Message {n}: {}", "word ".repeat(80)));
    let short = |n: usize| event::Event::user(&format!("Message {n}: and this."));
    let_go.let_go();
    // Message 5 is the first whose turn compacts.
    for n in 1..=4 {
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        world
            .harness
            .ask(&world.agent, &thread, say(n), pieces, None)
            .await
            .unwrap();
    }
    let before = world.asked().len();
    let_go.let_go_only(before);
    let asked_times = |n: usize| {
        link_test_kit::wait::eventually_async(
            "the model asked",
            std::time::Duration::from_secs(10),
            move || {
                let times = world.asked().len();
                (times >= n).then_some(()).ok_or(times)
            },
        )
    };
    let (pieces, _heard) = tokio::sync::mpsc::channel(64);
    let (told, answer) = tokio::sync::oneshot::channel();
    let turn = world.harness.ask_told(
        &world.agent,
        &thread,
        say(5),
        pieces,
        None,
        Some(Telling::new(told, Default::default())),
        None,
    );
    let steer = async {
        // Into its first round, then into its last, each held.
        for (n, held) in [(6, before + 1), (7, before + 2)] {
            asked_times(held).await;
            let (pieces, _heard) = tokio::sync::mpsc::channel(64);
            let steered = world
                .harness
                .ask(&world.agent, &thread, short(n), pieces, None)
                .await
                .unwrap();
            assert_eq!(steered, Asked::Steered, "message {n}");
            let_go.let_go_only(held);
        }
        let_go.let_go();
        answer.await.expect("message 5's turn tells its answer")
    };
    let (ended, told) = tokio::join!(turn, steer);
    assert!(told.text.starts_with("Answer "), "{}", told.text);
    let Asked::Answered(ended) = ended.unwrap() else {
        panic!("message 5's turn joined another");
    };
    // Asked again after the summary, with message 7, which the
    // answer it told hadn't read.
    let since = &world.asked()[before..];
    let summary = since
        .iter()
        .position(summarizing)
        .expect("message 5's turn summarizes");
    assert!(
        since[summary + 1..]
            .iter()
            .any(|r| !summarizing(r) && r["messages"].to_string().contains("Message 7:")),
        "message 7 was never answered, of {} requests",
        since.len()
    );
    assert_ne!(ended.text, told.text, "nothing answered after it told");
    // Kept for the chat: its caller went with the answer it told.
    let kept = std::fs::read(world.folder("telegram-42").join("turn.recovered")).unwrap();
    let kept: Value = serde_json::from_slice(&kept).unwrap();
    assert_eq!(kept["kept"], json!([{"seq": ended.seq}]), "{kept}");
}

/// A note that a turn saves as it summarizes answers no message, so one
/// the owner writes meanwhile doesn't hold it back: what leaves the window
/// is in the notes, and the message gets its own answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_while_it_saves_its_notes_loses_no_note() {
    let (notepad, calls) = fake_notepad().await;
    let env = vec![("LNK_TOOL_NOTEPAD".into(), notepad)];
    let world = world_paused("saving", "", env, 600, common::Hold::Until).await;
    let let_go = &world.asked.stand_in;
    let thread = Thread::new("telegram:42").unwrap();
    let_go.let_go();
    // Message 5 is the first whose turn compacts.
    world.say(&thread, 1, 4).await;
    let before = world.asked().len();
    // Its answer is let go, and its save is held.
    let_go.let_go_only(before + 1);
    let say = |n: usize| event::Event::user(&format!("Message {n}: {}", "word ".repeat(80)));
    let (pieces, _heard) = tokio::sync::mpsc::channel(64);
    let (told, answer) = tokio::sync::oneshot::channel();
    let turn = world.harness.ask_told(
        &world.agent,
        &thread,
        say(5),
        pieces,
        None,
        Some(Telling::new(told, Default::default())),
        None,
    );
    let next = async {
        answer.await.expect("message 5's turn compacts");
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let asked = world
            .harness
            .ask(&world.agent, &thread, say(6), pieces, None);
        let folder = world.folder("telegram-42");
        let release = async {
            let limit = link_test_kit::wait::scaled(std::time::Duration::from_secs(10));
            link_test_kit::wait::eventually_async("message 6 kept", limit, || {
                common::events(&folder).iter().any(|e| {
                    e["text"]
                        .as_str()
                        .is_some_and(|t| t.starts_with("Message 6"))
                })
            })
            .await;
            assert_eq!(world.asked().len(), before + 2, "its save is asked for");
            assert!(calls.lock().unwrap().is_empty(), "and isn't made yet");
            let_go.let_go();
        };
        tokio::join!(asked, release).0
    };
    let (first, second) = tokio::join!(turn, next);
    first.unwrap();
    assert!(matches!(second.unwrap(), Asked::Answered(_)));
    let saved = calls.lock().unwrap().clone();
    assert_eq!(
        saved.first().map(|call| &call["name"]),
        Some(&json!("remember"))
    );
    let summaries = summaries(&world.folder("telegram-42"));
    assert_eq!(summaries[0]["calls"][0]["name"], "notepad__remember");
}
