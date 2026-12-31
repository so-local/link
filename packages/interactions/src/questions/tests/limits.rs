//! The limits an agent's spec sets on what it asks.

use super::*;

/// An agent's own limits on what it asks are its spec's, and a question
/// past one is refused naming the setting that would take it.
#[test]
fn an_agents_limits_on_its_questions_are_its_own() {
    let (_root, questions) = folder("own-limits");
    let questions = questions.limited(Limits {
        waiting: 1,
        per_day: 2,
    });
    // The questions it writes itself, as the day's count is of those.
    let asks = |prompt: &str| {
        let mut question = question("agent", "question", 600);
        question.questions[0].prompt = prompt.into();
        Asked::to_reply(question, None).unwrap()
    };
    let held = questions.ask(asks("one")).unwrap();
    let refused = questions.ask(asks("two")).err().unwrap().to_string();
    assert!(refused.contains("[connections] ask_waiting"), "{refused}");
    held.end(How::CallerLeft).unwrap();
    held.settle(Outcome::NoCall).unwrap();
    let held = questions.ask(asks("two")).unwrap();
    held.end(How::CallerLeft).unwrap();
    held.settle(Outcome::NoCall).unwrap();
    let refused = questions.ask(asks("three")).err().unwrap().to_string();
    assert!(refused.contains("[connections] ask_per_day"), "{refused}");
}

/// A day's count holds past what's kept of settled questions otherwise:
/// today's stay until the day is over.
#[test]
fn a_days_count_past_what_is_kept_still_holds() {
    let (_root, questions) = folder("many-a-day");
    let per_day = crate::constants::MAX_ASKER_SETTLED + 2;
    let questions = questions.limited(Limits {
        waiting: 1,
        per_day,
    });
    let asks = |n: usize| {
        let mut question = question("agent", "question", 600);
        question.questions[0].prompt = format!("question {n}");
        Asked::to_reply(question, None).unwrap()
    };
    for n in 0..per_day {
        let held = questions.ask(asks(n)).unwrap();
        held.end(How::CallerLeft).unwrap();
        held.settle(Outcome::NoCall).unwrap();
    }
    let refused = questions.ask(asks(per_day)).err().unwrap().to_string();
    assert!(refused.contains("[connections] ask_per_day"), "{refused}");
}
