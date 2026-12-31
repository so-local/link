//! What waits is kept in the connection's folder, and goes on after a
//! restart: each message once, or its sender told.

use super::super::super::threads::Turn;
use super::*;
use crate::constants::{
    GIVEN_UP, KEPT, LET_GO, LOST_MIDWAY, OLD_AFTER, TAKEN_KEPT, TRIES, UNSENT, UNSENT_HOURS,
    UNSENT_IN_THREAD,
};
use link_test_kit::TempDir;
use serde_json::{Value, json};

fn bridge(state: &TempDir) -> Bridge {
    Bridge {
        state: state.to_path_buf(),
        ..Bridge::default()
    }
}

/// The owner's message an event is: none from anyone else, as a
/// connection reads one.
fn read(event: &Value) -> Option<Said> {
    (event["from"] == "owner").then(|| Said::direct(event["text"].as_str()))
}

fn event(text: &str) -> Value {
    json!({"from": "owner", "text": text})
}

/// Takes each of `texts`, its ID its text.
fn take(queue: &Queue<Said>, texts: &[&str]) {
    for text in texts {
        let event = event(text);
        queue.take(text, &event, read(&event).unwrap());
    }
}

/// How a bridge ends.
#[derive(Clone, Copy, PartialEq)]
enum Ends {
    /// Killed, once it can do no more.
    Killed,
    Stopped,
    Paused,
}

/// Runs a bridge on `state` that takes `texts`, until it ends as `ends`
/// says: what the harness was handed, and what people were told. The
/// harness never answers a message that says "hangs", nor takes one that
/// says "untaken", and one that says "slow" isn't handed on yet.
async fn run_on(bridge: Bridge, texts: &[&str], ends: Ends) -> (Vec<String>, Vec<String>) {
    run_sending(bridge, texts, ends, true).await
}

/// [`run_on`], whose chat service takes what's said only if it `sends`.
async fn run_sending(
    bridge: Bridge,
    texts: &[&str],
    ends: Ends,
    sends: bool,
) -> (Vec<String>, Vec<String>) {
    let went = || match sends {
        true => Ok(()),
        false => Err(anyhow::anyhow!("the network is down")),
    };
    let (ask, stopping) = Stopping::asked_by();
    let (queue, messages) = queue_with(&bridge, Arc::new(Asked), stopping);
    queue.restore(read);
    take(&queue, texts);
    let (handed, told) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    let mut carrying = Box::pin(super::super::super::per_thread(
        messages,
        |message| {
            let handed = &handed;
            async move {
                if message.said() == "slow" {
                    std::future::pending::<()>().await;
                }
                Turn::current().handing().unwrap();
                handed.lock().unwrap().push(message.said().to_string());
                if message.said() == "untaken" {
                    std::future::pending::<()>().await;
                }
                if bridge.recover {
                    Turn::current().kept();
                }
                if message.said().starts_with("hangs") {
                    std::future::pending::<()>().await;
                }
                Turn::current().said(Some(&format!("{} is answered", message.said())));
                went()
            }
        },
        |_, words| {
            told.lock().unwrap().push(words);
            std::future::ready(went())
        },
    ));
    // It does nothing but what it's polled for, so it's done all it can.
    for _ in 0..200 {
        assert!(futures_util::poll!(&mut carrying).is_pending());
        tokio::task::yield_now().await;
    }
    if ends != Ends::Killed {
        ask.send_replace(Some(Ending {
            pausing: ends == Ends::Paused,
        }));
        within(&mut carrying).await;
    }
    drop(carrying);
    (handed.into_inner().unwrap(), told.into_inner().unwrap())
}

fn said(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| text.to_string()).collect()
}

