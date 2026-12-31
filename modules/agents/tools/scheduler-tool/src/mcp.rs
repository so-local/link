//! The scheduler as a tool: an MCP server over stdio offering `task`,
//! `schedule`, `message` (to a subagent), `list`, `read`,
//! `cancel`, `schedules` and `unschedule`, and `send` for an agent on a
//! team, each as its declarations say (`actions.toml`). Each call writes the store; the runner fires
//! what falls due. On a
//! machine that runs the agent only while it answers, each call that
//! changes the jobs tells the machine when they're next due
//! ([`crate::Address`]).
//!
//! A call says which conversation it's made in, and how many messages led
//! to it, in its `_meta` (`link.local/thread`, `link.local/hops`), as
//! Link Harness sends them: never in its arguments, which the model
//! writes. A job made from it is one hop further, refused past the cap.
//! A harness that keeps a conversation's tools says them too
//! (`link.local/tools`): a subagent gets those, or fewer, never more.
//! The owner's command line alone says `link.local/all` on a `list`, for
//! every conversation's jobs (`lnk agent task list --all`).
//! It says the standing of the message the conversation is answering
//! (`link.local/standing`), which every job keeps, so a schedule or a
//! subagent never fires as more than the conversation that made it.
//! It says the number of the turn it's made in and its own name
//! (`link.local/number`, `link.local/call`), which every job keeps, so
//! what the owner stopped never starts one ([`crate::holding`]).
//! A schedule call that names no conversation is refused, as every call
//! that needs one is: an agent has no chat of its own to fall back on.

use std::io::{BufRead, Write};

use anyhow::{Context, bail, ensure};
use link_connection_contract::{
    AnswerTo,
    access::{CALL_META, OWNER_CALL, Standing},
};
use link_interactions::stops::Number;
use serde_json::{Value, json};

use crate::constants::{
    CALL_MAX, COMMAND_LINE, ELSEWHERE_CHATS_MAX, HERE, LIST_CALL, NOWHERE, SCHEDULES_CALL,
};
use crate::limits::limits;
use crate::{
    Address, Caps, Job, Kind, Peers, Store, Teams, cron::Cron, local_offset, now, offset_text,
    zone_name,
};

mod children;
mod compacting;
mod making;
mod offered;
mod sending;
mod timing;
use making::{message, schedule, task};
use sending::send;
use timing::{link_time, link_time_in};

/// The protocol versions it speaks, newest first.
const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// The tool: the store it writes, the caps it keeps to, the agent's
/// teams, and on the address driver, where it tells the machine when the
/// jobs are next due.
#[derive(Clone)]
pub struct Tool {
    pub store: Store,
    pub caps: Caps,
    pub teams: Teams,
    pub address: Option<Address>,
    /// The agent's floor (`--floor`): the least standing anyone reaches it
    /// with, which a call that says none keeps, and above which a call's
    /// own never goes.
    pub floor: link_connection_contract::access::Standing,
    /// The connections the agent is connected to (`--connection`): where
    /// a schedule's answer may go, besides here, nowhere and the command
    /// line.
    pub connections: Vec<String>,
    /// How long a message to a teammate waits for its answer, which the
    /// call then gives back (`--wait`): zero waits for none, and the
    /// answer comes back as a message from the teammate.
    pub wait: std::time::Duration,
}

impl Tool {
    /// Where a schedule's answer may go, by the names `answer` takes:
    /// here, nowhere, the command line, then each connection.
    pub(crate) fn answers(&self) -> Vec<String> {
        let mut answers: Vec<String> = [HERE, NOWHERE, COMMAND_LINE].map(str::to_string).into();
        for connection in &self.connections {
            if !answers.contains(connection) {
                answers.push(connection.clone());
            }
        }
        answers
    }
}

