//! What the bridge does about its agent's stops.

use link_connection_contract::acp::NotStarted;
use link_connection_contract::acp::fake::{self, Turn};
use link_connection_contract::{AnswerTo, Firing, Number, work as stops};
use link_interactions::stops::{Change, Holds, Stops};
use link_interactions::{Ingress, InputKind, sources};

use super::super::work::Looks;
use super::*;

pub(super) const PARENT: &str = "telegram:42";

/// The stops of [`Fake`]'s agent.
pub(super) fn stops_of(fake: &Fake) -> Stops {
    let stops = Stops::of(&fake.dir.join("approvals"), AGENT).unwrap();
    stops.make().unwrap();
    stops
}

/// Has `fake`'s stops lost, as when a disk loses their count.
pub(super) fn lose_stops(fake: &Fake) {
    let number = fake
        .dir
        .join("approvals")
        .join(AGENT)
        .join("stops/number.json");
    std::fs::remove_file(number).unwrap();
}

pub(super) fn change(fake: &Fake, conversation: &str, change: Change) -> Number {
    let by = Ingress {
        actor: sources::owner(),
        route: PARENT.into(),
        surface: "telegram".into(),
        input_kind: InputKind::Typed,
    };
    let changed = stops_of(fake).change(conversation, change, by);
    changed.unwrap().number
}

fn owners() -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([("telegram".into(), vec![PARENT.into()])])
}

fn look(fake: &Fake, looks: &mut Looks) {
    fake.way_in.look_at_stops(&owners(), looks, Instant::now());
}

/// A subagent's answer brings its parent the number it was asked under.
#[test]
fn an_answer_is_as_old_as_what_asked_it() {
    let fake = Fake::new("number-answer", serde_json::json!([]));
    let firing = Firing {
        thread: "task-a1b2c3d4e5f6".into(),
        from: "task:a1b2c3d4e5f6".into(),
        text: "Look".into(),
        answer: AnswerTo::Thread(PARENT.into()),
        number: Number(7),
        ..Default::default()
    };
    fake.runtime.block_on(fake.way_in.fire(firing)).unwrap();
    fake.wait_sent(1);
    assert_eq!(
        *fake.numbers.lock().unwrap(),
        [
            ("task-a1b2c3d4e5f6".to_string(), Number(7)),
            (PARENT.to_string(), Number(7))
        ]
    );
}

/// A subagent that finishes once its parent was stopped starts nothing
/// there, and its owner hears that it finished.
#[test]
fn a_late_answer_starts_nothing_and_its_owner_is_told() {
    let mut fake = Fake::new("late-answer", serde_json::json!([]));
    change(&fake, PARENT, Change::Stop);
    let harness = fake.runtime.block_on(fake::serve_script(
        |_| Turn::NotStarted(NotStarted::Held(Holds::Stopped)),
        |_| Vec::new(),
        |_| {},
    ));
    fake.way_in.endpoint.endpoint = harness.endpoint;
    let owed = Owed {
        from: "task:a1b2c3d4e5f6".into(),
        answer: AnswerTo::Thread(PARENT.into()),
        number: Some(Number(7)),
        ..Owed::default()
    };
    let answered = fake
        .way_in
        .answer_received("task-a1b2c3d4e5f6", &owed, "Done", &[], None);
    fake.runtime.block_on(answered).unwrap();
    let told = "A subagent finished after you stopped this. Its answer is kept";
    assert_eq!(fake.wait_sent(1), [("42".to_string(), told.to_string())]);
}

/// An answer that its parent's harness doesn't keep stays with the bridge.
#[test]
fn an_answer_to_a_paused_parent_waits() {
    let mut fake = Fake::new("held-answer", serde_json::json!([]));
    let endpoint = fake.way_in.endpoint.endpoint.clone();
    let harness = fake.runtime.block_on(fake::serve_script(
        |_| Turn::NotStarted(NotStarted::Held(Holds::Paused)),
        |_| Vec::new(),
        |_| {},
    ));
    fake.way_in.endpoint.endpoint = harness.endpoint;
    let owed = Owed {
        from: "task:a1b2c3d4e5f6".into(),
        answer: AnswerTo::Thread(PARENT.into()),
        ..Owed::default()
    };
    let answered = fake
        .way_in
        .answer_received("task-a1b2c3d4e5f6", &owed, "Done", &[], None);
    assert!(fake.runtime.block_on(answered).is_err());
    fake.way_in.endpoint.endpoint = endpoint;
    look(&fake, &mut Looks::default());
    assert_eq!(
        fake.wait_sent(1),
        [("42".to_string(), "On Done".to_string())]
    );
}

