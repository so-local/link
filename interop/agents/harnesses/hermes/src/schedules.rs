use anyhow::{Context, bail, ensure};
use link_harness_contract::asp::schedules::{
    Destination, DestinationOwner, NotCarried, Origin, Schedule, ScheduleId, Schedules, When,
};
use link_harness_contract::asp::schedules::{DestinationThread, WhenAt, WhenCron, WhenEvery};
use link_harness_contract::harness::schedules as source;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

const ADAPTER: &str = "hermes";
pub(crate) const JOBS: &str = "cron/jobs.json";
const ARCHIVE: &str = ".lnk/schedule-imports";
const EMPTY: &[u8] = br#"{"version":1,"jobs":[]}"#;

/// `schedules.toml`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    link_platforms: Vec<String>,
    home_order: Vec<String>,
    home_variables: BTreeMap<String, String>,
}

static DELIVERY: LazyLock<Delivery> = LazyLock::new(|| {
    toml::from_str(include_str!("schedules.toml")).expect("schedules.toml is checked in")
});
/// The origins Hermes can't send back to, and treats as none
/// (`cron/scheduler_delivery.py`).
const NO_PUSH: &[&str] = &["api_server"];

pub fn clear_root(home: &Path, revision: &str, context: Option<&str>) -> anyhow::Result<()> {
    let still_original = source::read(&home.join(JOBS))?
        .is_some_and(|bytes| link_digest::sha256(&bytes) == revision);
    if let Some(context) = context.filter(|c| !c.is_empty() && still_original) {
        let zone = profile_zone(home, source::machine_zone().as_deref())?;
        ensure!(
            zone.is_some_and(|zone| link_digest::sha256(zone.as_bytes()) == context),
            "native schedule timezone changed after export; export again before clearing"
        );
    }
    source::clear(&home.join(JOBS), &home.join(ARCHIVE), revision, EMPTY)
}

pub fn export(home: &Path) -> anyhow::Result<Schedules> {
    export_root(&home.join(".hermes"))
}

pub fn export_root(home: &Path) -> anyhow::Result<Schedules> {
    export_in(home, source::machine_zone().as_deref())
}

/// [`export_root`], or — when the source can't be read or parsed at all —
/// its file named not carried, so a migration or a clean names it and goes
/// on rather than failing outright on a source it can't read.
pub fn export_or_named(home: &Path) -> Schedules {
    source::or_named(export_root(home), &home.join(JOBS))
}

/// [`export_root`] on a machine in time zone `machine`, which Hermes runs
/// a cron job by when neither the job nor its settings name one.
fn export_in(home: &Path, machine: Option<&str>) -> anyhow::Result<Schedules> {
    let Some(bytes) = source::read(&home.join(JOBS))? else {
        return Ok(Schedules::default());
    };
    let raw: Value = serde_json::from_slice(&bytes).context("reading native cron/jobs.json")?;
    let jobs = native_jobs(&raw)?;
    let mut out = Schedules {
        source_revision: Some(link_digest::sha256(&bytes)),
        ..Default::default()
    };
    let mut ids = std::collections::BTreeSet::new();
    // Settings that can't be read may name a zone or a chat for any job, so
    // none is carried by a guess: each stays, and says why.
    let config = config(home);
    let unread = config.as_ref().err().map(|err| format!("{err:#}"));
    let catches_up =
        config.is_ok_and(|config| config["cron"]["catch_up_missed"].as_bool() != Some(false));
    let mut unkept = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        let id = job["id"].as_str().filter(|s| !s.is_empty());
        ensure!(
            id.is_none_or(|id| ids.insert(id)),
            "duplicate native schedule identity"
        );
        let id = id
            .map(str::to_owned)
            .unwrap_or_else(|| format!("record:{index}"));
        let converted = match &unread {
            Some(why) => Err(anyhow::anyhow!("{why}")),
            None => convert(home, job, machine),
        };
        match converted.and_then(|job| {
            link_scheduler_tool_contract::timing::check(&job)?;
            job.check()?;
            Ok(job)
        }) {
            Ok(carried) => {
                for (key, reason) in left_of(job, catches_up) {
                    unkept.push(NotCarried {
                        job: format!("{id}:{key}"),
                        name: format!("{}'s {key} setting", carried.name),
                        reason,
                    });
                }
                out.carried.push(carried);
            }
            Err(err) => out.not_carried.push(NotCarried {
                job: id,
                name: name_of(job),
                reason: format!("{err:#}"),
            }),
        }
    }
    out.not_carried.extend(unkept);
    // What the profile's zone was, so a clear sees it changed.
    if out
        .carried
        .iter()
        .any(|job| matches!(job.when, When::Cron(_)))
        && let Some(zone) = profile_zone(home, machine)?
    {
        out.source_context = Some(link_digest::sha256(zone.as_bytes()));
    }
    Ok(out)
}

