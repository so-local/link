//! What a call and a question are named by, and what their folders keep.

use super::*;

fn gives_up(questions: &Questions, call: &Call) -> Fate {
    questions.give_up(call, Instant::now()).unwrap()
}

/// Its conversation was deleted and used again, so its log counts from
/// the start again.
#[test]
fn a_call_named_as_one_of_a_deleted_conversation_is_another() {
    let (_root, questions) = folder("named-again");
    let old = questions.ask(asks("0")).unwrap();
    another_says(&questions, old.code(), YES);
    old.start(PAYLOAD, &out()).unwrap();
    old.settle(Outcome::Ran).unwrap();
    let given_up = questions.ask(asks("1")).unwrap();
    gives_up(&questions, &call("1"));
    let why = "Given up".into();
    given_up.settle(Outcome::NeverMade { why }).unwrap();

    for id in ["0", "1"] {
        let new = Call {
            log: "c07b".into(),
            ..call(id)
        };
        let waiting = questions
            .ask(Asked::of_call(asks(id).question, new.clone()))
            .unwrap();
        assert!(
            waiting.ending().unwrap().is_none(),
            "{id} ended as it began"
        );
        assert_eq!(gives_up(&questions, &new), Fate::NeverMade);
    }
}

#[test]
fn a_call_that_names_no_log_or_no_id_is_refused() {
    let (_root, questions) = folder("no-log");
    let nowhere = Call {
        log: String::new(),
        ..call("0")
    };
    let asked = Asked::of_call(asks("0").question, nowhere);
    assert!(questions.ask(asked).is_err());
    let asked = Asked::of_call(asks("").question, call(""));
    assert!(questions.ask(asked).is_err(), "it names no call");
}

#[test]
fn a_yes_makes_no_call_whose_own_stops_werent_looked_at() {
    let (root, questions) = folder("other-stops");
    let stops = Stops::of(root.path(), "a1").unwrap();
    let number = stops.make().unwrap().number;
    let work = Work {
        number,
        owners: true,
    };
    let waiting = questions.ask(asks("one")).unwrap();
    another_says(&questions, waiting.code(), YES);
    let Going::Out(other) = stops.go_out("telegram:2", work).unwrap() else {
        panic!("a stop holds it");
    };
    let refused = waiting.start(PAYLOAD, &other).unwrap_err();
    assert!(matches!(refused, Refused::Failed(_)));
    let refused = waiting.start(PAYLOAD, &stops.go_out_unnamed().unwrap());
    assert!(refused.is_err());
    let another = Stops::of(root.path(), "b2").unwrap();
    let number = another.make().unwrap().number;
    let work = Work { number, ..work };
    let Going::Out(others) = another.go_out("cli:main", work).unwrap() else {
        panic!("a stop holds it");
    };
    let refused = waiting.start(PAYLOAD, &others).unwrap_err();
    assert!(
        matches!(refused, Refused::Failed(_)),
        "another agent's stops"
    );
    // One whose harness names no conversation has only that lock.
    let nowhere = Call {
        conversation: None,
        ..call("two")
    };
    let unnamed = questions
        .ask(Asked::of_call(asks("two").question, nowhere))
        .unwrap();
    another_says(&questions, unnamed.code(), YES);
    assert!(unnamed.start(PAYLOAD, &out()).is_err());
    let lock = stops.go_out_unnamed().unwrap();
    unnamed.start(PAYLOAD, &lock).unwrap();
    waiting.start(PAYLOAD, &out()).unwrap();
}

/// Its file was changed to name none.
#[test]
fn a_question_that_allows_a_call_it_doesnt_name_is_damaged() {
    let (root, questions) = folder("nameless");
    let waiting = questions.ask(asks("one")).unwrap();
    let mut asked = waiting.asked().clone();
    asked.call = None;
    let name = Name::of(waiting.code(), &asked).unwrap();
    let at = root.join("a1/open").join(name.file());
    std::fs::write(at, print_json(&asked).unwrap()).unwrap();
    assert!(is_unreadable(&questions.load(name).err().unwrap()));
}

/// It was settled as the bridge sent it to a chat, and no other will say
/// so there.
#[test]
fn whoever_notes_a_chat_hears_whether_the_question_is_still_open() {
    let (_root, questions) = folder("noted-late");
    let place = Place::on(CHAT, "telegram");
    let waiting = questions.ask(asks("one")).unwrap();
    let open = questions.find(waiting.code()).unwrap().unwrap();
    assert!(open.sent_to(vec![place.clone()]).unwrap());
    waiting.end(How::CallerLeft).unwrap();
    assert!(!open.sent_to(vec![place.clone()]).unwrap(), "it ended");
    let why = "its caller left".to_string();
    waiting.settle(Outcome::NeverMade { why }).unwrap();
    assert!(!open.sent_to(vec![place.clone()]).unwrap());
    assert_eq!(questions.owed().unwrap()[0].places, [place]);
}

