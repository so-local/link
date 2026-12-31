//! The owner lists and answers questions in their terminal.
use link_interactions::questions::{Asked, How, Questions};
use link_interactions::*;
use link_test_kit::{TempDir, env};
use serde_json::{Value, json};

fn run(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    env::command(env!("CARGO_BIN_EXE_lnk-agent"), home)
        .args(["question", "list"])
        .args(args)
        .env("LNK_SERVICES", "off")
        .output()
        .unwrap()
}

fn draft() -> QuestionDraft {
    serde_json::from_value(json!({"title":"Report", "caller_idempotency_key":"cli", "questions":[
        {"id":"focus", "prompt":"What should it cover?", "answer_shape":{"kind":"text","max_bytes":1000,"allow_empty":false}},
        {"id":"format", "prompt":"Include the appendix?", "answer_shape":{"kind":"confirmation"}}]})).unwrap()
}

const AGENT: &str = "a1b2c3d4e5f6";
const ANSWER: &str = "q1: text Measured costs\n--\nKeep my qualification";

/// What the answer in `form` must hold.
fn assert_answered(form: &Value) {
    let resolution = &form["resolution"];
    assert_eq!(resolution["trigger"], "user_submission", "{form}");
    assert_eq!(resolution["comment"]["text"], "Keep my qualification");
    assert_eq!(resolution["items"]["format"]["kind"], "skipped");
    assert_eq!(form["effect"]["kind"], "none");
}

fn parsed(done: &std::process::Output) -> Value {
    assert!(done.status.success(), "{done:?}");
    serde_json::from_slice(&done.stdout).unwrap()
}

#[test]
fn a_question_is_listed_and_answered_once_by_its_code() {
    let home = TempDir::new("owner-question-files");
    let settings = format!("harness = 'link'\nid = '{AGENT}'\n");
    crate::common::write_agent(&home, "main", &settings);
    let questions = Questions::of(&home.join(".lnk/safe/link/approvals"), AGENT).unwrap();
    let question = sources::question(
        sources::requester("agent", "service:m1a2i3n4s5v6", "main").unwrap(),
        sources::owner(),
        DomainId::new("question").unwrap(),
        draft(),
        approval::Effect::ReplyOnly,
        None,
        now(),
    );
    let asked = Asked::to_reply(question.unwrap(), Some("telegram:42".into())).unwrap();
    let waiting = questions.ask(asked).unwrap();
    let code = waiting.code().to_string();
    assert_eq!(parsed(&run(&home, &["--json"]))["response_code"], *code);
    let listed = run(&home, &[]);
    let listed = String::from_utf8_lossy(&listed.stdout);
    assert!(listed.contains("Asked by main, in telegram:42"), "{listed}");
    assert_eq!(
        parsed(&run(&home, &[&code, "--json"])).get("resolution"),
        None
    );
    // An agent's tool says nothing as you.
    let forged = env::command(env!("CARGO_BIN_EXE_lnk-agent"), &home)
        .args(["question", "list", &code, "--reply", ANSWER])
        .env("LNK_SERVICES", "off")
        .env("LNK_SANDBOX_CALLER_ID", AGENT)
        .output()
        .unwrap();
    assert!(!forged.status.success(), "{forged:?}");
    let said = String::from_utf8_lossy(&forged.stderr);
    assert!(said.contains("Only you"), "{said}");
    assert_eq!(waiting.ending().unwrap(), None);
    assert_answered(&parsed(&run(&home, &[&code, "--reply", ANSWER, "--json"])));
    let ending = waiting.ending().unwrap().unwrap();
    let How::Answered { by, .. } = &ending.how else {
        panic!("{ending:?}")
    };
    assert_eq!((&*by.route, &*by.surface), ("cli:main", "cli"));
    let late = run(&home, &[&code, "--reply", "q1: text Other"]);
    assert!(!late.status.success(), "{late:?}");
    let said = String::from_utf8_lossy(&late.stderr);
    assert!(said.contains("Already answered on cli."), "{said}");
    assert_eq!(waiting.ending().unwrap().unwrap(), ending);
    // Answered, though whoever asked hasn't taken it yet.
    assert!(run(&home, &["--json"]).stdout.is_empty());
    waiting.settle(questions::Outcome::NoCall).unwrap();
    let settled = parsed(&run(&home, &[&code, "--json"]));
    assert_eq!(settled["settled"]["ending"]["how"]["kind"], "answered");
    assert!(run(&home, &["--json"]).stdout.is_empty());
}

/// An answer typed at a terminal, not asked for as JSON, is said back.
#[test]
fn an_answer_typed_at_a_terminal_is_said_back() {
    let home = TempDir::new("owner-question-said");
    let settings = format!("harness = 'link'\nid = '{AGENT}'\n");
    crate::common::write_agent(&home, "main", &settings);
    let questions = Questions::of(&home.join(".lnk/safe/link/approvals"), AGENT).unwrap();
    let question = sources::question(
        sources::requester("agent", "service:m1a2i3n4s5v6", "main").unwrap(),
        sources::owner(),
        DomainId::new("question").unwrap(),
        draft(),
        approval::Effect::ReplyOnly,
        None,
        now(),
    );
    let waiting = questions
        .ask(Asked::to_reply(question.unwrap(), None).unwrap())
        .unwrap();
    let code = waiting.code().to_string();
    let answered = run(&home, &[&code, "--reply", ANSWER]);
    assert!(answered.status.success(), "{answered:?}");
    let again = run(&home, &[&code]);
    assert!(again.status.success(), "{again:?}");
    let none = run(&home, &[]);
    let none = String::from_utf8_lossy(&none.stdout);
    assert!(none.contains("No questions are waiting."), "{none}");
}

/// One whose file can't be read is said, and the others are listed.
#[test]
fn a_file_that_cant_be_read_hides_no_other_question() {
    let home = TempDir::new("owner-question-unreadable");
    let settings = format!("harness = 'link'\nid = '{AGENT}'\n");
    crate::common::write_agent(&home, "main", &settings);
    let approvals = home.join(".lnk/safe/link/approvals");
    let questions = Questions::of(&approvals, AGENT).unwrap();
    let ask = || {
        let question = sources::question(
            sources::requester("agent", "service:m1a2i3n4s5v6", "main").unwrap(),
            sources::owner(),
            DomainId::new("question").unwrap(),
            draft(),
            approval::Effect::ReplyOnly,
            None,
            now(),
        );
        questions
            .ask(Asked::to_reply(question.unwrap(), None).unwrap())
            .unwrap()
    };
    let (damaged, good) = (ask(), ask());
    let end = format!("{AGENT}/open/{}.end.json", damaged.code());
    std::fs::write(approvals.join(end), "{").unwrap();
    let listed = run(&home, &["--json"]);
    assert_eq!(parsed(&listed)["response_code"], *good.code());
    let said = String::from_utf8_lossy(&listed.stderr);
    assert!(said.contains(damaged.code()), "{said}");
}
