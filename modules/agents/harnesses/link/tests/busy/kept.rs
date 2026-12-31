//! An answer nobody waited for is kept for the owner's chat only when it
//! answered a message a person sent: one that read only a teammate's
//! messages went back to that teammate, and never shows the owner.

use super::*;

/// `message` asked and answered, then its caller gone before it was told
/// (its bridge stopped): what recovery hands the bridge for the chat.
async fn kept_after(world: &World, message: Event) -> Vec<(String, String)> {
    let (pieces, _received) = tokio::sync::mpsc::channel::<String>(64);
    let asked = world
        .harness
        .ask(&world.agent, &world.thread, message, pieces, None)
        .await
        .unwrap();
    let Asked::Answered(answer) = asked else {
        panic!("steered: {asked:?}");
    };
    world
        .harness
        .untaken(&world.agent, &world.thread, answer.seq.into());
    world.harness.recovered(&world.agent).await
}

#[tokio::test]
async fn an_answer_to_a_teammate_is_never_kept_for_the_owners_chat() {
    let world = world("kept-teammate", "", Duration::ZERO, None).await;
    let teammate = Event {
        from: Some("agent:bbbbbbbbbbb2".into()),
        from_name: Some("cto".into()),
        ..Event::user("CTO here: what do you need from me?")
    };
    assert_eq!(kept_after(&world, teammate).await, []);
    // The owner's next message, its caller gone too: kept for the chat.
    let kept = kept_after(&world, Event::user("Where are we?")).await;
    assert_eq!(kept, [("telegram:42".to_string(), "Answer 2".to_string())]);
}

/// A caller gone in the middle of a turn that goes on for a message
/// steered in: each answer it didn't hear is kept for the chat, not only
/// the last.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_answer_after_its_caller_went_is_kept() {
    let world = world("kept-each", "", common::Hold::Until, None).await;
    let server = Arc::new(Server::new(
        Harness::new(world.agents.clone(), world.store.clone()).unwrap(),
        world.agent.clone(),
    ));
    let port = common::serve(server::router(server.clone())).await;
    let ask = |text: &'static str| {
        let asking = common::Asking {
            key: "test-key",
            ..Default::default()
        };
        common::ask_as(port, "telegram:42", text, asking)
    };
    let gone = tokio::spawn(ask("One."));
    world.asked_times(1).await;
    gone.abort();
    let deadline = Duration::from_secs(10);
    link_test_kit::wait::eventually_async("the caller's connection closed", deadline, || {
        server.connections() == 0
    })
    .await;
    ask("Two.").await.unwrap();
    world.asked.stand_in.let_go();
    let bridge = bridge(port);
    let ended = || !world.store.turn_running(&world.agent, &world.thread);
    link_test_kit::wait::eventually_async("the turn's end", deadline, ended).await;
    let kept = link_connection_contract::recovered(&bridge).await.unwrap();
    let texts: Vec<&str> = kept.iter().map(|kept| kept.text.as_str()).collect();
    assert_eq!(texts, ["Answer 1", "Answer 2"]);
}

/// A caller that heard a turn's first answer and went while it gave the
/// next: the chat is sent a turn's answers together, so both are kept.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_heard_before_its_caller_went_is_kept_too() {
    let world = world("kept-heard", "", common::Hold::Until, None).await;
    let server = Arc::new(Server::new(
        Harness::new(world.agents.clone(), world.store.clone()).unwrap(),
        world.agent.clone(),
    ));
    let port = common::serve(server::router(server.clone())).await;
    let ask = |text: &'static str| {
        let asking = common::Asking {
            key: "test-key",
            ..Default::default()
        };
        common::ask_as(port, "telegram:42", text, asking)
    };
    let gone = tokio::spawn(ask("One."));
    world.asked_times(1).await;
    ask("Two.").await.unwrap();
    world.asked.stand_in.let_go_up_to(1);
    world.asked_times(2).await;
    gone.abort();
    let deadline = Duration::from_secs(10);
    link_test_kit::wait::eventually_async("the caller's connection closed", deadline, || {
        server.connections() == 0
    })
    .await;
    world.asked.stand_in.let_go();
    let ended = || !world.store.turn_running(&world.agent, &world.thread);
    link_test_kit::wait::eventually_async("the turn's end", deadline, ended).await;
    let last = || !world.store.recovered(&world.agent).is_empty();
    link_test_kit::wait::eventually_async("an answer kept", deadline, last).await;
    let texts = link_connection_contract::recovered(&bridge(port))
        .await
        .unwrap();
    let texts: Vec<&str> = texts.iter().map(|kept| kept.text.as_str()).collect();
    assert_eq!(texts, ["Answer 1", "Answer 2"]);
}