fn required<'a>(job: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    job[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("missing {key}"))
}

/// The second of timestamp `text`: Hermes writes microseconds, a
/// schedule of Link's counts whole seconds.
fn instant(text: &str) -> anyhow::Result<u64> {
    let timestamp: jiff::Timestamp = text
        .parse()
        .context("timestamp must include its UTC offset")?;
    Ok(u64::try_from(timestamp.as_second())?)
}

/// What a job is called: its name, else its prompt's start as Hermes
/// names one, on one line.
fn name_of(job: &Value) -> String {
    let text = ["name", "prompt", "id"]
        .iter()
        .filter_map(|key| job[key].as_str())
        .map(str::trim)
        .find(|text| !text.is_empty())
        .unwrap_or("unnamed job");
    let line: String = text
        .chars()
        .take(50)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.trim().to_string()
}

/// The settings of carried job `job` no schedule of Link's has, and what
/// that changes: `catches_up` is the profile's `cron.catch_up_missed`.
fn left_of(job: &Value, catches_up: bool) -> Vec<(&'static str, String)> {
    const LATE: &str = "Link runs a missed time once when it can, however late, unless the \
                        agent's scheduler is set late = \"skip\"";
    let mut left = Vec::new();
    let recurring = job["schedule"]["kind"].as_str() != Some("once");
    if let Some(minutes) = job["grace_minutes"].as_u64() {
        left.push((
            "grace_minutes",
            format!("Hermes skips a run more than {minutes} minutes late; {LATE}"),
        ));
    }
    if job["catch_up"] == Value::Bool(false) {
        left.push(("catch_up", format!("Hermes skips a missed run; {LATE}")));
    } else if job["catch_up"].is_null()
        && job["grace_minutes"].is_null()
        && recurring
        && !catches_up
    {
        left.push((
            "cron.catch_up_missed",
            format!("Hermes skips a missed run; {LATE}"),
        ));
    }
    if job["jitter_seconds"].as_u64().is_some_and(|s| s > 0) {
        left.push(("jitter_seconds", "Link fires it on time".into()));
    }
    if !job["failure_deliver"].is_null() {
        left.push((
            "failure_deliver",
            "Link says a failed run where the answer goes".into(),
        ));
    }
    left
}

