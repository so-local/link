//! What a question's files promise when the program that asked is killed.

use std::path::Path;
use std::time::{Duration, Instant};

use link_interactions::approval::{Effect, PermissionReview, Scope};
use link_interactions::questions::{Asked, Call, Fate, How, Outcome, Questions, Said, Shown};
use link_interactions::stops::{Going, Stops, Work};
use link_interactions::*;
use link_test_kit::process::{ChildGroup, rerun, rerun_said};
use link_test_kit::{TempDir, wait};

link_test_kit::program!(system);

const HERE: &str = "LNK_TEST_QUESTIONS";

fn call() -> Call {
    Call {
        conversation: Some("cli:main".into()),
        log: "9f3a".into(),
        id: "one".into(),
    }
}

/// A question whether to make [`call`].
fn asked() -> anyhow::Result<Asked> {
    asked_of("write(path=report)".into())
}

/// One that shows its owner `exact`, all of what the call would do.
fn asked_of(exact: String) -> anyhow::Result<Asked> {
    let requester = sources::requester("sandbox", identity::OWNER, "main")?;
    let review = PermissionReview {
        capability: "Run this tool call".into(),
        targets: vec!["example tool".into()],
        lifetime: "This call once".into(),
        consequences: vec!["The tool may change data.".into()],
        requester_reason: None,
        exact_operation: exact,
    };
    let source = requester.source.clone();
    let once = Scope::OperationOnce;
    let bound = sources::operation(source, b"payload", &review, once)?;
    let wait = Duration::from_secs(600);
    let draft = sources::confirmation("A call".into(), "Allow it?".into(), "k".into(), wait);
    let created_at = now();
    let question = QuestionSet {
        version: PROTOCOL.current,
        id: RequestId::new(link_files::random_token()?).map_err(anyhow::Error::msg)?,
        revision: 1,
        domain: DomainId::new("tool.operation").map_err(anyhow::Error::msg)?,
        requester,
        recipient: sources::owner(),
        title: draft.title,
        questions: draft.questions,
        effect: Effect::Authorize(Box::new(bound)),
        review: Some(review),
        timeout: sources::timeout(wait),
        created_at,
        expires_at: created_at + wait.as_secs(),
    };
    Ok(Asked::of_call(question, call()))
}

/// The system lets go of a killed program's lock, whatever it was doing.
#[test]
fn a_program_killed_as_it_waits_holds_its_question_no_more() {
    const TEST: &str = "a_program_killed_as_it_waits_holds_its_question_no_more";
    if let Some(root) = std::env::var_os(HERE) {
        let questions = Questions::of(Path::new(&root), "a1").unwrap();
        questions.ask(asked().unwrap()).unwrap().wait().unwrap();
        return;
    }
    let root = TempDir::new("sigkill");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let mut watch = questions.watch();
    let log = root.join("log");
    let mut program = rerun(TEST, root.path(), &log).unwrap();
    let mut program = ChildGroup::spawn(program.env(HERE, root.path())).unwrap();
    let until = Instant::now() + wait::scaled(Duration::from_secs(10));
    let open = loop {
        if let Some(open) = questions.list().unwrap().pop() {
            break open;
        }
        assert!(Instant::now() < until, "{}", rerun_said(&log));
        watch.wait(Some(Duration::from_secs(1)));
    };
    assert!(open.is_held().unwrap());
    assert!(questions.any_held().unwrap(), "its agent could sleep");
    program.stop();
    assert!(!open.is_held().unwrap());
    let settled = questions.sweep().unwrap();
    assert_eq!(settled[0].ending.how, How::AskerGone);
    assert!(matches!(settled[0].outcome, Outcome::NeverMade { .. }));
    let fate = questions.give_up(&call(), Instant::now()).unwrap();
    assert_eq!(fate, Fate::NeverMade);
}