/// A bridge that's killed leaves what waited to the next, which answers
/// each once, in order: what was answered, or handed on, never again.
#[tokio::test]
async fn what_waits_is_answered_once_after_a_crash() {
    let state = TempDir::new("kept-crash");
    let texts = ["done", "hangs", "second", "third"];
    let (handed, told) = run_on(bridge(&state), &texts, Ends::Killed).await;
    assert_eq!((handed, told), (said(&["done", "hangs"]), vec![]));
    // Its service hands it one over again, and a new one.
    let again = ["done", "hangs", "third", "new"];
    let (handed, told) = run_on(bridge(&state), &again, Ends::Killed).await;
    assert_eq!(handed, said(&["second", "third", "new"]));
    assert_eq!(told, [LOST_MIDWAY], "the one begun is told of");
    let (handed, told) = run_on(bridge(&state), &again, Ends::Killed).await;
    assert_eq!((handed, told), (vec![], vec![]), "and nothing is left");
}

/// The answer of a turn begun is the harness's to keep where it does: its
/// sender is told nothing.
#[tokio::test]
async fn a_turn_the_harness_keeps_is_left_to_it() {
    let state = TempDir::new("kept-recover");
    let keeps = || Bridge {
        recover: true,
        ..bridge(&state)
    };
    run_on(keeps(), &["hangs"], Ends::Killed).await;
    let after = run_on(keeps(), &["hangs"], Ends::Killed).await;
    assert_eq!(after, (vec![], vec![]));
}

/// A stop says that what waits is kept, and it is. A pause keeps nothing,
/// as the agent may answer from another machine next, and says so.
#[tokio::test]
async fn a_stop_keeps_what_waits_and_a_pause_does_not() {
    for (ends, says, next) in [
        (Ends::Stopped, KEPT, said(&["slow later"])),
        (Ends::Paused, STOPPED, vec![]),
    ] {
        let state = TempDir::new("kept-stop");
        let (_, told) = run_on(bridge(&state), &["slow", "slow later"], ends).await;
        assert_eq!(told, [says]);
        let store = Store::of(&bridge(&state));
        let left: Vec<String> = store
            .left()
            .iter()
            .filter_map(|left| left.event["text"].as_str().map(str::to_string))
            .filter(|text| text != "slow")
            .collect();
        assert_eq!(left, next);
    }
    // Midway, told once: the next bridge has nothing more to say.
    let state = TempDir::new("kept-midway");
    let (_, told) = run_on(bridge(&state), &["hangs"], Ends::Stopped).await;
    assert_eq!(told, [STOPPED_MIDWAY]);
    let after = run_on(bridge(&state), &[], Ends::Killed).await;
    assert_eq!(after, (vec![], vec![]));
}

/// Whoever may no longer talk to the agent isn't answered from what was
/// kept.
#[tokio::test]
async fn one_no_longer_allowed_is_let_go() {
    let state = TempDir::new("kept-denied");
    run_on(bridge(&state), &["hangs", "waits"], Ends::Killed).await;
    let (queue, messages) = queued_for(&bridge(&state));
    queue.restore(|_| None);
    assert_eq!(answer_one(&messages), None);
    assert_eq!(told(&messages), []);
    drop((queue, messages));
    assert!(Store::of(&bridge(&state)).left().is_empty());
}

/// A connection disconnected as its bridge stops leaves nothing behind,
/// and nobody is told that anything is kept.
#[tokio::test]
async fn a_disconnected_connection_keeps_nothing() {
    let state = TempDir::new("kept-gone");
    let folder = state.join("telegram");
    std::fs::create_dir(&folder).unwrap();
    let bridge = Bridge {
        state: folder.clone(),
        ..Bridge::default()
    };
    let (queue, messages) = queued_for(&bridge);
    take(&queue, &["waits"]);
    std::fs::remove_dir_all(&folder).unwrap();
    let telling = messages.leave(Ending::default(), vec![], vec![]);
    let words: Vec<_> = telling.iter().map(|telling| &telling.words).collect();
    assert_eq!(words, [STOPPED]);
    assert!(!folder.exists());
}

