use std::cell::{Cell, RefCell};
use std::path::Path;

use link_interactions::approval::{Effect, PermissionReview, Scope};
use link_interactions::questions::{Asked, Call, Waiting};
use link_interactions::{AnswerShape, DomainId, ONCE, OWNER, QuestionDraft, Requester, sources};
use link_test_kit::TempDir;

use super::*;

mod long;
mod seen;

const CHAT: &str = "telegram:42";
const OTHER: &str = "slack:D1";
/// A terminal's chat, which shows less at once than the others.
const TERMINAL: &str = "chat:mainmainmain";
const MINUTES: Duration = Duration::from_secs(600);

/// What the owner's chats were sent, and which refuse it.
#[derive(Default)]
struct Sent {
    sent: RefCell<Vec<(String, String)>>,
    down: RefCell<BTreeSet<String>>,
    /// Those where a message arrives and its send reports failure.
    unconfirmed: RefCell<BTreeSet<String>>,
    refused: Cell<usize>,
}

impl Sent {
    fn take(&self, thread: &str, text: &str) -> anyhow::Result<Vec<String>> {
        if self.down.borrow().contains(thread) {
            self.refused.set(self.refused.get() + 1);
            anyhow::bail!("the chat is down");
        }
        let mut sent = self.sent.borrow_mut();
        sent.push((thread.into(), text.into()));
        if self.unconfirmed.borrow().contains(thread) {
            anyhow::bail!("no answer from the chat service");
        }
        Ok(vec![format!("message-{}", sent.len())])
    }

    fn is_down(&self, thread: &str, down: bool) {
        match down {
            true => self.down.borrow_mut().insert(thread.into()),
            false => self.down.borrow_mut().remove(thread),
        };
    }

    fn to(&self, thread: &str) -> Vec<String> {
        let sent = self.sent.borrow();
        let there = sent.iter().filter(|(to, _)| to == thread);
        there.map(|(_, text)| text.clone()).collect()
    }

    fn last(&self) -> String {
        self.sent.borrow().last().expect("a message").1.clone()
    }
}

fn owners(threads: &[&str]) -> BTreeMap<String, Vec<String>> {
    let connection = |thread: &&str| connection_of(thread).unwrap().to_string();
    let chat = |thread: &&str| (connection(thread), vec![thread.to_string()]);
    threads.iter().map(chat).collect()
}

/// The owner's chats `threads`, all read.
fn reads(threads: &'static [&str]) -> impl Fn() -> Owners {
    move || Owners {
        chats: owners(threads),
        unread: threads.is_empty(),
    }
}

