mod limits;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use std::time::UNIX_EPOCH;

use link_test_kit::TempDir;

use super::*;
use crate::approval::{Effect, PermissionReview, Scope};
use crate::stops::{Going, Out, Stops, Work};
use crate::whole::killed_after;

const CHAT: &str = "telegram:1";
const PAYLOAD: &[u8] = b"write(path=report, bytes=hello)";
const YES: bool = true;

fn folder(name: &str) -> (TempDir, Questions) {
    let root = TempDir::in_memory(name);
    let questions = Questions::of(root.path(), "a1").unwrap();
    (root, questions)
}

fn call(id: &str) -> Call {
    Call {
        conversation: Some("cli:main".into()),
        log: "9f3a".into(),
        id: id.into(),
    }
}

/// A question from `source`, in the shape every source here gives one.
fn question(source: &str, domain: &str, wait: u64) -> QuestionSet {
    let created_at = now();
    QuestionSet {
        version: PROTOCOL.current,
        id: RequestId::new(link_files::random_token().unwrap()).unwrap(),
        revision: 1,
        domain: DomainId::new(domain).unwrap(),
        requester: sources::requester(source, "owner", "work").unwrap(),
        recipient: Actor::Owner,
        title: "Tool operation".into(),
        questions: vec![QuestionItem {
            id: ItemId::new(CONFIRM_ITEM).unwrap(),
            prompt: "Allow this call?".into(),
            answer_shape: AnswerShape::Confirmation,
            default_answer: None,
        }],
        effect: Effect::ReplyOnly,
        review: None,
        timeout: sources::timeout(Duration::from_secs(wait)),
        created_at,
        expires_at: created_at + wait,
    }
}

/// A question that asks to make the call `id`.
pub(crate) fn asks(id: &str) -> Asked {
    let review = PermissionReview {
        capability: "Run this tool call".into(),
        targets: vec!["example tool".into()],
        lifetime: "This call once".into(),
        consequences: vec!["The tool may change data.".into()],
        requester_reason: None,
        exact_operation: String::from_utf8(PAYLOAD.into()).unwrap(),
    };
    let mut question = question("sandbox", "tool.operation", 600);
    question.requester.routing_agent = Some("main".into());
    let source = question.requester.source.clone();
    let bound = sources::operation(source, PAYLOAD, &review, Scope::OperationOnce).unwrap();
    question.effect = Effect::Authorize(Box::new(bound));
    question.review = Some(review);
    Asked::of_call(question, call(id))
}

/// No stop holds the call of [`asks`].
fn out() -> Out {
    let root = TempDir::in_memory("out");
    let stops = Stops::of(root.path(), "a1").unwrap();
    let number = stops.make().unwrap().number;
    let work = Work {
        number,
        owners: true,
    };
    match stops.go_out("cli:main", work).unwrap() {
        Going::Out(out) => out,
        Going::Held(..) => panic!("a stop holds it"),
    }
}

/// A webhook's question, which nobody waits on.
fn posted(wait: u64) -> QuestionSet {
    question("webhook", "external.consent", wait)
}

fn person() -> Ingress {
    Ingress {
        actor: Actor::Owner,
        route: CHAT.into(),
        surface: "telegram".into(),
        input_kind: InputKind::Typed,
    }
}

fn confirm(yes: bool) -> ResponseValue {
    let item = ItemId::new(CONFIRM_ITEM).unwrap();
    ResponseValue::Submit(SetSubmission {
        answers: [(item, ItemAnswer::Confirmation { yes })].into(),
        comment: None,
    })
}

fn event(name: &str) -> TransportEventId {
    TransportEventId::new(name).unwrap()
}

fn say(open: &Open, yes: bool, name: &str) -> anyhow::Result<Said> {
    open.answer(person(), confirm(yes), event(name), Shown::Here)
}

/// Another program finds the question `code` and says `yes` to it.
fn another_says(questions: &Questions, code: &str, yes: bool) -> Option<Said> {
    std::thread::scope(|scope| {
        let said = scope.spawn(|| {
            let open = questions.find(code).unwrap()?;
            Some(say(&open, yes, "another").unwrap())
        });
        said.join().unwrap()
    })
}

fn left_open(questions: &Questions) -> Vec<String> {
    names(&questions.open).unwrap()
}

#[test]
fn a_yes_makes_exactly_the_call_shown_once() {
    let (_root, questions) = folder("exact");
    let mut waiting = questions.ask(asks("one")).unwrap();
    assert!(
        waiting.start(PAYLOAD, &out()).is_err(),
        "nobody has answered"
    );
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert_eq!(say(&open, YES, "e").unwrap(), Said::Counted);
    let ending = waiting.wait().unwrap().unwrap();
    assert!(ending.is_yes(&waiting.asked().question));
    assert!(waiting.start(b"another call", &out()).is_err());
    waiting.start(PAYLOAD, &out()).unwrap();
    assert!(waiting.start(PAYLOAD, &out()).is_err(), "it was made twice");
    let settled = waiting.settle(Outcome::Ran).unwrap();
    assert_eq!(settled.outcome, Outcome::Ran);
    assert_eq!(left_open(&questions), Vec::<String>::new());
    let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
    assert_eq!(fate, Fate::Ended(Outcome::Ran));
}