/// One that couldn't be kept is answered as ever, and never said to be.
#[test]
fn one_that_cannot_be_kept_is_not_said_to_be() {
    let state = TempDir::new("kept-unwritable");
    let missing = Bridge {
        state: state.join("missing"),
        ..Bridge::default()
    };
    let (queue, messages) = queued_for(&missing);
    take(&queue, &["one", "one", "two"]);
    assert_eq!(answer_one(&messages), Some(Said::direct(Some("one"))));
    let telling = messages.leave(Ending::default(), vec![], vec![]);
    assert_eq!(telling[0].words, STOPPED);
}

/// One that can't be marked as begun isn't handed on: the next bridge
/// would hand it on again.
#[tokio::test]
async fn one_that_cannot_be_marked_is_not_handed_on() {
    let state = TempDir::new("kept-unmarked");
    let folder = state.join("telegram");
    std::fs::create_dir(&folder).unwrap();
    let store = Store::of(&Bridge {
        state: folder.clone(),
        ..Bridge::default()
    });
    let place = store.take("1", &event("hi"), None).unwrap().unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    place.begin().unwrap_err();
    // A folder made anew is another connection's.
    std::fs::create_dir(&folder).unwrap();
    place.begin().unwrap_err();
    assert!(store.take("2", &event("hi"), None).unwrap().is_none());
    assert!(!folder.join("waiting.json").exists());
}

/// A bridge keeps nothing in a file that isn't its own any more: one
/// forgotten as its connection was made anew, or one the next bridge
/// goes on with.
#[tokio::test]
async fn a_bridge_never_writes_over_the_next_ones() {
    let state = TempDir::new("kept-two");
    let old = Store::of(&bridge(&state));
    let waits = old.take("waits", &event("waits"), None).unwrap().unwrap();
    let new = Store::of(&bridge(&state));
    let left = new.left().remove(0).place;
    left.begin().unwrap();
    waits.begin().unwrap_err();
    waits.over();
    assert!(!waits.keeps() && left.keeps());
    let third = Store::of(&bridge(&state));
    assert!(third.left()[0].begun.is_some());

    let aside = state.join("waiting.damaged-1.json");
    std::fs::write(&aside, "{").unwrap();
    crate::forget_waiting(&state).unwrap();
    assert!(!aside.exists(), "it may hold people's messages");
    assert!(third.take("late", &event("late"), None).unwrap().is_none());
    assert!(Store::of(&bridge(&state)).left().is_empty());
}

/// An answer the harness gave is the bridge's to say: killed before it
/// was, the next one says it, though the harness keeps those nobody waited
/// for. One begun with a harness that keeps none is told of.
#[tokio::test]
async fn an_answer_the_harness_does_not_keep_is_never_lost_unsaid() {
    let recovers = |state: &TempDir| Bridge {
        recover: true,
        ..bridge(state)
    };
    let state = TempDir::new("kept-said");
    let store = Store::of(&recovers(&state));
    let place = store.take("1", &event("hi"), None).unwrap().unwrap();
    let turn = super::super::super::threads::Turn::of(Default::default(), Some(place), true);
    turn.handing().unwrap();
    turn.kept();
    turn.said(Some("Hello."));
    let after = run_on(recovers(&state), &[], Ends::Killed).await;
    assert_eq!(after, (vec![], said(&["Hello."])));

    let state = TempDir::new("kept-switched");
    run_on(bridge(&state), &["hangs"], Ends::Killed).await;
    let after = run_on(recovers(&state), &[], Ends::Killed).await;
    assert_eq!(after, (vec![], said(&[LOST_MIDWAY])));
}