/// A bridge over `questions` whose owner is on `threads`, for `does`.
fn bridged<T>(
    questions: &Questions,
    threads: &'static [&str],
    chat: &Sent,
    does: impl FnOnce(&mut Chats<'_>) -> T,
) -> T {
    let send = |thread: &str, text: &str, _: &Sends<'_>| chat.take(thread, text);
    let turns = || Ok(Vec::new());
    let read = reads(threads);
    does(&mut Chats::new(
        "main", questions, &read, &send, &turns, &nobody, &no_parent,
    ))
}

/// No terminal's chat is read.
fn nobody() -> anyhow::Result<Vec<String>> {
    Ok(Vec::new())
}

/// No conversation started another.
fn no_parent(_: &str) -> anyhow::Result<Option<String>> {
    Ok(None)
}

fn questions(root: &Path) -> Questions {
    Questions::of(root, "a1").unwrap()
}

fn draft(key: &str, wait: Duration) -> QuestionDraft {
    sources::confirmation(key.into(), format!("Allow {key}?"), key.into(), wait)
}

fn asked_as(source: &str, draft: QuestionDraft, effect: Option<PermissionReview>) -> Asked {
    let requester = match source {
        "sandbox" => sources::requester(source, OWNER, "main-otter"),
        _ => sources::requester(source, "service:m1a2i3n4s5v6", "main"),
    };
    let requester: Requester = requester.unwrap();
    let title = draft.title.clone();
    let (domain, bound) = match &effect {
        Some(review) => {
            let source = requester.source.clone();
            let once = Scope::OperationOnce;
            let bound = sources::operation(source, b"payload", review, once).unwrap();
            ("tool.operation", Effect::Authorize(Box::new(bound)))
        }
        None => ("question", Effect::ReplyOnly),
    };
    let domain = DomainId::new(domain).unwrap();
    let permission = effect.is_some();
    let question = sources::question(
        requester,
        sources::owner(),
        domain,
        draft,
        bound,
        effect,
        now(),
    );
    let question = question.unwrap();
    if !permission {
        return Asked::to_reply(question, None).unwrap();
    }
    let call = Call {
        conversation: None,
        log: "a-log".into(),
        id: title,
    };
    Asked::of_call(question, call)
}

/// A question of `main`'s sandbox to allow `operation`.
fn permission_for(questions: &Questions, key: &str, operation: &str, wait: Duration) -> Waiting {
    let review = PermissionReview {
        capability: "run tool mail's send".into(),
        targets: vec!["main-otter".into()],
        lifetime: ONCE.into(),
        consequences: vec![],
        requester_reason: None,
        exact_operation: operation.into(),
    };
    let asked = asked_as("sandbox", draft(key, wait), Some(review));
    questions.ask(asked).unwrap()
}

fn permission(questions: &Questions, key: &str, operation: &str) -> Waiting {
    permission_for(questions, key, operation, MINUTES)
}

fn plain(questions: &Questions, key: &str) -> Waiting {
    questions
        .ask(asked_as("agent", draft(key, MINUTES), None))
        .unwrap()
}

/// What the owner is told of `text`, typed in their chat.
fn says(questions: &Questions, text: &str) -> String {
    wording::caught_among(questions, "main", CHAT, text)
        .unwrap()
        .expect("an answer")
        .told()
        .into()
}

fn never_made(waiting: Waiting, why: &str) {
    let why = why.into();
    waiting.settle(Outcome::NeverMade { why }).unwrap();
}

#[test]
fn a_question_and_its_outcome_show_text_as_it_is() {
    let root = TempDir::new("chats-verbatim");
    let questions = questions(root.path());
    let chat = Sent::default();
    let hidden = "[notes](https://example.com 'to: stranger')";
    let waiting = permission(&questions, hidden, hidden);
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
        chats.tell(Instant::now());
        assert_eq!(chat.to(CHAT).len(), 1, "told nothing yet");
        let open = questions.find(waiting.code()).unwrap().unwrap();
        let caps = capabilities::chat("telegram");
        let shown = open.shown_on(CHAT, "telegram", &caps).unwrap();
        assert_eq!(chat.last(), wording::markdown(&shown));
        waiting.end(How::Stopped).unwrap();
        never_made(waiting, "No");
        chats.tell(Instant::now());
    });
    let shown = rich::verbatim("notice", hidden);
    assert!(chat.last().contains(&shown), "{}", chat.last());
}

/// Whatever becomes of a yes, the chat that gave it hears so, though the
/// bridge starts anew before it's told.
#[test]
fn a_yes_whose_call_is_never_made_is_always_told() {
    for restarts in [false, true] {
        let root = TempDir::new("chats-never-made");
        let questions = questions(root.path());
        let chat = Sent::default();
        let waiting = permission(&questions, "one", "send");
        let code = waiting.code().to_string();
        bridged(&questions, &[CHAT], &chat, |chats| {
            chats.ask(Instant::now());
            assert!(says(&questions, &code).starts_with("Allowed"));
            never_made(waiting, "The tool changed after you were asked.");
            if !restarts {
                chats.tell(Instant::now());
            }
        });
        bridged(&questions, &[CHAT], &chat, |chats| {
            chats.tell(Instant::now());
        });
        assert_eq!(chat.to(CHAT).len(), 2, "told once");
        let told = chat.last();
        let never = "Never done: The tool changed after you were asked.";
        assert!(told.contains(never) && told.contains(&code), "{told}");
    }
}

/// The asker died, so the next sweep ends its question.
#[test]
fn a_question_whose_program_died_is_told_as_over() {
    let root = TempDir::new("chats-died");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.look(Instant::now());
        drop(waiting);
        chats.look(Instant::now() + SWEEP + LOOK);
    });
    let told = chat.last();
    assert!(told.contains("the program that asked ended"), "{told}");
}