/// Lost stops are told in the owner's chat once, and again only when
/// they're lost again. A chat that's down is tried again.
#[test]
fn lost_stops_are_told_once() {
    let fake = Fake::new("lost-stops", serde_json::json!([]));
    change(&fake, PARENT, Change::Pause);
    let number = fake
        .dir
        .join("approvals")
        .join(AGENT)
        .join("stops/number.json");
    std::fs::remove_file(&number).unwrap();
    let down = BTreeMap::from([("telegram".into(), vec!["telegram:99".into()])]);
    let mut looks = Looks::default();
    let start = Instant::now();
    fake.way_in.look_at_stops(&down, &mut looks, start);
    assert!(stops::untold_loss(&fake.way_in.endpoint).unwrap().is_some());
    let later = start + Duration::from_secs(60);
    fake.way_in.look_at_stops(&owners(), &mut looks, later);
    look(&fake, &mut Looks::default());
    let told = "What was stopped or paused in main was lost. Nothing older starts until you \
                send /work resume";
    assert_eq!(fake.sent(), [("42".to_string(), told.to_string())]);
    std::fs::remove_file(&number).unwrap();
    look(&fake, &mut Looks::default());
    assert_eq!(fake.sent().len(), 2);
}

/// A deletion whose command died is finished as the bridge starts.
#[test]
fn a_deletion_cut_short_is_finished() {
    let fake = Fake::new("deletion-left", serde_json::json!([]));
    let asked = change(&fake, PARENT, Change::Delete);
    look(&fake, &mut Looks::default());
    let news = stops_of(&fake).news(PARENT).unwrap();
    assert_eq!((news.deleting, news.stopped), (None, asked));
    let told = fake.stopped.lock().unwrap();
    assert_eq!(told[0].news.deleting, Some(asked));
}

/// Commands typed in a terminal while a turn runs are done at once, and
/// said before the turn's end.
#[test]
fn a_command_typed_during_a_turn_is_done_at_once() {
    let mut fake = Fake::new("typed-stop", serde_json::json!([]));
    let (end, ended) = tokio::sync::watch::channel(false);
    let harness = fake.runtime.block_on(fake::serve_script(
        move |_| {
            let mut ended = ended.clone();
            Turn::once(async move {
                ended.wait_for(|over| *over).await.unwrap();
                String::new()
            })
        },
        |_| Vec::new(),
        move |seen| {
            if let fake::Seen::Stopping(_) = seen {
                end.send_replace(true);
            }
        },
    ));
    fake.way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    let way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    let chat = crate::chat::Chat::with(way_in, "chat:mainmainmain".into(), held, false);
    let (typing, mut lines) = tokio::sync::mpsc::channel(1);
    typing.try_send("/stop".to_string()).unwrap();
    let (mut out, mut typed) = (Vec::new(), std::collections::VecDeque::new());
    let (_, mut never) = tokio::sync::mpsc::channel(1);
    let turn = chat.turn_answering("slow", &mut out, &mut never, Some((&mut lines, &mut typed)));
    let said = fake.runtime.block_on(turn).unwrap();
    assert_eq!(said, crate::chat::Said::Commanded);
    assert!(typed.is_empty());
    let shown = String::from_utf8(out).unwrap();
    assert!(shown.contains("Stopped."), "{shown}");
}

/// Ctrl-C stops the turn itself, not only the wait for its answer: the
/// harness is told, its turn ends, and nothing of it waits for the next
/// message.
#[test]
fn ctrl_c_stops_the_turn() {
    let mut fake = Fake::new("ctrl-c-stops", serde_json::json!([]));
    let (end, ended) = tokio::sync::watch::channel(false);
    let mut stopped = end.subscribe();
    let harness = fake.runtime.block_on(fake::serve_script(
        move |_| {
            let mut ended = ended.clone();
            Turn::once(async move {
                ended.wait_for(|over| *over).await.unwrap();
                String::new()
            })
        },
        |_| Vec::new(),
        move |seen| {
            if let fake::Seen::Stopping(_) = seen {
                end.send_replace(true);
            }
        },
    ));
    fake.way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    let held = crate::chat::Held::at(&fake.dir.join("held.jsonl"));
    let way_in = Fake::way_in_at(&fake.dir, &harness.endpoint);
    let chat = crate::chat::Chat::with(way_in, "chat:mainmainmain".into(), held, false);
    let prompted = harness.asked.clone();
    let mut out = Vec::new();
    let said = fake.runtime.block_on(async {
        let begun =
            link_test_kit::eventually_async("the turn runs", Duration::from_secs(10), || {
                !prompted.lock().unwrap().is_empty()
            });
        chat.turn("Write a file every minute.", &mut out, begun)
            .await
    });
    assert_eq!(said.unwrap(), crate::chat::Said::Stopped("Stopped.".into()));
    assert!(*stopped.borrow_and_update(), "its harness was told");
}
