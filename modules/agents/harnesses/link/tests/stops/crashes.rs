//! What a crash leaves: a call nobody can speak for, a question still
//! open, and a turn cut off.
use super::*;
use link_harness_wire::evidence::{Outcome as Became, Record};

/// Ends `task`'s harness as a kill does, and lets its lease lapse.
async fn killed(w: &World, thread: &str, task: Asking) {
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let folder = common::flat(w.root.join("files")).data.join("chats");
    let lease = folder.join(thread.replace(':', "-")).join("turn.json");
    let kept = std::fs::read(&lease).unwrap();
    let mut kept: Value = serde_json::from_slice(&kept).unwrap();
    kept["renewed"] = json!(1);
    std::fs::write(&lease, kept.to_string()).unwrap();
}

/// How the one call in `thread` ended.
fn became(w: &World, thread: &str) -> Became {
    let events = w.events(thread);
    let ended = events
        .iter()
        .find_map(|event| match &event.evidence.as_ref()?.record {
            Record::Finished { outcome, .. } => Some(outcome.clone()),
            _ => None,
        });
    ended.expect("the call ended")
}

/// The harness dies as its model's call asks the owner. The next gives
/// the call up first, so a yes that comes later runs nothing, and says
/// what became of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_question_of_a_crashed_turn_ends_before_it_goes_on() {
    let w = world(false).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    let open = w.question().await;
    killed(&w, MAIN, task).await;
    let next = harness_of(&w.agents, &w.approvals);
    next.recover(&w.agent).await;
    assert!(w.questions().list().unwrap().is_empty());
    assert!(w.questions().settled(&open.code).unwrap().is_some());
    assert!(
        !matches!(became(&w, MAIN), Became::Completed { .. }),
        "{:?}",
        became(&w, MAIN)
    );
    assert_eq!(w.said(MAIN, RECEIVED), 1, "the turn went on");
    assert_eq!(w.called.load(Ordering::SeqCst), 1);
}

/// A crash as the model writes left nothing done: the turn is made again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_cut_off_as_its_model_writes_goes_on() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Hello"));
    w.model_asked(1).await;
    killed(&w, MAIN, task).await;
    w.model.let_go();
    let next = harness_of(&w.agents, &w.approvals);
    next.recover(&w.agent).await;
    assert_eq!(w.said(MAIN, RECEIVED), 1);
    assert_eq!(w.said(MAIN, "Hello"), 1);
}

/// Stopped with no harness there to hear it, a crashed turn stays ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_stopped_while_its_harness_was_down_stays_so() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Hello"));
    w.model_asked(1).await;
    killed(&w, MAIN, task).await;
    w.model.let_go();
    w.changed(MAIN, Change::Stop);
    let next = harness_of(&w.agents, &w.approvals);
    next.recover(&w.agent).await;
    next.recover(&w.agent).await;
    assert_eq!(w.requests().len(), 1);
    assert_eq!(w.said(MAIN, RECEIVED), 0);
}

/// A call whose outcome nobody knows: only the owner's word goes on from
/// there, and a schedule's firing waits for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_call_nobody_can_speak_for_only_the_owner_goes_on() {
    let w = world_of(false, Reach::Folder, Tool::Says("Sent.")).await;
    let mut fired = w.message("Prepare a report");
    fired.from = Some("schedule:reports".into());
    done(ask(&w, MAIN, fired)).await;
    cut_after_a_call(&w);
    let next = harness_of(&w.agents, &w.approvals);
    let asked = w.requests().len();
    let mut again = w.message("Tell me the time.");
    again.from = Some("schedule:reports".into());
    // Nothing says a turn crashed, so the next to come finds it.
    let first = done(ask_on(&next, &w, MAIN, again.clone(), None)).await;
    assert_eq!(first, Asked::NotStarted(NotStarted::Unsettled));
    assert!(matches!(became(&w, MAIN), Became::Unknown { .. }));
    let second = done(ask_on(&next, &w, MAIN, again, None)).await;
    assert_eq!(second, Asked::NotStarted(NotStarted::Unsettled));
    assert_eq!(w.requests().len(), asked);
    let owners = ask_on(&next, &w, MAIN, w.message("Go on then"), None);
    assert_eq!(text(done(owners).await), RECEIVED);
    let last = w.requests().pop().unwrap().to_string();
    assert!(last.contains("Tell me the time.") && last.contains("Go on then"));
}

/// A turn of [`MAIN`]'s made its call, and crashed before the answer.
async fn crashed_after_a_call(w: &World) {
    done(ask(w, MAIN, w.message("Prepare a report"))).await;
    cut_after_a_call(w);
}

/// Leaves [`MAIN`]'s log as a crash between a call and its answer does.
fn cut_after_a_call(w: &World) {
    let thread = Thread::new(MAIN).unwrap();
    let store = Files::new(w.agents.clone());
    let events = store.read(&w.agent, &thread).unwrap();
    let cut = events
        .iter()
        .position(|e| {
            let record = e.evidence.as_ref().map(|e| &e.record);
            matches!(record, Some(Record::Finished { .. }))
        })
        .unwrap();
    store.erase(&w.agent, &thread).unwrap();
    for (n, event) in events[..cut].iter().enumerate() {
        store
            .append(&w.agent, &thread, event, &events[..n])
            .unwrap();
    }
}

/// Gives up as many other calls as are kept, so there's room for no more.
fn no_room(w: &World) {
    let gives_up = |n: u32| {
        let call = Call::named("chat:otherothersx", &format!("turn:{n}.0"));
        w.questions().give_up(&call, std::time::Instant::now())
    };
    assert!((0..1000).any(|n| gives_up(n).is_err()));
}

/// How many calls are kept as given up.
fn given_up(w: &World) -> usize {
    let left = w.root.join("approvals").join(ID).join("left");
    std::fs::read_dir(left).map_or(0, Iterator::count)
}

/// The owner writes over a question while nothing more can be kept as given
/// up: they're heard once, and the question ends.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_is_taken_with_no_room_to_give_up_a_call() {
    let w = world(false).await;
    no_room(&w);
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    w.question().await;
    let instead = "Produce a one-page summary instead";
    let steer = done(ask(&w, MAIN, w.message(instead))).await;
    assert_eq!(steer, Asked::Steered);
    assert_eq!(text(done(task).await), RECEIVED);
    assert_eq!(w.said(MAIN, instead), 1);
    assert!(w.questions().list().unwrap().is_empty());
}

/// Nor does it keep a chat whose turn crashed from being answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crashed_turn_goes_on_with_no_room_to_give_up_its_call() {
    let w = world_of(false, Reach::Folder, Tool::Says("Sent.")).await;
    no_room(&w);
    crashed_after_a_call(&w).await;
    let next = harness_of(&w.agents, &w.approvals);
    let asked = ask_on(&next, &w, MAIN, w.message("Tell me the time."), None);
    text(done(asked).await);
}

/// A call is kept as given up only until its end is in the log.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_given_up_is_let_go_of_once_its_end_is_written() {
    for reach in [Reach::Folder, Reach::Route] {
        let w = world_of(false, reach, Tool::Says("Sent.")).await;
        crashed_after_a_call(&w).await;
        let next = harness_of(&w.agents, &w.approvals);
        let asked = ask_on(&next, &w, MAIN, w.message("Tell me the time."), None);
        text(done(asked).await);
        assert!(!matches!(became(&w, MAIN), Became::Completed { .. }));
        assert_eq!(given_up(&w), 0);
    }
}