/// Answers the messages on `input` on `output`, until `input` ends and
/// every call is answered. A `send` waits for its teammates' answers, so
/// it's answered beside the rest: another call, another conversation's
/// among them, never waits behind it.
pub fn serve(tool: &Tool, input: impl BufRead, output: impl Write + Send) -> anyhow::Result<()> {
    let output = std::sync::Mutex::new(output);
    let say = |reply: &Value| -> anyhow::Result<()> {
        let mut output = output
            .lock()
            .map_err(|_| anyhow::anyhow!("another call's answer failed as it was written"))?;
        writeln!(output, "{reply}")?;
        output.flush()?;
        Ok(())
    };
    std::thread::scope(|beside| {
        for line in input.lines() {
            let line = line.context("reading a message")?;
            if line.trim().is_empty() {
                continue;
            }
            if waits(&line) {
                let say = &say;
                beside.spawn(move || {
                    if let Some(reply) = answer(tool, &line)
                        && let Err(err) = say(&reply)
                    {
                        crate::warn_why(
                            link_format::sentence!("The harness that sent a message is gone."),
                            &err,
                        );
                        sending::unheard(tool, &reply);
                    }
                });
            } else if let Some(reply) = answer(tool, &line) {
                say(&reply)?;
            }
        }
        Ok(())
    })
}

/// Whether message `line` is a call that waits: a `send`.
fn waits(line: &str) -> bool {
    serde_json::from_str::<Value>(line).is_ok_and(|message| {
        message["method"] == "tools/call" && message["params"]["name"] == "send"
    })
}

/// The reply to message `line`: none for a notification.
pub fn answer(tool: &Tool, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "not JSON".into()));
    };
    let method = message.get("method").and_then(Value::as_str)?;
    let id = message.get("id")?.clone();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS
                .iter()
                .find(|v| Some(**v) == asked)
                .unwrap_or(&VERSIONS[0]);
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "link-scheduler", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => match offered::offered(tool) {
            Ok(tools) => result(id, json!({"tools": tools})),
            Err(why) => error(id, -32603, format!("{why:#}")),
        },
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let meta = params.get("_meta").cloned().unwrap_or(Value::Null);
            let declared = link_scheduler_tool_contract::calls()
                .is_ok_and(|calls| calls.iter().any(|call| call == name));
            if !declared || (name == "send" && tool.teams.teammates.is_empty()) {
                return Some(error(id, -32602, format!("no tool {name:?}")));
            }
            // Its arguments, refused by their declaration before its handler.
            if let Err(refused) = crate::cli::check_call(name, &arguments) {
                return Some(result(
                    id,
                    json!({"content": [{"type": "text", "text": refused.to_string()}], "isError": true}),
                ));
            }
            let mut called = call(tool, name, &arguments, &meta);
            // Kept, but the machine not told: a success that says so,
            // never an error, which would invite making it again.
            let reads = link_scheduler_tool_contract::reads()
                .is_ok_and(|reads| reads.iter().any(|read| read == name));
            if let Some(address) = &tool.address
                && !reads
                && let Ok(value) = &mut called
                && let Err(err) = address.post(&tool.store)
            {
                let warning = format!(
                    "Done, but the machine wasn't told when the jobs are next due, so \
                             it may not wake for them: {err:#}. Don't make it again."
                );
                match value.as_object_mut() {
                    Some(said) => {
                        said.insert("warning".into(), json!(warning));
                    }
                    None => crate::warn_why(
                        link_format::sentence!("The machine wasn't told when the jobs are due."),
                        &err,
                    ),
                }
            }
            match called {
                Ok(value) => result(
                    id,
                    json!({"content": [{"type": "text", "text": value.to_string()}],
                        "structuredContent": value}),
                ),
                Err(err) => result(
                    id,
                    json!({"content": [{"type": "text", "text": format!("{err:#}")}],
                        "isError": true}),
                ),
            }
        }
        other => error(id, -32601, format!("no method {other:?}")),
    })
}

/// Where a call was made: its conversation, and how many messages led
/// to it.
struct Made {
    /// The number of the turn it was made in: none said, the lowest.
    number: Number,
    /// The call's own name, from a harness that logs its calls.
    call: Option<String>,
    /// Whether that turn names no sender, as the owner's own doesn't.
    from_owner: bool,
    thread: Option<String>,
    hops: u32,
    /// The conversation's tools, from a harness that keeps them: none
    /// from one that doesn't.
    tools: Option<Vec<String>>,
    /// The model the conversation runs on, from a harness that says.
    model: Option<String>,
    /// The standing a job made from it keeps: its harness's claim
    /// (`link.local/standing`), at most the agent's floor, or the floor
    /// when it says none. None: a claim that isn't a standing.
    standing: Option<link_connection_contract::access::Standing>,
}

