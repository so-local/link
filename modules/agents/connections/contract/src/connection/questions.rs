//! Authenticated owner responses, classified before ordinary turn admission.
use super::work;
use crate::Bridge;
use crate::connection::Chains;
use crate::constants::NOT_RECORDED;
use link_interactions::{delivery::DeliveryEnvelope, presence::Presences, *};

mod answering;
#[cfg(any(test, feature = "test-support"))]
pub mod fake;

use answering::Chat;
pub use answering::{counted, over};
use link_interactions::questions::Questions;

/// A question as every chat is sent it, in the Markdown a connection
/// renders: the question [`verbatim`](crate::rich::verbatim), since the
/// owner approves what it says and an agent wrote some of it, then how
/// to answer.
pub fn markdown(envelope: &DeliveryEnvelope) -> String {
    format!("{}\n{}", shown(envelope), render::instructions(envelope))
}

/// [`markdown`]'s question alone, for where it can't be answered.
pub fn shown(envelope: &DeliveryEnvelope) -> String {
    crate::rich::verbatim("question", &render::shown(envelope))
}

/// How `agent`'s questions are answered where nothing typed is read.
pub fn answered_with(agent: &str) -> String {
    format!("Answer it with {}.", listed(agent))
}

/// The codes of the questions `bridge`'s agent waits on.
pub fn waiting(bridge: &Bridge) -> anyhow::Result<Vec<String>> {
    match Questions::if_any(&approvals_of(bridge)?, &bridge.identity.agent)? {
        Some(questions) => questions.codes(),
        None => Ok(Vec::new()),
    }
}

/// What the owner's chat is told of a question too long to show there
/// whole: what it asks, how long it is and waits, where to answer it, and
/// how to refuse it here, as of `now`, where what's typed is read (`read`).
/// It's never allowed here ([`only_refused`]).
pub fn too_long(envelope: &DeliveryEnvelope, agent: &str, now: u64, read: bool) -> String {
    let q = &envelope.question;
    let action = q.review.as_ref().map_or(&q.title, |r| &r.capability);
    let mut shown = render::escaped(action);
    let cut = shown.floor_char_boundary(MOST_ACTION);
    if cut < shown.len() {
        shown.truncate(cut);
        shown.push_str("...");
    }
    let code = &envelope.response_code;
    let (refusing, does) = match q.questions[..] {
        [
            QuestionItem {
                answer_shape: AnswerShape::Confirmation,
                ..
            },
        ] => (format!("no {code}"), "refuse it"),
        _ => (format!("cancel {code}"), "dismiss it"),
    };
    let or_here = match read {
        true => format!(", or reply {refusing} here to {does}"),
        false => String::new(),
    };
    format!(
        "{} asks you something too long to show here whole:\n{}\nIt's {} KiB, and waits {}. \
         Read and answer it with {}{or_here}.",
        link_format::clean(&q.requester.label),
        crate::rich::verbatim("question", &shown),
        render::question(q).len().div_ceil(1024),
        render::time_left(q.expires_at.saturating_sub(now)),
        listed(agent),
    )
}

/// The most bytes of what a question asks that [`too_long`] says.
const MOST_ACTION: usize = 300;

/// The command that shows `agent`'s questions whole.
fn listed(agent: &str) -> String {
    format!("lnk agent question list --agent {agent}")
}

/// Refuses `value` as an answer on `surface` to a question it didn't show
/// whole, unless it only refuses or closes it.
fn only_refused(
    question: &QuestionSet,
    surface: &str,
    agent: &str,
    value: &ResponseValue,
) -> anyhow::Result<()> {
    let refuses = match value {
        ResponseValue::Dismiss { .. } => true,
        ResponseValue::Submit(set) => {
            let no = |a: &ItemAnswer| matches!(a, ItemAnswer::Confirmation { yes: false });
            !set.answers.is_empty() && set.answers.values().all(no)
        }
    };
    anyhow::ensure!(
        refuses || shows_whole(question, &capabilities::chat(surface)),
        "this chat didn't show all of it, so it's only refused here. Read and answer it with {}",
        listed(agent)
    );
    Ok(())
}

