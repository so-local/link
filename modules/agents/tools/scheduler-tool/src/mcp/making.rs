//! The jobs a call makes: a subagent (`task`), a schedule, the tools
//! each gets, and their message.

use link_agent_state_protocol::schedules::{ScheduleId, ScheduledOccurrence};

use super::*;

/// A subagent: a new conversation, now, its answer back here.
pub(super) fn task(
    tool: &Tool,
    made: &Made,
    arguments: &Value,
    id: &str,
    hops: u32,
) -> anyhow::Result<Job> {
    let parent = made
        .thread
        .clone()
        .context("a subagent's answer needs a conversation to come back to")?;
    ensure!(
        tool.store.subagents() < tool.caps.subagents,
        "Not started: {} subagents at work, the cap ([tool.scheduler] subagents). Wait for \
         their answers.",
        tool.caps.subagents
    );
    let text = message(arguments, "prompt")?;
    let description = arguments
        .get("description")
        .map(|given| {
            given
                .as_str()
                .map(str::trim)
                .filter(|d| !d.is_empty() && d.len() <= limits().description_max)
                .map(str::to_string)
                .with_context(|| {
                    format!(
                        "'description' is a few words, at most {} bytes",
                        limits().description_max
                    )
                })
        })
        .transpose()?;
    let tools = tools_of(made, arguments)?;
    let model = match arguments.get("model") {
        None => made.model.clone(),
        Some(model) => Some(
            model
                .as_str()
                .filter(|m| link_connection_contract::is_model_name(m))
                .context("'model' is a model's name, or an alias")?
                .to_string(),
        ),
    };
    Ok(Job {
        number: made.number,
        owners: made.owners(),
        made: made.call(id),
        firing: None,
        occurrence: None,
        portable: None,
        id: id.to_string(),
        kind: Kind::Task,
        thread: format!("task-{id}"),
        text,
        answer: AnswerTo::Thread(parent),
        due: now(),
        cron: None,
        zone: None,
        untimed: false,
        origin: None,
        hops,
        created: now(),
        tries: 0,
        tools,
        standing: made.standing()?,
        model,
        to: None,
        parent: coordinator(&tool.store, made),
        after: after(tool, made, arguments)?,
        description,
        outcome: None,
        failed: None,
        delayed: None,
    })
}

/// The task a call's conversation is, as its coordinator: the ID of
/// `task-<id>`, or the subagent whose schedule is firing there; none for
/// the agent's own conversations. Read from where the call was made,
/// never from what the model says.
pub(super) fn coordinator(store: &Store, made: &Made) -> Option<String> {
    let thread = made.thread.as_deref()?;
    match thread.strip_prefix("task-") {
        Some(id) => Some(id.to_string()).filter(|id| link_machine::machine::check_id(id).is_ok()),
        None => fired(store, made).and_then(|job| job.parent),
    }
}

/// The chat a job made by a call comes from ([`Job::origin`]): its
/// conversation or, a subagent's or a schedule's, the one that came from.
pub(super) fn origin(store: &Store, made: &Made) -> Option<String> {
    let thread = made.thread.as_deref()?;
    let maker = match thread.strip_prefix("task-") {
        Some(id) => store.find(id),
        None => fired(store, made),
    };
    Some(
        maker
            .and_then(|job| job.origin)
            .unwrap_or_else(|| thread.to_string()),
    )
}

/// The schedule whose firing a call's conversation is
/// (`schedule-<id>-<time>`), being fired or cancelled since.
fn fired(store: &Store, made: &Made) -> Option<Job> {
    let (id, _) = made
        .thread
        .as_deref()?
        .strip_prefix("schedule-")?
        .rsplit_once('-')?;
    store
        .firing()
        .into_iter()
        .chain(store.jobs())
        .chain(store.ended_jobs())
        .find(|job| job.id == id && job.kind == Kind::Schedule)
}

/// Whether the work a call's conversation belongs to goes on: false in a
/// subagent's that was cancelled or failed, and in a firing of a schedule
/// cancelled since, so neither starts anything more.
pub(super) fn at_work(store: &Store, made: &Made) -> bool {
    match fired(store, made) {
        Some(job) => job.outcome.is_none(),
        None => coordinator(store, made).is_none_or(|id| store.at_work(&id)),
    }
}

/// The tools a schedule made in a call's conversation is kept to: those of
/// the subagent it's in, or of the schedule firing there. None in the
/// agent's own conversations, which a list would narrow for good. A
/// schedule deleted since says nothing of its own, so what it makes keeps
/// the tools its harness says it has.
fn schedules_tools(store: &Store, made: &Made) -> Option<Vec<String>> {
    let thread = made.thread.as_deref()?;
    if thread.starts_with("task-") {
        return made.tools.clone();
    }
    match fired(store, made) {
        Some(job) => job.tools,
        None => made
            .tools
            .clone()
            .filter(|_| thread.starts_with("schedule-")),
    }
}

