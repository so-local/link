//! Where an agent's owner is asked and told, and how often.
use super::WayIn;
use super::outbox::Sends;
use link_format::WithinExt;
use link_interactions::questions::Questions;
use link_interactions::*;
use std::collections::BTreeMap;
use std::io::Write;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
pub(super) const LOOK: Duration = Duration::from_millis(500);
/// The longest wait before a message that couldn't be sent is tried again.
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(5 * 60);
/// The same for a question an operation waits on.
pub(super) const PERMISSION_WAIT: Duration = Duration::from_secs(15);
/// The longest question, in bytes, that every chat takes in one message. A
/// longer one's failed send may have sent the first of its parts, so it
/// waits as other questions do.
const ONE_MESSAGE: usize = 750;
/// A wait is at most this share of the time left to answer.
const SHARE_OF_LEFT: u32 = 8;

impl WayIn {
    pub(super) fn owner_threads(&self) -> BTreeMap<String, Vec<String>> {
        let mut threads = BTreeMap::new();
        for (connection, (program, request)) in &self.connections {
            match owner_chats(program, request) {
                Ok(chats) if !chats.is_empty() => {
                    threads.insert(
                        connection.clone(),
                        chats
                            .iter()
                            .map(|chat| format!("{connection}:{chat}"))
                            .collect(),
                    );
                }
                Ok(_) => {}
                Err(err) => link_format::daemon::warn!("asking the owner on {connection}: {err:#}"),
            }
        }
        threads
    }

    /// Tells the owner `text` once: in the first direct chat of theirs that
    /// takes it, and where none does, at their next `lnk agent chat`.
    pub(crate) fn tell_owner(&self, text: &str) -> anyhow::Result<()> {
        for thread in self.owner_threads().into_values().flatten() {
            match self.send_owner(&thread, text) {
                Ok(()) => return Ok(()),
                Err(err) => link_format::daemon::warn!("telling the owner on {thread}: {err:#}"),
            }
        }
        self.held.keep(crate::chat::CONNECTION, text)
    }

    pub(super) fn ask_owner(&self, agent: &str, stop: &AtomicBool) {
        std::thread::scope(|scope| {
            scope.spawn(|| self.native_questions(agent, stop));
            scope.spawn(|| self.owner_questions(agent, stop));
            self.keep_stops(agent, stop);
        });
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "looks for questions without a separate service"
    )]
    fn native_questions(&self, agent: &str, stop: &AtomicBool) {
        if !native::Desktop::available() {
            return;
        }
        let Some(presences) = &self.presences else {
            return;
        };
        let approvals = presences.approvals();
        native::clear_left(approvals);
        let questions = match Questions::of(approvals, &self.interaction_agent) {
            Ok(questions) => questions,
            Err(err) => {
                link_format::daemon::warn!("opening {agent}'s questions: {err:#}");
                return;
            }
        };
        let mut attempted = std::collections::BTreeSet::new();
        while !stop.load(Ordering::Relaxed) {
            if let Some(waiting) = said("what waits for its owner", questions.list()) {
                // One that ended is never listed again.
                attempted.retain(|code| waiting.iter().any(|open| open.code == *code));
                for open in waiting
                    .into_iter()
                    .filter(|open| open.asked.question().requester.source.as_str() == "agent")
                {
                    if attempted.insert(open.code.clone())
                        && let Err(err) =
                            native::present_until(&open, approvals, &native::Desktop, &|| {
                                stop.load(Ordering::Relaxed)
                            })
                    {
                        link_format::daemon::warn!(
                            "native question uses CLI/chat fallback: {err:#}"
                        );
                    }
                }
            }
            std::thread::sleep(LOOK);
        }
    }
}

/// Sends `text` to a thread, on from how far it got there before, answering
/// the IDs of the messages sent now.
pub(super) type Send<'a> = dyn Fn(&str, &str, &Sends<'_>) -> anyhow::Result<Vec<String>> + 'a;

/// What was answered of `what`, an error said in the log: the owner
/// is asked with what's known.
fn said<T>(what: &str, answer: anyhow::Result<T>) -> Option<T> {
    answer
        .inspect_err(|err| link_format::daemon::warn!("reading {what}: {err:#}"))
        .ok() // Said just above.
}

/// How long a send that failed waits, and when it's due again.
pub(super) type Try = (Duration, Instant);

/// The longest wait before `question`, which has `left` to be answered, is
/// tried again on `thread`: never so long that a chat that's back while it
/// can still be answered doesn't show it.
pub(super) fn longest_wait(question: &QuestionSet, thread: &str, left: Duration) -> Duration {
    let surface = link_connection_contract::connection_of(thread).unwrap_or_default();
    // One message, either whole or the notice that it's too long.
    let short = || {
        render::question(question).len() <= ONE_MESSAGE
            || !shows_whole(question, &capabilities::chat(surface))
    };
    if !matches!(question.effect, approval::Effect::ReplyOnly) && short() {
        return PERMISSION_WAIT;
    }
    (left / SHARE_OF_LEFT).clamp(PERMISSION_WAIT, LONGEST_WAIT)
}

pub(super) fn due(failed: Option<&Try>, at: Instant) -> bool {
    failed.is_none_or(|(_, next)| at >= *next)
}

pub(super) fn later(failed: Option<&Try>, at: Instant, longest: Duration) -> Try {
    let wait = failed.map_or(LOOK, |(wait, _)| (*wait * 2).min(longest));
    (wait, at + wait)
}

pub(super) fn where_to_ask(
    owners: &BTreeMap<String, Vec<String>>,
    turns: &[String],
) -> Vec<String> {
    let mut threads = Vec::new();
    for turn in turns {
        let connection = link_connection_contract::connection_of(turn).unwrap_or_default();
        let routes = if connection == crate::chat::CONNECTION {
            vec![turn.clone()]
        } else {
            owners.get(connection).cloned().unwrap_or_default()
        };
        for route in routes {
            if !threads.contains(&route) {
                threads.push(route);
            }
        }
    }
    if threads.is_empty() {
        threads = owners.values().flatten().cloned().collect();
    }
    threads
}

/// What `lnk-<connection> owner` says the owner's direct chats are.
pub(super) fn owner_chats(
    program: &std::path::Path,
    request: &link_connection_contract::Bridge,
) -> anyhow::Result<Vec<String>> {
    let mut child = link_secretive::process::ours(program)
        .arg("owner")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .within(format!("running {} owner", program.display()))?;
    let mut stdin = child.stdin.take().within("no stdin")?;
    stdin.write_all(link_connection_contract::stated(request)?.as_bytes())?;
    drop(stdin);
    let output = child.wait_with_output()?;
    // A connection with no `owner` command (webhook's): no chat of the
    // owner's to ask on.
    if !output.status.success() {
        return Ok(Vec::new());
    }
    serde_json::from_slice(&output.stdout).within("reading the owner's chats")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_delivery_preserves_initiating_connection_and_direct_chat_fallback() {
        let owners = BTreeMap::from([
            ("telegram".into(), vec!["telegram:42".into()]),
            ("slack".into(), vec!["slack:D1".into()]),
        ]);
        assert_eq!(
            where_to_ask(&owners, &["telegram:-1007".into()]),
            ["telegram:42"]
        );
        assert_eq!(
            where_to_ask(&owners, &["chat:mainmainmain".into()]),
            ["chat:mainmainmain"]
        );
        assert_eq!(
            where_to_ask(&owners, &["missing:thread".into()]),
            ["slack:D1", "telegram:42"]
        );
        assert_eq!(where_to_ask(&owners, &[]), ["slack:D1", "telegram:42"]);
    }
}