/// What the owner is told of an answer `requester` was sent, with their
/// `words`, and whether those are all of them.
pub fn answer_sent(requester: &Requester, words: Option<(String, bool)>) -> String {
    let label = link_format::clean(&requester.label);
    if requester.source.as_str() == WEBHOOK_SOURCE {
        match words {
            Some((_, true)) => return format!("{label} was told no, with your words."),
            Some((_, false)) => {
                return format!(
                    "{label} was told no, with the first {MAX_WORDS_CHARS} characters of your words."
                );
            }
            None => {}
        }
    }
    format!("Answer sent to {label}.")
}

pub fn urgent(text: Option<&str>, reply: bool) -> bool {
    reply || text.is_some_and(|t| reply::code_reply(t).is_some() || work::is_command(t))
}

/// What came of a message that answers a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It's done with, and its sender is told this.
    Said(String),
    /// It's neither a yes nor a no to something to allow. The question
    /// still waits, its sender is told so ([`UNCLEAR`]), and `words`, what
    /// they wrote beside its code, go to the agent like any message.
    Unclear { words: String },
}

impl Heard {
    /// What its sender is told.
    pub fn told(&self) -> &str {
        match self {
            Self::Said(said) => said,
            Self::Unclear { .. } => UNCLEAR,
        }
    }
}

/// Which of the owner's messages are answers to a question, or commands,
/// and what comes of one.
pub(super) trait Answers: Send + Sync {
    /// Whether the owner's `message` to `bridge`'s agent goes beside its
    /// thread's turn, which may wait for it: a command, or an answer to a
    /// question still open.
    fn urgent(&self, bridge: &Bridge, message: &dyn super::Carried) -> bool;
    /// What's taken of `message` as it's received: its number, and a
    /// command's stop.
    fn received(&self, _bridge: &Bridge, _message: &dyn super::Carried) -> work::Received {
        work::Received::default()
    }
    /// The same of a `message` that an earlier bridge received as `number`:
    /// nothing is written again.
    fn again(
        &self,
        bridge: &Bridge,
        message: &dyn super::Carried,
        number: Option<link_interactions::stops::Number>,
    ) -> work::Received {
        work::again(bridge, message, number)
    }
    /// What `text`, a code's answer, comes to: none, it isn't one.
    /// `message` is its ID, where its connection gives one.
    fn caught(
        &self,
        bridge: &Bridge,
        thread: &str,
        text: &str,
        message: Option<&str>,
    ) -> anyhow::Result<Option<Heard>>;
    /// What `text`, a reply, comes to: none, not a question's.
    fn replied(
        &self,
        bridge: &Bridge,
        reply: &super::Reply<'_>,
        text: &str,
    ) -> anyhow::Result<Option<Heard>>;
}

/// The questions this machine keeps.
pub(super) struct Machine;

/// The questions `bridge`'s agent keeps, once it has an ID: none where its
/// bridge keeps nothing here ([`Chains::Nowhere`]), whose home is
/// read-only.
fn questions_of(bridge: &Bridge) -> anyhow::Result<Option<Questions>> {
    let agent = &bridge.identity.agent;
    (!agent.is_empty() && bridge.chains != Chains::Nowhere)
        .then(|| Questions::of(&approvals_of(bridge)?, agent))
        .transpose()
}

/// The approvals folder `bridge` reads.
fn approvals_of(bridge: &Bridge) -> anyhow::Result<std::path::PathBuf> {
    match &bridge.approvals {
        Some(approvals) => Ok(approvals.clone()),
        None => link_files::layout::Hidden::Approvals.try_path(),
    }
}

impl Answers for Machine {
    fn received(&self, bridge: &Bridge, message: &dyn super::Carried) -> work::Received {
        work::received(bridge, message)
    }

    fn urgent(&self, bridge: &Bridge, message: &dyn super::Carried) -> bool {
        let text = message.text().unwrap_or_default();
        if work::is_command(text) {
            return true;
        }
        let code = reply::code_reply(text);
        let reply = message.replies();
        if code.is_none() && reply.is_none() {
            return false;
        }
        let code = code.as_ref().map(|code| &*code.code);
        let open = || -> anyhow::Result<bool> {
            match questions_of(bridge)? {
                Some(questions) => answering::is_open(&questions, code, reply.as_ref()),
                None => Ok(false),
            }
        };
        // Not known: never kept from a turn that may wait for it.
        open().unwrap_or_else(|err| {
            super::warn(&format!(
                "looking for the question a message answers: {err:#}"
            ));
            true
        })
    }