#[test]
fn a_no_makes_no_call_and_a_yes_with_words_ends_nothing() {
    let (_root, questions) = folder("no");
    let but = ResponseValue::Submit(SetSubmission {
        comment: Some("but only the first".into()),
        ..match confirm(YES) {
            ResponseValue::Submit(submission) => submission,
            ResponseValue::Dismiss { .. } => unreachable!(),
        }
    });
    let dismiss = ResponseValue::Dismiss { comment: None };
    let waiting = questions.ask(asks("words")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    let said = open.answer(person(), but, event("e"), Shown::Here).unwrap();
    assert_eq!(said, Said::Unclear);
    assert!(open.ending().unwrap().is_none());
    assert!(waiting.start(PAYLOAD, &out()).is_err());
    for (n, value) in [confirm(false), dismiss].into_iter().enumerate() {
        let mut waiting = questions.ask(asks(&n.to_string())).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        open.answer(person(), value, event("e"), Shown::Here)
            .unwrap();
        waiting.wait().unwrap().unwrap();
        assert!(waiting.start(PAYLOAD, &out()).is_err());
    }
}

#[test]
fn a_second_answer_is_told_the_first_and_the_same_one_again_that_it_counted() {
    let (_root, questions) = folder("second");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert_eq!(say(&open, false, "first").unwrap(), Said::Counted);
    assert_eq!(say(&open, false, "first").unwrap(), Said::Counted);
    let Said::Ended(ending) = say(&open, YES, "second").unwrap() else {
        panic!("two answers counted");
    };
    assert!(!ending.is_yes(&open.asked.question));
}

#[test]
fn an_answer_after_the_asker_left_or_died_or_after_its_time_allows_nothing() {
    let (_root, questions) = folder("late");
    let waiting = questions.ask(asks("left")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    waiting.end(How::CallerLeft).unwrap();
    assert!(matches!(say(&open, YES, "e").unwrap(), Said::Ended(e) if e.how == How::CallerLeft));

    let waiting = questions.ask(asks("died")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    drop(waiting);
    assert!(matches!(say(&open, YES, "e").unwrap(), Said::Ended(e) if e.how == How::AskerGone));

    let mut late = asks("late");
    late.question.created_at -= 600;
    late.question.expires_at -= 600;
    let mut waiting = questions.ask(late).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert!(matches!(say(&open, YES, "e").unwrap(), Said::Ended(e) if e.how == How::TimedOut));
    assert_eq!(waiting.wait().unwrap().unwrap().how, How::TimedOut);
    assert!(waiting.start(PAYLOAD, &out()).is_err());
}

#[test]
fn an_answer_counts_only_from_its_person_and_where_it_was_asked() {
    let (_root, questions) = folder("who");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    let from_chat = |by| open.answer(by, confirm(YES), event("e"), Shown::InChat);
    assert!(from_chat(person()).is_err(), "it was never asked there");
    let place = Place {
        sent: true,
        messages: vec!["7".into()],
        ..Place::on(CHAT, "telegram")
    };
    open.sent_to(vec![place.clone()]).unwrap();
    let mut other = person();
    other.actor = "user:o1t2h3e4r5u6".parse().unwrap();
    assert!(from_chat(other).is_err(), "someone else answered");
    let mut elsewhere = person();
    elsewhere.route = "telegram:2".into();
    assert!(from_chat(elsewhere).is_err());
    assert_eq!(from_chat(person()).unwrap(), Said::Counted);
    let why = "the tool was removed".into();
    let settled = waiting.settle(Outcome::NeverMade { why }).unwrap();
    assert_eq!(settled.places, [place]);
}

#[test]
fn an_asker_wakes_as_its_question_ends() {
    let (_root, questions) = folder("wakes");
    let mut waiting = questions.ask(asks("one")).unwrap();
    assert_eq!(waiting.unwatched(), None);
    let code = waiting.code().to_string();
    std::thread::scope(|scope| {
        let waits = scope.spawn(move || {
            let start = Instant::now();
            let ending = waiting.wait().unwrap().unwrap();
            (ending, start.elapsed())
        });
        another_says(&questions, &code, YES);
        let (ending, took) = waits.join().unwrap();
        assert!(matches!(ending.how, How::Answered { .. }));
        assert!(took < UNWATCHED_LOOK, "it took {took:?}: nothing woke it");
    });
}

/// The program that asked is killed at each change it makes, around a yes
/// from someone else. Whatever it left, its call is made once at most,
/// and what's said of the call is true.
#[test]
fn an_asker_killed_at_any_point_never_leaves_a_call_misreported() {
    for sweeps_first in [false, true] {
        let mut fates = Vec::new();
        let out = out();
        for changes in 0.. {
            let (_root, questions) = folder("killed");
            let mut made = 0;
            let (_, killed) = killed_after(changes, || -> anyhow::Result<()> {
                let mut waiting = questions.ask(asks("one"))?;
                another_says(&questions, waiting.code(), YES);
                waiting.wait()?.context("no ending")?;
                waiting.start(PAYLOAD, &out)?;
                made += 1;
                waiting.settle(Outcome::Ran)?;
                Ok(())
            });
            for code in questions.codes().unwrap() {
                let said = another_says(&questions, &code, YES);
                assert!(said.is_some(), "a question that waits can be answered");
            }
            if sweeps_first {
                questions.sweep().unwrap();
            }
            let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
            match made {
                0 => assert!(
                    matches!(fate, Fate::NeverMade | Fate::NotKnown),
                    "killed after {changes} changes, a call never made is {fate:?}"
                ),
                1 => assert!(
                    matches!(fate, Fate::Ended(Outcome::Ran) | Fate::NotKnown),
                    "killed after {changes} changes, a call that was made is {fate:?}"
                ),
                _ => panic!("it was made {made} times"),
            }
            fates.push(fate);
            questions.sweep().unwrap();
            assert_eq!(left_open(&questions), Vec::<String>::new());
            if !killed {
                break;
            }
        }
        assert!(fates.len() > 10, "{fates:?}");
        for seen in [Fate::NeverMade, Fate::NotKnown, Fate::Ended(Outcome::Ran)] {
            assert!(fates.contains(&seen), "{seen:?} never came of a kill");
        }
    }
}

/// Whoever answers is killed at each change it makes. The question takes
/// the next answer, or has ended with that one, whole.
#[test]
fn an_answer_killed_at_any_point_counts_whole_or_not_at_all() {
    for changes in 0.. {
        let (_root, questions) = folder("killed-answer");
        let mut waiting = questions.ask(asks("one")).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        let (said, killed) = killed_after(changes, || say(&open, YES, "first"));
        let saved = waiting.ending().unwrap().is_some();
        assert_eq!(said.is_ok(), saved, "killed after {changes}: {said:?}");
        let next = say(&open, false, "next").unwrap();
        let ending = waiting.wait().unwrap().unwrap();
        let yes = ending.is_yes(&waiting.asked().question);
        assert_eq!(yes, next != Said::Counted, "killed after {changes}");
        assert_eq!(waiting.start(PAYLOAD, &out()).is_ok(), yes);
        if !killed {
            return;
        }
    }
}

/// A sweep is itself killed at each change, and the next one finishes.
#[test]
fn a_sweep_killed_at_any_point_is_finished_by_the_next() {
    for changes in 0.. {
        let (_root, questions) = folder("killed-sweep");
        let waiting = questions.ask(asks("one")).unwrap();
        another_says(&questions, waiting.code(), YES);
        waiting.start(PAYLOAD, &out()).unwrap();
        drop(waiting);
        let (_, killed) = killed_after(changes, || questions.sweep());
        questions.sweep().unwrap();
        assert_eq!(left_open(&questions), Vec::<String>::new());
        let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
        assert_eq!(fate, Fate::NotKnown, "killed after {changes}");
        if !killed {
            return;
        }
    }
}

/// An answer, a stop, the caller leaving, a steer and the time all race.
/// Everyone is told the one ending, and the call is made only on a yes.
#[test]
fn of_every_ending_that_races_one_wins_and_all_are_told_it() {
    let yeses = AtomicUsize::new(0);
    for round in 0..60 {
        let (_root, questions) = folder("race");
        let mut waiting = questions.ask(asks("one")).unwrap();
        let code = waiting.code().to_string();
        let start = std::sync::Barrier::new(5);
        std::thread::scope(|scope| {
            let answers: Vec<_> = (0..2)
                .map(|n| {
                    let (questions, code, start) = (&questions, &code, &start);
                    scope.spawn(move || {
                        let open = questions.find(code).unwrap().unwrap();
                        start.wait();
                        say(&open, YES, &format!("e{n}")).unwrap()
                    })
                })
                .collect();
            let stops = (round % 3 == 0).then(|| {
                scope.spawn(|| {
                    let open = questions.find(&code).unwrap().unwrap();
                    start.wait();
                    open.stop().unwrap()
                })
            });
            let steers = (round % 3 == 1).then(|| {
                scope.spawn(|| {
                    start.wait();
                    questions
                        .give_up(&call("one"), Instant::now() + Duration::from_secs(20))
                        .unwrap()
                })
            });
            if round % 3 == 2 {
                scope.spawn(|| start.wait());
            }
            let asks = scope.spawn(|| {
                start.wait();
                if round % 2 == 0 {
                    waiting.end(How::CallerLeft).unwrap();
                }
                let ending = waiting.wait().unwrap().unwrap();
                let made = waiting.start(PAYLOAD, &out()).is_ok();
                let yes = ending.is_yes(&waiting.asked().question);
                // A steer after the yes still stops a call not made yet.
                assert!(made == yes || yes && round % 3 == 1);
                let outcome = match made {
                    true => Outcome::Ran,
                    false => Outcome::NeverMade { why: "no".into() },
                };
                waiting.settle(outcome).unwrap()
            });
            start.wait();
            let settled = asks.join().unwrap();
            let answered = matches!(settled.ending.how, How::Answered { .. });
            let mut counted = 0;
            for said in answers {
                match said.join().unwrap() {
                    Said::Counted => counted += 1,
                    Said::Ended(ending) => assert_eq!(*ending, settled.ending),
                    Said::Unclear => panic!("a plain answer"),
                    Said::Unconfirmed(why) => panic!("{why}"),
                }
            }
            assert_eq!(counted, usize::from(answered), "{:?}", settled.ending);
            if let Some(stopped) = stops {
                assert_eq!(stopped.join().unwrap(), settled.ending);
            }
            if let Some(fate) = steers {
                let made = settled.outcome == Outcome::Ran;
                let said = match made {
                    true => Fate::Ended(Outcome::Ran),
                    false => Fate::NeverMade,
                };
                assert_eq!(fate.join().unwrap(), said);
            }
            yeses.fetch_add(counted, Ordering::Relaxed);
        });
        assert_eq!(left_open(&questions), Vec::<String>::new());
    }
    let yeses = yeses.load(Ordering::Relaxed);
    assert!(yeses > 0, "no yes ever won, so nothing was raced");
}

/// The question was settled and cleared after this program read it, so
/// the ending's name is free again.
#[test]
fn an_ending_after_the_question_was_settled_is_told_the_one_that_counted() {
    let (_root, questions) = folder("after");
    let mut waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    let same = questions.find(waiting.code()).unwrap().unwrap();
    assert_eq!(say(&same, YES, "first").unwrap(), Said::Counted);
    waiting.wait().unwrap();
    waiting.start(PAYLOAD, &out()).unwrap();
    let settled = waiting.settle(Outcome::Ran).unwrap();
    assert_eq!(open.stop().unwrap(), settled.ending);
    assert_eq!(left_open(&questions), Vec::<String>::new());
}

/// As above, with another late ending in the name when this one tries it.
#[test]
fn an_ending_that_loses_to_a_late_one_is_told_the_one_that_counted() {
    let (_root, questions) = folder("after-late");
    let waiting = questions.ask(asks("one")).unwrap();
    let find = || questions.find(waiting.code()).unwrap().unwrap();
    let (open, late) = (find(), find());
    waiting.end(How::Stopped).unwrap();
    let why = "you stopped it".to_string();
    let settled = waiting.settle(Outcome::NeverMade { why }).unwrap();
    // Killed once its ending has the name, before it looks any further.
    let how = How::Answered {
        by: person(),
        value: confirm(YES),
        event: event("late"),
    };
    let (_, killed) = killed_after(4, || late.end(how));
    assert!(killed && left_open(&questions).iter().any(|name| name.ends_with(END)));
    assert_eq!(open.stop().unwrap(), settled.ending);
    questions.sweep().unwrap();
    assert_eq!(left_open(&questions), Vec::<String>::new());
}

#[test]
fn a_call_given_up_before_its_question_is_never_made() {
    let (_root, questions) = folder("mark");
    let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
    assert_eq!(fate, Fate::NotKnown);
    let waiting = questions.ask(asks("one")).unwrap();
    let ended = waiting.ending().unwrap();
    assert!(ended.is_some_and(|ending| ending.how == How::GivenUp));
    assert!(waiting.start(PAYLOAD, &out()).is_err());
    questions.let_go(&call("one")).unwrap();
    assert!(!questions.is_given_up(&call("one")).unwrap());
    // Another conversation may name its call the same.
    let mut other = call("one");
    questions.give_up(&other, Instant::now()).unwrap();
    other.log = "c07b".into();
    assert!(!questions.is_given_up(&other).unwrap());
    questions.let_go_of_all(0).unwrap();
    assert!(names(&questions.left).unwrap().is_empty());
}

/// A mark and a question made at the same moment: one sees the other.
#[test]
fn a_call_given_up_as_it_asks_is_never_made_once_thats_said() {
    for _ in 0..100 {
        let (_root, questions) = folder("mark-race");
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let asks = scope.spawn(|| {
                start.wait();
                let mut waiting = questions.ask(asks("one")).unwrap();
                another_says(&questions, waiting.code(), YES);
                waiting.wait().unwrap().unwrap();
                waiting.start(PAYLOAD, &out()).is_ok()
            });
            start.wait();
            let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
            let made = asks.join().unwrap();
            assert!(!made || fate != Fate::NeverMade, "it was made all the same");
        });
    }
}

#[test]
fn a_call_being_made_is_waited_for() {
    let (_root, questions) = folder("going");
    let waiting = questions.ask(asks("one")).unwrap();
    another_says(&questions, waiting.code(), YES);
    waiting.start(PAYLOAD, &out()).unwrap();
    let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
    assert_eq!(fate, Fate::StillGoing);
    questions.let_go_of_all(0).unwrap();
    std::thread::scope(|scope| {
        let long = Instant::now() + Duration::from_secs(20);
        let questions = &questions;
        let asked = scope.spawn(move || questions.give_up(&call("one"), long).unwrap());
        waiting.settle(Outcome::Ran).unwrap();
        assert_eq!(asked.join().unwrap(), Fate::Ended(Outcome::Ran));
    });
}

#[test]
fn a_posted_question_takes_an_answer_with_nobody_holding_it() {
    let (_root, questions) = folder("posted");
    let code = questions.post(posted(600)).unwrap();
    assert!(questions.sweep().unwrap().is_empty(), "it still waits");
    assert!(!questions.any_held().unwrap(), "its agent may sleep");
    let open = questions.find(&code.to_ascii_uppercase()).unwrap().unwrap();
    assert_eq!(say(&open, YES, "e").unwrap(), Said::Counted);
    let settled = questions.settled(&code).unwrap().unwrap();
    let resolution = settled.ending.resolution(&open.asked.question);
    assert_eq!(resolution.trigger, Trigger::UserSubmission);
    assert!(questions.find(&code).unwrap().is_none());

    let mut old = posted(600);
    old.created_at -= 600;
    old.expires_at -= 600;
    let code = questions.post(old).unwrap();
    assert_eq!(questions.sweep().unwrap()[0].ending.how, How::TimedOut);
    assert!(questions.settled(&code).unwrap().is_some());
    assert!(questions.post(asks("one").question).is_err());
    let nobodys = Asked::to_reply(asks("one").question, None);
    assert!(nobodys.is_err(), "nobody could give its call up");
}

#[test]
fn an_older_questions_ending_isnt_a_new_ones_of_the_same_code() {
    let (_root, questions) = folder("reused");
    let waiting = questions.ask(asks("one")).unwrap();
    let old = Ending {
        question: RequestId::new("older").unwrap(),
        how: How::Answered {
            by: person(),
            value: confirm(YES),
            event: event("old"),
        },
        at: now(),
    };
    let name = format!("{}{END}", waiting.code());
    put(&questions.open, &name, &old, Lasts::Whole).unwrap();
    assert!(
        waiting.start(PAYLOAD, &out()).is_err(),
        "an older yes allowed it"
    );
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert_eq!(say(&open, YES, "new").unwrap(), Said::Counted);
}

#[test]
fn an_asker_at_its_limits_changes_nothing_for_another() {
    let (_root, questions) = folder("limits");
    let held: Vec<_> = (0..MAX_ASKER_WAITING)
        .map(|n| questions.ask(asks(&n.to_string())).unwrap())
        .collect();
    let refused = questions.ask(asks("more")).err().unwrap().to_string();
    assert!(refused.contains("the most Link keeps"), "{refused}");
    questions.post(posted(600)).unwrap();
    let open = questions.find(held[0].code()).unwrap().unwrap();
    assert_eq!(say(&open, YES, "e").unwrap(), Said::Counted);
    assert!(questions.any_held().unwrap());
}

/// Sandboxes that run no agent share a folder, and none is refused, or
/// loses what it was told, for what another asked.
#[test]
fn a_sandbox_at_its_limits_changes_nothing_for_another() {
    let (_root, questions) = folder("sandboxes");
    let of = |name: &str, id: &str| {
        let mut asked = asks(id);
        asked.question.requester.routing_agent = None;
        asked.question.requester.label = name.into();
        asked
    };
    let held: Vec<_> = (0..MAX_ASKER_WAITING)
        .map(|n| questions.ask(of("one", &n.to_string())).unwrap())
        .collect();
    let refused = questions.ask(of("one", "more")).err().unwrap().to_string();
    assert!(refused.starts_with("one has 100"), "{refused}");
    let other = questions.ask(of("two", "first")).unwrap();
    let kept = |waiting: Waiting| {
        waiting.end(How::CallerLeft).unwrap();
        let why = "its caller left".into();
        waiting.settle(Outcome::NeverMade { why }).unwrap().code
    };
    let folders = [kept(other), kept(held.into_iter().next().unwrap())].map(|code| {
        let end = format!(".{code}.json");
        let found = questions.settled_where(|_| true, |name| name.ends_with(&end));
        let (asker, _) = found.unwrap().pop().unwrap();
        assert_eq!(source_of(&asker), "sandbox");
        asker
    });
    assert_ne!(folders[0], folders[1]);
}

#[test]
fn a_question_larger_than_its_askers_part_waits_alone() {
    let (_root, questions) = folder("large");
    let large = |id: &str, bytes: usize| {
        let mut asked = asks(id);
        let mut review = asked.question.review.take().unwrap();
        review.exact_operation = "x".repeat(bytes);
        if let Effect::Authorize(bound) = &mut asked.question.effect {
            bound.review_digest = link_approvals::review_digest(&review).unwrap();
        }
        asked.question.review = Some(review);
        asked
    };
    let six = 6 * 1024 * 1024;
    let waiting = questions.ask(large("one", six)).unwrap();
    assert!(questions.ask(asks("two")).is_err());
    waiting.end(How::CallerLeft).unwrap();
    let why = "its caller left".to_string();
    waiting.settle(Outcome::NeverMade { why }).unwrap();
    let small = questions.ask(asks("two")).unwrap();
    assert!(questions.ask(large("three", six)).is_err());
    drop(small);
    assert!(questions.ask(large("four", MAX_QUESTION_BYTES)).is_err());
}

#[test]
fn an_agent_asks_only_so_much_in_a_day() {
    let (_root, questions) = folder("day");
    let asks = |prompt: &str| {
        let mut question = question("agent", "question", 600);
        question.questions[0].prompt = prompt.into();
        Asked::to_reply(question, None).unwrap()
    };
    assert!(
        questions
            .ask(asks(&"x".repeat(MAX_PROPOSAL_BYTES)))
            .is_err()
    );
    for _ in 0..MAX_ASKED_A_DAY {
        let waiting = questions.ask(asks("Which one?")).unwrap();
        waiting.end(How::CallerLeft).unwrap();
        waiting.settle(Outcome::NoCall).unwrap();
    }
    let refused = questions.ask(asks("Which?")).err().unwrap().to_string();
    assert!(refused.contains("ask again tomorrow"), "{refused}");
}

#[test]
fn settled_questions_leave_at_their_time_or_when_there_are_too_many() {
    let (_root, questions) = folder("prune");
    for n in 0..3 {
        let waiting = questions.ask(asks(&n.to_string())).unwrap();
        waiting.end(How::CallerLeft).unwrap();
        let why = "x".repeat(MAX_OUTCOME_BYTES * 2);
        let settled = waiting.settle(Outcome::NeverMade { why }).unwrap();
        let Outcome::NeverMade { why } = settled.outcome else {
            panic!("another outcome");
        };
        assert_eq!(why.len(), MAX_OUTCOME_BYTES);
    }
    let folder = questions.settled_folder("sandbox").unwrap().unwrap();
    for n in 0..MAX_ASKER_SETTLED {
        let mut file = folder
            .create_new(OsStr::new(&format!("old-{n}.json")), 0o600)
            .unwrap();
        std::io::Write::write_all(&mut file, b"{}").unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(now() - 60))
            .unwrap();
    }
    settling::prune(&folder, MAX_ASKER_SETTLED, now(), None).unwrap();
    let kept = names(&folder).unwrap();
    assert_eq!(kept.len(), MAX_ASKER_SETTLED);
    let newest = kept.iter().filter(|name| !name.starts_with("old-"));
    assert_eq!(newest.count(), 3, "a newer one left before an older");
    settling::prune(&folder, MAX_ASKER_SETTLED, now() + SETTLED_SECS, None).unwrap();
    assert!(names(&folder).unwrap().is_empty());
}