fn finish(job: &Value, when: When, message: &str, to: Destination) -> anyhow::Result<Schedule> {
    let id = required(job, "id")?;
    let schedule = Schedule {
        id: ScheduleId(format!("{ADAPTER}:{id}")),
        name: name_of(job),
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
    if let Some(jobs) = raw.as_array() {
        return Ok(jobs);
    }
    raw["jobs"]
        .as_array()
        .context("Hermes jobs must be an array")
}

/// The zone the profile in `home` names: its `HERMES_TIMEZONE`, else its
/// configuration's `timezone`.
fn configured_zone(home: &Path) -> anyhow::Result<Option<String>> {
    // Read the profile's configured value, never this adapter process's TZ.
    if let Some(bytes) = source::read(&home.join(".env"))? {
        let text = String::from_utf8(bytes)?;
        if let Some(value) = text
            .lines()
            .filter_map(|l| {
                l.trim()
                    .trim_start_matches("export ")
                    .strip_prefix("HERMES_TIMEZONE=")
            })
            .next()
            .map(|value| value.trim().trim_matches(['\'', '"']))
            .filter(|value| !value.is_empty())
        {
            return Ok(Some(value.into()));
        }
    }
    let Some(bytes) = source::read(&home.join("config.yaml"))? else {
        return Ok(None);
    };
    let config: serde_norway::Value = serde_norway::from_slice(&bytes)?;
    Ok(config["timezone"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Into::into))
}

/// Whether `zone` names a time zone; Hermes passes over one that doesn't.
fn known(zone: &str) -> bool {
    jiff::tz::TimeZone::get(zone).is_ok()
}

/// The zone Hermes runs the profile in `home` by: the one it names, else
/// the machine's (`hermes_time.py`). `None` where neither has a name.
fn profile_zone(home: &Path, machine: Option<&str>) -> anyhow::Result<Option<String>> {
    Ok(configured_zone(home)?
        .filter(|zone| known(zone))
        .or_else(|| machine.map(Into::into)))
}

/// The zone a cron job's expression is in: the job's own `timezone`, else
/// its profile's.
fn zone(home: &Path, job: &Value, machine: Option<&str>) -> anyhow::Result<String> {
    if let Some(own) = job["timezone"].as_str().map(str::trim).filter(|z| known(z)) {
        return Ok(own.into());
    }
    profile_zone(home, machine)?.context("it names no time zone, and this machine's has no name")
}

fn convert(home: &Path, job: &Value, machine: Option<&str>) -> anyhow::Result<Schedule> {
    for key in [
        "script",
        "monitor_script",
        "monitor_url",
        "model",
        "provider",
        "base_url",
        "context_from",
        "enabled_toolsets",
        "workdir",
        "reasoning_effort",
    ] {
        ensure!(
            job[key].is_null(),
            "it sets {key}, which a schedule of Link's doesn't have"
        );
    }
    ensure!(
        job["skills"].as_array().is_none_or(Vec::is_empty)
            && job["skill"].is_null()
            && job["no_agent"].as_bool() != Some(true),
        "it runs skills or a script of Hermes's, which a schedule of Link's doesn't"
    );
    let one_shot = job["schedule"]["kind"].as_str() == Some("once");
    ensure!(
        job["repeat"]["times"].is_null()
            || (one_shot
                && job["repeat"]["times"].as_u64() == Some(1)
                && job["repeat"]["completed"].as_u64().unwrap_or(0) == 0),
        "finite repeat count or completed one-shot cannot be represented"
    );
    ensure!(
        job["fire_claim"].is_null(),
        "a native firing is still active"
    );
    let native = &job["schedule"];
    let when = match native["kind"].as_str() {
        Some("cron") => When::Cron(WhenCron {
            cron: required(native, "expr")?.into(),
            zone: zone(home, job, machine)?,
        }),
        Some("interval") => {
            let seconds = native["minutes"]
                .as_u64()
                .context("interval minutes must be a positive integer")?
                .checked_mul(60)
                .context("interval overflow")?;
            // A paused job, or one whose next run failed to compute, has
            // none: its phase is its last run's, else its making's.
            let anchor = match job["next_run_at"].as_str() {
                Some(next) => instant(next)?,
                None => instant(
                    job["last_run_at"]
                        .as_str()
                        .map_or_else(|| required(job, "created_at"), Ok)?,
                )?
                .checked_add(seconds)
                .context("interval overflow")?,
            };
            When::Every(WhenEvery { seconds, anchor })
        }
        Some("once") => When::At(WhenAt {
            at: instant(required(native, "run_at")?)?,
        }),
        _ => bail!("unsupported schedule cadence"),
    };
    finish(job, when, required(job, "prompt")?, destination(home, job)?)
}

/// The profile's `config.yaml`, null where there's none.
fn config(home: &Path) -> anyhow::Result<serde_norway::Value> {
    let Some(bytes) = source::read(&home.join("config.yaml"))? else {
        return Ok(serde_norway::Value::Null);
    };
    serde_norway::from_slice(&bytes).context("reading Hermes's config.yaml")
}

/// A chat on a platform, and its thread in it.
struct Chat {
    platform: String,
    chat: String,
    thread: Option<String>,
}

/// An id as Hermes writes one, a number or a string.
fn id_text(value: &serde_norway::Value) -> Option<String> {
    match value {
        serde_norway::Value::String(text) if !text.is_empty() => Some(text.clone()),
        serde_norway::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The home chat the profile in `home` names for `platform`: its `.env`'s,
/// else its `config.yaml`'s.
fn home_chat(home: &Path, platform: &str) -> anyhow::Result<Option<Chat>> {
    let variable = DELIVERY
        .home_variables
        .get(platform)
        .cloned()
        .unwrap_or_else(|| format!("{}_HOME_CHANNEL", platform.to_uppercase()));
    let env = home.join(".env");
    let read = |name: &str| -> anyhow::Result<Option<String>> {
        let value = link_harness_contract::harness::read_env_file(&env, name)?;
        Ok(value.filter(|v| !v.is_empty()))
    };
    if let Some(chat) = read(&variable)? {
        let mut thread = match platform == "telegram" {
            true => read("TELEGRAM_CRON_THREAD_ID")?,
            false => None,
        };
        if thread.is_none() {
            thread = read(&format!("{variable}_THREAD_ID"))?;
        }
        return Ok(Some(Chat {
            platform: platform.into(),
            chat,
            thread,
        }));
    }
    let config = config(home)?;
    Ok([
        &config["platforms"][platform],
        &config["gateway"]["platforms"][platform],
        &config[platform],
    ]
    .iter()
    .find_map(|block| {
        let saved = &block["home_channel"];
        Some(Chat {
            platform: platform.into(),
            chat: id_text(&saved["chat_id"])?,
            thread: id_text(&saved["thread_id"]),
        })
    }))
}

/// The chat job `job` was made in, where Hermes can send to it.
fn origin_chat(job: &Value) -> anyhow::Result<Option<Chat>> {
    let origin = &job["origin"];
    let text = |key: &str| match &origin[key] {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    let (Some(platform), Some(chat)) = (text("platform"), text("chat_id")) else {
        return Ok(None);
    };
    if NO_PUSH.contains(&platform.to_lowercase().as_str()) {
        return Ok(None);
    }
    ensure!(
        origin["account_id"].is_null(),
        "native delivery account cannot be represented"
    );
    Ok(Some(Chat {
        platform,
        chat,
        thread: text("thread_id"),
    }))
}

/// `chat` as a thread of Link's, where Link has a connection for it.
fn thread(chat: Chat) -> anyhow::Result<String> {
    let Chat {
        platform,
        chat,
        thread,
    } = chat;
    ensure!(
        DELIVERY.link_platforms.contains(&platform),
        "Link has no {platform} connection to deliver it on"
    );
    ensure!(
        !chat.starts_with('#') && !chat.contains(char::is_whitespace),
        "delivery names no exact chat: {chat} is a chat's name, not its id"
    );
    let mut named = format!("{platform}:{chat}");
    if let Some(topic) = thread {
        ensure!(
            platform == "telegram",
            "native threaded delivery needs a supported routing mapping"
        );
        named.push_str(&format!(".{topic}"));
    }
    Ok(named)
}

/// The chat one of a job's `deliver` targets names, as Hermes resolves
/// it; none for one it keeps to itself, which goes to the owner.
fn target(home: &Path, job: &Value, target: &str) -> anyhow::Result<Option<Chat>> {
    match target {
        // Its own transcript, and its own profile's desktop chat.
        "local" | "bot-chat" => Ok(None),
        "origin" => match origin_chat(job)? {
            Some(chat) => Ok(Some(chat)),
            // Made in no chat: Hermes sends it to the first home chat.
            None => {
                for platform in &DELIVERY.home_order {
                    if let Some(chat) = home_chat(home, platform)? {
                        return Ok(Some(chat));
                    }
                }
                Ok(None)
            }
        },
        "all" => bail!("delivery to all its home chats names no exact chat"),
        other if other.starts_with("bot-chat:") => {
            bail!("it delivers into another profile's chat, which Link can't reach")
        }
        other => match other.split_once(':') {
            Some((platform, chat)) => {
                let (chat, thread) = match (platform, chat.split_once(':')) {
                    // A Signal group's id holds a colon of its own.
                    ("signal", _) | (_, None) => (chat.to_string(), None),
                    (_, Some((chat, thread))) => (chat.to_string(), Some(thread.to_string())),
                };
                Ok(Some(Chat {
                    platform: platform.into(),
                    chat,
                    thread,
                }))
            }
            None => {
                if let Some(chat) = home_chat(home, other)? {
                    return Ok(Some(chat));
                }
                let origin = origin_chat(job)?.filter(|chat| chat.platform == other);
                match origin {
                    Some(chat) => Ok(Some(chat)),
                    None => bail!(
                        "delivery names no exact chat: Hermes has no home chat set for {other}"
                    ),
                }
            }
        },
    }
}

/// Where a job's answer goes. One Hermes keeps to itself (`local`, its
/// default), or sends to the chat it was made in when it was made in none
/// and there's no home chat, goes to the person who owns the agent, never
/// to a chat guessed for them.
fn destination(home: &Path, job: &Value) -> anyhow::Result<Destination> {
    let targets: Vec<&str> = match &job["deliver"] {
        Value::Null => Vec::new(),
        Value::String(text) => text.split(',').collect(),
        Value::Array(parts) => parts
            .iter()
            .map(|part| {
                part.as_str()
                    .context("delivery does not identify an exact chat")
            })
            .collect::<anyhow::Result<_>>()?,
        _ => bail!("delivery does not identify an exact chat"),
    };
    let mut threads = Vec::new();
    for part in targets.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
        if let Some(chat) = target(home, job, part)? {
            let named = thread(chat)?;
            if !threads.contains(&named) {
                threads.push(named);
            }
        }
    }
    ensure!(
        threads.len() < 2,
        "it delivers to {}: a schedule of Link's delivers to one chat",
        threads.join(" and ")
    );
    Ok(match threads.pop() {
        Some(thread) => Destination::Thread(DestinationThread { thread }),
        None => Destination::Owner(DestinationOwner { connection: None }),
    })
}

#[cfg(test)]
mod carried_tests;
#[cfg(test)]
mod tests;