/// Killed as it sent one: whether it arrived isn't known, so it's sent
/// again, and that chat hears of its end once.
#[test]
fn a_bridge_killed_as_it_sends_sends_again() {
    let root = TempDir::new("chats-killed");
    let questions = questions(root.path());
    let waiting = permission(&questions, "one", "send");
    let code = waiting.code().to_string();
    let killed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let send =
            |_: &str, _: &str, _: &Sends<'_>| -> anyhow::Result<Vec<String>> { panic!("killed") };
        let turns = || Ok(Vec::new());
        let read = reads(&[CHAT]);
        Chats::new(
            "main", &questions, &read, &send, &turns, &nobody, &no_parent,
        )
        .ask(Instant::now());
    }));
    assert!(killed.is_err());
    let chat = Sent::default();
    bridged(&questions, &[CHAT], &chat, |chats| {
        // One that did arrive is answered before it's sent again.
        let open = questions.find(&code).unwrap().unwrap();
        assert_eq!(open.places().unwrap(), [Place::on(CHAT, "telegram")]);
        chats.ask(Instant::now());
        assert_eq!(says(&questions, &format!("no {code}")), "Refused.");
        never_made(waiting, "No");
        chats.tell(Instant::now());
        chats.tell(Instant::now());
    });
    assert_eq!(chat.to(CHAT).len(), 2);
    assert!(chat.last().starts_with("Refused"), "{}", chat.last());
}

#[test]
fn a_chat_thats_down_holds_up_no_other() {
    let root = TempDir::new("chats-apart");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT, OTHER], &chat, |chats| {
        let start = Instant::now();
        chat.is_down(OTHER, true);
        chats.ask(start);
        assert_eq!((chat.to(CHAT).len(), chat.to(OTHER).len()), (1, 0));
        chat.is_down(OTHER, false);
        chats.ask(start + LONGEST_WAIT);
        chat.is_down(OTHER, true);
        waiting.end(How::GivenUp).unwrap();
        never_made(waiting, "No");
        chats.tell(start);
        assert_eq!((chat.to(CHAT).len(), chat.to(OTHER).len()), (2, 1));
        chat.is_down(OTHER, false);
        chats.tell(start + LONGEST_WAIT);
        assert_eq!((chat.to(CHAT).len(), chat.to(OTHER).len()), (2, 2));
    });
    assert!(questions.owed().unwrap().is_empty());
}

/// A call may run for minutes after its yes. The chats that weren't asked
/// by then aren't any more, and nothing looks at it again and again.
#[test]
fn an_answered_question_is_asked_nowhere_while_its_call_runs() {
    let root = TempDir::new("chats-answered");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT, OTHER], &chat, |chats| {
        let start = Instant::now();
        chat.is_down(OTHER, true);
        chats.ask(start);
        chat.is_down(OTHER, false);
        says(&questions, waiting.code());
        let later = start + LONGEST_WAIT;
        assert!(chats.ask_next(later), "it's found to be over");
        assert!(!chats.ask_next(later), "and left alone");
    });
    // Nor by a bridge that starts now.
    bridged(&questions, &[CHAT, OTHER], &chat, |chats| {
        assert!(!chats.ask_next(Instant::now()));
    });
    assert!(chat.to(OTHER).is_empty());
}

/// Whether a failed send arrived isn't known, so that chat hears of the
/// end, once, though it may have no question to go with it.
#[test]
fn a_chat_whose_send_failed_hears_of_the_end_once() {
    let root = TempDir::new("chats-never-sent");
    let questions = questions(root.path());
    let chat = Sent::default();
    chat.is_down(CHAT, true);
    let waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
        chat.is_down(CHAT, false);
        waiting.end(How::GivenUp).unwrap();
        never_made(waiting, "No");
        chats.tell(Instant::now() + LONGEST_WAIT);
        chats.tell(Instant::now() + LONGEST_WAIT * 2);
    });
    assert_eq!(chat.to(CHAT).len(), 1);
    let told = chat.last();
    assert!(told.contains("the call was given up"), "{told}");
}