#[test]
fn one_question_that_cant_be_read_hides_no_other() {
    let (root, questions) = folder("damaged");
    let waiting = questions.ask(asks("one")).unwrap();
    std::fs::write(root.join("a1/open/abcdef.none.sandbox.question.json"), "{").unwrap();
    let listed = questions.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].code, waiting.code());
}

/// A failing disk may leave a file empty. Whichever it is, the rest go on,
/// and what's said of its call is never that it wasn't made.
#[test]
fn a_damaged_file_stops_no_sweep_and_no_one_who_gives_its_call_up() {
    for (end, sweeps_first) in [QUESTION, END, STARTED, SENT, JSON]
        .into_iter()
        .flat_map(|end| [(end, false), (end, true)])
    {
        let (root, questions) = folder("empty");
        let waiting = questions.ask(asks("one")).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        open.sent_to(vec![]).unwrap();
        another_says(&questions, waiting.code(), YES);
        waiting.start(PAYLOAD, &out()).unwrap();
        if end == JSON {
            // Killed once it's settled, before the rest is removed.
            let settled = || waiting.settle(Outcome::Ran);
            let (settled, _) = killed_after(6, settled);
            assert!(settled.is_err() && questions.settled(&open.code).unwrap().is_some());
            let at = format!("a1/settled/sandbox/{}", open.settled_name().unwrap());
            std::fs::write(root.join(at), "").unwrap();
        } else {
            drop(waiting);
            let names = left_open(&questions);
            let name = names.iter().find(|name| name.ends_with(end)).unwrap();
            std::fs::write(root.join("a1/open").join(name), "").unwrap();
        }
        let other = questions.ask(asks("two")).unwrap();
        let code = other.code().to_string();
        drop(other);
        if sweeps_first {
            questions.sweep().unwrap();
        }
        let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
        assert_eq!(fate, Fate::NotKnown, "{end}, {sweeps_first}");
        questions.sweep().unwrap();
        questions.sweep().unwrap();
        // It was asked in no chat, so none is to be told.
        assert!(questions.owed().unwrap().is_empty());
        assert_eq!(left_open(&questions), Vec::<String>::new(), "{end}");
        assert!(questions.settled(&code).unwrap().is_some());
    }
}