/// Every message said to be kept is answered, though more were kept than
/// may wait: those in a turn were beside them.
#[test]
fn all_that_was_kept_goes_on() {
    let state = TempDir::new("kept-more");
    let ids: Vec<String> = (0..=OWNER_WAITING_IN_CHAT).map(|n| n.to_string()).collect();
    let store = Store::of(&bridge(&state));
    for id in &ids {
        store.take(id, &event(id), None).unwrap().unwrap();
    }
    let (queue, messages) = queued_for(&bridge(&state));
    queue.restore(read);
    assert_eq!(told(&messages), []);
    let answered = std::iter::from_fn(|| answer_one(&messages)).count();
    assert_eq!(answered, ids.len());
}

/// A message left out for want of room isn't answered after a restart
/// either: its sender was told to send it again.
#[test]
fn one_left_out_stays_so() {
    let state = TempDir::new("kept-left-out");
    let ids: Vec<String> = (0..=OWNER_WAITING_IN_CHAT).map(|n| n.to_string()).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (queue, messages) = queued_for(&bridge(&state));
    take(&queue, &ids);
    assert_eq!(told(&messages).len(), 1);
    drop((queue, messages));
    let (queue, messages) = queued_for(&bridge(&state));
    queue.restore(read);
    take(&queue, &ids);
    assert_eq!(told(&messages), []);
    let answered = std::iter::from_fn(|| answer_one(&messages)).count();
    assert_eq!(answered, OWNER_WAITING_IN_CHAT);
}

/// Only so many IDs are remembered, and the file stays private.
#[test]
fn the_file_is_private_and_bounded() {
    use std::os::unix::fs::PermissionsExt;
    let state = TempDir::new("kept-bounded");
    let store = Store::of(&bridge(&state));
    for n in 0..TAKEN_KEPT + 10 {
        let place = store
            .take(&n.to_string(), &event("x"), None)
            .unwrap()
            .unwrap();
        place.over();
    }
    assert!(store.take("0", &event("x"), None).is_some());
    assert!(
        store
            .take(&TAKEN_KEPT.to_string(), &event("x"), None)
            .is_none()
    );
    let file = state.join("waiting.json");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["schema"], 1);
    assert_eq!(kept["taken"].as_array().unwrap().len(), TAKEN_KEPT);
}

/// A damaged file is put aside, and the bridge goes on with a new one. One
/// a newer release wrote stays as it is.
#[test]
fn a_file_it_cannot_read_never_stops_it() {
    let state = TempDir::new("kept-damaged");
    let file = state.join("waiting.json");
    std::fs::write(&file, "{").unwrap();
    let store = Store::of(&bridge(&state));
    assert!(store.take("1", &event("x"), None).unwrap().is_some());
    assert!(state.join("waiting.damaged-1.json").exists());
    let newer = json!({"schema": 99, "taken": [], "messages": []}).to_string();
    std::fs::write(&file, &newer).unwrap();
    let store = Store::of(&bridge(&state));
    assert!(store.take("2", &event("x"), None).unwrap().is_none());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
}

/// A harness has a message only once it says it took it: killed or stopped
/// before, its sender is told, though the harness keeps its answers.
#[tokio::test]
async fn one_the_harness_never_took_is_told_of() {
    let state = TempDir::new("kept-untaken");
    let keeps = || Bridge {
        recover: true,
        ..bridge(&state)
    };
    run_on(keeps(), &["untaken"], Ends::Killed).await;
    let after = run_on(keeps(), &[], Ends::Killed).await;
    assert_eq!(after, (vec![], said(&[LOST_MIDWAY])));
    let (_, told) = run_on(keeps(), &["untaken", "untaken"], Ends::Stopped).await;
    assert_eq!(told, Vec::<String>::new(), "the service gave it before");
    let state = TempDir::new("kept-untaken-stopped");
    let stopped = Bridge {
        recover: true,
        ..bridge(&state)
    };
    let (_, told) = run_on(stopped, &["untaken"], Ends::Stopped).await;
    assert_eq!(told, [STOPPED_MIDWAY]);
}