/// The jobs a subagent waits on (`after`): each one of this
/// conversation's subagents or messages, still to end or ended, at most
/// [`Limits::after_max`](crate::limits::Limits::after_max) of them.
fn after(tool: &Tool, made: &Made, arguments: &Value) -> anyhow::Result<Vec<String>> {
    let Some(asked) = arguments.get("after") else {
        return Ok(Vec::new());
    };
    let asked: Vec<String> = asked
        .as_array()
        .context("'after' is a list of jobs' IDs")?
        .iter()
        .map(|t| t.as_str().map(str::to_string))
        .collect::<Option<_>>()
        .context("'after' is a list of jobs' IDs")?;
    ensure!(
        asked.len() <= limits().after_max,
        "Not started: it may wait on {} jobs at most.",
        limits().after_max
    );
    let mine = super::mine(&tool.store, made)?;
    let mut after: Vec<String> = Vec::new();
    for id in asked {
        ensure!(
            mine.iter().any(|job| job.id == id && job.keeps_outcome()),
            "Not started: {} isn't a subagent or message of this conversation's: {} lists \
             them.",
            link_format::clean(&id),
            super::LIST_CALL
        );
        if !after.contains(&id) {
            after.push(id);
        }
    }
    Ok(after)
}

/// A subagent's tools: those `tools` names, each one of its parent's, or,
/// left out, all its parent's. None from a harness that doesn't say its
/// conversation's tools: it can't give a subagent fewer, so a list is
/// refused there rather than ignored.
fn tools_of(made: &Made, arguments: &Value) -> anyhow::Result<Option<Vec<String>>> {
    let Some(asked) = arguments.get("tools") else {
        return Ok(made.tools.clone());
    };
    let asked: Vec<String> = asked
        .as_array()
        .context("'tools' is a list of your tools' names")?
        .iter()
        .map(|t| t.as_str().map(str::to_string))
        .collect::<Option<_>>()
        .context("'tools' is a list of your tools' names")?;
    let Some(mine) = &made.tools else {
        bail!(
            "Not started: this harness can't give a subagent fewer tools. Leave out 'tools', and \
             it gets all of yours."
        );
    };
    let not_mine: Vec<&str> = asked
        .iter()
        .filter(|t| !mine.contains(t))
        .map(String::as_str)
        .collect();
    ensure!(
        not_mine.is_empty(),
        "Not started: {} isn't among your tools, which are: {}. A subagent gets yours, or fewer.",
        not_mine.join(", "),
        mine.join(", ")
    );
    let mut tools: Vec<String> = Vec::new();
    for tool in asked {
        if !tools.contains(&tool) {
            tools.push(tool);
        }
    }
    Ok(Some(tools))
}

/// A message to a conversation later, or every so often.
pub(super) fn schedule(
    tool: &Tool,
    made: &Made,
    arguments: &Value,
    id: &str,
    hops: u32,
) -> anyhow::Result<Job> {
    let text = message(arguments, "prompt")?;
    let thread = made
        .thread
        .clone()
        .context("a schedule is made in a conversation, which the call names")?;
    let expression = arguments
        .get("cron")
        .and_then(Value::as_str)
        .context("'cron' is when it fires: a standard 5-field cron expression")?;
    // Recurring unless it says not: fired once, it keeps no cron.
    let recurring = arguments
        .get("recurring")
        .map(|given| given.as_bool().context("'recurring' is true or false"))
        .transpose()?
        .unwrap_or(true);
    let zone = arguments
        .get("zone")
        .map(|given| {
            given
                .as_str()
                .map(str::to_string)
                .context("'zone' is a time zone's name, such as Europe/Lisbon")
        })
        .transpose()?;
    let cron = Cron::parse(expression)?;
    let cron = match &zone {
        Some(zone) if link_agent_spec::is_zone(zone) => {
            Cron::in_zone(expression, zone).map_err(|_| unknown_zone(zone))?
        }
        Some(zone) => return Err(unknown_zone(zone)),
        None => cron,
    };
    if recurring && let Some(interval) = tool.caps.interval {
        let gap = u64::from(cron.shortest_gap()) * 60;
        ensure!(
            gap >= interval.as_secs(),
            "Not scheduled: it would fire {} apart, more often than every {}, the \
                     shortest a schedule may repeat ([tool.scheduler] interval).",
            minutes(gap / 60),
            minutes(interval.as_secs().div_ceil(60))
        );
    }
    let due = cron
        .next_after(now())
        .context("that cron expression never fires")?;
    let answer = match arguments.get("answer") {
        None => here(tool, made, &thread)?,
        Some(given) => {
            let given = given
                .as_str()
                .context("'answer' is where your answer goes, by name")?;
            let answers = tool.answers();
            ensure!(
                answers.iter().any(|a| a == given),
                "Not scheduled: {} isn't where an answer may go, which is one of: {}.",
                link_format::clean(given),
                answers.join(", ")
            );
            match given {
                super::HERE => here(tool, made, &thread)?,
                super::NOWHERE => AnswerTo::Nowhere,
                connection => AnswerTo::Connection(connection.into()),
            }
        }
    };
    Ok(Job {
        number: made.number,
        // Its firings answer no message of the owner's.
        owners: false,
        made: made.call(id),
        firing: None,
        occurrence: Some(ScheduledOccurrence {
            schedule: ScheduleId(format!("tool:{id}")),
            revision: 1,
            scheduled_at: due,
        }),
        portable: None,
        id: id.to_string(),
        kind: Kind::Schedule,
        thread,
        text,
        answer,
        due,
        cron: recurring.then(|| expression.to_string()),
        zone,
        untimed: false,
        origin: None,
        hops,
        created: now(),
        tries: 0,
        // A subagent's conversation's tools, so a schedule it makes fires
        // with no more than it has. Another conversation's aren't kept: a
        // list narrows the conversation it fires in for good.
        tools: schedules_tools(&tool.store, made),
        standing: made.standing()?,
        model: None,
        to: None,
        // A subagent's schedule goes with it: cancelling the subagent
        // cancels it.
        parent: coordinator(&tool.store, made),
        after: Vec::new(),
        description: None,
        outcome: None,
        failed: None,
        delayed: None,
    })
}

