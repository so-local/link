//! The mini harness's agent state over ASP, answered by `lnk-mini-harness acp`
//! itself: its sessions, each thread's file of messages. It keeps no
//! instructions, skills, tools, memory or settings.

use super::threads;
use link_connection_contract::acp::Said;
use link_harness_contract::asp::acp::schema::v1::SessionId;
use link_harness_contract::asp::forms::{By, Message, Session};
use link_harness_contract::asp::methods::{Described, Imported, NotTaken};
use link_harness_contract::asp::{AgentState, Kind, State};
use link_harness_contract::harness::{quoted, random_token, sender_line};

/// What it gives and takes: sessions.
pub(crate) fn kinds() -> AgentState {
    AgentState {
        export: vec![Kind::Sessions],
        import: vec![Kind::Sessions],
    }
}

pub(crate) fn describe() -> Described {
    Described {
        kinds: [(Kind::Sessions, threads::names().len())].into(),
    }
}

/// Its sessions, when asked for.
pub(crate) fn export(kinds: &[Kind]) -> anyhow::Result<State> {
    let sessions = kinds
        .contains(&Kind::Sessions)
        .then(|| {
            threads::names()
                .into_iter()
                .map(|thread| {
                    let messages: Vec<Message> = threads::read(&thread)?
                        .iter()
                        .filter_map(|line| {
                            let by = match line.role.as_str() {
                                "user" => By::User,
                                "assistant" => By::Agent,
                                _ => return None,
                            };
                            let text = line.text.clone();
                            if text.is_empty() {
                                return None;
                            }
                            Some(Message { by, text })
                        })
                        .collect();
                    let tools = threads::tools(&thread)?;
                    let id = SessionId::new(thread);
                    Ok(Session {
                        tools,
                        ..Session::of_messages(id, None, &messages)
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()
        })
        .transpose()?;
    Ok(State {
        sessions,
        ..State::default()
    })
}

/// Each session a thread of its own: its name where that's free, else
/// a new one no other has, and each message whose it was. Every other kind isn't taken.
pub(crate) fn import(state: State) -> anyhow::Result<Imported> {
    let mut imported = Imported::default();
    for kind in state.kinds() {
        if kind != Kind::Sessions {
            imported.not_taken.push(NotTaken {
                kind,
                reason: "the mini harness keeps none".into(),
            });
        }
    }
    let Some(sessions) = state.sessions else {
        return Ok(imported);
    };
    // Each message's sender and each list of tools is read before any is
    // kept: one that can't be leaves nothing half taken.
    for session in &sessions {
        link_connection_contract::tools_header(session.tools.as_deref().unwrap_or_default())?;
    }
    let read = sessions
        .iter()
        .map(said)
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut names: std::collections::BTreeSet<String> = threads::names().into_iter().collect();
    for (session, messages) in sessions.iter().zip(read) {
        let old = session.session_id.0.to_string();
        let clean = threads::check(&old).is_ok();
        let thread = match clean && !names.contains(&old) {
            true => old,
            false => loop {
                let fresh = format!("imported-{}", random_token()?);
                if !names.contains(&fresh) {
                    break fresh;
                }
            },
        };
        names.insert(thread.clone());
        // Limited before its first message.
        if let Some(tools) = &session.tools {
            threads::narrow(&thread, tools.clone())?;
        }
        for (role, text) in messages {
            threads::append(&thread, role, &text)?;
        }
        imported
            .sessions
            .insert(session.session_id.clone(), SessionId::new(thread));
    }
    imported.taken.push(Kind::Sessions);
    Ok(imported)
}

/// What `session` says since it was last cleared, each message's role and its text as it's kept.
fn said(session: &Session) -> anyhow::Result<Vec<(&'static str, String)>> {
    // Only what was said since it was cleared.
    let current = link_harness_contract::harness::transcript::current(&session.updates);
    let current = Session {
        updates: (current.iter())
            .map(|at| session.updates[*at].clone())
            .collect(),
        ..session.clone()
    };
    let messages = current.sent().into_iter().map(|(message, meta)| {
        // Another's words stay theirs, as a prompt from them reads.
        let (role, said) = match message.by {
            By::User => ("user", Said::of(meta.as_ref())?),
            By::Agent => ("assistant", Said::default()),
        };
        let text = match sender_line(&said) {
            Some(line) => format!("{line}\n{}", quoted(&message.text)),
            None => message.text,
        };
        Ok((role, text))
    });
    messages.collect()
}

#[cfg(test)]
#[path = "../../tests/link/state.rs"]
mod tests;
