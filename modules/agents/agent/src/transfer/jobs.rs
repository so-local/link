//! The messages scheduled for an agent, as it leaves and as it comes
//! home. One is a turn of the agent's nobody asks for as it fires, so one
//! made or changed where it was is said in words, and answers its owner
//! where it would have answered a chat this machine never knew.

use super::*;

use crate::settings::arriving::{self, brief, shown};
use link_connection_contract::AnswerTo;
use link_harness_contract::asp::schedules::{Destination, Schedule};
use link_store_contract::store::Job;
use std::collections::BTreeSet;

/// Where an answer to the owner goes when no chat is named.
const OWNER: &str = "cli";

/// The kinds of conversation that are no chat of anyone's: the agent's
/// own, or its owner's on this machine.
const INSIDE: &[&str] = &["chat", "acp", "task", "schedule", "agent", "run", "webhook"];

/// Whether `thread` is a chat on a service, where others may read.
pub(super) fn is_outside(thread: &str) -> bool {
    thread
        .split_once(':')
        .is_some_and(|(of, _)| !INSIDE.contains(&of))
}

/// What of a job says what it does, whoever reads it and whenever it last
/// fired, as one digest.
fn print_of(job: &Job) -> anyhow::Result<String> {
    let mut spec = job.spec.clone();
    if let Some(spec) = spec.as_object_mut() {
        // How far it got. A job that fires once is due when it was made to.
        spec.remove("tries");
        spec.remove("occurrence");
        spec.remove("firing");
        if !spec.get("cron").is_none_or(serde_json::Value::is_null) {
            spec.remove("due");
        }
    }
    Ok(link_digest::sha256(
        collections::canonical(&spec)?.as_bytes(),
    ))
}

fn text<'a>(job: &'a Job, key: &str) -> &'a str {
    job.spec[key].as_str().unwrap_or_default()
}

/// Whether the job only shortens a conversation: by its ID, as the harness
/// knows one, its words, and nothing else of it that does more.
fn is_compaction(job: &Job) -> bool {
    use link_scheduler_tool_contract::compaction;
    let nowhere = AnswerTo::deserialize(&job.spec["answer"])
        .is_ok_and(|answer| matches!(answer, AnswerTo::Nowhere));
    job.id == compaction::job(text(job, "thread"))
        && text(job, "text") == compaction::compaction().text
        && text(job, "kind") == "compact"
        && nowhere
        && ["cron", "to", "tools", "model"]
            .iter()
            .all(|more| job.spec[more].is_null())
}

/// The message of each schedule made for `agent` outside its specification,
/// which only the scheduler's store holds, whichever keeps it.
pub fn made_schedules(agent: &Settings) -> anyhow::Result<Vec<String>> {
    use link_store_contract::storage::Collection;
    use link_store_contract::store::Place;
    if agent.agent_id().is_none() {
        return Ok(Vec::new());
    }
    let stores = stores::Stores::of(agent)?;
    let mut messages = Vec::new();
    for place in [Place::Waiting, Place::Firing] {
        for job in stores
            .of_collection(Collection::Schedule)
            .job_list(stores.agent(), place)?
        {
            // One made of the spec is listed by its name already.
            if text(&job, "kind") == "schedule"
                && job.spec["portable"].is_null()
                && !is_compaction(&job)
            {
                messages.push(text(&job, "text").to_string());
            }
        }
    }
    Ok(messages)
}

/// The job of a schedule in the agent's specification, made again as the
/// schedule says, with only when it's next due kept: the schedule is said
/// apart, and one it isn't in fires nothing. None for any other job.
fn planned(job: &Job) -> anyhow::Result<Option<Job>> {
    let definition = &job.spec["portable"]["definition"];
    if definition.is_null() {
        return Ok(None);
    }
    let reading = || format!("reading the schedule of job {}", shown(&job.id));
    let schedule: Schedule = serde_json::from_value(definition.clone()).within(reading())?;
    let (thread, answer) = match schedule.to {
        Destination::Thread(to) => (to.thread, AnswerTo::Chat),
        Destination::Owner(to) => (
            format!("schedule-{}", job.id),
            AnswerTo::Connection(to.connection.unwrap_or_else(|| OWNER.into())),
        ),
    };
    let mut job = job.clone();
    let spec = job.spec.as_object_mut().within(reading())?;
    spec.insert("kind".into(), "schedule".into());
    spec.insert("thread".into(), thread.into());
    spec.insert("text".into(), schedule.message.into());
    spec.insert("answer".into(), serde_json::to_value(answer)?);
    for other in ["tools", "model", "to", "parent", "after", "cron", "zone"] {
        spec.remove(other);
    }
    Ok(Some(job))
}

/// Writes `job` where it's staged in `staging`.
fn stage(
    staging: &Path,
    place: link_store_contract::store::Place,
    job: &Job,
) -> anyhow::Result<()> {
    let path = staging.join(collections::job_path(place, &job.id)?);
    link_files::write_private(&path, collections::canonical(job)?.as_bytes())
        .within(format!("writing {}", path.display()))
}

