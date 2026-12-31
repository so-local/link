//! Messages that wait: held by a pause, for a turn of their own, for the
//! owner, and as their conversation is deleted.
use super::*;

/// A child's result.
fn result(w: &World, text: &str) -> Event {
    let mut message = w.message(text);
    message.from = Some("task:child".into());
    message.hops = 1;
    message.delivery = Some(TransportEventId::new("child-result-3").unwrap());
    message
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_result_handed_over_while_paused_is_answered_once_after() {
    let w = world(false).await;
    w.change(MAIN, Change::Pause).await;
    let message = result(&w, "The child measured the cost at 12 units.");
    // Handed over twice, it's kept once.
    for _ in 0..2 {
        let held = done(ask(&w, MAIN, message.clone())).await;
        assert_eq!(held, Asked::NotStarted(NotStarted::Kept(Holds::Paused)));
    }
    assert!(w.requests().is_empty());
    assert_eq!(w.said(MAIN, &message.text), 1);
    w.change(MAIN, Change::Resume).await;
    wait::eventually_async("its answer", SOON, || w.said(MAIN, RECEIVED) == 1).await;
    let repeated = done(ask(&w, MAIN, message.clone())).await;
    assert_eq!(repeated, Asked::Repeated);
    assert_eq!(w.requests().len(), 1, "a repeat starts no turn");
    let changed = result(&w, "Changed child result");
    let refused = ask(&w, MAIN, changed).await.unwrap();
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(w.said(MAIN, &message.text), 1);
}

/// One that waited as its harness ended is answered by the next, once its
/// owner resumes it, and not before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_waited_outlives_its_harness() {
    let w = world(false).await;
    w.change(MAIN, Change::Pause).await;
    let message = result(&w, "The child measured the cost at 12 units.");
    done(ask(&w, MAIN, message)).await;
    let next = harness_of(&w.agents, &w.approvals);
    next.recover(&w.agent).await;
    assert!(w.requests().is_empty(), "it's paused still");
    // Resumed with no harness there to hear it.
    w.changed(MAIN, Change::Resume);
    let after = harness_of(&w.agents, &w.approvals);
    after.recover(&w.agent).await;
    assert_eq!(w.said(MAIN, RECEIVED), 1);
    after.recover(&w.agent).await;
    assert_eq!(w.requests().len(), 1, "it's answered once");
}

/// A message its sender asked to queue is read by no turn but its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_queued_message_waits_for_a_turn_of_its_own() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    w.model_asked(1).await;
    let queue = Some(link_agent_spec::Busy::Queue);
    let message = w.message("Review the appendix next");
    let queued = ask_on(&w.harness, &w, MAIN, message, queue);
    wait::eventually_async("it's kept", SOON, || {
        w.said(MAIN, "Review the appendix next") == 1
    })
    .await;
    w.model.let_go();
    let open = w.question().await;
    w.answer(&open, "Use the cost figures");
    done(task).await;
    assert_eq!(text(done(queued).await), RECEIVED);
    let requests = w.requests();
    assert_eq!(requests.len(), 3);
    for (n, request) in requests.iter().enumerate() {
        let has = request.to_string().contains("Review the appendix next");
        assert_eq!(has, n == 2, "request {n}");
    }
    w.harness.recover(&w.agent).await;
    assert_eq!(w.requests().len(), 3, "it's never answered twice");
}

/// A stop takes the messages that waited with it. One sent after is
/// answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_ends_what_waits() {
    let w = world(false).await;
    w.change(MAIN, Change::Pause).await;
    done(ask(&w, MAIN, w.message("Never mind this"))).await;
    w.change(MAIN, Change::Stop).await;
    w.change(MAIN, Change::Resume).await;
    // The turn that clears what the resume left may take it in.
    match done(ask(&w, MAIN, w.message("Hello"))).await {
        Asked::Steered => {}
        answered => assert_eq!(text(answered), RECEIVED),
    }
    wait::eventually_async("its answer", SOON, || w.said(MAIN, RECEIVED) == 1).await;
    wait::eventually_async("nothing waits", SOON, || {
        Files::new(w.agents.clone()).marked(&w.agent).is_empty()
    })
    .await;
    assert_eq!(w.requests().len(), 1);
}

/// A pause of one conversation holds no other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pause_holds_its_own_conversation_alone() {
    let w = world(false).await;
    w.change(MAIN, Change::Pause).await;
    let other = done(ask(&w, "telegram:42", w.message("Hello"))).await;
    assert_eq!(text(other), RECEIVED);
}

/// A number no agent of this home was given is refused, and kept nowhere.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_number_never_given_starts_nothing() {
    let w = world(false).await;
    let mut message = w.message("Hello");
    message.number = Number(message.number.0 + 1_000_000);
    let held = done(ask(&w, MAIN, message)).await;
    assert_eq!(held, Asked::NotStarted(NotStarted::Held(Holds::NotGiven)));
    assert!(w.requests().is_empty() && w.events(MAIN).is_empty());
}

/// Deleting a conversation ends its turn and erases it whole, and what's
/// sent until that's done is neither kept nor answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deletion_ends_the_turn_and_erases_the_conversation() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    w.model_asked(1).await;
    let news = w.changed(MAIN, Change::Delete);
    let number = news.deleting.unwrap();
    let heard = w.told(MAIN, news).await;
    assert_eq!((heard.ended, heard.erased), (true, Some(number)));
    assert!(!heard.gone);
    w.model.let_go();
    done(task).await;
    assert!(w.events(MAIN).is_empty());
    let held = done(ask(&w, MAIN, w.message("Hello"))).await;
    assert_eq!(held, Asked::NotStarted(NotStarted::Held(Holds::Deleting)));
    assert!(w.events(MAIN).is_empty());
    // Erased, its name is used again.
    let news = w.stops().deleted(MAIN, number).unwrap();
    w.told(MAIN, news).await;
    assert_eq!(
        text(done(ask(&w, MAIN, w.message("Hello"))).await),
        RECEIVED
    );
}

/// A deletion of a conversation that isn't there erases nothing, and says so.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deletion_of_what_isnt_there_says_so() {
    let w = world(false).await;
    let heard = w.change(MAIN, Change::Delete).await;
    assert!(heard.erased.is_some() && heard.gone, "{heard:?}");
}