/// The message may have arrived, and the owner's answer to it counts.
#[test]
fn an_answer_is_taken_where_a_send_reported_failure() {
    let root = TempDir::new("chats-unconfirmed");
    let questions = questions(root.path());
    let chat = Sent::default();
    chat.unconfirmed.borrow_mut().insert(CHAT.into());
    let waiting = permission(&questions, "one", "send");
    let refuse = format!("no {}", waiting.code());
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
        assert_eq!(says(&questions, &refuse), "Refused.");
    });
}

/// It ended between two tries. The first may have arrived, so the chat
/// stays noted.
#[test]
fn a_chat_stays_noted_when_its_question_ends_before_the_next_try() {
    let root = TempDir::new("chats-ends-between");
    let questions = questions(root.path());
    let chat = Sent::default();
    chat.unconfirmed.borrow_mut().insert(CHAT.into());
    let waiting = permission(&questions, "one", "send");
    let code = waiting.code().to_string();
    bridged(&questions, &[CHAT], &chat, |chats| {
        let start = Instant::now();
        chats.ask(start);
        waiting.end(How::GivenUp).unwrap();
        chats.ask(start + LONGEST_WAIT);
        let open = questions.find(&code).unwrap().unwrap();
        assert_eq!(open.places().unwrap(), [Place::on(CHAT, "telegram")]);
    });
}

/// Twenty results for a chat that's down take one try, not twenty, before
/// whatever else waits.
#[test]
fn a_chat_thats_down_is_tried_once_however_much_its_owed() {
    let root = TempDir::new("chats-owed-much");
    let questions = questions(root.path());
    let chat = Sent::default();
    bridged(&questions, &[OTHER], &chat, |chats| {
        let waiting: Vec<_> = (0..20)
            .map(|n| permission(&questions, &format!("q{n}"), "send"))
            .collect();
        chats.ask(Instant::now());
        for one in waiting {
            one.end(How::Stopped).unwrap();
            never_made(one, "No");
        }
        chat.is_down(OTHER, true);
        let start = Instant::now();
        chats.tell(start);
        assert_eq!(chat.refused.get(), 1);
        chats.tell(start);
        assert_eq!(chat.refused.get(), 1, "it's waited for");
        chat.is_down(OTHER, false);
        chats.tell(start + LONGEST_WAIT);
    });
    assert_eq!(chat.to(OTHER).len(), 40);
    assert!(questions.owed().unwrap().is_empty());
}

/// A question asked while results are told goes before the next of them.
#[test]
fn a_new_question_is_asked_between_two_results() {
    let root = TempDir::new("chats-between");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting: Vec<_> = (0..3)
        .map(|n| permission(&questions, &format!("old-{n}"), "send"))
        .collect();
    let meanwhile = RefCell::new(None);
    let send = |thread: &str, text: &str, _: &Sends<'_>| {
        if text.contains("That was the question") && meanwhile.borrow().is_none() {
            *meanwhile.borrow_mut() = Some(permission(&questions, "new", "send"));
        }
        chat.take(thread, text)
    };
    let turns = || Ok(Vec::new());
    let read = reads(&[CHAT]);
    let mut chats = Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    );
    chats.ask(Instant::now());
    for one in waiting {
        one.end(How::Stopped).unwrap();
        never_made(one, "No");
    }
    chats.tell(Instant::now());
    let sent = chat.to(CHAT);
    assert!(sent[4].contains("Allow new?"), "{}", sent[4]);
}

/// The file at `at` in agent `a1`'s folder under `root`.
fn file(root: &Path, waiting_code: &str, end: &str) -> std::path::PathBuf {
    root.join(format!("a1/open/{waiting_code}{end}"))
}

/// Puts a folder where the file of where a question was asked is, so it
/// can't be written, as on a full disk. Gives what it held.
fn block(at: &Path) -> Vec<u8> {
    let held = std::fs::read(at).unwrap();
    std::fs::remove_file(at).unwrap();
    std::fs::create_dir(at).unwrap();
    held
}

fn unblock(at: &Path, held: &[u8]) {
    std::fs::remove_dir(at).unwrap();
    std::fs::write(at, held).unwrap();
}