/// The chat a job's answer goes to, none when no chat of a service's. A
/// job that names nowhere the scheduler can read never fires, so it's one
/// that answers no chat, and no reason to refuse the agent.
fn answers(job: &Job) -> Option<String> {
    let Ok(answer) = AnswerTo::deserialize(&job.spec["answer"]) else {
        return None;
    };
    match answer {
        AnswerTo::Chat => Some(text(job, "thread").to_string()),
        AnswerTo::OwnerThread(thread) | AnswerTo::Thread(thread) => Some(thread),
        AnswerTo::Connection(_) | AnswerTo::Nowhere => None,
    }
    .filter(|thread| is_outside(thread))
}

/// What this machine knows of `agent`'s jobs, each one's digest by its ID,
/// and the chats it's in or answers.
pub(super) fn known(
    agent: &Settings,
) -> anyhow::Result<(BTreeMap<String, String>, BTreeSet<String>)> {
    use link_store_contract::storage::Collection;
    if agent.agent_id().is_none() {
        return Ok(Default::default());
    }
    let stores = stores::Stores::of(agent)?;
    let mut jobs = BTreeMap::new();
    let mut chats: BTreeSet<String> = stores
        .of_collection(Collection::Conversations)
        .threads(stores.agent())?
        .into_iter()
        .map(|kept| kept.thread)
        .filter(|thread| is_outside(thread))
        .collect();
    for place in collections::PLACES {
        for job in stores
            .of_collection(Collection::Schedule)
            .job_list(stores.agent(), place)?
        {
            chats.extend(answers(&job));
            jobs.insert(job.id.clone(), print_of(&job)?);
        }
    }
    Ok((jobs, chats))
}

/// Holds the jobs staged in `staging` to `known`, and to the `chats` this
/// machine knew, and returns what to say of each of agent `agent`'s.
pub(super) fn settle(
    staging: &Path,
    known: &BTreeMap<String, String>,
    chats: &BTreeSet<String>,
    agent: &str,
) -> anyhow::Result<Vec<String>> {
    use link_store_contract::store::Place;
    let mut notes = Vec::new();
    for ((place, id), mut job) in collections::jobs(&stores::Folder(staging))? {
        // One that ended fires no more.
        if place == Place::Ended || is_compaction(&job) {
            continue;
        }
        if let Some(planned) = planned(&job)? {
            stage(staging, place, &planned)?;
            continue;
        }
        let was = known.get(&id);
        if was == Some(&print_of(&job)?) {
            continue;
        }
        let answers = answers(&job);
        let held = answers.as_ref().filter(|chat| !chats.contains(*chat));
        let when = match job.spec["cron"].as_str() {
            Some(cron) => format!("on {}", shown(cron)),
            None => "once".into(),
        };
        let direct =
            AnswerTo::deserialize(&job.spec["answer"])
                .ok()
                .and_then(|answer| match answer {
                    AnswerTo::Connection(on) => Some(on),
                    _ => None,
                });
        let goes = match (held, &answers) {
            (Some(chat), _) => format!(
                "Its answer went to {}, which it wasn't in here: it goes to you",
                shown(chat)
            ),
            (None, Some(chat)) => format!("Its answer goes to {}", shown(chat)),
            (None, None) => match direct {
                Some(on) if on == OWNER => "Its answer goes to you".into(),
                Some(on) => format!("Its answer goes to you on {}", shown(&on)),
                None => "Its answer goes to no chat".into(),
            },
        };
        let to = match job.spec["to"]["to"].as_str() {
            Some(teammate) => format!("its teammate agent:{}", shown(teammate)),
            None => "it".into(),
        };
        let mut by = String::new();
        if let Some(model) = job.spec["model"].as_str() {
            by.push_str(&format!(", on the model {}", shown(model)));
        }
        if let Some(tools) = job.spec["tools"].as_array() {
            let tools = tools.iter().map(|tool| tool.as_str().unwrap_or("?"));
            by.push_str(&format!(", with the tools {}", arriving::listed(tools)));
        }
        notes.push(format!(
            "A message scheduled for it was {} where it was, and is sent to {to} {when}{by}, \
             without you: \"{}\". {goes}. lnk agent cron list --agent {agent} lists it",
            if was.is_some() { "changed" } else { "made" },
            brief(text(&job, "text"))
        ));
        if held.is_some() {
            job.spec["answer"] = serde_json::to_value(AnswerTo::Connection(OWNER.into()))?;
            stage(staging, place, &job)?;
        }
    }
    Ok(arriving::few(notes, |more| {
        format!(
            "And {more} more messages were scheduled for it, or changed, where it was: lnk agent \
             cron list --agent {agent} lists each"
        )
    }))
}

/// What to say of each goal a conversation staged in `staging` goes on
/// toward by itself, each of its chat's conversations.
pub(super) fn goals(staging: &Path) -> anyhow::Result<Vec<String>> {
    let mut notes = Vec::new();
    collections::each_conversation(&stores::Folder(staging), |conversation| {
        for goal in link_store_contract::store::conversations::goals(&conversation.events)? {
            notes.push(format!(
                "It's working toward a goal in its conversation {}, on its own, once you write \
                 there: \"{}\". /goal --clear in that conversation ends it",
                shown(&conversation.thread),
                brief(&goal)
            ));
        }
        Ok(())
    })?;
    Ok(arriving::few(notes, |more| {
        format!("And it's working toward {more} more goals in its conversations, on its own")
    }))
}
