//! A chat that was asked hears what came of it, whoever dies meanwhile.

use super::*;
use crate::whole::steps;

const OTHER: &str = "slack:D1";

fn place(route: &str) -> Place {
    Place {
        sent: true,
        messages: vec!["7".into()],
        ..Place::on(route, route.split(':').next().unwrap())
    }
}

/// Asked in both chats, and allowed.
fn asked(questions: &Questions, id: &str) -> Waiting {
    let waiting = questions.ask(asks(id)).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    open.sent_to(vec![place(CHAT), place(OTHER)]).unwrap();
    say(&open, YES, "e").unwrap();
    waiting
}

fn never() -> Outcome {
    Outcome::NeverMade { why: "No".into() }
}

/// What the agent's bridge does as it starts and at each change: tells
/// every chat, and notes that it did.
fn tells(questions: &Questions, told: &mut Vec<(String, Outcome)>) -> anyhow::Result<()> {
    for mut owed in questions.owed()? {
        for place in owed.places.clone() {
            told.push((place.route.clone(), owed.settled.outcome.clone()));
            owed.told(&place)?;
        }
    }
    Ok(())
}

#[test]
fn whoever_dies_and_whenever_each_chat_hears_what_came_of_a_yes() {
    let settles = 10;
    for asker_dies in 0..=settles {
        for bridge_dies in 0..=4 {
            let (_root, questions) = folder("told");
            let waiting = asked(&questions, "one");
            let (done, killed) = killed_after(asker_dies, || waiting.settle(never()));
            assert_eq!(killed, asker_dies < settles, "{asker_dies}");
            drop(done);
            let mut told = vec![];
            _ = killed_after(bridge_dies, || {
                _ = questions.sweep().and_then(|_| tells(&questions, &mut told));
            });
            // Both start again.
            questions.sweep().unwrap();
            tells(&questions, &mut told).unwrap();
            let at = format!("asker {asker_dies}, bridge {bridge_dies}: {told:?}");
            for chat in [CHAT, OTHER] {
                let heard = told.iter().filter(|(route, _)| route == chat).count();
                // Twice only where it died before it noted the first.
                assert!((1..=2).contains(&heard), "{at}");
            }
            assert!(told.len() <= 3, "{at}");
            assert!(
                told.iter()
                    .all(|(_, of)| matches!(of, Outcome::NeverMade { .. }))
            );
            assert!(left_open(&questions).is_empty(), "{at}");
            tells(&questions, &mut told).unwrap();
            assert!(told.len() <= 3, "told again: {at}");
        }
    }
}

#[test]
fn a_chat_that_fails_is_still_owed_and_the_others_arent() {
    let (_root, questions) = folder("one-fails");
    let waiting = asked(&questions, "one");
    assert!(questions.owed().unwrap().is_empty(), "it isn't over");
    let code = waiting.code().to_string();
    waiting.settle(Outcome::Ran).unwrap();
    let mut owed = questions.owed().unwrap().remove(0);
    assert_eq!(owed.settled.code, code);
    owed.told(&place(CHAT)).unwrap();
    assert_eq!(owed.places, [place(OTHER)]);
    questions.sweep().unwrap();
    let mut owed = questions.owed().unwrap().remove(0);
    assert_eq!(owed.places, [place(OTHER)]);
    owed.told(&place(OTHER)).unwrap();
    assert!(questions.owed().unwrap().is_empty());
    assert!(left_open(&questions).is_empty());
}

/// The bridge sends it to a chat, it's settled, and only then does the
/// bridge note the chat.
#[test]
fn a_chat_noted_after_the_question_was_settled_is_told() {
    let (_root, questions) = folder("late-note");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    waiting.end(How::CallerLeft).unwrap();
    waiting.settle(never()).unwrap();
    open.sent_to(vec![place(CHAT)]).unwrap();
    questions.sweep().unwrap();
    assert_eq!(questions.owed().unwrap().remove(0).places, [place(CHAT)]);
}

