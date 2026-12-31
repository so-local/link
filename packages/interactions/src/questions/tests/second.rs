//! A call asked about more than once, strangers among the files, and who
//! is told what.

use super::*;
use crate::whole::steps;

fn gives_up(questions: &Questions, id: &str) -> Fate {
    questions.give_up(&call(id), Instant::now()).unwrap()
}

/// Its harness was told that it was never made.
#[test]
fn a_call_asked_about_twice_and_given_up_is_made_by_neither_yes() {
    let out = out();
    let (_root, questions) = folder("twice");
    let one = questions.ask(asks("one")).unwrap();
    let two = questions.ask(asks("one")).unwrap();
    assert_eq!(gives_up(&questions, "one"), Fate::NeverMade);
    for waiting in [&one, &two] {
        another_says(&questions, waiting.code(), YES);
        assert!(waiting.start(PAYLOAD, &out).is_err());
    }
}

#[test]
fn a_call_given_up_and_asked_about_again_isnt_made() {
    let out = out();
    let (_root, questions) = folder("again-asked");
    let first = questions.ask(asks("one")).unwrap();
    assert_eq!(gives_up(&questions, "one"), Fate::NeverMade);
    let why = "Given up".into();
    first.settle(Outcome::NeverMade { why }).unwrap();
    let again = questions.ask(asks("one")).unwrap();
    another_says(&questions, again.code(), YES);
    assert!(again.start(PAYLOAD, &out).is_err());
}

/// One of its two questions had its yes, and its call is under way.
#[test]
fn a_call_that_may_be_made_by_one_of_two_is_never_said_not_to_be() {
    let out = out();
    for swap in [false, true] {
        let (_root, questions) = folder("two-fates");
        let mut both = [asks("one"), asks("one")].map(|asked| questions.ask(asked).unwrap());
        // Whichever is looked at first.
        both.sort_by(|a, b| a.code().cmp(b.code()));
        let [first, second] = &both;
        let made = if swap { second } else { first };
        another_says(&questions, made.code(), YES);
        made.start(PAYLOAD, &out).unwrap();
        assert_eq!(gives_up(&questions, "one"), Fate::StillGoing);
        let [first, second] = both;
        let (made, other) = if swap {
            (second, first)
        } else {
            (first, second)
        };
        made.settle(Outcome::Ran).unwrap();
        assert_eq!(gives_up(&questions, "one"), Fate::Ended(Outcome::Ran));
        assert!(
            other.ending().unwrap().is_some(),
            "it can still be answered"
        );
    }
}

/// An owner who steers often is never told that there's no more room.
#[test]
fn a_settled_question_takes_its_calls_mark_along() {
    let (_root, questions) = folder("marks");
    for n in 0..MAX_LEFT + 5 {
        let id = n.to_string();
        let waiting = questions.ask(asks(&id)).unwrap();
        assert_eq!(gives_up(&questions, &id), Fate::NeverMade);
        let why = "Given up".into();
        waiting.settle(Outcome::NeverMade { why }).unwrap();
    }
    assert_eq!(names(&questions.left).unwrap(), Vec::<String>::new());
}

/// A Mac leaves a `.DS_Store` in any folder a person looks at.
#[test]
fn a_strangers_file_stops_nothing() {
    let (root, questions) = folder("strangers");
    for dir in ["open", "settled", "left"] {
        let at = root.join("a1").join(dir);
        std::fs::write(at.join(".DS_Store"), "").unwrap();
        std::fs::create_dir(at.join("folder")).unwrap();
    }
    let waiting = questions.ask(asks("one")).unwrap();
    let code = waiting.code().to_string();
    assert_eq!(gives_up(&questions, "one"), Fate::NeverMade);
    drop(waiting);
    let settled = questions.sweep().unwrap();
    assert_eq!(settled.len(), 1, "its chats are never told");
    assert_eq!(questions.settled(&code).unwrap().unwrap(), settled[0]);
    questions.let_go_of_all(0).unwrap();
}

/// It was killed before it could say so to anyone.
#[test]
fn a_question_settled_as_its_program_died_is_told_by_the_next_sweep() {
    let mut told = 0;
    for changes in 0.. {
        let (_root, questions) = folder("killed-settling");
        let waiting = questions.ask(asks("one")).unwrap();
        let code = waiting.code().to_string();
        another_says(&questions, &code, YES);
        let why = "Its tool changed".into();
        let never = Outcome::NeverMade { why };
        let (settled, killed) = killed_after(changes, || waiting.settle(never.clone()));
        let still = questions.codes().unwrap().contains(&code);
        let swept = questions.sweep().unwrap();
        assert_eq!(swept.len(), usize::from(still), "killed after {changes}");
        assert!(settled.is_ok() || still, "killed after {changes}");
        told += swept.iter().filter(|one| one.outcome == never).count();
        if !killed {
            break;
        }
    }
    assert!(told > 0, "none was killed between the two");
}

#[test]
fn a_settled_answer_is_told_to_nobody_it_wasnt_for() {
    let (_root, questions) = folder("whose");
    let waiting = questions.ask(asks("one")).unwrap();
    let code = waiting.code().to_string();
    another_says(&questions, &code, YES);
    waiting.settle(Outcome::Ran).unwrap();
    let asks = |by: Ingress, shown| questions.answer(&code, by, confirm(YES), event("e"), shown);
    let member = serde_json::json!({ "kind": "principal", "principal": "user:k3m4n5p6q7r8" });
    let member = Ingress {
        actor: serde_json::from_value(member).unwrap(),
        ..person()
    };
    assert!(asks(member, Shown::Here).is_err());
    assert!(asks(person(), Shown::InChat).is_err(), "never asked there");
    assert!(asks(person(), Shown::Here).unwrap().is_some());
}