fn made(meta: &Value, floor: Standing) -> anyhow::Result<Made> {
    Ok(Made {
        number: link_connection_contract::number_of(meta)?,
        // The owner's own command is in no log a harness could look in.
        call: meta[CALL_META]
            .as_str()
            .filter(|call| !call.starts_with(OWNER_CALL))
            .filter(|call| (1..=CALL_MAX).contains(&call.len()))
            .map(str::to_string),
        from_owner: meta["link.local/from"].is_null(),
        standing: match meta.get("link.local/standing") {
            None | Some(Value::Null) => Some(floor),
            Some(claim) => {
                serde_json::from_value::<link_connection_contract::access::Standing>(claim.clone())
                    .ok()
                    .map(|claim| claim.at_most(floor))
            }
        },
        thread: meta["link.local/thread"]
            .as_str()
            .filter(|t| plain_thread(t))
            .map(str::to_string),
        hops: meta["link.local/hops"]
            .as_u64()
            .map_or(0, |h| h.min(u32::MAX as u64) as u32),
        // Said, but not as a list of tools' names: none of them, never
        // all.
        tools: meta.get("link.local/tools").map(|tools| {
            tools
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|t| link_connection_contract::is_tool_name(t))
                .take(link_connection_contract::TOOLS_MAX)
                .map(str::to_string)
                .collect()
        }),
        model: meta["link.local/model"]
            .as_str()
            .filter(|m| link_connection_contract::is_model_name(m))
            .map(str::to_string),
    })
}