/// What can't be sent is kept, and the next bridge sends it, however the
/// one before ended: an answer as it was, never that it wasn't finished.
#[tokio::test]
async fn what_could_not_be_sent_is_sent_by_the_next_bridge() {
    for ends in [Ends::Killed, Ends::Stopped, Ends::Paused] {
        let state = TempDir::new("kept-unsent");
        run_on(bridge(&state), &["hangs"], Ends::Killed).await;
        // The one it's to be told of, and one it answers, neither sent.
        for _ in 0..2 {
            run_sending(bridge(&state), &["hi"], ends, false).await;
        }
        let (handed, mut told) = run_on(bridge(&state), &["hi"], Ends::Killed).await;
        told.sort();
        assert_eq!(handed, Vec::<String>::new(), "it's answered once");
        assert_eq!(told, [LOST_MIDWAY, "hi is answered"]);
        let after = run_on(bridge(&state), &[], Ends::Killed).await;
        assert_eq!(after, (vec![], vec![]));
    }
}

/// While the bridge runs it sends again what couldn't be sent, until it
/// goes, one chat's holding up no other's. What the service refuses is let
/// go.
#[tokio::test(start_paused = true)]
async fn what_could_not_be_sent_is_sent_again() {
    let state = TempDir::new("kept-again");
    let (queue, messages) = queued_for(&bridge(&state));
    take(&queue, &["down", "refused", "gone"]);
    let tried = watch::channel(Vec::<String>::new()).0;
    let mut seen = tried.subscribe();
    let carrying = super::super::super::per_thread(
        messages,
        |message| async move {
            Turn::current().said(Some(message.said()));
            Err(match message.said() {
                "refused" => anyhow::Error::from(crate::ReplyRefused),
                _ => anyhow::anyhow!("the network is down"),
            })
        },
        |_, words| {
            let tried = &tried;
            async move {
                tried.send_modify(|tried| tried.push(words.clone()));
                let times = tried.borrow().iter().filter(|w| **w == words).count();
                match words == "gone" || times > 3 {
                    true => Ok(()),
                    false => Err(anyhow::anyhow!("the network is down")),
                }
            }
        },
    );
    let all = async {
        seen.wait_for(|tried| tried.len() == 5).await.unwrap();
        tokio::task::yield_now().await;
    };
    // The clock is paused, so this is no time at all.
    let long = std::time::Duration::from_secs(600);
    tokio::select! {
        () = carrying => panic!("it ended"),
        all = tokio::time::timeout(long, all) => all.expect("it's sent again"),
    }
    assert_eq!(*tried.borrow(), ["down", "gone", "down", "down", "down"]);
    assert!(Store::of(&bridge(&state)).left().is_empty());
}

/// One on which each bridge ended is let go after so many, its sender
/// told, and what waits behind it goes on. A stop asked for isn't counted.
#[tokio::test]
async fn one_that_ends_each_bridge_is_let_go() {
    let state = TempDir::new("kept-tries");
    run_on(bridge(&state), &["slow", "next"], Ends::Killed).await;
    for _ in 0..TRIES {
        run_on(bridge(&state), &[], Ends::Stopped).await;
    }
    for _ in 0..TRIES {
        let after = run_on(bridge(&state), &[], Ends::Killed).await;
        assert_eq!(after, (vec![], vec![]));
    }
    let after = run_on(bridge(&state), &[], Ends::Killed).await;
    assert_eq!(after, (said(&["next"]), said(&[GIVEN_UP])));
}

/// The agent is told when a message came that waited for more than a day,
/// so an old yes isn't taken for a new one.
#[test]
fn one_that_waited_long_says_when_it_came() {
    let state = TempDir::new("kept-old");
    let store = Store::of(&bridge(&state));
    let late = |store: &Arc<Store>| {
        Turn::of(
            Default::default(),
            store.left().pop().map(|left| left.place),
            true,
        )
        .came_late()
    };
    store.take("1", &event("yes"), None).unwrap().unwrap();
    assert_eq!(late(&store), None);
    let file = state.join("waiting.json");
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let at = kept["messages"][0]["at"].as_u64().unwrap();
    kept["messages"][0]["at"] = (at - OLD_AFTER - 1).into();
    std::fs::write(&file, kept.to_string()).unwrap();
    let told = late(&Store::of(&bridge(&state))).unwrap();
    assert!(told.contains("This message came at 20"), "{told}");
}

