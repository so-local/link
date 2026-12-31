//! A schedule that answers in a chat its owner writes in too, over the
//! real endpoint: each answer has one place in the chat.

use super::*;
use link_connection_contract::{AnswerTo, Firing, Outcome, Recovered};

/// A schedule's message and, while the model is held, the owner's, on one
/// chat. How the schedule's ended, how the owner's did, and what's then
/// kept: as if the schedule's bridge went before it said its reply was
/// sent.
async fn fired_beside_the_owner(name: &str) -> (Outcome, Asked, Vec<Recovered>) {
    let world = world(name, "", common::Hold::Until, None).await;
    let server = Arc::new(Server::sharing(world.harness.clone(), world.agent.clone()));
    let port = common::serve(server::router(server.clone())).await;
    let bridge = bridge(port);
    let firing = Firing {
        thread: "telegram:42".into(),
        from: "schedule:a1b2c3d4e5f6".into(),
        text: "Morning report.".into(),
        answer: AnswerTo::Chat,
        standing: link_agent_identity::access::Standing::Owner,
        delivery: None,
        occurrence: None,
        parent: None,
        hops: 0,
        tools: None,
        model: None,
        number: Default::default(),
        made: None,
    };
    let (progress, _) = tokio::sync::watch::channel(Default::default());
    let fired = link_connection_contract::ask_occurrence(&bridge, &firing, None, false)
        .await
        .unwrap();
    let fired = tokio::spawn(async move { fired.answer_received(&progress).await });
    world.asked_times(1).await;
    let owner = world.ask("Mine.");
    let limit = Duration::from_secs(10);
    link_test_kit::wait::eventually_async("the owner's message taken", limit, || {
        world.events().iter().any(|event| event.text == "Mine.")
    })
    .await;
    world.asked.stand_in.let_go();
    let (owner, _) = tokio::time::timeout(limit, owner)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let ended = tokio::time::timeout(limit, fired).await.unwrap().unwrap();
    let kept = link_connection_contract::recovered(&bridge).await.unwrap();
    (ended.unwrap(), owner, kept)
}

/// The schedule's turn read the owner's message too, so its reply holds
/// both answers and is for the chat: the owner's own reply says only that
/// it joined, and the chat is sent each once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_a_schedule_answers_in_is_shown_its_owners_answer_once() {
    let (fired, owner, _) = fired_beside_the_owner("placed-once").await;
    let both = link_connection_contract::Asked::Answer("Answer 1\n\nAnswer 2".into());
    assert_eq!(fired.asked, both);
    assert_eq!((fired.own, fired.for_chat), (None, true));
    assert_eq!(owner, Asked::Steered);
}

/// A schedule whose bridge went once it was answered, before it said so:
/// its own answer is kept to send, and the owner's, for the chat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_answer_a_schedule_was_given_is_kept_until_it_went() {
    let (_, _, kept) = fired_beside_the_owner("placed-kept").await;
    let kept: Vec<_> = kept
        .iter()
        .map(|kept| (kept.text.as_str(), kept.along, kept.for_chat))
        .collect();
    assert_eq!(
        kept,
        [("Answer 1", false, false), ("Answer 2", false, true)]
    );
}

/// An answer written before it read a message that had come says so, and
/// that message's own answer doesn't: a chat tells which is its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_that_missed_a_message_says_so() {
    let (_, _, kept) = fired_beside_the_owner("placed-unread").await;
    let kept: Vec<_> = kept
        .iter()
        .map(|kept| (kept.text.as_str(), kept.unread))
        .collect();
    assert_eq!(kept, [("Answer 1", true), ("Answer 2", false)]);
}
