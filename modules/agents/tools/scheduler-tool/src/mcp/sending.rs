//! `send`: a message to a teammate, or to each of a team's, who it
//! reaches, and what each answered while the call waited.

use std::time::{Duration, Instant};

use link_agent_contract::namespace::Reply;

use super::*;
use crate::How;

/// A message to a teammate, or to each of a team's: now, to its
/// conversation with this agent (`agent-<this agent's ID>`) or the
/// team's (`team-<its ID>`). The call waits for each answer, the tool's
/// `wait` at most, and gives it back, so the asker answers with it in the
/// turn it's in, a person's among them; an answer later than that comes
/// back here as a message from the teammate.
pub(super) fn send(
    tool: &Tool,
    made: &Made,
    arguments: &Value,
    hops: u32,
) -> anyhow::Result<Value> {
    let back = made
        .thread
        .clone()
        .context("a message to a teammate needs a conversation for its answer to come back to")?;
    let me = tool
        .teams
        .agent
        .clone()
        .context("this agent is on no team")?;
    let to = arguments
        .get("to")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .context("'to' is a teammate's name, or your team's")?;
    let text = message(arguments, "message")?;
    let targets = recipients(&tool.teams, &me, to)?;
    ensure!(
        tool.store.waiting() + targets.len() <= limits().jobs_max,
        "Not sent: {} jobs waiting.",
        limits().jobs_max
    );
    let mut sent = Vec::new();
    for (name, agent, thread) in targets {
        let job = Job {
            occurrence: None,
            portable: None,
            id: link_id::candidate()?,
            kind: Kind::Send,
            thread,
            text: text.clone(),
            answer: AnswerTo::Thread(back.clone()),
            due: now(),
            cron: None,
            zone: None,
            hops,
            created: now(),
            tries: 0,
            tools: None,
            standing: made.standing()?,
            model: None,
            to: Some(Peers {
                from: me.clone(),
                to: agent,
            }),
            parent: super::making::coordinator(made),
            after: Vec::new(),
            description: None,
            outcome: None,
        };
        let disposition = crate::interactions::prepare(&tool.store, &job, &made.meta)?;
        // Marked before it's kept, so no runner fires it unawaited.
        if !tool.wait.is_zero() {
            tool.store.await_answer(&job.id)?;
        }
        tool.store.put(&job)?;
        sent.push(link_agent_contract::namespace::Recipient {
            to: name,
            id: job.id,
            delegation: disposition,
            held: false,
            reply: None,
        });
    }
    if !tool.wait.is_zero() {
        awaited(&tool.store, &mut sent, tool.wait);
    }
    Ok(serde_json::to_value(
        link_agent_contract::namespace::Sent { sent },
    )?)
}

/// Waits `wait` at most for each of `sent` to end, and says what came of
/// each. One that hasn't ended by then is given up here, its mark taken
/// back, so its answer comes back as a message of its own; one whose
/// answer the runner already took is waited for a moment more, while
/// it's kept.
#[expect(clippy::disallowed_methods, reason = "the scheduler's own period")]
fn awaited(store: &Store, sent: &mut [link_agent_contract::namespace::Recipient], wait: Duration) {
    let until = Instant::now() + wait;
    let look = |sent: &mut [link_agent_contract::namespace::Recipient]| {
        for each in sent.iter_mut().filter(|each| each.reply.is_none()) {
            if let Some(ended) = store.ended(&each.id) {
                each.reply = Some(reply_of(store, &ended));
            }
        }
        sent.iter().all(|each| each.reply.is_some())
    };
    while !look(sent) && Instant::now() < until {
        std::thread::sleep(limits().send_look());
    }
    for each in sent.iter_mut().filter(|each| each.reply.is_none()) {
        if store.take_awaited(&each.id) {
            each.reply = Some(Reply::Later {
                why: format!(
                    "{} hasn't answered in {} s: the answer comes back here as a message from them",
                    each.to,
                    wait.as_secs()
                ),
            });
            continue;
        }
        // The runner took it: its outcome is being kept.
        let settle = Instant::now() + limits().send_settle();
        each.reply = loop {
            if let Some(ended) = store.ended(&each.id) {
                break Some(reply_of(store, &ended));
            }
            if Instant::now() >= settle {
                break Some(Reply::Later {
                    why: format!(
                        "{}'s answer comes back here as a message from them",
                        each.to
                    ),
                });
            }
            std::thread::sleep(limits().send_look());
        };
    }
}

/// What came of `ended`, a message to a teammate that ended while its
/// call waited. Its mark is taken here unless the runner took it: then
/// the runner had something to send back, which this gives instead, and
/// an empty answer is the notice it would have sent. Left here, an empty
/// answer is a teammate off this machine's, which answers with a message
/// of its own.
fn reply_of(store: &Store, ended: &Job) -> Reply {
    let taken_by_runner = !store.take_awaited(&ended.id);
    let teammate = ended.to.as_ref().map_or("", |peers| peers.to.as_str());
    match ended.outcome.as_ref().map(|outcome| &outcome.how) {
        Some(How::Done { answer }) if !answer.trim().is_empty() => Reply::Answered {
            answer: answer.clone(),
        },
        Some(How::Done { .. }) if taken_by_runner => Reply::Failed {
            why: crate::constants::no_answer(teammate),
        },
        Some(How::Done { .. }) => Reply::Later {
            why: "the teammate answers with a message of its own, which comes back here".into(),
        },
        Some(How::Failed { why } | How::Cancelled { why }) => Reply::Failed { why: why.clone() },
        None => Reply::Failed {
            why: "it ended with no outcome kept".into(),
        },
    }
}

/// Whom `to` names: a teammate by its name (or `<team>/<name>` where two
/// teams' members share one), or a team, each of its members but this
/// agent; each once, with the conversation it lands in there.
fn recipients(teams: &Teams, me: &str, to: &str) -> anyhow::Result<Vec<(String, String, String)>> {
    let names = || {
        let mut names: Vec<String> = teams.teams.keys().cloned().collect();
        for mate in &teams.teammates {
            if !names.contains(&mate.name) {
                names.push(mate.name.clone());
            }
        }
        names.join(", ")
    };
    let mut found: Vec<(String, String, String)> = Vec::new();
    if let Some(team_id) = teams.teams.get(to) {
        for mate in teams.teammates.iter().filter(|m| m.team == to) {
            if !found.iter().any(|(_, agent, _)| *agent == mate.agent) {
                found.push((
                    format!("{}/{}", mate.team, mate.name),
                    mate.agent.clone(),
                    crate::teams_thread(team_id),
                ));
            }
        }
        ensure!(
            !found.is_empty(),
            "Not sent: team {to} has no one else on it."
        );
        return Ok(found);
    }
    let (team, name) = match to.split_once('/') {
        Some((team, name)) => (Some(team), name),
        None => (None, to),
    };
    let named: Vec<&crate::Teammate> = teams
        .teammates
        .iter()
        .filter(|m| m.name == name && team.is_none_or(|t| m.team == t))
        .collect();
    let first = named
        .first()
        .with_context(|| format!("Not sent: no teammate {to}. Yours: {}.", names()))?;
    ensure!(
        named.iter().all(|m| m.agent == first.agent),
        "Not sent: {to} names a teammate on more than one team: say which, as {}.",
        named
            .iter()
            .map(|m| format!("{}/{}", m.team, m.name))
            .collect::<Vec<_>>()
            .join(" or ")
    );
    Ok(vec![(
        to.to_string(),
        first.agent.clone(),
        crate::teammates_thread(me),
    )])
}
