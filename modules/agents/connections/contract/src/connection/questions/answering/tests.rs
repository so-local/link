use std::time::{Duration, Instant};

use link_interactions::approval::{Effect, PermissionReview, Scope};
use link_interactions::questions::{Asked, Call, Outcome, Place, Waiting};
use link_interactions::stops::Stops;
use link_interactions::{DomainId, ONCE, QuestionDraft};
use link_test_kit::TempDir;

use super::super::{Heard, caught_among, caught_reply_in, message_among};
use super::*;

const CHAT: &str = "telegram:42";
const PAYLOAD: &[u8] = b"the exact call";

fn draft(operation: &str) -> QuestionDraft {
    let wait = Duration::from_secs(600);
    sources::confirmation(operation.into(), "Allow it?".into(), "one".into(), wait)
}

/// A question of a sandbox to make a call, `operation`.
fn permission(operation: &str) -> Asked {
    let review = PermissionReview {
        capability: "run tool mail's send".into(),
        targets: vec!["main".into()],
        lifetime: ONCE.into(),
        consequences: vec![],
        requester_reason: None,
        exact_operation: operation.into(),
    };
    let requester = sources::requester("sandbox", link_interactions::OWNER, "main").unwrap();
    let source = requester.source.clone();
    let bound = sources::operation(source, PAYLOAD, &review, Scope::OperationOnce).unwrap();
    let question = sources::question(
        requester,
        sources::owner(),
        DomainId::new("tool.operation").unwrap(),
        draft("Send"),
        Effect::Authorize(Box::new(bound)),
        Some(review),
        now(),
    );
    let call = Call {
        conversation: None,
        log: "a-log".into(),
        id: operation.into(),
    };
    Asked::of_call(question.unwrap(), call)
}

/// `asked`, sent to the owner's chat as message `message`.
fn sent(questions: &Questions, asked: Asked, message: &str) -> Waiting {
    let waiting = questions.ask(asked).unwrap();
    let place = Place {
        sent: true,
        messages: vec![message.into()],
        ..Place::on(CHAT, "telegram")
    };
    let open = questions.find(waiting.code()).unwrap().unwrap();
    open.sent_to(vec![place]).unwrap();
    waiting
}

fn say(questions: &Questions, thread: &str, text: &str) -> Option<String> {
    let heard = caught_among(questions, "main", thread, text).unwrap();
    heard.map(|heard| heard.told().into())
}

fn reply(questions: &Questions, message: &str, text: &str, event: &str) -> Option<String> {
    let heard = caught_reply_in(questions, "main", CHAT, message, text, event).unwrap();
    heard.map(|heard| heard.told().into())
}

#[test]
fn a_yes_by_its_code_makes_the_call_and_a_later_answer_hears_so() {
    let root = TempDir::new("chat-code");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let waiting = sent(&questions, permission("one"), "7");
    let code = waiting.code().to_string();
    assert_eq!(
        say(&questions, "telegram:9", &code),
        None,
        "not asked there"
    );
    assert_eq!(say(&questions, CHAT, "zzzzzz"), None, "no such question");
    let allowed = say(&questions, CHAT, &code.to_uppercase()).unwrap();
    assert!(allowed.starts_with("Allowed"), "{allowed}");
    let late = say(&questions, CHAT, &format!("no {code}")).unwrap();
    assert_eq!(late, "Already answered on telegram.");
    let stops = Stops::of(root.path(), "a1").unwrap();
    waiting
        .start(PAYLOAD, &stops.go_out_unnamed().unwrap())
        .unwrap();
    waiting.settle(Outcome::Ran).unwrap();
    let settled = say(&questions, CHAT, &format!("no {code}")).unwrap();
    assert_eq!(settled, "Already answered on telegram.");
    assert_eq!(say(&questions, "telegram:9", &code), None);
}

/// The chat service may deliver one message twice.
#[test]
fn a_reply_answers_the_question_it_replies_to_and_counts_once() {
    let root = TempDir::new("chat-reply");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let _first = sent(&questions, permission("one"), "7");
    let second = sent(&questions, permission("two"), "8");
    assert_eq!(reply(&questions, "9", "yes", "1"), None);
    for _ in 0..2 {
        assert_eq!(reply(&questions, "8", "no", "2").unwrap(), "Refused.");
    }
    let late = reply(&questions, "8", "yes", "3").unwrap();
    assert_eq!(late, "Already answered on telegram.");
    assert_eq!(second.ending().unwrap().unwrap().confirmed(), Some(false));
    assert_eq!(questions.codes().unwrap().len(), 2, "the first still waits");
}

