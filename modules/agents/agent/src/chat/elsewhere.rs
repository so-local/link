//! A question of a turn, shown where nothing typed answers it, and an
//! agent's tool kept from answering one.

use std::collections::{BTreeMap, BTreeSet};

use link_connection_contract::{questions as wording, rich};
use link_interactions::delivery::DeliveryEnvelope;
use link_interactions::questions::Questions;
use link_interactions::{capabilities, now, render, reply, shows_whole};

use super::{Asked, CONNECTION, Chat, Held, Way};
use crate::settings::{Settings, ids};

/// How the owner answers the question in `envelope`, `agent`'s, on any
/// terminal.
pub fn answered_by(agent: &str, envelope: &DeliveryEnvelope) -> String {
    let code = &envelope.response_code;
    let command = format!("lnk agent question list {code} --agent {agent} --reply");
    render::commanded(envelope, &command)
}

/// The question `code` of `questions`, `agent`'s, with the command that
/// answers it: `None` once it's over. One too long for a chat is told of.
fn asked(questions: &Questions, code: &str, agent: &str) -> anyhow::Result<Option<String>> {
    let Some(open) = questions.find(code)? else {
        return Ok(None);
    };
    let envelope = open.shown_on(CONNECTION, CONNECTION, &render::text_capabilities())?;
    Ok(Some(told(agent, &envelope)))
}

/// The question in `envelope`, `agent`'s, with the command that answers it.
pub fn told(agent: &str, envelope: &DeliveryEnvelope) -> String {
    match shows_whole(&envelope.question, &capabilities::chat(CONNECTION)) {
        true => format!(
            "{}\n{}",
            wording::shown(envelope),
            answered_by(agent, envelope)
        ),
        false => wording::too_long(envelope, agent, now(), false),
    }
}

impl Chat {
    /// [`Self::questions`], where nothing typed is read: each that still
    /// waits, once (`shown`), and the command that answers it. One of
    /// another agent's, which this chat's turn sent a message, is among
    /// them. What else is kept waits for a chat.
    pub(super) fn questions_elsewhere(&self, shown: &mut BTreeSet<String>) -> Vec<String> {
        self.asked_elsewhere(shown).unwrap_or_else(|err| {
            link_format::daemon::warn!("reading the questions kept for a chat: {err:#}");
            Vec::new()
        })
    }

    fn asked_elsewhere(&self, shown: &mut BTreeSet<String>) -> anyhow::Result<Vec<String>> {
        let Way::Here { way_in, held, .. } = &self.way else {
            return Ok(Vec::new());
        };
        if !held.any(&self.thread)? {
            return Ok(Vec::new());
        }
        let bridge = way_in.endpoint();
        let approvals = match &bridge.approvals {
            Some(approvals) => approvals.clone(),
            None => link_files::layout::Hidden::Approvals.try_path()?,
        };
        let mut waiting = BTreeMap::new();
        for questions in Questions::everyones(&approvals)? {
            for code in questions.codes()? {
                waiting.insert(code, questions.clone());
            }
        }
        let asks = |text: &str| waiting.iter().find(|(code, _)| text.contains(*code));
        // One shown to the owner of an agent's tool may be shown here.
        let by_tool = link_sandbox_contract::run_by_an_agents_tool();
        let wanted =
            |text: &str| asks(text).is_some_and(|(code, _)| !by_tool || !shown.contains(code));
        let mut found = Vec::new();
        for text in held.take_if(&self.thread, wanted)? {
            let Some((code, questions)) = asks(&text) else {
                continue;
            };
            if !shown.insert(code.clone()) {
                continue;
            }
            let agent = match questions.agent() == bridge.identity.agent {
                true => Ok(bridge.agent.clone()),
                false => Settings::name_of(&ids::written(questions.agent())),
            };
            match agent.and_then(|agent| asked(questions, code, &agent)) {
                Ok(asked) => found.extend(asked),
                Err(err) => {
                    link_format::daemon::warn!("reading the question {code}: {err:#}");
                    found.push(text);
                }
            }
        }
        Ok(found)
    }

    /// Refuses `text` where an agent's tool sends it as the answer to a
    /// question that waits here: only its owner answers one.
    pub(super) fn owners_answer(&self, text: &str) -> anyhow::Result<()> {
        let Way::Here { way_in, .. } = &self.way else {
            return Ok(());
        };
        if !link_sandbox_contract::run_by_an_agents_tool() {
            return Ok(());
        }
        let Some(answer) = reply::code_reply(text) else {
            return Ok(());
        };
        let code = answer.code.to_ascii_lowercase();
        if wording::waiting(way_in.endpoint())?.contains(&code) {
            return Err(only_the_owner());
        }
        Ok(())
    }
}

/// The refusal of an answer an agent's tool gives.
pub fn only_the_owner() -> anyhow::Error {
    link_format::refused(anyhow::anyhow!(
        "Only you answer that: in your connected chat or your own terminal"
    ))
}

/// Shows `asked`, a turn's, away from an answer that a program reads. An
/// agent's tool is the program where one agent sends another a message, and
/// what it's told waits for the answer and is its agent's to read, so the
/// question goes to that agent's owner, where they see its own.
pub fn ask_aside(asked: &Asked) {
    let Some(caller) = std::env::var_os(link_core::CALLER_ID) else {
        return notice_aside(&asked.text);
    };
    let (caller, asked) = (caller.to_string_lossy().into_owned(), asked.clone());
    // Apart from the chat, whose Ctrl-C waits for no connection.
    drop(tokio::task::spawn_blocking(move || {
        ask_owner(&caller, &asked)
    }));
}

/// Shows `asked` to the owner of the agent `caller`, by its ID, whose tool
/// sent the message it's asked because of. Where that can't be, it's kept
/// for the owner's next chat, and the tool hears only that it waits.
pub fn ask_owner(caller: &str, asked: &Asked) {
    // On a box, the agent whose tool sent it is another machine's.
    let asker = Settings::name_of(&ids::written(caller)).ok();
    if let Some(name) = &asker {
        let shown =
            Settings::load(name).and_then(|asker| crate::bridge::show_question(&asker, asked));
        match shown {
            Ok(()) => return,
            Err(err) => {
                link_format::aside_failed("show a question to its owner", &format!("{err:#}"));
            }
        }
    }
    let here = |name: &&String| Settings::path_of(name).exists();
    let agents = asker.iter().chain(Some(&asked.agent).filter(here));
    for agent in agents {
        match Held::of(agent).keep(CONNECTION, &asked.text) {
            Ok(()) => break,
            Err(err) => {
                link_format::aside_failed("keep a question for its owner", &format!("{err:#}"));
            }
        }
    }
    let waits = link_format::Verbatim::new().line(waits_for_owner(&asked.agent));
    link_format::aside(waits);
}

/// What an agent's tool is told of a question of `agent`'s, which a box's
/// `lnk` tells the one that ran it.
pub fn waits_for_owner(agent: &str) -> String {
    format!("A question waits for the owner of {agent}.")
}

/// Shows `notice` on stderr, beside an answer a program reads.
pub fn notice_aside(notice: &str) {
    let notice = rich::unmarked(notice);
    let lines = notice.lines();
    link_format::aside(lines.fold(link_format::Verbatim::new(), |block, line| block.line(line)));
}