/// A conversation's name as Link Harness takes one: letters, digits,
/// `-`, `_`, `.`, one `:`, at most 128.
fn plain_thread(thread: &str) -> bool {
    (1..=128).contains(&thread.len())
        && thread.starts_with(|c: char| c.is_ascii_alphanumeric())
        && thread.matches(':').count() <= 1
        && thread
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

fn call(tool: &Tool, name: &str, arguments: &Value, meta: &Value) -> anyhow::Result<Value> {
    let made = made(meta, tool.floor)?;
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);
    if name == link_scheduler_tool_contract::compaction::compaction().call {
        return compacting::keep(tool, &made, arguments, now());
    }
    match name {
        "read" => {
            let id = text("id").context("read needs a job ID")?;
            let job = mine(&tool.store, &made)?
                .into_iter()
                .find(|job| job.id == id)
                .context("no job of this conversation has that ID")?;
            Ok(serde_json::to_value(job)?)
        }
        "list" | "schedules" => {
            // The owner's view from their command line (`lnk agent task
            // list --all`): every conversation's, which no model's call says.
            let mut mine = match meta["link.local/all"] == true {
                true => every(&tool.store),
                false => mine(&tool.store, &made)?,
            };
            // `schedules` is the `cron` namespace's view: schedules alone.
            let schedules = name == "schedules";
            mine.retain(|job| !schedules || job.kind == Kind::Schedule);
            mine.sort_by_key(|job| job.due);
            let jobs: Vec<Value> = mine
                .iter()
                .take(limits().list_max)
                .map(|job| {
                    let (cron, zone) = match job.kind {
                        Kind::Schedule => {
                            let (cron, zone) = job.fires();
                            (Some(cron), zone)
                        }
                        _ => (job.cron.clone(), job.zone.as_deref()),
                    };
                    let mut listed = json!({"id": job.id, "kind": job.kind,
                        "thread": job.thread,
                        "text": listed_text(&job.text),
                        "next": link_time_in(job.due, zone), "cron": cron});
                    if job.untimed {
                        listed["next"] = json!("unknown: this machine doesn't have its time zone");
                    }
                    if let Some(zone) = zone {
                        listed["zone"] = json!(zone);
                    } else if job.kind == Kind::Schedule {
                        listed["zone"] = json!(zone_name());
                    }
                    if !job.after.is_empty() {
                        listed["after"] = json!(job.after);
                    }
                    if let Some(description) = &job.description {
                        listed["description"] = json!(description);
                    }
                    // How it ended; its answer is 'read''s.
                    if let Some(outcome) = &job.outcome {
                        listed["ended"] = match &outcome.how {
                            crate::How::Done { .. } => json!("done"),
                            crate::How::Failed { why } => json!({"failed": why}),
                            crate::How::Cancelled { why } => json!({"cancelled": why}),
                            crate::How::Stopped { why } => json!({"stopped": why}),
                        };
                    }
                    listed
                })
                .collect();
            let mut listed = json!({"jobs": jobs});
            if meta["link.local/all"] != true
                && let Some(said) = elsewhere(&tool.store, &made)
            {
                listed["elsewhere"] = json!(said);
            }
            if mine.len() > limits().list_max {
                // How many more there are, not shown.
                listed["cut"] = json!(mine.len() - limits().list_max);
            }
            Ok(listed)
        }
        "cancel" | "unschedule" => {
            // `unschedule` is the `cron` namespace's: schedules alone.
            let (list, only) = match name {
                "unschedule" => (SCHEDULES_CALL, Some(Kind::Schedule)),
                _ => (LIST_CALL, None),
            };
            let id = text("id")
                .with_context(|| format!("cancelling needs the job's 'id', as {list} gives it"))?;
            let no_job = || format!("no job {id} of this conversation's: {list} lists them");
            ensure!(
                mine(&tool.store, &made)?
                    .iter()
                    .any(|job| job.id == id && only.is_none_or(|kind| job.kind == kind)),
                no_job()
            );
            // `unschedule` is a delete: the schedule is gone from every
            // list; `cancel` keeps a job ended, as `list` shows what ended.
            match only {
                Some(_) => match tool.store.delete(id)? {
                    true => Ok(json!({"deleted": id})),
                    false => bail!(no_job()),
                },
                None => match tool.store.cancel(id)? {
                    true => Ok(json!({"cancelled": id})),
                    false => bail!(no_job()),
                },
            }
        }
        "task" | "schedule" | "send" | "message" => {
            ensure!(
                made.hops != link_connection_contract::access::NO_TURN_HOPS,
                "Not sent: this call is from no conversation you're answering, so nothing says \
                 who asked for it. Call again while you answer a message: {}.",
                link_connection_contract::access::NO_TURN_NEXT
            );
            let hops = made.hops.saturating_add(1);
            ensure!(
                hops <= tool.caps.hops,
                "Not sent: {hops} agents' messages in a chain since a person last spoke, past \
                 the cap of {} ([tool.scheduler] hops). Your owner's next message starts a new \
                 chain, and a higher [tool.scheduler] hops in your specification lets a longer \
                 one through.",
                tool.caps.hops
            );
            // A subagent's work is outside the day's budget ([`Kind::counts`]).
            ensure!(
                !matches!(name, "schedule" | "send")
                    || tool.store.sent_on(now()) < tool.caps.per_day,
                "Not sent: {} messages today, the cap ([tool.scheduler] per_day).",
                tool.caps.per_day
            );
            ensure!(
                tool.store.waiting() < limits().jobs_max,
                "Not sent: {} jobs waiting.",
                limits().jobs_max
            );
            // A subagent cancelled, or failed, starts nothing more.
            ensure!(
                making::at_work(&tool.store, &made),
                "Not sent: this subagent or schedule was cancelled or ended. Answer from what \
                 you have."
            );
            if name == "send" {
                return send(tool, &made, arguments, hops);
            }
            let id = link_id::candidate()?;
            let mut job = match name {
                "task" => task(tool, &made, arguments, &id, hops)?,
                "message" => children::message(tool, &made, arguments, &id, hops)?,
                _ => schedule(tool, &made, arguments, &id, hops)?,
            };
            job.origin = making::origin(&tool.store, &made);
            crate::holding::ensure_not_over(&tool.store, &job)?;
            tool.store.put(&job)?;
            let mut made = json!({"id": job.id, "kind": job.kind, "thread": job.thread,
                "next": link_time_in(job.due, job.zone.as_deref()), "cron": job.cron});
            if let Some(zone) = &job.zone {
                made["zone"] = json!(zone);
            }
            Ok(made)
        }
        _ => bail!("no tool {name:?}"),
    }
}