#[test]
fn a_file_that_cant_be_read_stops_no_other_question() {
    let root = TempDir::new("chats-unreadable");
    let questions = questions(root.path());
    let chat = Sent::default();
    let ending = permission(&questions, "ending", "send");
    let sent = permission(&questions, "sent", "send");
    let _good = permission(&questions, "good", "send");
    for (waiting, end) in [(&ending, ".end.json"), (&sent, ".sent.json")] {
        std::fs::write(file(root.path(), waiting.code(), end), "{").unwrap();
    }
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
    });
    assert_eq!(chat.to(CHAT).len(), 1);
    assert!(chat.last().contains("Allow good?"), "{}", chat.last());
}

#[test]
fn a_result_that_cant_be_noted_is_told_once() {
    let root = TempDir::new("chats-full-disk");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", "send");
    let at = file(root.path(), waiting.code(), ".sent.json");
    let held = RefCell::new(None);
    let send = |thread: &str, text: &str, _: &Sends<'_>| {
        if text.contains("That was the question") {
            *held.borrow_mut() = Some(block(&at));
        }
        chat.take(thread, text)
    };
    let turns = || Ok(Vec::new());
    let read = reads(&[CHAT]);
    let mut chats = Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    );
    let start = Instant::now();
    chats.ask(start);
    waiting.end(How::Stopped).unwrap();
    never_made(waiting, "No");
    chats.tell(start);
    unblock(&at, &held.take().unwrap());
    chats.tell(start + LONGEST_WAIT);
    chats.tell(start + LONGEST_WAIT * 2);
    assert_eq!(chat.to(CHAT).len(), 2, "asked, and told once");
    assert!(questions.owed().unwrap().is_empty());
}

/// Whether a reply to `message` on the owner's chat finds its question
/// settled.
fn replies_to_settled(questions: &Questions, message: &str) -> bool {
    use link_interactions::questions::Found;
    let found = questions.asked_by(CHAT, message).unwrap();
    matches!(found, Some(Found::Settled(_)))
}

#[test]
fn a_question_that_ends_as_its_sent_keeps_its_messages() {
    let root = TempDir::new("chats-ends-sending");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = RefCell::new(Some(permission(&questions, "one", "send")));
    let send = |thread: &str, text: &str, _: &Sends<'_>| {
        if let Some(waiting) = waiting.take() {
            waiting.end(How::Stopped).unwrap();
            never_made(waiting, "No");
        }
        chat.take(thread, text)
    };
    let turns = || Ok(Vec::new());
    let read = reads(&[CHAT]);
    let mut chats = Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    );
    chats.look(Instant::now());
    assert_eq!(chat.to(CHAT).len(), 2, "asked, and told");
    assert!(replies_to_settled(&questions, "message-1"));
}

#[test]
fn messages_that_cant_be_noted_are_noted_later() {
    for ends in [false, true] {
        let root = TempDir::new("chats-note-later");
        let questions = questions(root.path());
        let chat = Sent::default();
        let waiting = permission(&questions, "one", "send");
        let code = waiting.code().to_string();
        let at = file(root.path(), &code, ".sent.json");
        let held = RefCell::new(None);
        let send = |thread: &str, text: &str, _: &Sends<'_>| {
            if held.borrow().is_none() {
                *held.borrow_mut() = Some(block(&at));
            }
            chat.take(thread, text)
        };
        let turns = || Ok(Vec::new());
        let read = reads(&[CHAT]);
        let mut chats = Chats::new(
            "main", &questions, &read, &send, &turns, &nobody, &no_parent,
        );
        let start = Instant::now();
        chats.ask(start);
        unblock(&at, held.borrow().as_ref().unwrap());
        if ends {
            waiting.end(How::Stopped).unwrap();
            never_made(waiting, "No");
            chats.tell(start + LONGEST_WAIT);
            assert!(replies_to_settled(&questions, "message-1"));
        } else {
            chats.ask(start + LONGEST_WAIT);
            let open = questions.find(&code).unwrap().unwrap();
            assert_eq!(open.places().unwrap()[0].messages, ["message-1"]);
        }
        assert_eq!(chat.to(CHAT).len(), if ends { 2 } else { 1 });
    }
}