/// It says what it says, to a newer Link, so nothing removes it.
#[test]
fn a_newer_releases_question_outlasts_a_sweep() {
    let (root, questions) = folder("newer");
    let mut old = posted(600);
    old.created_at -= 600;
    old.expires_at -= 600;
    let code = questions.post(old).unwrap();
    let at = root.join("a1/open").join(&left_open(&questions)[0]);
    let text = std::fs::read_to_string(&at).unwrap();
    let newer = text.replacen("\"schema\":1", "\"schema\":2", 1);
    assert_ne!(newer, text);
    std::fs::write(&at, &newer).unwrap();
    assert!(questions.sweep().unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(&at).unwrap(), newer);
    let err = questions.find(&code).err().unwrap();
    assert!(link_files::schema::is_newer(&err), "{err:#}");
}

/// Whether it was made can't be told, and it isn't from here on.
#[test]
fn a_call_whose_question_a_newer_release_wrote_can_be_given_up() {
    let (root, questions) = folder("newer-call");
    let waiting = questions.ask(asks("one")).unwrap();
    let at = root.join("a1/open").join(&left_open(&questions)[0]);
    let text = std::fs::read_to_string(&at).unwrap();
    // Its own is the last: a yes names one too.
    let (before, after) = text.rsplit_once("\"schema\":1").unwrap();
    let newer = format!("{before}\"schema\":2{after}");
    std::fs::write(&at, &newer).unwrap();
    let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
    assert_eq!(fate, Fate::NotKnown);
    assert!(questions.is_given_up(&call("one")).unwrap());
    assert_eq!(std::fs::read_to_string(&at).unwrap(), newer);
    drop(waiting);
}

