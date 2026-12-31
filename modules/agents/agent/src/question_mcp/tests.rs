use super::*;
use link_interactions::questions::Shown;
use serde_json::json;
use std::sync::Mutex;
use std::time::Duration;

const AGENT: &str = "aaaaaaaaaaa1";

fn proposal(prompt: &str) -> QuestionProposal {
    serde_json::from_value(
        json!({"title":"Report", "questions":[{"id":"focus", "prompt":prompt,
        "answer_shape":{"kind":"text", "max_bytes":32768, "allow_empty":false}}]}),
    )
    .unwrap()
}

/// Asks from `thread` as its call `call`, where it's named.
fn asked(
    questions: &Questions,
    thread: &str,
    call: Option<&str>,
    prompt: &str,
) -> anyhow::Result<Waiting> {
    let asker = sources::Asker {
        service: "s1s2s3s4s5s6",
        label: "main",
        call,
    };
    let opinions = InteractionOpinions::default();
    ask(
        questions,
        Some(thread),
        &asker,
        proposal(prompt),
        (&opinions, Duration::from_secs(60)),
        now(),
    )
}

fn ask_as(questions: &Questions, thread: &str) -> anyhow::Result<Waiting> {
    let call = Some("turn-one:7.0");
    asked(questions, thread, call, "What should it emphasize?")
}

#[derive(Default)]
struct Written(Vec<u8>);
impl std::io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn reply(written: &Arc<Mutex<Written>>) -> Value {
    serde_json::from_slice(&written.lock().unwrap().0).unwrap()
}

#[test]
fn a_question_is_asked_in_its_agents_folder_and_answered_as_before() {
    let root = link_test_kit::TempDir::new("question-tool");
    let questions = Questions::of(&root, AGENT).unwrap();
    let waiting = ask_as(&questions, "chat:mainmainmain").unwrap();
    let question = waiting.asked().question().clone();
    assert_eq!(waiting.asked().chat(), Some("chat:mainmainmain"));
    let code = waiting.code().to_owned();
    assert_eq!(questions.codes().unwrap(), std::slice::from_ref(&code));

    let written = Arc::new(Mutex::new(Written::default()));
    let mut waits = Waits::default();
    waits.wait_on("7".into(), waiting, json!(7), written.clone());
    let value = reply::parse(&question, "The costs", false, false, false).unwrap();
    let by = Ingress {
        actor: sources::owner(),
        route: "cli".into(),
        surface: "cli".into(),
        input_kind: InputKind::Typed,
    };
    let event = TransportEventId::new("answer").unwrap();
    questions
        .answer(&code, by, value, event, Shown::Here)
        .unwrap();
    // The answer is there first, so leaving as this drops changes nothing.
    drop(waits);

    let settled = questions.settled(&code).unwrap().unwrap();
    assert_eq!(settled.outcome, Outcome::NoCall);
    let expected = serde_json::to_value(settled.ending.resolution(&question)).unwrap();
    let reply = reply(&written);
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["result"]["structuredContent"], expected);
    assert_eq!(expected["requester"]["tool_call"], "turn-one:7.0");
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), expected);
    assert!(text.contains("The costs"), "{text}");
}

#[test]
fn a_cancelled_call_or_a_closing_session_ends_its_question_as_its_caller_leaving() {
    let root = link_test_kit::TempDir::new("question-tool-left");
    let questions = Questions::of(&root, AGENT).unwrap();
    for (call, cancels) in [("one:7.0", true), ("two:7.0", false)] {
        let waiting = asked(&questions, "chat:mainmainmain", Some(call), "Which?").unwrap();
        let code = waiting.code().to_owned();
        let written = Arc::new(Mutex::new(Written::default()));
        let mut waits = Waits::default();
        waits.wait_on("7".into(), waiting, json!(7), written.clone());
        if cancels {
            waits.cancel(&json!(7));
            // `cancel` alone ends the wait: its key is the call's text.
            let (_, worker) = waits.workers.pop().unwrap();
            worker.join().unwrap();
        } else {
            drop(waits);
        }
        let settled = questions.settled(&code).unwrap().unwrap();
        assert_eq!(settled.ending.how, How::CallerLeft);
        let answer = &reply(&written)["result"]["structuredContent"];
        assert_eq!(answer["trigger"], "closed", "{answer}");
    }
}

#[test]
fn a_named_call_asks_once() {
    let root = link_test_kit::TempDir::new("question-tool-once");
    let questions = Questions::of(&root, AGENT).unwrap();
    let main = "chat:mainmainmain";
    let refused = |result: anyhow::Result<Waiting>| match result {
        Ok(_) => panic!("asked"),
        Err(err) => format!("{err:#}"),
    };
    let large = "x".repeat(32 * 1024);
    let large = asked(&questions, main, Some("turn-one:6.0"), &large);
    assert!(refused(large).contains("too large"));

    let waiting = ask_as(&questions, main).unwrap();
    assert!(refused(ask_as(&questions, main)).contains("asked once"));
    waiting.end(How::CallerLeft).unwrap();
    waiting.settle(Outcome::NoCall).unwrap();
    // Still refused once it's over, whatever it now holds.
    let again = asked(&questions, main, Some("turn-one:7.0"), "Another?");
    assert!(refused(again).contains("asked once"));
    // The next call of its turn, and the same one of another turn, are
    // others.
    for other in ["turn-one:7.1", "turn-two:7.0"] {
        drop(asked(&questions, main, Some(other), "Which?").unwrap());
    }
}

/// A harness that names no calls asks too: each question is its own.
#[test]
fn a_call_with_no_name_asks_every_time() {
    let root = link_test_kit::TempDir::new("question-tool-unnamed");
    let questions = Questions::of(&root, AGENT).unwrap();
    let first = asked(&questions, "telegram:42", None, "Which?").unwrap();
    let second = asked(&questions, "telegram:42", None, "Which?").unwrap();
    assert_ne!(first.code(), second.code());
    assert_eq!(first.asked().chat(), Some("telegram:42"));
}
