use anyhow::{Context, bail, ensure};
use link_harness_contract::asp::schedules::{
    Destination, NotCarried, Origin, Schedule, ScheduleId, Schedules, When,
};
use link_harness_contract::asp::schedules::{
    DestinationOwner, DestinationThread, WhenAt, WhenCron, WhenEvery,
};
use link_harness_contract::harness::schedules as source;
use serde_json::Value;
use std::path::Path;

mod store;

const ADAPTER: &str = "openclaw";
/// The install's own agent, whose a job naming no agent is.
const OWN: &str = "main";
pub(crate) const JOBS: &str = "cron/jobs.json";
const ARCHIVE: &str = ".lnk/schedule-imports";
pub(crate) const EMPTY: &[u8] = br#"{"version":1,"jobs":[]}"#;

/// Takes every job out of the home, once the export `revision` names them
/// all: from OpenClaw's store and from `cron/jobs.json`, each kept in the
/// archive first. A home whose store holds none is its jobs file alone.
pub fn clear_root(home: &Path, revision: &str) -> anyhow::Result<()> {
    let found = Found::read(home)?;
    if !found.rows.is_empty() {
        ensure!(
            found.revision()?.as_deref() == Some(revision),
            "native schedules changed after export; export again before clearing"
        );
        return store::clear(home, &home.join(ARCHIVE), revision, &found);
    }
    // Cleared already: nothing left, and the archive holds what there was.
    let kept = home.join(ARCHIVE).join(format!("{revision}.sqlite"));
    let kept_file = home.join(ARCHIVE).join(format!("{revision}.json"));
    if store::holds_jobs_table(home)? && kept.is_file() && store::finish(home, &kept_file)? {
        return Ok(());
    }
    source::clear(&home.join(JOBS), &home.join(ARCHIVE), revision, EMPTY)
}

/// The schedules of whichever agent's home `home` is: a home brought in
/// from an install holds every agent's jobs in one file, so the export
/// reads the agent the home was settled as, not always the install's own.
pub fn export(home: &Path) -> anyhow::Result<Schedules> {
    let agent = crate::roster::own(home)?;
    export_root(&home.join(".openclaw"), agent.as_deref())
}

/// Keeps in state folder `home` (`~/.openclaw`) only agent `agent`'s jobs,
/// in its file and its store: a home brought in from an install of several
/// shares one of each across its agents, and each agent's jobs are its own
/// to keep where its home goes. Idempotent, so settling twice is settling
/// once.
pub(crate) fn keep_only(home: &Path, agent: &str) -> anyhow::Result<()> {
    keep_only_file(&home.join(JOBS), agent)?;
    store::keep_only(home, agent, OWN)
}

/// Drops from the jobs file `path` every agent's jobs but `agent`'s, a job
/// naming none being the install's own. The file is read and rewritten
/// through folders opened without following links, so a copy whose cron
/// folder is a link out to the person's own install is left untouched,
/// never written through. An unreadable or malformed file is left as it is
/// — the export names it not carried — so one never stops a home from
/// settling.
fn keep_only_file(path: &Path, agent: &str) -> anyhow::Result<()> {
    source::rewrite_within(path, |bytes| {
        let mut doc: Value = match serde_json::from_slice(&bytes) {
            Ok(doc) => doc,
            Err(err) => {
                link_format::aside_failed(
                    &format!("read {} to settle it", path.display()),
                    &anyhow::Error::from(err),
                );
                return Ok(None);
            }
        };
        let Some(jobs) = doc["jobs"].as_array() else {
            return Ok(None);
        };
        let kept: Vec<Value> = jobs
            .iter()
            .filter(|job| job["agentId"].as_str().unwrap_or(OWN) == agent)
            .cloned()
            .collect();
        if kept.len() == jobs.len() {
            return Ok(None);
        }
        doc["jobs"] = Value::Array(kept);
        Ok(Some(serde_json::to_vec(&doc)?))
    })
}

/// The jobs of native agent `agent` (else the install's own, `main`) in
/// state folder `home`: every agent of an install shares its jobs file,
/// and a job of another agent is that agent's to carry.
pub fn export_root(home: &Path, agent: Option<&str>) -> anyhow::Result<Schedules> {
    export_in(home, agent, source::machine_zone().as_deref())
}

/// [`export_root`], or — when the source can't be read or parsed at all —
/// the source named as one not-carried schedule, with a revision, so a
/// migration or a clean names its file and goes on rather than failing
/// outright on it. A per-job fault is already named by [`export_in`]; this
/// catches a whole source Link can't open or parse (a broken or
/// unsupported jobs file, a store it can't read).
pub fn export_or_named(home: &Path, agent: Option<&str>) -> Schedules {
    source::or_named(export_root(home, agent), &home.join(JOBS))
}

