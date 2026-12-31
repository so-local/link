//! Observe admission and exclusion at their actual lock boundaries.

use super::*;
use futures_util::poll;
use link_interactions::stops::Lost;

const OWNERS: Work = Work {
    number: link_interactions::stops::Number(0),
    owners: true,
};

#[tokio::test]
async fn different_sessions_can_run_together_but_one_session_is_serialized() {
    let activity = Activity::new(false);
    let first = activity.enter("one").await;
    let other = activity.enter("two").await;
    let mut waiting = Box::pin(activity.enter("one"));
    assert!(poll!(waiting.as_mut()).is_pending());
    drop(first);
    let resumed = waiting.await;
    drop((other, resumed));
    assert!(crate::harness::lock(&activity.threads).is_empty());
}

#[tokio::test]
async fn single_session_execution_serializes_different_sessions() {
    let activity = Activity::new(true);
    let first = activity.enter("one").await;
    let mut second = Box::pin(activity.enter("two"));
    assert!(poll!(second.as_mut()).is_pending());
    drop(first);
    let second = second.await;
    drop(second);
    assert!(crate::harness::lock(&activity.threads).is_empty());
}

#[tokio::test]
async fn capture_waits_for_admitted_work_then_excludes_later_operations() {
    let activity = Activity::new(false);
    let first = activity.enter("one").await;
    let mut queued = Box::pin(activity.enter("one"));
    assert!(poll!(queued.as_mut()).is_pending());
    let mut capture = Box::pin(activity.capture());
    assert!(poll!(capture.as_mut()).is_pending());
    let mut later = Box::pin(activity.enter("two"));
    assert!(poll!(later.as_mut()).is_pending());
    drop(first);
    let queued = queued.await;
    assert!(poll!(capture.as_mut()).is_pending());
    drop(queued);
    let captured = capture.await.unwrap();
    assert!(poll!(later.as_mut()).is_pending());
    drop(captured);
    later.await;
    assert!(crate::harness::lock(&activity.threads).is_empty());
}

#[tokio::test]
async fn cancelling_a_waiting_operation_does_not_leave_a_busy_session() {
    let activity = Activity::new(false);
    let first = activity.enter("one").await;
    let mut cancelled = Box::pin(activity.enter("one"));
    assert!(poll!(cancelled.as_mut()).is_pending());
    drop(cancelled);
    drop(first);
    assert!(crate::harness::lock(&activity.threads).is_empty());
    activity.capture().await.unwrap();
}

#[tokio::test]
async fn blocking_capture_ownership_outlives_its_waiting_caller() {
    let activity = Activity::new(false);
    let captured = activity.capture().await.unwrap();
    let retained = captured.clone();
    let mut later = Box::pin(activity.enter("one"));
    assert!(poll!(later.as_mut()).is_pending());
    drop(captured);
    assert!(poll!(later.as_mut()).is_pending());
    drop(retained);
    later.await;
}

/// A stop marks the turn that runs, and the turn ends by itself before the
/// harness is told: the harness isn't told then, since the next message's
/// turn may have reached it, waiting already or come in since.
#[tokio::test]
async fn a_stop_whose_turns_ended_ends_no_later_turn() {
    for waiting in [true, false] {
        let activity = Activity::new(false);
        let mut told = 0;
        let (mut first, _) = activity.turn("one", OWNERS);
        first.admitted().await;
        let stopping = activity.stop("one").unwrap();
        activity.tell("one", Some(&stopping), || told += 1);
        assert_eq!(told, 1, "its turn runs");
        let next = waiting.then(|| activity.turn("one", OWNERS));
        drop(first);
        let (mut next, stop) = next.unwrap_or_else(|| activity.turn("one", OWNERS));
        next.admitted().await;
        assert!(!stop.asked());
        activity.tell("one", Some(&stopping), || told += 1);
        assert_eq!(told, 1, "only the next message's turn runs");
        drop(next);
        activity.tell("one", Some(&stopping), || told += 1);
        assert_eq!(told, 2, "nothing runs, so nothing is cut short");
    }
}

/// A stop can be lost with the file that held it. Only the owner's newer
/// messages go on then, so a firing's turn under way ends.
#[tokio::test]
async fn a_firings_turn_ends_when_the_stops_are_lost() {
    let activity = Activity::new(false);
    let lost = News {
        lost: Some(Lost {
            below: OWNERS.number,
            told: false,
        }),
        ..News::default()
    };
    for (work, ends) in [
        (OWNERS, false),
        (
            Work {
                owners: false,
                ..OWNERS
            },
            true,
        ),
    ] {
        let (mut turn, stop) = activity.turn("one", work);
        turn.admitted().await;
        assert_eq!(activity.end("one", &lost).is_some(), ends);
        assert_eq!(stop.asked(), ends);
    }
}

/// Each turn counts from the moment it comes in, waiting or running, until
/// it ends; an operation that's no turn doesn't.
#[tokio::test]
async fn a_turn_is_open_from_when_it_comes_until_it_ends() {
    let activity = Activity::new(false);
    let other = activity.enter("one").await;
    assert_eq!(activity.open(), 0);
    let first = activity.turn("one", OWNERS).0;
    let second = activity.turn("two", OWNERS).0;
    assert_eq!(activity.open(), 2);
    drop((other, first));
    assert_eq!(activity.open(), 1);
    drop(second);
    assert_eq!(activity.open(), 0);
}
