//! Where a question is asked, so that its owner sees it.

use super::*;

/// Where the question of conversation `from` is sent, with a turn under way
/// in `turns`, `live` chats read, and the owner on `chats`.
fn asked_of(from: &str, turns: &[&str], live: &[&str], chats: &'static [&str]) -> Vec<String> {
    let dir = TempDir::new("chats-seen");
    let questions = questions(dir.path());
    let question = asked_as("agent", draft("file", MINUTES), None);
    let question = question.question().clone();
    let waiting = questions.ask(Asked::to_reply(question, Some(from.into())).unwrap());
    let waiting = waiting.unwrap();
    let chat = Sent::default();
    let send = |thread: &str, text: &str, _: &Sends<'_>| chat.take(thread, text);
    let all = |threads: &[&str]| {
        threads
            .iter()
            .map(|one| one.to_string())
            .collect::<Vec<_>>()
    };
    let (turns, live) = (|| Ok(all(turns)), || Ok(all(live)));
    let read = reads(chats);
    let mut asking = Chats::new("main", &questions, &read, &send, &turns, &live, &no_parent);
    asking.ask(Instant::now());
    let asked = chat
        .sent
        .borrow()
        .iter()
        .map(|(to, _)| to.clone())
        .collect();
    if asked == ["link"] {
        assert!(chat.last().contains("lnk agent question list --agent main"));
    }
    waiting.end(How::TimedOut).unwrap();
    waiting.settle(Outcome::NoCall).unwrap();
    asking.tell(Instant::now());
    let sent: Vec<_> = chat
        .sent
        .borrow()
        .iter()
        .map(|(to, _)| to.clone())
        .collect();
    assert_eq!(
        sent,
        [&asked, &asked].map(Vec::as_slice).concat(),
        "each hears its end"
    );
    asked
}

/// A terminal's chat is asked alone only while someone reads it: a reminder
/// set there, or a script's message, asks the owner's other chats too.
#[test]
fn a_terminals_question_is_asked_where_its_owner_sees_it() {
    let cli = "chat:mainmainmain";
    assert_eq!(asked_of(cli, &[], &[], &[CHAT]), [cli, CHAT]);
    assert_eq!(asked_of(cli, &[cli], &[], &[CHAT]), [cli, CHAT]);
    assert_eq!(
        asked_of(cli, &[], &["chat:otherotherot"], &[CHAT]),
        [cli, CHAT]
    );
    assert_eq!(asked_of(cli, &[cli], &[cli], &[CHAT]), [cli]);
    assert_eq!(asked_of(cli, &[], &[], &[]), [cli]);
}

/// With no chat to ask on, the owner's next `lnk agent chat` tells them.
#[test]
fn a_question_with_no_chat_waits_in_the_terminal() {
    assert_eq!(asked_of("schedule-a-1", &[], &[], &[]), ["link"]);
    assert_eq!(asked_of("schedule-a-1", &[], &[], &[CHAT]), [CHAT]);
}

/// One too long to show there names the command alone: its code answers it in
/// no terminal, and refuses it in none.
#[test]
fn a_long_question_with_no_chat_names_only_its_command() {
    let dir = TempDir::new("chats-seen-long");
    let questions = questions(dir.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", &"x ".repeat(20 * 1024));
    bridged(&questions, &[], &chat, |chats| chats.ask(Instant::now()));
    let told = &chat.to(crate::chat::CONNECTION)[0];
    let listed = "Read and answer it with lnk agent question list --agent main.";
    assert!(told.ends_with(listed), "{told}");
    assert!(!told.contains(waiting.code()), "{told}");
}

/// A webhook's conversation is no chat of its own, so its question goes to
/// the owner's chats, and to the terminal that waits on it.
#[test]
fn a_webhooks_question_is_asked_in_the_terminal_that_waits() {
    let hook = "webhook:deploys";
    assert_eq!(asked_of(hook, &[hook], &[hook], &[]), [hook]);
    assert_eq!(asked_of(hook, &[hook], &[hook], &[CHAT]), [CHAT, hook]);
    assert_eq!(asked_of(hook, &[hook], &[], &[CHAT]), [CHAT]);
    assert_eq!(asked_of(hook, &[hook], &[], &[]), ["link"]);
}