/// A yes that's saved is never told as a failure.
#[test]
fn an_answer_thats_saved_and_cant_be_confirmed_says_so() {
    let (root, questions) = folder("unconfirmed");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    let at = format!("a1/settled/sandbox/{}", open.settled_name().unwrap());
    std::fs::write(root.join(at), "").unwrap();
    let said = say(&open, YES, "e").unwrap();
    assert!(matches!(said, Said::Unconfirmed(_)), "{said:?}");
    assert!(waiting.ending().unwrap().is_some());
}

#[test]
fn a_webhooks_answer_killed_at_any_point_is_told_as_it_is() {
    for changes in 0.. {
        let (_root, questions) = folder("killed-posted");
        let code = questions.post(posted(600)).unwrap();
        let open = questions.find(&code).unwrap().unwrap();
        let (said, killed) = killed_after(changes, || say(&open, YES, "e"));
        let saved = questions.settled(&code).unwrap().is_some()
            || left_open(&questions).iter().any(|name| name.ends_with(END));
        assert_eq!(said.is_ok(), saved, "killed after {changes}: {said:?}");
        if saved {
            questions.sweep().unwrap();
            let settled = questions.settled(&code).unwrap().unwrap();
            assert!(matches!(settled.ending.how, How::Answered { .. }));
        }
        if !killed {
            return;
        }
    }
}