/// Webhooks come and go, and their questions are from outside.
#[test]
fn a_webhooks_folder_keeps_few_and_goes_once_its_empty() {
    let (root, questions) = folder("webhooks");
    let code = questions.post(posted(600)).unwrap();
    let asker = questions.waiting().unwrap()[0].asker.clone();
    let at = root.join("a1/settled").join(&asker);
    questions.sweep().unwrap();
    assert!(at.exists(), "a question of its waits");
    let open = questions.find(&code).unwrap().unwrap();
    say(&open, YES, "e").unwrap();
    let kept = questions.settled_folder(&asker).unwrap().unwrap();
    for n in 0..MAX_WEBHOOK_SETTLED {
        kept.create_new(OsStr::new(&format!("{n}.json")), 0o600)
            .unwrap();
    }
    questions.sweep().unwrap();
    assert_eq!(names(&kept).unwrap().len(), MAX_WEBHOOK_SETTLED);
    for name in names(&kept).unwrap() {
        remove(&kept, &name).unwrap();
    }
    // Whoever asks has its lock, and is about to write.
    let asks = questions.lock_asker(&asker, Instant::now()).unwrap();
    questions.sweep().unwrap();
    assert!(at.exists(), "it went from under who asks");
    drop(asks);
    questions.sweep().unwrap();
    assert!(!at.exists());
    questions.post(posted(600)).unwrap();
}

/// It waited for the lock of a folder that a sweep removed meanwhile.
#[test]
fn a_question_asked_as_its_folder_goes_is_counted_with_its_others() {
    let (root, questions) = folder("folder-goes");
    // Its asker is at another point each time.
    for round in 0..200 {
        goes_as_its_asked(&root, &questions, round);
    }
}

fn goes_as_its_asked(root: &TempDir, questions: &Questions, round: usize) {
    questions.make_settled_folder("webhook-a").unwrap();
    let gone = questions.settled_folder("webhook-a").unwrap().unwrap();
    let held = gone.lock(libc::LOCK_EX).unwrap();
    std::thread::scope(|scope| {
        let asks = scope.spawn(|| {
            questions
                .lock_asker("webhook-a", Instant::now() + LOCK_WAIT)
                .unwrap()
        });
        for _ in 0..round * 1000 {
            std::hint::spin_loop();
        }
        let at = root.join("a1/settled/webhook-a");
        std::fs::remove_dir(&at).unwrap();
        // Another asked meanwhile. Who waits may have made it already.
        if let Err(err) = std::fs::create_dir(&at) {
            assert_eq!(err.kind(), ErrorKind::AlreadyExists, "{err}");
        }
        drop(held);
        let _asks = asks.join().unwrap();
        let there = questions.settled_folder("webhook-a").unwrap().unwrap();
        let second = there.lock(libc::LOCK_EX | libc::LOCK_NB);
        assert!(second.is_err(), "another asks beside it, round {round}");
    });
}

#[test]
fn a_folder_named_as_a_mark_keeps_no_other_from_being_let_go() {
    let (root, questions) = folder("folder-mark");
    for name in ["0", "x"] {
        std::fs::create_dir(root.join(format!("a1/left/{name}.json"))).unwrap();
    }
    let strangers = root.join("a1/left/notes.json");
    std::fs::write(&strangers, "mine").unwrap();
    let ours = format!("{}{JSON}", call("two").key().unwrap());
    std::fs::create_dir(root.join("a1/left").join(ours)).unwrap();
    gives_up(&questions, &call("one"));
    questions.let_go_of_all(0).unwrap();
    assert!(!questions.is_given_up(&call("one")).unwrap());
    questions.forget_left().unwrap();
    assert!(strangers.exists());
}

#[test]
fn a_time_far_past_any_clock_is_refused() {
    let (_root, questions) = folder("far");
    for at in [u64::MAX, u64::MAX - 700] {
        let mut asked = asks("one");
        asked.question.created_at = at;
        asked.question.expires_at = at.saturating_add(600);
        assert!(questions.post(asked_of_none(&asked)).is_err());
        assert!(questions.ask(asked).is_err());
    }
}

fn asked_of_none(asked: &Asked) -> QuestionSet {
    QuestionSet {
        created_at: asked.question.created_at,
        expires_at: asked.question.expires_at,
        ..posted(600)
    }
}

/// Another program of the same asker was halted as it asked.
#[test]
fn an_asker_waits_for_another_only_so_long() {
    let (_root, questions) = folder("asker-halted");
    let halted = questions.lock_asker("sandbox", Instant::now()).unwrap();
    let late = questions.lock_asker("sandbox", Instant::now());
    assert!(late.is_err());
    drop(halted);
    questions.lock_asker("sandbox", Instant::now()).unwrap();
}