/// The owner's chats couldn't be read as the bridge started.
#[test]
fn a_result_owed_where_no_chat_could_be_read_is_kept() {
    let root = TempDir::new("chats-unread");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
        waiting.end(How::Stopped).unwrap();
        never_made(waiting, "No");
    });
    bridged(&questions, &[], &chat, |chats| chats.tell(Instant::now()));
    assert_eq!(chat.to(CHAT).len(), 1, "nothing to send it on");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.tell(Instant::now())
    });
    assert_eq!(chat.to(CHAT).len(), 2);
}

#[test]
fn a_chat_told_late_reads_which_question_and_when() {
    let root = TempDir::new("chats-late");
    let questions = questions(root.path());
    let waiting = permission(&questions, "Send the report", "send");
    let code = waiting.code().to_string();
    waiting.end(How::TimedOut).unwrap();
    let why = "No".into();
    let settled = waiting.settle(Outcome::NeverMade { why }).unwrap();
    let soon = became(&settled, settled.ending.at + 5);
    assert!(!soon.contains("ago"), "{soon}");
    let late = became(&settled, settled.ending.at + 3 * 3600);
    for said in [
        "Never done, since nobody answered in time.",
        &format!("the question {code}, which ended 3 hours ago"),
        "Send the report",
    ] {
        assert!(late.contains(said), "{said}: {late}");
    }
}

/// A question sent already costs a look nothing: its file isn't read again.
#[test]
fn a_question_sent_already_is_only_looked_at() {
    let root = TempDir::new("chats-sent");
    let questions = questions(root.path());
    let chat = Sent::default();
    let _waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
        let open = root.path().join("a1/open");
        for file in std::fs::read_dir(open).unwrap() {
            std::fs::write(file.unwrap().path(), "not read").unwrap();
        }
        assert!(!chats.ask_next(Instant::now() + LONGEST_WAIT));
        assert_eq!(chats.known.len(), 1);
    });
    assert_eq!(chat.to(CHAT).len(), 1);
}

/// How often a question is tried in ten minutes of looks, half a second
/// apart, on a chat that refuses it.
fn tries(name: &str, asks: impl Fn(&Questions) -> Waiting) -> usize {
    let root = TempDir::new(name);
    let questions = questions(root.path());
    let chat = Sent::default();
    chat.is_down(CHAT, true);
    let _waiting = asks(&questions);
    bridged(&questions, &[CHAT], &chat, |chats| {
        let start = Instant::now();
        for look in 0..1200 {
            chats.ask(start + LOOK * look);
        }
        chat.is_down(CHAT, false);
        chats.ask(start + LOOK * 1200 + LONGEST_WAIT);
    });
    assert_eq!(chat.to(CHAT).len(), 1);
    chat.refused.get()
}

/// The chat in `threads`, down for the first `down` seconds of the `wait` a
/// permission of `bytes` has: whether its owner is asked in time.
fn asked_in_time(threads: &'static [&str], name: &str, bytes: usize, wait: u64, down: u64) -> bool {
    let root = TempDir::new(name);
    let questions = questions(root.path());
    let chat = Sent::default();
    let long = "x ".repeat(bytes / 2);
    let _waiting = permission_for(&questions, "one", &long, Duration::from_secs(wait));
    bridged(&questions, threads, &chat, |chats| {
        let start = Instant::now();
        for look in 0..(wait * 2) as u32 {
            chat.is_down(threads[0], LOOK * look < Duration::from_secs(down));
            chats.ask(start + LOOK * look);
        }
    });
    !chat.to(threads[0]).is_empty()
}

/// However long a permission is, its tries come close enough for a chat
/// that's back in time to show it.
#[test]
fn a_chat_thats_back_in_time_shows_a_long_permission() {
    assert!(asked_in_time(&[CHAT], "chats-back-ten", 4000, 600, 515));
    assert!(asked_in_time(&[CHAT], "chats-back-two", 4000, 120, 64));
    // Too long to show there, it's one short notice, tried as one is.
    assert!(asked_in_time(
        &[TERMINAL],
        "chats-back-notice",
        40 * 1024,
        600,
        580
    ));
}