#[test]
fn an_answer_delivered_again_hears_that_it_counted_though_its_over() {
    let (root, questions) = folder("again");
    let waiting = questions.ask(asks("one")).unwrap();
    let code = waiting.code().to_string();
    let answer = |value, name| {
        let value = confirm(value);
        questions
            .answer(&code, person(), value, event(name), Shown::Here)
            .unwrap()
            .unwrap()
    };
    assert_eq!(answer(YES, "e"), Said::Counted);
    // As if its time had passed, in the file its asker holds.
    let at = root
        .join("a1/open")
        .join(questions.waiting().unwrap()[0].file());
    let mut asked = waiting.asked().clone();
    asked.question.created_at -= 600;
    asked.question.expires_at -= 600;
    std::fs::write(&at, print_json(&asked).unwrap()).unwrap();
    assert_eq!(answer(YES, "e"), Said::Counted, "its time had passed");
    waiting.settle(Outcome::Ran).unwrap();
    assert_eq!(answer(YES, "e"), Said::Counted, "it was settled");
    assert!(matches!(answer(false, "other"), Said::Ended(_)));
}

/// A call sent twice, to two programs at once, asks its owner once.
#[test]
fn a_call_asks_its_question_once_whoever_asks_it() {
    let (_root, questions) = folder("asked-once");
    let waiting = std::thread::scope(|scope| {
        let asks: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| questions.ask_once(asks("one"))))
            .collect();
        let asked = asks.into_iter().map(|one| one.join().unwrap());
        asked.filter_map(Result::ok).collect::<Vec<_>>()
    });
    assert_eq!(waiting.len(), 1);
    assert_eq!(questions.list().unwrap().len(), 1);
}

