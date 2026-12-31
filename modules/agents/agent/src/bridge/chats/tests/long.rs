//! Questions of many messages, and those too long for a chat.

use super::*;

/// A question of many messages is asked whole in the chat, its code in the
/// last alone, and a yes there counts.
#[test]
fn a_long_question_is_asked_whole_and_answered_in_the_chat() {
    let root = TempDir::new("chats-long");
    let questions = questions(root.path());
    let chat = Sent::default();
    let operation = "send it ".repeat(12 * 1024);
    let waiting = permission(&questions, "one", &operation);
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now())
    });
    let (told, code) = (chat.last(), waiting.code().to_string());
    assert!(told.contains(operation.trim()), "{told:.300}");
    let first = told.find(&code).expect("its code");
    assert!(first > told.rfind("send it").unwrap());
    let said = says(&questions, &format!("{code} yes"));
    assert!(said.starts_with("Allowed"), "{said}");
}

/// A chat that takes only some of a question's messages is sent the rest
/// later, of the same words, however often it fails, and it's noted as
/// there only once all of it is.
#[test]
fn a_question_sent_in_part_goes_on_from_there() {
    let root = TempDir::new("chats-partly");
    let questions = questions(root.path());
    let _waiting = permission(&questions, "one", &"send it ".repeat(1024));
    let tries = RefCell::new(Vec::new());
    // Takes two messages of five each time.
    let send = |thread: &str, text: &str, sends: &Sends<'_>| {
        let from = sends.parts(thread);
        tries.borrow_mut().push((from, text.to_string()));
        for part in from + 1..=(from + 2).min(5) {
            sends.sent(thread, part);
        }
        anyhow::ensure!(from + 2 >= 5, "told to wait");
        Ok(vec!["last".into()])
    };
    let turns = || Ok(Vec::new());
    let read = reads(&[CHAT]);
    let mut chats = Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    );
    let start = Instant::now();
    for (n, from) in [0, 2, 4, 4].into_iter().enumerate() {
        chats.ask(start + LONGEST_WAIT * n as u32);
        assert_eq!(tries.borrow().last().unwrap().0, from);
        let there = questions.asked_by(CHAT, "last").unwrap().is_some();
        assert_eq!(there, n >= 2);
    }
    let tries = tries.borrow();
    assert_eq!(tries.len(), 3);
    assert!(tries.iter().all(|(_, text)| *text == tries[0].1));
    assert!(chats.partly.is_empty());
}

/// An owner with only a chat learns what's asked and how long it waits, can
/// refuse it and never allow it there, and hears its end.
#[test]
fn a_question_too_long_for_a_chat_is_told_there_and_only_refused() {
    let root = TempDir::new("chats-too-long");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", &"x ".repeat(150 * 1024));
    // A bridge that started again says it once too.
    for _ in 0..2 {
        bridged(&questions, &[CHAT], &chat, |chats| {
            chats.ask(Instant::now())
        });
    }
    assert_eq!(chat.to(CHAT).len(), 1);
    let (told, code) = (chat.last(), waiting.code().to_string());
    let listed = "lnk agent question list --agent main";
    let refuse = format!("no {code}");
    for said in [listed, "run tool mail's send", "301 KiB", &refuse] {
        assert!(told.contains(said), "{said}: {told}");
    }
    assert!(!told.contains("x x x") && told.len() < 1024);
    for yes in [code.clone(), format!("{code} yes")] {
        let said = says(&questions, &yes);
        assert!(said.contains(listed), "{said}");
        assert_eq!(waiting.ending().unwrap(), None);
    }
    assert_eq!(says(&questions, &refuse), "Refused.");
    never_made(waiting, "No");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.tell(Instant::now())
    });
    assert_eq!(chat.to(CHAT).len(), 2, "told of its end");
}

/// A question to answer in words can't be refused with a no: it's
/// dismissed. Only a terminal's chat takes less than the longest there is.
#[test]
fn a_text_question_too_long_for_a_chat_is_dismissed_there() {
    let root = TempDir::new("chats-too-long-text");
    let questions = questions(root.path());
    let chat = Sent::default();
    let mut words = draft("one", MINUTES);
    // Each is three bytes, and eight as it's shown.
    words.questions[0].prompt = "\u{200b}".repeat(5 * 1024);
    words.questions[0].answer_shape = AnswerShape::Text {
        max_bytes: 128,
        allow_empty: false,
    };
    let waiting = questions.ask(asked_as("agent", words, None)).unwrap();
    bridged(&questions, &[TERMINAL], &chat, |chats| {
        chats.ask(Instant::now())
    });
    let cancel = format!("cancel {}", waiting.code());
    let told = chat.last();
    assert!(
        told.contains("too long") && told.contains(&cancel),
        "{told:.600}"
    );
    wording::caught_among(&questions, "main", TERMINAL, &cancel).unwrap();
    assert!(waiting.ending().unwrap().is_some());
}