#[test]
fn nothing_is_owed_once_the_settled_question_is_gone() {
    // Either clears it: a bridge that looks, or a sweep where there's none.
    for sweeps in [false, true] {
        let (_root, questions) = folder("bounded");
        asked(&questions, "one").settle(never()).unwrap();
        for at in questions.settled_where(|_| true, |_| true).unwrap() {
            let kept = questions.settled_folder(&at.0).unwrap().unwrap();
            crate::whole::remove(&kept, &at.1).unwrap();
        }
        match sweeps {
            true => drop(questions.sweep().unwrap()),
            false => assert!(questions.owed().unwrap().is_empty()),
        }
        assert!(left_open(&questions).is_empty(), "sweeps: {sweeps}");
    }
}

/// Its code was used again, and the file is of the question before.
#[test]
fn a_chat_isnt_told_of_a_question_it_wasnt_asked() {
    let (root, questions) = folder("another");
    let waiting = asked(&questions, "one");
    let at = root.join(format!("a1/open/{}{SENT}", waiting.code()));
    let sent = Sent {
        question: RequestId::new("another").unwrap(),
        places: vec![place(CHAT)],
    };
    std::fs::write(&at, print_json(&sent).unwrap()).unwrap();
    waiting.settle(never()).unwrap();
    assert!(questions.owed().unwrap().is_empty());
    assert!(!at.exists());
}

/// Of those it was asked in, which heard can't be read: twice, then,
/// rather than never.
#[test]
fn a_damaged_file_keeps_no_chat_from_hearing() {
    let (root, questions) = folder("damaged-owed");
    let broken = asked(&questions, "one");
    let at = root.join(format!("a1/open/{}{SENT}", broken.code()));
    broken.settle(never()).unwrap();
    std::fs::write(&at, "{").unwrap();
    asked(&questions, "two").settle(Outcome::Ran).unwrap();
    let mut told = vec![];
    tells(&questions, &mut told).unwrap();
    let ran = |(_, of): &&(String, Outcome)| *of == Outcome::Ran;
    assert_eq!((told.len(), told.iter().filter(ran).count()), (4, 2));
    assert!(left_open(&questions).is_empty());
}

/// Nobody can say what came of it, and no other chat waits on that.
#[test]
fn a_damaged_settled_question_keeps_no_other_chat_from_hearing() {
    let (root, questions) = folder("damaged-settled");
    asked(&questions, "one").settle(never()).unwrap();
    let (asker, name) = questions
        .settled_where(|_| true, |_| true)
        .unwrap()
        .remove(0);
    std::fs::write(root.join("a1/settled").join(asker).join(name), "{").unwrap();
    asked(&questions, "two").settle(Outcome::Ran).unwrap();
    let owed = questions.owed().unwrap();
    assert_eq!(owed.len(), 1);
    assert_eq!(owed[0].settled.outcome, Outcome::Ran);
    assert_eq!(left_open(&questions).len(), 1);
}

#[test]
fn nothing_to_tell_changes_nothing() {
    let (_root, questions) = folder("nothing-owed");
    let waiting = questions.ask(asks("one")).unwrap();
    waiting.end(How::CallerLeft).unwrap();
    waiting.settle(never()).unwrap();
    assert!(steps(|| assert!(questions.owed().unwrap().is_empty())).is_empty());
}

/// Its asker is gone, and nothing else can say what it asked.
#[test]
fn a_damaged_question_is_said_to_be_over_in_its_chats() {
    let (root, questions) = folder("damaged-told");
    let place = Place {
        sent: true,
        messages: vec![],
        ..Place::on(CHAT, "telegram")
    };
    let waiting = questions.ask(asks("one")).unwrap();
    let code = waiting.code().to_string();
    let open = questions.find(&code).unwrap().unwrap();
    open.sent_to(vec![place.clone()]).unwrap();
    drop((waiting, open));
    let names = left_open(&questions);
    let name = names.iter().find(|name| name.ends_with(QUESTION)).unwrap();
    std::fs::write(root.join("a1/open").join(name), "").unwrap();
    let settled = questions.sweep().unwrap();
    assert_eq!((settled.len(), &settled[0].code), (1, &code));
    let owed = questions.owed().unwrap();
    assert_eq!(owed[0].places, [place]);
    assert_eq!(owed[0].settled.outcome, Outcome::NotKnown);
    assert_eq!(left_open(&questions).len(), 1, "only where it was asked");
}