#[test]
fn all_who_ask_at_once_stay_within_their_askers_limits() {
    let (_root, questions) = folder("limits-race");
    let held: Vec<_> = (0..MAX_ASKER_WAITING - 2)
        .map(|n| questions.ask(asks(&n.to_string())).unwrap())
        .collect();
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for n in 0..8 {
            let (questions, start) = (&questions, &start);
            scope.spawn(move || {
                start.wait();
                let asked = questions.ask(asks(&format!("more-{n}")));
                start.wait();
                drop(asked);
            });
        }
    });
    assert_eq!(questions.codes().unwrap().len(), MAX_ASKER_WAITING);
    drop(held);
}

/// The wall clock was set back an hour just after this was asked.
#[test]
fn a_clock_set_back_neither_holds_a_question_nor_drops_what_was_just_settled() {
    let (_root, questions) = folder("clock");
    let mut waiting = questions.ask(asks("one")).unwrap();
    waiting.over = Instant::now();
    assert_eq!(waiting.wait().unwrap().unwrap().how, How::TimedOut);

    let folder = questions.make_settled_folder("sandbox").unwrap();
    for (name, at) in [("new.json", 0), ("a.json", now()), ("b.json", now())] {
        let file = folder.create_new(OsStr::new(name), 0o600).unwrap();
        file.set_len(MAX_SETTLED_BYTES).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(at))
            .unwrap();
    }
    settling::prune(&folder, MAX_ASKER_SETTLED, now(), Some("new.json")).unwrap();
    assert!(names(&folder).unwrap().contains(&"new.json".to_string()));
}