/// A chat's words that are neither a yes nor a no allow nothing and close
/// nothing: they go on to the agent, and a plain yes still counts.
#[test]
fn neither_a_yes_nor_a_no_leaves_the_question_waiting() {
    let root = TempDir::new("chat-words");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let waiting = sent(&questions, permission("one"), "7");
    let words = ["yes, but only the drafts", "only the drafts", "which ones?"];
    for (n, words) in words.into_iter().enumerate() {
        let event = n.to_string();
        let heard = caught_reply_in(&questions, "main", CHAT, "7", words, &event).unwrap();
        let unclear = Heard::Unclear {
            words: words.into(),
        };
        assert_eq!(heard, Some(unclear.clone()));
        // By its code, which isn't among what the agent is told.
        let coded = format!("{} {words}", waiting.code());
        let heard = caught_among(&questions, "main", CHAT, &coded).unwrap();
        assert_eq!(heard, Some(unclear));
        assert_eq!(waiting.ending().unwrap(), None);
    }
    assert!(
        reply(&questions, "7", "yes", "9")
            .unwrap()
            .starts_with("Allowed")
    );
    let ending = waiting.ending().unwrap().unwrap();
    assert!(ending.is_yes(waiting.asked().question()));
}

/// A chat that couldn't show all of it takes a no and never a yes.
#[test]
fn a_question_too_long_for_a_chat_is_only_refused_there() {
    let root = TempDir::new("chat-long");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let waiting = sent(&questions, permission(&"x".repeat(400_000)), "7");
    let code = waiting.code().to_string();
    let refused = say(&questions, CHAT, &code).unwrap();
    assert!(refused.contains("didn't show all of it"), "{refused}");
    assert_eq!(waiting.ending().unwrap(), None);
    assert_eq!(
        say(&questions, CHAT, &format!("no {code}")).unwrap(),
        "Refused."
    );
}

#[test]
fn an_answer_that_comes_late_is_told_why() {
    let root = TempDir::new("chat-late");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let waiting = sent(&questions, permission("one"), "7");
    let code = waiting.code().to_string();
    let open = |code: Option<&str>, to: Option<&str>| {
        let reply = to.map(|to| crate::Reply {
            route: CHAT.into(),
            to,
            event: "1",
        });
        is_open(&questions, code, reply.as_ref()).unwrap()
    };
    assert!(open(Some(&code), None) && open(None, Some("7")));
    assert!(!open(Some("zzzzzz"), None) && !open(None, Some("5")));
    questions
        .give_up(waiting.asked().call().unwrap(), Instant::now())
        .unwrap();
    let late = say(&questions, CHAT, &code).unwrap();
    assert_eq!(late, "No longer waiting: the call was given up.");
}

/// The code names one question and the reply another: neither is answered,
/// and the code goes to nobody.
#[test]
fn a_reply_that_names_another_questions_code_answers_nothing() {
    let root = TempDir::new("chat-other-code");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let first = sent(&questions, permission("one"), "7");
    let second = sent(&questions, permission("two"), "8");
    let code = first.code().to_string();
    let texts = [
        code.clone(),
        format!("no {code}"),
        format!("yes, {}.", code.to_uppercase()),
        format!("cancel {code}"),
    ];
    for (event, text) in texts.iter().enumerate() {
        let said = reply(&questions, "8", text, &event.to_string()).unwrap();
        assert!(said.contains("another question's code"), "{text}: {said}");
    }
    assert_eq!(first.ending().unwrap(), None);
    assert_eq!(second.ending().unwrap(), None);
    // Its own question's code is no other's.
    let own = format!("no {}", second.code());
    assert_eq!(reply(&questions, "8", &own, "9").unwrap(), "Refused.");
}

/// Delivered again, an answer by code is told that it counted, settled or
/// not. Another message with the same words isn't that answer.
#[test]
fn an_answer_by_code_delivered_twice_counted_once() {
    let root = TempDir::new("chat-code-twice");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let waiting = sent(&questions, permission("one"), "7");
    let no = format!("no {}", waiting.code());
    let says = |message| {
        message_among(&questions, "main", CHAT, &no, Some(message))
            .unwrap()
            .unwrap()
            .told()
            .to_string()
    };
    assert_eq!([says("41"), says("41")], ["Refused.", "Refused."]);
    assert_eq!(says("42"), "Already answered on telegram.");
    let why = "No".into();
    waiting.settle(Outcome::NeverMade { why }).unwrap();
    assert_eq!(says("41"), "Your answer counted.");
    assert_eq!(says("42"), "Already answered on telegram.");
}