/// The largest question waits, and everything else goes on as if it
/// weren't there: no one reads it but who asks its owner.
#[cfg(target_os = "linux")]
#[test]
fn a_large_question_that_waits_costs_no_other_anything() {
    /// The bytes this thread has read, of any file.
    fn read() -> u64 {
        let text = std::fs::read_to_string("/proc/thread-self/io").unwrap();
        let line = text.lines().find_map(|line| line.strip_prefix("rchar:"));
        line.unwrap().trim().parse().unwrap()
    }
    let root = TempDir::in_memory("large");
    let questions = Questions::of(root.path(), "a1").unwrap();
    // An agent's own question, and beside it the sandbox's large one.
    let mut small = asked().unwrap().question().clone();
    small.domain = DomainId::new("question").unwrap();
    small.requester.source = SourceId::new("agent").unwrap();
    small.effect = Effect::ReplyOnly;
    small.review = None;
    let small = Asked::to_reply(small, None).unwrap();
    let costs = || {
        let start = read();
        let mut waiting = questions.ask(small.clone()).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        open.stop().unwrap();
        waiting.wait().unwrap().unwrap();
        waiting.settle(Outcome::NoCall).unwrap();
        let other = Call {
            id: "two".into(),
            ..call()
        };
        let fate = questions.give_up(&other, Instant::now()).unwrap();
        assert_eq!(fate, Fate::NotKnown);
        questions.any_held().unwrap();
        questions.sweep().unwrap();
        read() - start
    };
    let alone = costs();
    let large = asked_of("x".repeat(15 * 1024 * 1024)).unwrap();
    let _waiting = questions.ask(large).unwrap();
    let beside = costs();
    assert!(
        beside < alone + 4096,
        "it read {beside} bytes beside a large question and {alone} alone"
    );
}

/// A system gives a person's programs few watches, 128 by default.
#[cfg(target_os = "linux")]
#[test]
fn each_question_that_waits_holds_one_file_and_no_watch_of_its_own() {
    const TEST: &str = "each_question_that_waits_holds_one_file_and_no_watch_of_its_own";
    // By itself, so no other test's files are counted.
    if let Some(root) = std::env::var_os(HERE) {
        let held = || {
            let links = std::fs::read_dir("/proc/self/fd").unwrap();
            let to: Vec<_> = links
                .filter_map(|link| std::fs::read_link(link.unwrap().path()).ok()) // This look's own is closed by now.
                .collect();
            let watches = to.iter().filter(|to| to.ends_with("anon_inode:inotify"));
            (to.len(), watches.count())
        };
        let questions = Questions::of(Path::new(&root), "a1").unwrap();
        let _first = questions.ask(asked().unwrap()).unwrap();
        let (files, _) = held();
        let more: Vec<_> = (0..60)
            .map(|_| questions.ask(asked().unwrap()).unwrap())
            .collect();
        assert_eq!(held(), (files + more.len(), 1));
        return;
    }
    let root = TempDir::new("handles");
    let log = root.join("log");
    let mut program = rerun(TEST, root.path(), &log).unwrap();
    let status = program.env(HERE, root.path()).status().unwrap();
    assert!(status.success(), "{}", rerun_said(&log));
}

/// What a question costs its asker and its answerer, on this disk
/// (`cargo test --release -p link-interactions --test questions costs --
/// --ignored --nocapture`).
#[test]
#[ignore = "measured by hand, release build"]
fn what_a_question_costs_to_ask_and_to_answer() {
    const ROUNDS: usize = 200;
    let root = TempDir::new("costs");
    let questions = Questions::of(root.path(), "a1").unwrap();
    let stops = Stops::of(root.path(), "a1").unwrap();
    let number = stops.make().unwrap().number;
    let work = Work {
        number,
        owners: true,
    };
    let (mut asks, mut answers) = (Vec::new(), Vec::new());
    for round in 0..ROUNDS {
        let mut call = call();
        call.id = round.to_string();
        let one = Asked::of_call(asked().unwrap().question().clone(), call);
        let start = Instant::now();
        let mut waiting = questions.ask(one).unwrap();
        let open = questions.find(waiting.code()).unwrap().unwrap();
        open.sent_to(vec![]).unwrap();
        asks.push(start.elapsed());
        let start = Instant::now();
        let item = waiting.asked().question().questions[0].id.clone();
        let yes = ResponseValue::Submit(SetSubmission {
            answers: [(item, ItemAnswer::Confirmation { yes: true })].into(),
            comment: None,
        });
        let by = Ingress {
            actor: Actor::Owner,
            route: "chat".into(),
            surface: "telegram".into(),
            input_kind: InputKind::Typed,
        };
        let event = TransportEventId::new(round.to_string()).unwrap();
        let said = open.answer(by, yes, event, Shown::Here);
        assert_eq!(said.unwrap(), Said::Counted);
        waiting.wait().unwrap().unwrap();
        let Going::Out(out) = stops.go_out("cli:main", work).unwrap() else {
            panic!("a stop holds it");
        };
        waiting.start(b"payload", &out).unwrap();
        drop(out);
        waiting.settle(Outcome::Ran).unwrap();
        answers.push(start.elapsed());
    }
    for (what, mut took) in [("ask", asks), ("answer and settle", answers)] {
        took.sort();
        println!(
            "{what}: median {:?}, p95 {:?}",
            took[ROUNDS / 2],
            took[ROUNDS * 95 / 100]
        );
    }
}
