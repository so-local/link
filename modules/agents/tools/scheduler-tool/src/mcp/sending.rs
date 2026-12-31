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
    // A turn answering a teammate's message answers it by its reply, which
    // goes back to them by itself: a send to them as well would land in
    // another conversation of theirs than the one waiting on the answer,
    // and their answer to it would start the two talking back and forth.
    if made.hops > 0
        && let Some((name, ..)) = targets
            .iter()
            .find(|(_, agent, _)| back == crate::teammates_thread(agent))
    {
        bail!(
            "Not sent: you're answering {name}'s message, and your reply in this turn goes \
             back to {name} by itself. Put your answer in your reply."
        );
    }
    ensure!(
        tool.store.waiting() + targets.len() <= limits().jobs_max,
        "Not sent: {} jobs waiting.",
        limits().jobs_max
    );
    // Each member of a team is sent a message of its own, and counts.
    let today = tool.store.sent_on(now());
    ensure!(
        today as usize + targets.len() <= tool.caps.per_day as usize,
        "Not sent: {today} messages today and {} to send, past the cap of {} ([tool.scheduler] \
         per_day). Send to one teammate by name, or tomorrow.",
        targets.len(),
        tool.caps.per_day
    );
    let mut sent = Vec::new();
    // Held until each is answered, or this process ends.
    let mut marks = Vec::new();
    for (name, agent, thread) in targets {
        let id = link_id::candidate()?;
        let job = Job {
            number: made.number,
            owners: made.owners(),
            made: made.call(&id),
            firing: None,
            occurrence: None,
            portable: None,
            id,
            kind: Kind::Send,
            thread,
            text: text.clone(),
            answer: AnswerTo::Thread(back.clone()),
            due: now(),
            cron: None,
            zone: None,
            untimed: false,
            origin: super::making::origin(&tool.store, made),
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
            parent: super::making::coordinator(&tool.store, made),
            after: Vec::new(),
            description: None,
            outcome: None,
            failed: None,
            delayed: None,
        };
        crate::holding::ensure_not_over(&tool.store, &job)?;
        // Marked before it's kept, so no runner fires it unawaited.
        if !tool.wait.is_zero() {
            marks.push(tool.store.await_answer(&job.id)?);
        }
        tool.store.put(&job)?;
        sent.push(link_agent_contract::namespace::Recipient {
            to: name,
            id: job.id,
            held: false,
            reply: None,
        });
    }
    if !tool.wait.is_zero() {
        // On the address driver the machine runs the runner only when
        // told a job is due: told now, before the wait, or nothing fires
        // the message while its call waits for its answer.
        if let Some(address) = &tool.address
            && let Err(err) = address.post(&tool.store)
        {
            crate::warn_why(
                link_format::sentence!("The machine wasn't told a message to a teammate is due."),
                &err,
            );
        }
        awaited(&tool.store, &mut sent, tool.wait);
        drop(marks);
    }
    Ok(serde_json::to_value(
        link_agent_contract::namespace::Sent { sent },
    )?)
}

/// Sends back each answer that `reply`, a `send`'s, carried to a harness
/// that's gone: it comes as a message from the teammate instead.
pub(super) fn unheard(tool: &Tool, reply: &Value) {
    let sent = &reply["result"]["structuredContent"]["sent"];
    for each in sent.as_array().into_iter().flatten() {
        let given = matches!(each["reply"]["kind"].as_str(), Some("answered" | "failed"));
        if let (true, Some(id)) = (given, each["id"].as_str()) {
            crate::firing::unheard_by_call(&tool.store, id, tool.caps.hops);
        }
    }
    if let Some(address) = &tool.address
        && let Err(err) = address.post(&tool.store)
    {
        crate::warn_why(
            link_format::sentence!("The machine wasn't told a teammate's answer is due."),
            &err,
        );
    }
}

/// Waits `wait` at most for each of `sent` to end, or to be put off
/// ([`Job::delayed`]), and says what came of each. One that hasn't ended by then is given up here, its mark taken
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
            } else if let Some(delayed) = store.get(&each.id).and_then(|job| job.delayed)
                && store.take_awaited(&each.id)
            {
                // Not answered at its first try, and it may be long until it
                // is: the asker is told why now, never left in silence.
                each.reply = Some(Reply::Later {
                    why: format!("{} {delayed}", each.to),
                    put_off: true,
                });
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
                put_off: false,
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
                    put_off: false,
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
            put_off: false,
        },
        Some(How::Failed { why } | How::Cancelled { why } | How::Stopped { why }) => {
            Reply::Failed { why: why.clone() }
        }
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