/// [`export_root`] on a machine in time zone `zone`, which a cron job
/// naming none runs by.
fn export_in(home: &Path, agent: Option<&str>, zone: Option<&str>) -> anyhow::Result<Schedules> {
    let agent = agent.unwrap_or(OWN);
    let found = Found::read(home)?;
    let Some(revision) = found.revision()? else {
        return Ok(Schedules::default());
    };
    let jobs = found.jobs()?;
    let mut out = Schedules {
        source_revision: Some(revision),
        ..Default::default()
    };
    let mut ids = std::collections::BTreeSet::new();
    for (index, job) in jobs.iter().enumerate() {
        if job["agentId"].as_str().unwrap_or(OWN) != agent {
            continue;
        }
        let id = job["id"].as_str().filter(|s| !s.is_empty());
        ensure!(
            id.is_none_or(|id| ids.insert(id)),
            "duplicate native schedule identity"
        );
        // What OpenClaw keeps for itself isn't the person's: nothing of
        // theirs is left behind, and it makes the job again.
        if managed(job) || found.left_off(job) {
            continue;
        }
        match convert(job, zone).and_then(|job| {
            link_scheduler_tool_contract::timing::check(&job)?;
            Ok(job)
        }) {
            Ok(job) => {
                job.check()?;
                out.carried.push(job);
            }
            Err(err) => out.not_carried.push(NotCarried {
                job: id
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("record:{index}")),
                name: job["name"].as_str().unwrap_or("unnamed job").into(),
                reason: format!("{err:#}"),
            }),
        }
    }
    Ok(out)
}

/// The jobs a home holds: those in OpenClaw's store (every release since
/// it moved them there), then any in `cron/jobs.json` that the store
/// doesn't hold, which OpenClaw has yet to import.
struct Found {
    file: Option<Vec<u8>>,
    rows: Vec<store::Row>,
    /// The jobs OpenClaw made by itself, by id.
    provisioned: Vec<String>,
}

impl Found {
    fn read(home: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            file: source::read(&home.join(JOBS))?,
            rows: store::rows(home)?,
            provisioned: store::provisioned(home)?,
        })
    }

    /// A job OpenClaw made by itself and left off, as it makes its
    /// "Proactive check": nothing of the person's.
    fn left_off(&self, job: &Value) -> bool {
        job["enabled"] == false && self.provisioned.iter().any(|id| job["id"] == id.as_str())
    }

    /// What names these jobs: the file's digest where the store holds
    /// none, and `None` where the home has neither.
    fn revision(&self) -> anyhow::Result<Option<String>> {
        let file = self.file.as_deref().map(link_digest::sha256);
        if self.rows.is_empty() {
            return Ok(file);
        }
        let defined: Vec<&Value> = self.rows.iter().map(|row| &row.job).collect();
        Ok(Some(link_digest::sha256(&serde_json::to_vec(&(
            file, defined,
        ))?)))
    }

    fn jobs(&self) -> anyhow::Result<Vec<Value>> {
        let mut jobs: Vec<Value> = self.rows.iter().map(store::Row::current).collect();
        if let Some(bytes) = &self.file {
            let raw: Value =
                serde_json::from_slice(bytes).context("reading native cron/jobs.json")?;
            for job in native_jobs(&raw)? {
                if !self.rows.iter().any(|row| row.job["id"] == job["id"]) {
                    jobs.push(job.clone());
                }
            }
        }
        Ok(jobs)
    }
}

/// A job OpenClaw or a plugin of it keeps, and makes again by itself.
fn managed(job: &Value) -> bool {
    job["declarationKey"].is_string()
        && job["description"]
            .as_str()
            .is_some_and(|d| d.starts_with("[managed-by="))
}

fn required<'a>(job: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    job[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("missing {key}"))
}

fn instant(text: &str) -> anyhow::Result<u64> {
    let timestamp: jiff::Timestamp = text
        .parse()
        .context("timestamp must include its UTC offset")?;
    ensure!(
        timestamp.subsec_nanosecond() == 0,
        "subsecond timing cannot be represented"
    );
    Ok(u64::try_from(timestamp.as_second())?)
}

fn finish(job: &Value, when: When, message: &str, to: Destination) -> anyhow::Result<Schedule> {
    let id = required(job, "id")?;
    let schedule = Schedule {
        id: ScheduleId(format!("{ADAPTER}:{id}")),
        name: required(job, "name")?.into(),
        when,
        message: message.into(),
        to,
        enabled: job["enabled"].as_bool().context("missing enabled flag")?,
        revision: 1,
        origin: Some(Origin {
            adapter: ADAPTER.into(),
            job: id.into(),
        }),
    };
    schedule.check()?;
    Ok(schedule)
}

fn native_jobs(raw: &Value) -> anyhow::Result<&Vec<Value>> {
    ensure!(
        raw["version"].as_u64() == Some(1),
        "unsupported OpenClaw cron store version"
    );
    raw["jobs"]
        .as_array()
        .context("OpenClaw jobs must be an array")
}

fn milliseconds(value: &Value) -> anyhow::Result<u64> {
    let ms = value
        .as_u64()
        .context("missing millisecond time or interval")?;
    ensure!(
        ms.is_multiple_of(1000),
        "subsecond timing cannot be represented"
    );
    Ok(ms / 1000)
}