/// Every job of the model's, of every conversation: waiting, being fired
/// or ended and kept.
fn every(store: &Store) -> Vec<Job> {
    store
        .jobs()
        .into_iter()
        .chain(store.firing())
        .chain(store.ended_jobs())
        .filter(|job| job.kind.is_models())
        .collect()
}

/// What a chat's own list didn't look in, and the command that does: for
/// the owner, the other chats that have schedules it doesn't list; for anyone
/// else, the same words whether or not there are any.
fn elsewhere(store: &Store, made: &Made) -> Option<String> {
    const COMMAND: &str = "lnk agent cron list shows every chat's schedules";
    if made.standing != Some(Standing::Owner) {
        return Some(format!(
            "Only this chat's are listed. Other chats weren't looked in: on your owner's \
             computer, {COMMAND}."
        ));
    }
    let chats: std::collections::BTreeSet<String> = store
        .jobs()
        .into_iter()
        .chain(store.firing())
        .filter(|job| job.kind == Kind::Schedule && !owners_schedule(job))
        .filter(|job| Some(&job.thread) != made.thread.as_ref())
        .map(|job| job.thread)
        .collect();
    (!chats.is_empty()).then(|| {
        let named: Vec<&str> = chats
            .iter()
            .take(ELSEWHERE_CHATS_MAX)
            .map(String::as_str)
            .collect();
        let mut named = named.join(", ");
        if chats.len() > ELSEWHERE_CHATS_MAX {
            named = format!("{named} and {} more", chats.len() - ELSEWHERE_CHATS_MAX);
        }
        format!("Schedules in other chats ({named}) aren't listed here: {COMMAND}.")
    })
}

/// A job's message as `list` shows it: the whole of it, or its first
/// `listed_text_max` characters and an ellipsis, so a cut message says so.
fn listed_text(text: &str) -> String {
    let most = limits().listed_text_max;
    match text.chars().nth(most) {
        None => text.to_string(),
        Some(_) => text
            .chars()
            .take(most)
            .chain(std::iter::once('…'))
            .collect(),
    }
}

/// The jobs of the conversation a call was made in: those sent to it,
/// the subagents it started, and theirs, waiting, being fired or ended
/// and kept. A conversation never sees, nor cancels, another's, but for
/// the owner's schedules: a reminder the owner set in one chat is theirs
/// in every chat they speak in, though never in a member's or a
/// stranger's.
fn mine(store: &Store, made: &Made) -> anyhow::Result<Vec<Job>> {
    let thread = made
        .thread
        .clone()
        .context("this needs the conversation it's called in")?;
    let all: Vec<Job> = store
        .jobs()
        .into_iter()
        .chain(store.firing())
        .chain(store.ended_jobs())
        .collect();
    let mut threads = vec![thread];
    loop {
        let started: Vec<String> = all
            .iter()
            .filter(|job| {
                job.kind == Kind::Task
                    && matches!(&job.answer, AnswerTo::Thread(parent) if threads.contains(parent))
                    && !threads.contains(&job.thread)
            })
            .map(|job| job.thread.clone())
            .collect();
        if started.is_empty() {
            break;
        }
        threads.extend(started);
    }
    let owner = made.standing == Some(Standing::Owner);
    // A message to a teammate is this conversation's when its answer
    // comes back here.
    Ok(all
        .into_iter()
        .filter(|job| job.kind.is_models())
        .filter(|job| match (job.kind, &job.answer) {
            (Kind::Send, AnswerTo::Thread(back)) => threads.contains(back),
            _ => threads.contains(&job.thread) || (owner && owners_schedule(job)),
        })
        .collect())
}

/// Whether `job` is a schedule of the owner's, made in a conversation of
/// theirs or planned by the agent's specification, which every chat of
/// the owner's lists, reads and deletes.
fn owners_schedule(job: &Job) -> bool {
    job.kind == Kind::Schedule && job.standing == Standing::Owner
}

fn result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests;