/// The yes is there and its asker hasn't made the call yet.
#[test]
fn a_call_given_up_as_its_allowed_is_not_made_later() {
    let (_root, questions) = folder("allowed");
    let waiting = questions.ask(asks("one")).unwrap();
    another_says(&questions, waiting.code(), YES);
    let fate = questions.give_up(&call("one"), Instant::now()).unwrap();
    assert_eq!(fate, Fate::StillGoing);
    assert!(
        waiting.start(PAYLOAD, &out()).is_err(),
        "it was made all the same"
    );
}

#[test]
fn calls_given_up_long_ago_leave_room_for_new_ones() {
    let (_root, questions) = folder("left");
    for n in 0..MAX_LEFT {
        questions
            .give_up(&call(&n.to_string()), Instant::now())
            .unwrap();
    }
    assert!(questions.give_up(&call("new"), Instant::now()).is_err());
    let old = UNIX_EPOCH + Duration::from_secs(now() - LEFT_SECS);
    let name = &names(&questions.left).unwrap()[0];
    let mark = questions
        .left
        .open_file(OsStr::new(name), libc::O_RDWR, 0)
        .unwrap();
    mark.set_modified(old).unwrap();
    questions.give_up(&call("new"), Instant::now()).unwrap();
}

#[test]
fn an_agents_id_names_one_folder() {
    let root = TempDir::in_memory("ids");
    for id in ["", "..", "a/b", "a b"] {
        assert!(Questions::of(root.path(), id).is_err(), "{id:?}");
    }
}

mod answers;
mod named;
mod second;
mod telling;

/// A program that looks again reads only the folders that changed since,
/// and one that can't be read keeps no other from it.
#[test]
fn only_what_changed_is_looked_at_again() {
    let (root, one) = folder("changed");
    let other = Questions::of(root.path(), "b2").unwrap();
    let mut looked = Looked::default();
    let mut look = || -> Vec<String> {
        let found = Questions::changed(root.path(), &mut looked).unwrap();
        found.into_iter().map(|its| its.agent).collect()
    };
    let settle = |agent: &str| {
        let open = std::fs::File::open(root.path().join(agent).join("open")).unwrap();
        let earlier = std::time::SystemTime::now() - CHANGE_SETTLES * 2;
        open.set_modified(earlier).unwrap();
    };
    settle("a1");
    settle("b2");
    assert_eq!(look(), ["a1", "b2"]);
    assert!(look().is_empty());
    // One that changed just now may change again at the same time.
    let _waiting = other.ask(asks("one")).unwrap();
    assert_eq!(look(), ["b2"]);
    assert_eq!(look(), ["b2"]);
    drop(one);
}