/// A long question takes several messages, and a reply may be to any.
#[test]
fn a_reply_to_any_of_its_messages_finds_a_question() {
    let (_root, questions) = folder("by-message");
    let waiting = questions.ask(asks("one")).unwrap();
    let code = waiting.code().to_string();
    let open = questions.find(&code).unwrap().unwrap();
    let place = Place {
        messages: vec!["7".into(), "8".into()],
        ..place(CHAT)
    };
    open.sent_to(vec![place]).unwrap();
    let found = |route, message| questions.asked_by(route, message).unwrap();
    for message in ["7", "8"] {
        assert!(matches!(found(CHAT, message), Some(Found::Open(open)) if open.code == code));
    }
    assert!(found(CHAT, "9").is_none() && found(OTHER, "7").is_none());
    waiting.end(How::Stopped).unwrap();
    let why = "No".into();
    waiting.settle(Outcome::NeverMade { why }).unwrap();
    assert!(matches!(found(CHAT, "8"), Some(Found::Settled(settled)) if settled.code == code));
}

/// Whoever posted a question asks for it by its ID, never by the code that
/// answers it.
#[test]
fn a_question_is_found_by_its_requester_alone() {
    let (_root, questions) = folder("by-request");
    let question = posted(60);
    let (id, by) = (question.id.clone(), question.requester.clone());
    let code = questions.post(question).unwrap();
    let another = Requester {
        label: "another".into(),
        ..by.clone()
    };
    assert!(questions.requested(&another, &id).unwrap().is_none());
    let Some(Found::Open(open)) = questions.requested(&by, &id).unwrap() else {
        panic!("it waits");
    };
    open.answer(person(), confirm(YES), event("e"), Shown::Here)
        .unwrap();
    let Some(Found::Settled(settled)) = questions.requested(&by, &id).unwrap() else {
        panic!("it's over");
    };
    assert_eq!(
        (settled.code, settled.ending.confirmed()),
        (code, Some(true))
    );
    assert!(questions.requested(&another, &id).unwrap().is_none());
}

/// One question's damaged record of where it was asked, or a settled one too
/// large to read, stops no reply to another question.
#[test]
fn a_damaged_question_stops_no_reply_to_another() {
    let (root, questions) = folder("damaged-reply");
    let sent_to = |id: &str, message: &str| {
        let waiting = questions.ask(asks(id)).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        let place = Place {
            messages: vec![message.into()],
            ..place(CHAT)
        };
        open.sent_to(vec![place]).unwrap();
        waiting
    };
    let damaged: Vec<_> = (0..4).map(|n| sent_to(&format!("bad{n}"), "1")).collect();
    for one in &damaged {
        let name = format!("a1/open/{}{SENT}", one.code());
        std::fs::write(root.join(name), "{").unwrap();
    }
    let waiting = sent_to("good", "9");
    let found = questions.asked_by(CHAT, "9").unwrap();
    assert!(matches!(found, Some(Found::Open(open)) if open.code == waiting.code()));

    let settled = root.join("a1/settled/sandbox");
    std::fs::create_dir_all(&settled).unwrap();
    let huge = vec![b' '; MAX_QUESTION_BYTES * 2 + 1];
    for n in 0..4 {
        std::fs::write(settled.join(format!("{n}.huge{n}{JSON}")), &huge).unwrap();
    }
    waiting.end(How::Stopped).unwrap();
    let why = "No".into();
    waiting.settle(Outcome::NeverMade { why }).unwrap();
    let found = questions.asked_by(CHAT, "9").unwrap();
    assert!(matches!(found, Some(Found::Settled(_))));
}