/// What a zone's refusal says: the name, cleaned, and what a zone is.
fn unknown_zone(zone: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "Not scheduled: {:?} isn't a time zone this machine knows. 'zone' is an IANA name such \
         as Europe/Lisbon or America/New_York.",
        link_format::clean(zone)
    )
}

/// `n` minutes, as a person writes them.
fn minutes(n: u64) -> String {
    match n {
        1 => "1 minute".into(),
        n => format!("{n} minutes"),
    }
}

/// Where `here` is for a schedule made in `thread`: its chat, for a
/// conversation with one (`telegram:42`, `chat:k7m2p9q4r8s3`); for a subagent's,
/// the conversation that started it, its answer coming back there as
/// the subagent's does. Refused for one with neither (a teammate's, a
/// schedule's own), whose answer couldn't be delivered when it fires.
fn here(tool: &Tool, made: &Made, thread: &str) -> anyhow::Result<AnswerTo> {
    if thread.contains(':') {
        return Ok(AnswerTo::Chat);
    }
    if let Some(id) = coordinator(&tool.store, made) {
        let started = tool
            .store
            .jobs()
            .into_iter()
            .chain(tool.store.firing())
            .chain(tool.store.ended_jobs())
            .find(|job| job.id == id && job.kind == Kind::Task);
        if let Some(Job {
            answer: AnswerTo::Thread(parent),
            ..
        }) = started
        {
            return Ok(AnswerTo::Thread(parent));
        }
    }
    bail!(
        "Not scheduled: this conversation has no chat for 'here' to answer in. Give 'answer': \
         nowhere, cli, or a connection."
    )
}

/// The message of `key`: some text, at most
/// [`Limits::text_max`](crate::limits::Limits::text_max) bytes.
pub(super) fn message(arguments: &Value, key: &str) -> anyhow::Result<String> {
    let text = arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .with_context(|| format!("'{key}' is the message"))?;
    let most = limits().text_max;
    ensure!(text.len() <= most, "'{key}' is over {most} bytes");
    Ok(text.to_string())
}

impl super::Made {
    /// The standing a job made from the call keeps: the conversation's,
    /// never above the agent's floor. A claim that isn't a standing is
    /// refused.
    pub(super) fn standing(&self) -> anyhow::Result<link_connection_contract::access::Standing> {
        self.standing.context(
            "this call's standing (link.local/standing) is owner, member or stranger, or left out",
        )
    }

    /// Whether the call answers a message of the owner's own: no sender
    /// named, and the owner's standing.
    pub(super) fn owners(&self) -> bool {
        self.from_owner && self.standing == Some(Standing::Owner)
    }

    /// The call, as job `id` names what made it: none from a harness that
    /// doesn't say its conversation and its own name.
    pub(super) fn call(&self, id: &str) -> Option<link_connection_contract::acp::Made> {
        Some(link_connection_contract::acp::Made {
            thread: self.thread.clone()?,
            call: self.call.clone()?,
            job: id.into(),
        })
    }
}