#[test]
fn a_chat_that_refuses_is_tried_less_and_less() {
    let words = tries("chats-again", |questions| plain(questions, "one"));
    // Closer together as the ten minutes it has run out.
    assert!((20..=30).contains(&words), "{words}");
    // An operation waits on a permission, so it's tried every 15 seconds.
    let urgent = tries("chats-again-permission", |questions| {
        permission(questions, "one", "send")
    });
    assert!((40..=60).contains(&urgent), "{urgent}");
    // One that may take several messages: a send that failed may have sent
    // the first of them, so it isn't repeated that often.
    let long = tries("chats-again-long", |questions| {
        permission(questions, "one", &"send it ".repeat(500))
    });
    assert!((20..=30).contains(&long), "{long}");
}

/// Sending many takes a while: a permission goes first, and one asked
/// meanwhile is next.
#[test]
fn a_permission_is_sent_before_other_questions() {
    let root = TempDir::new("chats-order");
    let questions = questions(root.path());
    let _plain: Vec<_> = (0..4)
        .map(|n| plain(&questions, &format!("plain-{n}")))
        .collect();
    let _first = permission(&questions, "first", "send");
    let chat = Sent::default();
    let meanwhile = RefCell::new(None);
    let send = |thread: &str, text: &str, _: &Sends<'_>| {
        if meanwhile.borrow().is_none() {
            *meanwhile.borrow_mut() = Some(permission(&questions, "second", "send"));
        }
        chat.take(thread, text)
    };
    let turns = || Ok(Vec::new());
    let read = reads(&[CHAT]);
    Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    )
    .ask(Instant::now());
    let sent = chat.to(CHAT);
    assert_eq!(sent.len(), 6);
    assert!(sent[0].contains("Allow first?"), "{}", sent[0]);
    assert!(sent[1].contains("Allow second?"), "{}", sent[1]);
}

/// Link's own chat is asked while a turn runs there, and hears its end.
#[test]
fn links_own_chat_is_asked_and_told() {
    let root = TempDir::new("chats-own");
    let questions = questions(root.path());
    let chat = Sent::default();
    let send = |thread: &str, text: &str, _: &Sends<'_>| chat.take(thread, text);
    let thread = "chat:mainmainmain";
    let turns = || Ok(vec![thread.to_string()]);
    let read = reads(&[]);
    let mut chats = Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    );
    let waiting = permission(&questions, "one", "send");
    chats.ask(Instant::now());
    waiting.end(How::Stopped).unwrap();
    never_made(waiting, "No");
    chats.tell(Instant::now());
    let sent = chat.to(thread);
    assert_eq!(sent.len(), 2);
    assert!(sent[1].contains("you stopped it"), "{}", sent[1]);
}

/// A webhook waits on nothing, so the bridge ends its question on time.
#[test]
fn a_webhooks_question_ends_with_its_time() {
    let root = TempDir::in_memory("chats-expires");
    let questions = questions(root.path());
    let chat = Sent::default();
    // A second at least to be asked in, as its time is whole seconds.
    let code = posted(&questions, Duration::from_secs(2));
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.look(Instant::now());
        link_test_kit::wait::eventually("it's told", Duration::from_secs(10), || {
            chats.look(Instant::now());
            chat.to(CHAT).len() == 2
        });
    });
    let told = chat.last();
    assert!(told.contains("nobody answered in time") && told.contains(&code));
}

fn posted(questions: &Questions, wait: Duration) -> String {
    let question = sources::question(
        sources::requester("webhook", "service:m1a2i3n4s5v6", "deploys").unwrap(),
        sources::owner(),
        DomainId::new("external.consent").unwrap(),
        draft("deploy", wait),
        Effect::ReplyOnly,
        None,
        now(),
    );
    questions.post(question.unwrap()).unwrap()
}

