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
        .untaken(&world.agent, &world.thread, answer.seq);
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