/// A power cut never leaves a name with nothing in it, nor takes back
/// that a call was handed over or how it ended.
#[test]
fn what_must_outlast_a_power_cut_is_synced_with_its_folder() {
    let out = out();
    const WHOLE: [&str; 5] = ["create", "write", "sync", "link", "remove"];
    const ALWAYS: [&str; 6] = ["create", "write", "sync", "link", "sync folder", "remove"];
    let (_root, questions) = folder("power");
    let mut waiting = None;
    let asked = steps(|| waiting = Some(questions.ask(asks("one")).unwrap()));
    // The first of its source also makes that source's folder.
    assert_eq!(asked, [&["sync folder"][..], &WHOLE].concat());
    let waiting = waiting.unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert_eq!(steps(|| _ = say(&open, YES, "e").unwrap()), WHOLE);
    assert_eq!(steps(|| waiting.start(PAYLOAD, &out).unwrap()), ALWAYS);
    let settled = steps(|| _ = waiting.settle(Outcome::Ran).unwrap());
    // Then the question goes, and two of its other files.
    assert_eq!(settled, [&ALWAYS[..], &["remove"; 3]].concat());
}

#[test]
fn a_question_keeps_no_conversations_name_past_its_limit() {
    let (_root, questions) = folder("long-name");
    for (length, fits) in [
        (MAX_CONVERSATION_BYTES, true),
        (MAX_CONVERSATION_BYTES + 1, false),
    ] {
        let name = Some("x".repeat(length));
        let mut asked_in = asks("one");
        asked_in.conversation = name.clone();
        let mut called_in = asks("one");
        called_in.call.as_mut().unwrap().conversation = name;
        for asked in [asked_in, called_in] {
            assert_eq!(questions.ask(asked).is_ok(), fits, "{length} bytes");
        }
    }
}

/// The system never told it.
#[test]
fn an_asker_finds_an_ending_it_had_no_notice_of() {
    let (root, questions) = folder("no-notice");
    let mut waiting = questions.ask(asks("one")).unwrap();
    waiting.watch = crate::watch::Watch::on(root.path());
    assert_eq!(waiting.sleeps().unwrap(), ENDING_LOOK);
    waiting.look = Duration::from_millis(1);
    let code = waiting.code().to_string();
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| waiting.wait().unwrap().unwrap());
        another_says(&questions, &code, YES);
        assert!(matches!(waits.join().unwrap().how, How::Answered { .. }));
    });
}

/// So whoever was told "allowed" can be told what came of it.
#[test]
fn a_call_that_isnt_handed_over_says_which_way_and_what_came_of_it() {
    let out = out();
    let (_root, questions) = folder("refused");
    let allowed = |id: &str| {
        let waiting = questions.ask(asks(id)).unwrap();
        another_says(&questions, waiting.code(), YES);
        waiting
    };
    let never = |refused: &Refused| matches!(refused.outcome(), Outcome::NeverMade { .. });

    let waiting = questions.ask(asks("unanswered")).unwrap();
    let refused = waiting.start(PAYLOAD, &out).unwrap_err();
    assert!(matches!(refused, Refused::NotAllowed) && never(&refused));

    let waiting = allowed("changed");
    let refused = waiting.start(b"write(path=other)", &out).unwrap_err();
    assert!(matches!(refused, Refused::AnotherCall) && never(&refused));

    let waiting = allowed("given-up");
    gives_up(&questions, "given-up");
    let refused = waiting.start(PAYLOAD, &out).unwrap_err();
    assert!(matches!(refused, Refused::GivenUp) && never(&refused));
    let settled = waiting.settle(refused.outcome()).unwrap();
    assert!(settled.given_up);

    let waiting = allowed("full");
    let (refused, _) = killed_after(1, || waiting.start(PAYLOAD, &out).unwrap_err());
    assert!(matches!(refused, Refused::Failed(_)) && never(&refused));
    // The disk has room again, and nothing says that it was handed over.
    waiting.start(PAYLOAD, &out).unwrap();
    let refused = waiting.start(PAYLOAD, &out).unwrap_err();
    assert!(matches!(refused, Refused::HandedOver));
    assert_eq!(refused.outcome(), Outcome::NotKnown);
}

/// The disk fails as it clears what an old question left.
#[test]
fn a_sweep_that_cant_clear_up_still_gives_what_it_settled() {
    let (root, questions) = folder("clear-up");
    let settles = |changes| {
        drop(questions.ask(asks("one")).unwrap());
        killed_after(changes, || questions.sweep().unwrap().len()).0
    };
    drop(questions.ask(asks("one")).unwrap());
    let changes = steps(|| assert_eq!(questions.sweep().unwrap().len(), 1)).len();
    let left = root.join("a1/open/aaaaaa.end.json");
    std::fs::write(&left, "").unwrap();
    assert_eq!(settles(changes), 1);
    assert!(left.exists(), "it was cleared, so nothing failed");
    assert_eq!(settles(usize::MAX), 1);
    assert!(!left.exists());
}

/// Whoever still holds a question that was settled since isn't told that it
/// waits: nothing is left there to say how it ended.
#[test]
fn a_question_waits_until_it_ends_and_never_again() {
    let (_root, questions) = folder("waits");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert!(open.waits().unwrap());
    say(&open, !YES, "e").unwrap();
    assert!(!open.waits().unwrap());
    waiting.settle(Outcome::NoCall).unwrap();
    assert!(open.ending().unwrap().is_none());
    assert!(!open.waits().unwrap());
}