fn convert(job: &Value, zone: Option<&str>) -> anyhow::Result<Schedule> {
    for key in ["pacing", "failureAlert", "sessionKey"] {
        ensure!(job[key].is_null(), "{key} has native execution semantics");
    }
    // What OpenClaw writes on every job its owner adds: the same reach as
    // the owner's own turn. Any other policy is its own to enforce.
    let policy = &job["scheduledToolPolicy"];
    ensure!(
        policy.is_null() || *policy == serde_json::json!({"version": 1, "mode": "trusted"}),
        "scheduledToolPolicy has native execution semantics"
    );
    let payload = &job["payload"];
    let message = match payload["kind"].as_str() {
        Some("agentTurn") => {
            ensure!(
                payload
                    .as_object()
                    .is_some_and(|p| p.iter().all(|(key, value)| match key.as_str() {
                        "kind" | "message" => true,
                        // Every tool, as OpenClaw writes it by default.
                        "toolsAllow" => *value == serde_json::json!(["*"]),
                        _ => false,
                    })),
                "agent turn has native execution options"
            );
            required(payload, "message")?
        }
        Some("systemEvent") => {
            ensure!(
                payload
                    .as_object()
                    .is_some_and(|p| p.keys().all(|key| ["kind", "text"].contains(&key.as_str()))),
                "system event has native execution options"
            );
            required(payload, "text")?
        }
        _ => bail!("payload is not a portable message"),
    };
    ensure!(
        job["wakeMode"].as_str() == Some("now"),
        "heartbeat wake policy cannot be represented"
    );
    ensure!(
        !job["state"]["runningAtMs"].is_number(),
        "a native firing is still active"
    );
    let native = &job["schedule"];
    ensure!(
        job["deleteAfterRun"].as_bool() != Some(true) || native["kind"].as_str() == Some("at"),
        "delete-after-run changes a recurring definition"
    );
    ensure!(
        job["sessionTarget"]
            .as_str()
            .is_none_or(|target| ["main", "isolated"].contains(&target)),
        "native session binding cannot be represented"
    );
    let when = match native["kind"].as_str() {
        Some("cron") => {
            ensure!(
                native["staggerMs"].as_u64().unwrap_or(0) == 0,
                "staggered cron is not exact cron"
            );
            When::Cron(WhenCron {
                cron: required(native, "expr")?.into(),
                // With none named, OpenClaw runs it by the machine's.
                zone: match native["tz"].as_str().filter(|tz| !tz.is_empty()) {
                    Some(tz) => tz.into(),
                    None => zone
                        .context("it names no time zone, and this machine's has no name")?
                        .into(),
                },
            })
        }
        Some("every") => When::Every(WhenEvery {
            seconds: milliseconds(&native["everyMs"])?,
            // OpenClaw anchors an interval at the millisecond it was
            // added: the second it fell in keeps its phase.
            anchor: native
                .get("anchorMs")
                .unwrap_or(&job["createdAtMs"])
                .as_u64()
                .context("missing the time the interval counts from")?
                / 1000,
        }),
        Some("at") => When::At(WhenAt {
            at: instant(required(native, "at")?)?,
        }),
        _ => bail!("unsupported schedule cadence"),
    };
    finish(job, when, message, destination(&job["delivery"])?)
}

/// Where a job's answer goes. One naming no chat (sent nowhere, or to
/// whichever chat was last used) goes to the person who owns the agent,
/// never to a chat guessed for them.
fn destination(delivery: &Value) -> anyhow::Result<Destination> {
    ensure!(
        delivery["accountId"].is_null()
            && delivery["completionDestination"].is_null()
            && delivery["failureDestination"].is_null(),
        "delivery needs an unsupported account or secondary destination"
    );
    ensure!(
        matches!(delivery["mode"].as_str(), None | Some("announce" | "none")),
        "delivery is not to a chat"
    );
    let channel = delivery["channel"]
        .as_str()
        .filter(|channel| !channel.is_empty() && *channel != "last");
    let chat = delivery["to"].as_str().filter(|chat| !chat.is_empty());
    let silent = delivery["mode"].as_str() == Some("none");
    let topic = delivery.get("threadId").filter(|topic| !topic.is_null());
    let (Some(channel), false) = (channel, silent) else {
        ensure!(
            silent || (chat.is_none() && topic.is_none()),
            "it names a chat but not which channel that chat is on"
        );
        return Ok(Destination::Owner(DestinationOwner { connection: None }));
    };
    let Some(chat) = chat else {
        ensure!(topic.is_none(), "thread delivery needs its chat");
        return Ok(Destination::Owner(DestinationOwner {
            connection: Some(channel.into()),
        }));
    };
    let mut thread = format!("{channel}:{chat}");
    if let Some(topic) = topic {
        let topic = topic
            .as_str()
            .map(str::to_owned)
            .or_else(|| topic.as_u64().map(|n| n.to_string()))
            .context("invalid thread id")?;
        ensure!(
            channel == "telegram",
            "native threaded delivery needs a supported routing mapping"
        );
        thread.push_str(&format!(".{topic}"));
    }
    Ok(Destination::Thread(DestinationThread { thread }))
}

#[cfg(test)]
mod tests;