/// A bridge that could write nothing as it started keeps what comes once
/// it can.
#[test]
fn a_bridge_keeps_again_once_it_can() {
    let state = TempDir::new("kept-full");
    let folder = state.join("telegram");
    let store = Store::of(&Bridge {
        state: folder.clone(),
        ..Bridge::default()
    });
    assert!(store.take("1", &event("one"), None).unwrap().is_none());
    std::fs::create_dir(&folder).unwrap();
    assert!(store.take("2", &event("two"), None).unwrap().is_some());
}

/// Whether the file is still its own is looked at as it's written: a next
/// bridge that has the file meanwhile isn't written over.
#[test]
fn two_bridges_never_write_at_once() {
    let state = TempDir::new("kept-locked");
    let file = state.join("waiting.json");
    let store = Store::of(&bridge(&state));
    let place = store.take("1", &event("hi"), None).unwrap().unwrap();
    let next = link_files::nofollow::Dir::open(&state).unwrap();
    let writing = next.lock(libc::LOCK_EX).unwrap();
    let (begins, begun) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let old = scope.spawn(move || {
            begins.send(()).unwrap();
            place.begin()
        });
        begun.recv().unwrap();
        // As the next one writes it.
        let theirs = std::fs::read(&file).unwrap();
        let new = state.join("new");
        std::fs::write(&new, theirs).unwrap();
        std::fs::rename(new, &file).unwrap();
        drop(writing);
        old.join().unwrap().unwrap_err();
    });
}

/// An answer in parts goes on from the first that isn't sent, in this
/// bridge and in the next.
#[tokio::test(start_paused = true)]
async fn an_answer_in_parts_goes_on_where_it_stopped() {
    let state = TempDir::new("kept-parts");
    let sent = watch::channel(Vec::new()).0;
    // One part goes each time, and then the network.
    let one = || {
        let part = crate::connection::parts_sent();
        sent.send_modify(|sent| sent.push(part));
        crate::connection::part_sent(part + 1, 4);
        match part {
            3 => Ok(()),
            _ => Err(anyhow::anyhow!("the network is down")),
        }
    };
    for (texts, goes_on) in [(&["long"][..], 2), (&[], 4)] {
        let (queue, messages) = queued_for(&bridge(&state));
        queue.restore(read);
        take(&queue, texts);
        let carrying = super::super::super::per_thread(
            messages,
            |_| async {
                Turn::current().said(Some("Four parts."));
                one()
            },
            |_, words| {
                assert_eq!(words, "Four parts.");
                async { one() }
            },
        );
        let mut seen = sent.subscribe();
        let until = seen.wait_for(|sent| sent.len() >= goes_on);
        // The clock is paused, so this is no time at all.
        let long = std::time::Duration::from_secs(600);
        tokio::select! {
            () = carrying => panic!("it ended"),
            until = tokio::time::timeout(long, until) => {
                until.expect("it goes on").unwrap();
            }
        }
    }
    assert_eq!(*sent.borrow(), [0, 1, 2, 3]);
    assert!(Store::of(&bridge(&state)).left().is_empty());
}