#[test]
fn a_webhooks_owner_is_told_what_it_was_sent() {
    let long = "x".repeat(5_000);
    let words = "deploys was told no, with your words.";
    for (answer, expected) in [
        ("yes", "Answer sent to deploys."),
        ("no", "Answer sent to deploys."),
        ("yes, but only staging", words),
        ("no, not today", words),
        (
            &format!("no, {long}"),
            "deploys was told no, with the first 2000 characters of your words.",
        ),
    ] {
        let root = TempDir::new("chats-webhook");
        let questions = questions(root.path());
        let chat = Sent::default();
        let code = posted(&questions, MINUTES);
        let said = bridged(&questions, &[CHAT], &chat, |chats| {
            chats.ask(Instant::now());
            let said = says(&questions, &format!("{code} {answer}"));
            chats.tell(Instant::now());
            said
        });
        for said in [said, chat.last()] {
            assert!(said.contains(expected), "{answer}: {said}");
        }
    }
}

/// One that couldn't be read as the bridge started is read again, and
/// asked and told there.
#[test]
fn chats_that_couldnt_be_read_are_read_again() {
    let root = TempDir::new("chats-reread");
    let questions = questions(root.path());
    let chat = Sent::default();
    let send = |thread: &str, text: &str, _: &Sends<'_>| chat.take(thread, text);
    let turns = || Ok(Vec::new());
    let down = Cell::new(true);
    let read = || match down.get() {
        true => Owners {
            chats: BTreeMap::new(),
            unread: true,
        },
        false => reads(&[CHAT])(),
    };
    let mut chats = Chats::new(
        "main", &questions, &read, &send, &turns, &nobody, &no_parent,
    );
    let start = Instant::now();
    let waiting = permission(&questions, "one", "send");
    chats.look(start);
    assert!(chat.to(CHAT).is_empty());
    down.set(false);
    chats.look(start + LONGEST_WAIT);
    waiting.end(How::Stopped).unwrap();
    never_made(waiting, "No");
    chats.look(start + LONGEST_WAIT);
    assert_eq!(chat.to(CHAT).len(), 2);
    assert!(questions.owed().unwrap().is_empty());
}

/// Its connection's chats were read, and this isn't one any more.
#[test]
fn a_chat_thats_the_owners_no_more_is_told_nothing() {
    let root = TempDir::new("chats-no-more");
    let questions = questions(root.path());
    let chat = Sent::default();
    let waiting = permission(&questions, "one", "send");
    bridged(&questions, &[CHAT], &chat, |chats| {
        chats.ask(Instant::now());
        waiting.end(How::Stopped).unwrap();
        never_made(waiting, "No");
    });
    bridged(&questions, &["telegram:7"], &chat, |chats| {
        chats.tell(Instant::now())
    });
    assert_eq!(chat.sent.borrow().len(), 1);
    assert!(questions.owed().unwrap().is_empty());
}

/// A subagent's conversation is nobody's chat, so its question goes to the
/// one it was started from, however many are between. Where nobody can say
/// which, every chat of the owner's is asked.
#[test]
fn a_subagents_question_is_asked_where_it_was_started() {
    for (above, asked) in [
        (Ok("task-b"), [1, 0]),
        (Ok("task-a"), [1, 1]),
        (Err(()), [1, 1]),
    ] {
        let dir = TempDir::new("a-subagents-question");
        let questions = questions(dir.path());
        let from_it = asked_as("agent", draft("file", MINUTES), None);
        let question = from_it.question().clone();
        let question = Asked::to_reply(question, Some("task-a".into())).unwrap();
        let _waiting = questions.ask(question).unwrap();
        let chat = Sent::default();
        let send = |thread: &str, text: &str, _: &Sends<'_>| chat.take(thread, text);
        let turns = || Ok(vec![OTHER.to_string()]);
        let read = reads(&[CHAT, OTHER]);
        let started = |thread: &str| match (thread, above) {
            ("task-b", _) => Ok(Some(CHAT.to_string())),
            (_, Ok(above)) => Ok(Some(above.to_string())),
            (_, Err(())) => anyhow::bail!("its jobs can't be read"),
        };
        Chats::new("main", &questions, &read, &send, &turns, &nobody, &started).ask(Instant::now());
        let sent = [CHAT, OTHER].map(|thread| chat.to(thread).len());
        assert_eq!(sent, asked, "{above:?}");
    }
}