    fn caught(
        &self,
        bridge: &Bridge,
        thread: &str,
        text: &str,
        message: Option<&str>,
    ) -> anyhow::Result<Option<Heard>> {
        caught_message(bridge, thread, text, message)
    }

    fn replied(
        &self,
        bridge: &Bridge,
        reply: &super::Reply<'_>,
        text: &str,
    ) -> anyhow::Result<Option<Heard>> {
        caught_reply(bridge, &reply.route, reply.to, text, reply.event)
    }
}

/// A reply is meaningful only after transport ownership and the question's
/// place both match.
pub fn caught_reply(
    bridge: &Bridge,
    thread: &str,
    message: &str,
    text: &str,
    event: &str,
) -> anyhow::Result<Option<Heard>> {
    match questions_of(bridge)? {
        Some(questions) => caught_reply_in(&questions, &bridge.agent, thread, message, text, event),
        None => Ok(None),
    }
}

/// [`caught_reply`] among `questions`, `agent`'s.
pub fn caught_reply_in(
    questions: &Questions,
    agent: &str,
    thread: &str,
    message: &str,
    text: &str,
    event: &str,
) -> anyhow::Result<Option<Heard>> {
    Chat::of(agent, thread).replied(questions, message, text, event)
}

/// [`caught`] among `questions`, `agent`'s: an answer that starts with one's
/// code.
pub fn caught_among(
    questions: &Questions,
    agent: &str,
    thread: &str,
    text: &str,
) -> anyhow::Result<Option<Heard>> {
    message_among(questions, agent, thread, text, None)
}

/// [`caught_among`], `text` being the message `message`.
fn message_among(
    questions: &Questions,
    agent: &str,
    thread: &str,
    text: &str,
    message: Option<&str>,
) -> anyhow::Result<Option<Heard>> {
    match reply::code_reply(text) {
        Some(parsed) => Chat::of(agent, thread).coded(questions, &parsed, message),
        None => Ok(None),
    }
}

/// What the owner is told of `caught`, a message of theirs that may answer
/// a question: none, it answers none. One that couldn't be looked for
/// wasn't recorded, and never goes to the agent instead.
pub fn or_said(caught: anyhow::Result<Option<Heard>>) -> Option<Heard> {
    caught.unwrap_or_else(|err| {
        super::warn(&format!("recording the owner's answer: {err:#}"));
        Some(Heard::Said(NOT_RECORDED.into()))
    })
}

/// Call only after transport authentication established the owner.
pub fn caught(bridge: &Bridge, thread: &str, text: &str) -> anyhow::Result<Option<Heard>> {
    caught_message(bridge, thread, text, None)
}

/// [`caught`], `text` being the message `message`. One with no code answers
/// nothing, so the questions aren't opened for it: a folder that can't be
/// read keeps no other message from the agent.
fn caught_message(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    message: Option<&str>,
) -> anyhow::Result<Option<Heard>> {
    if reply::code_reply(text).is_none() {
        return Ok(None);
    }
    match questions_of(bridge)? {
        Some(questions) => message_among(&questions, &bridge.agent, thread, text, message),
        None => Ok(None),
    }
}

/// Says that `agent`'s owner can be asked in `thread`, for as long as it's
/// held.
pub(super) fn turn(agent: &str, thread: &str) -> Option<presence::Presence> {
    Presences::machine()
        .and_then(|there| there.presence(&format!("turn:{agent}"), Some(thread)))
        .inspect_err(|err| super::warn(&format!("saying that its owner can be asked: {err:#}")))
        .ok() // Said just above.
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer to a question that can't be looked for is said not to be
    /// recorded, never taken for a message to the agent.
    #[test]
    fn unreadable_questions_never_pass_an_answer_on() {
        let dir = link_test_kit::TempDir::new("questions-unreadable");
        let file = dir.join("approvals");
        std::fs::write(&file, "").unwrap();
        let caught = Questions::of(&file, "a1")
            .and_then(|questions| caught_among(&questions, "main", "telegram:42", "k7m2qx yes"));
        assert_eq!(or_said(caught).unwrap().told(), NOT_RECORDED);
    }
}