/// An answer is let go once it was tried for a week of hours, however long
/// ago it was known.
#[tokio::test]
async fn an_answer_is_tried_for_a_week_of_hours() {
    let state = TempDir::new("kept-week");
    let file = state.join("waiting.json");
    run_sending(bridge(&state), &["later"], Ends::Killed, false).await;
    for (hours, left) in [(1, 1), (UNSENT_HOURS - 1, 1), (UNSENT_HOURS, 0)] {
        let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        kept["messages"][0]["at"] = 1.into();
        kept["messages"][0]["unsent"] = json!({"hours": hours, "last": 0});
        std::fs::write(&file, kept.to_string()).unwrap();
        run_sending(bridge(&state), &[], Ends::Killed, false).await;
        assert_eq!(Store::of(&bridge(&state)).left().len(), left, "{hours}");
    }
}

/// Only so many answers wait to be sent, in a conversation and in all: the
/// oldest go, each conversation is told so once, and what stays is sent.
#[tokio::test(start_paused = true)]
async fn only_so_many_answers_wait_to_be_sent() {
    let state = TempDir::new("kept-unsent-many");
    let said = |event: &Value| {
        let mut said = Said::direct(event["text"].as_str());
        said.chat = event["chat"].to_string();
        Some(said)
    };
    let chats = UNSENT / UNSENT_IN_THREAD + 2;
    let (queue, messages) = queued_for(&bridge(&state));
    for chat in 0..chats {
        for n in 0..UNSENT_IN_THREAD + 3 {
            let event = json!({"chat": chat, "text": format!("{chat} {n:02}")});
            queue.take(&format!("{chat}.{n}"), &event, said(&event).unwrap());
        }
    }
    let answered = watch::channel(0).0;
    let down = std::sync::atomic::AtomicBool::new(true);
    let told = watch::channel(Vec::new()).0;
    let send = |message: &Said, words: &str| match down.load(std::sync::atomic::Ordering::Relaxed) {
        true => Err(anyhow::anyhow!("the network is down")),
        false => {
            let said = (message.chat.clone(), words.to_string());
            told.send_modify(|told| told.push(said));
            Ok(())
        }
    };
    let carrying = super::super::super::per_thread(
        messages,
        |message| {
            let (answered, send) = (&answered, &send);
            async move {
                Turn::current().said(message.text());
                answered.send_modify(|answered| *answered += 1);
                send(&message, message.said())
            }
        },
        |message, words| {
            let send = &send;
            async move { send(&message, &words) }
        },
    );
    let left = || -> Vec<Value> {
        let kept = std::fs::read(state.join("waiting.json")).unwrap();
        let kept: Value = serde_json::from_slice(&kept).unwrap();
        kept["messages"].as_array().unwrap().clone()
    };
    let all = chats * (UNSENT_IN_THREAD + 3);
    let (mut seen, mut heard) = (answered.subscribe(), told.subscribe());
    let rest = async {
        seen.wait_for(|answered| *answered == all).await.unwrap();
        tokio::task::yield_now().await;
        let kept = left();
        let notices = kept.iter().filter(|m| m["answer"] == LET_GO).count();
        assert_eq!(notices, chats);
        // One may be on its way to being sent again.
        assert!(kept.len() - notices <= UNSENT + 1, "{}", kept.len());
        down.store(false, std::sync::atomic::Ordering::Relaxed);
        // Each goes from the file as it's told.
        heard.wait_for(|_| left().is_empty()).await.unwrap();
    };
    // The clock is paused, so this is no time at all.
    let long = std::time::Duration::from_secs(100_000);
    tokio::select! {
        () = carrying => panic!("it ended"),
        rest = tokio::time::timeout(long, rest) => rest.expect("they're sent"),
    }
    let told = told.borrow();
    let newest = format!("{} {:02}", chats - 1, UNSENT_IN_THREAD + 2);
    assert!(told.iter().any(|(_, words)| *words == newest), "{told:?}");
    for chat in 0..chats {
        let chat = chat.to_string();
        let times = told.iter().filter(|(c, w)| *c == chat && w == LET_GO);
        assert_eq!(times.count(), 1, "{chat}");
        // The very first may have been on its way.
        assert!(!told.contains(&(chat.clone(), format!("{chat} 01"))));
    }
}
