//! One-way native import, with a durable firing-owner handoff.
use crate::{
    adapter::{Adapter, Boxed},
    settings::{self, Settings},
};
use anyhow::{Context, ensure};
use link_harness_contract::asp::schedules::{Schedule, Schedules};
pub use link_scheduler_tool_contract::definitions::{Kept, identified};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const PENDING: &str = "schedule-handoff.json";
const LOCK: &str = "schedule-handoff";
pub const DEFINITIONS: &str = "portable.json";
/// The agent's saved record of its schedules' identities, beside its
/// settings: what its spec never says.
const RECORD: &str = "schedules.json";

/// The agent's saved record ([`RECORD`]): each schedule's identity,
/// naming its schema.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    schedules: Vec<Kept>,
}

link_files::specification!(Record, include_str!("schedules/record.schema.toml"));

/// Each agent's schedule identities, which an upgrade converts.
pub(crate) fn saved_record() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Record>()
}

/// The agent's record, by its schedules' names: none before its first.
pub fn record(agent: &Settings) -> anyhow::Result<Vec<Kept>> {
    match std::fs::read(settings::config_of(&agent.name).join(RECORD)) {
        Ok(bytes) => Ok(link_files::saved::parse_json::<Record>(&bytes)
            .context("reading the schedules' record")?
            .schedules),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err.into()),
    }
}

/// Checks each revision of `kept`, as a move or an import brings it.
pub(crate) fn check_kept(kept: &[Kept]) -> anyhow::Result<()> {
    for schedule in kept {
        link_harness_contract::asp::schedules::check_revision(schedule.revision)
            .with_context(|| format!("schedule {:?}", schedule.definition.name))?;
    }
    Ok(())
}

/// Writes agent `name`'s record whole: as a move lands it, the identities
/// its schedules had where it came from.
pub fn put_record(name: &str, kept: &[Kept]) -> anyhow::Result<()> {
    check_kept(kept)?;
    let record = Record {
        schedules: kept.to_vec(),
    };
    Ok(link_files::write_private(
        &settings::config_of(name).join(RECORD),
        &link_files::saved::print_json(&record)?,
    )?)
}

/// What its runner keeps of each definition it took up, so a schedule that
/// fired once or was cancelled stays over wherever the agent goes.
pub fn activations(
    agent: &Settings,
) -> anyhow::Result<Vec<link_scheduler_tool_contract::definitions::Activation>> {
    link_scheduler_tool_contract::definitions::activations(&state(agent))
}

/// Keeps `activations` for the runner `agent` has here, as a move lands it.
pub(crate) fn put_activations(
    agent: &Settings,
    activations: &[link_scheduler_tool_contract::definitions::Activation],
) -> anyhow::Result<()> {
    link_scheduler_tool_contract::definitions::put_activations(&state(agent), activations)
}

/// The scheduler's folder.
fn state(agent: &Settings) -> PathBuf {
    agent
        .folder()
        .of(link_store_contract::storage::Collection::Schedule)
}

fn keep_record(agent: &Settings, schedules: &[Schedule]) -> anyhow::Result<()> {
    let kept: Vec<Kept> = schedules
        .iter()
        .map(|schedule| Kept {
            id: schedule.id.clone(),
            revision: schedule.revision,
            origin: schedule.origin.clone(),
            definition: link_agent_spec::Schedule::of(schedule),
        })
        .collect();
    put_record(&agent.name, &kept)
}

/// Turns off each schedule of `agent`'s own spec set for one time before
/// `now`, for an agent an archive brought: its runner here would fire it
/// anew, as nothing comes that says it ran. Their names.
pub(crate) fn end_passed(agent: &Settings, now: u64) -> anyhow::Result<Vec<String>> {
    use link_harness_contract::asp::schedules::{When, WhenAt};
    let Some(mut spec) = agent.own_spec()? else {
        return Ok(Vec::new());
    };
    let mut over = Vec::new();
    for schedule in spec.schedules.iter_mut().flatten() {
        if schedule.enabled && matches!(schedule.when, When::At(WhenAt { at }) if at < now) {
            schedule.enabled = false;
            over.push(schedule.name.clone());
        }
    }
    if !over.is_empty() {
        crate::settings::configuration::write_behavior(agent, &link_spec::print_spec(&spec)?)?;
    }
    Ok(over)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Prepared,
    Recorded,
    NativeCleared,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Handoff {
    harness: String,
    root: PathBuf,
    /// The native agent whose schedules these are, where the install's
    /// agents share them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    schedules: Schedules,
    stage: Stage,
    #[serde(default)]
    superseded: Vec<Schedule>,
}

link_files::specification!(Handoff, include_str!("schedules/handoff.schema.toml"));

/// Each schedule handoff, which an upgrade converts.
pub(crate) fn saved_handoff() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Handoff>()
}

fn pending(agent: &Settings) -> PathBuf {
    settings::config_of(&agent.name).join(PENDING)
}

/// The schedule named in a harness change's explanation.
pub fn words(schedule: &Schedule) -> String {
    use link_harness_contract::asp::schedules::{Destination, When};
    use link_harness_contract::asp::schedules::{
        DestinationOwner, DestinationThread, WhenAt, WhenCron, WhenEvery,
    };
    let when = match &schedule.when {
        When::Cron(WhenCron { cron, zone }) => format!("{cron} in {zone}"),
        When::Every(WhenEvery { seconds, anchor }) => {
            format!("every {seconds} seconds, anchored at Unix time {anchor}")
        }
        When::At(WhenAt { at }) => format!("once at Unix time {at}"),
    };
    let to = match &schedule.to {
        Destination::Owner(DestinationOwner {
            connection: Some(connection),
        }) => format!("your direct chat on {connection}"),
        Destination::Owner(DestinationOwner { connection: None }) => "a new chat each time".into(),
        Destination::Thread(DestinationThread { thread }) => format!("chat {thread}"),
    };
    format!("{} ({when}, to {to})", schedule.name)
}

/// A schedule as its owner reads it before it's theirs: what it is
/// ([`words`]) and the whole message it sends the agent, on one line.
pub fn said(schedule: &Schedule) -> String {
    let message = schedule.message.split_whitespace().collect::<Vec<_>>();
    format!("{}: {}", words(schedule), message.join(" "))
}

/// The schedules `agent` has, each with its identity.
pub fn known(agent: &Settings) -> anyhow::Result<Vec<Schedule>> {
    let own = agent.spec()?.spec.schedules.unwrap_or_default();
    Ok(identified(&own, &record(agent)?))
}

/// The `incoming` schedules that would be new beside those `known`, each
/// by the name it would have.
pub fn offered(known: &[Schedule], incoming: &[Schedule]) -> anyhow::Result<Vec<Schedule>> {
    let mut merged = merge(known, incoming)?;
    Ok(merged.split_off(known.len()))
}

/// The immutable source id binds to the same definition on every retry.
/// Owner-edited imported definitions take precedence over a repeated export.
/// A name is for show: a new schedule whose name another has comes under
/// one of its own ([`own_name`]).
pub fn merge(existing: &[Schedule], incoming: &[Schedule]) -> anyhow::Result<Vec<Schedule>> {
    let mut merged = existing.to_vec();
    for schedule in incoming {
        schedule.check()?;
        let known = merged
            .iter()
            .find(|s| s.id == schedule.id || (s.origin.is_some() && s.origin == schedule.origin));
        if let Some(known) = known {
            ensure!(
                known.id == schedule.id && known.origin == schedule.origin,
                "schedule {:?} has the identity of {:?}, which came from another job",
                schedule.name,
                known.name
            );
            continue;
        }
        let mut schedule = schedule.clone();
        schedule.name = own_name(&schedule, &merged);
        merged.push(schedule);
    }
    Ok(merged)
}

/// `schedule`'s name, or, when one of `others` has it, that with the job
/// it came from after it, else with the first number none has.
fn own_name(schedule: &Schedule, others: &[Schedule]) -> String {
    let job = schedule.origin.iter().map(|origin| origin.job.clone());
    let marked = job
        .chain((2u64..).map(|n| n.to_string()))
        .map(|mark| format!("{} ({mark})", schedule.name));
    std::iter::once(schedule.name.clone())
        .chain(marked)
        .find(|name| others.iter().all(|other| other.name != *name))
        .expect("numbers never run out")
}

/// Called with the native runner stopped, for schedules their owner agreed
/// to. An existing handoff is always reconciled first, even when its native
/// file was already cleared. One that can't be finished brings nothing and
/// leaves nothing to finish later: the agent's settings are as they were.
pub fn import(
    agent: &Settings,
    harness: &str,
    root: &Path,
    native: Option<&str>,
    schedules: &Schedules,
) -> anyhow::Result<()> {
    let _lock = link_files::lock_of(&settings::config_of(&agent.name).join(LOCK))?;
    recover_locked(agent)?;
    if schedules.source_revision.is_none()
        || (schedules.carried.is_empty() && schedules.not_carried.is_empty())
    {
        return Ok(());
    }
    for definition in &schedules.carried {
        link_scheduler_tool_contract::timing::check(definition)?;
        ensure!(
            definition
                .origin
                .as_ref()
                .is_some_and(|origin| origin.adapter == harness),
            "native definition does not belong to the exporting adapter"
        );
    }
    let mut handoff = Handoff {
        harness: harness.into(),
        root: root.into(),
        agent: native.map(str::to_string),
        schedules: schedules.clone(),
        stage: Stage::Prepared,
        superseded: Vec::new(),
    };
    let path = Settings::path_of(&agent.name);
    let settings = std::fs::read_to_string(&path)?;
    let kept = record(agent)?;
    save(agent, &handoff)?;
    let mut wrote = None;
    let Err(error) = finish(agent, &mut handoff, &mut wrote) else {
        return Ok(());
    };
    if handoff.stage == Stage::NativeCleared {
        // Its harness's copy is gone, so what's recorded is the only one:
        // the next start finishes it.
        return Err(error);
    }
    if let Some(wrote) = wrote {
        let now = std::fs::read_to_string(&path)?;
        link_files::write_private(&path, taken_back(&settings, &wrote, now)?.as_bytes())?;
    }
    put_record(&agent.name, &kept)?;
    std::fs::remove_file(pending(agent))?;
    Err(error.context(format!(
        "no schedule was brought in from {harness}, whose copy is as it was"
    )))
}

/// Settings `now`, without the schedules an import that failed brought in
/// between `before` and `wrote`: as they were, but for what someone changed
/// meanwhile, which stays.
fn taken_back(before: &str, wrote: &str, now: String) -> anyhow::Result<String> {
    if now == wrote {
        return Ok(before.to_string());
    }
    let schedules = |text: &str| -> anyhow::Result<(String, Vec<link_agent_spec::Schedule>)> {
        let behavior = settings::configuration::behavior_text(text)?.unwrap_or_default();
        let schedules = link_agent_spec::parse(&behavior)?.schedules;
        Ok((behavior, schedules.unwrap_or_default()))
    };
    let (_, own) = schedules(before)?;
    let (_, brought) = schedules(wrote)?;
    let (behavior, mut left) = schedules(&now)?;
    let held = left.len();
    left.retain(|schedule| own.contains(schedule) || !brought.contains(schedule));
    if left.len() == held {
        return Ok(now);
    }
    let behavior = link_agent_spec::with_schedules(&behavior, &left)?;
    settings::configuration::with_behavior(&now, &behavior)
}

fn save(agent: &Settings, handoff: &Handoff) -> anyhow::Result<()> {
    Ok(link_files::write_private(
        &pending(agent),
        &link_files::saved::print_json(handoff)?,
    )?)
}

pub fn recover(agent: &Settings) -> anyhow::Result<()> {
    let _lock = link_files::lock_of(&settings::config_of(&agent.name).join(LOCK))?;
    recover_locked(agent)
}

fn recover_locked(agent: &Settings) -> anyhow::Result<()> {
    let mut handoff: Handoff = match std::fs::read(pending(agent)) {
        Ok(bytes) => {
            link_files::saved::parse_json(&bytes).context("reading pending schedule handoff")?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    if handoff.stage == Stage::Prepared {
        // Stopped before any was the agent's: the harness's own copy still
        // has them, and the next switch away from it asks about them.
        let known = known(agent)?;
        let recorded = |schedule: &Schedule| {
            known
                .iter()
                .any(|k| k.id == schedule.id && k.origin == schedule.origin)
        };
        if !handoff.schedules.carried.iter().all(recorded) {
            return Ok(std::fs::remove_file(pending(agent))?);
        }
    }
    let Err(error) = finish(agent, &mut handoff, &mut None) else {
        return Ok(());
    };
    if handoff.stage == Stage::NativeCleared {
        return Err(error);
    }
    // Link fires what it recorded, and no harness fires its own under
    // Link: a copy that can't be cleared never holds the agent back.
    link_format::daemon::warn!(
        "{}'s own copy of the schedules Link took over couldn't be cleared: {error:#}",
        handoff.harness
    );
    std::fs::remove_file(pending(agent))?;
    publish(agent)?;
    Ok(())
}

/// Takes `handoff` through the stages it has left, each saved as it's
/// reached, then gives the runner what the agent has now. `wrote` is the
/// settings it wrote, once it does.
fn finish(
    agent: &Settings,
    handoff: &mut Handoff,
    wrote: &mut Option<String>,
) -> anyhow::Result<()> {
    advance(
        handoff,
        |handoff| {
            *wrote = Some(record_definitions(agent, handoff)?);
            Ok(())
        },
        |handoff| {
            let adapter = Adapter::find(&handoff.harness)?;
            let boxed = Boxed::new(agent, &handoff.harness)?;
            adapter.clear_schedules(
                &boxed,
                &handoff.root,
                handoff
                    .schedules
                    .source_revision
                    .as_deref()
                    .context("handoff has no native revision")?,
                handoff.schedules.source_context.as_deref(),
            )
        },
        |handoff| save(agent, handoff),
    )?;
    // Only after the copied native source is durably clear may Link fire.
    publish(agent)?;
    let revision = handoff
        .schedules
        .source_revision
        .as_deref()
        .context("handoff has no native revision")?;
    let report = settings::config_of(&agent.name)
        .join("schedule-imports")
        .join(format!("{revision}.json"));
    link_files::write_private(&report, &link_files::saved::print_json(handoff)?)?;
    std::fs::remove_file(pending(agent))?;
    Ok(())
}

/// Writes `handoff`'s in the agent's settings, whose text it answers.
fn record_definitions(agent: &Settings, handoff: &Handoff) -> anyhow::Result<String> {
    let path = Settings::path_of(&agent.name);
    let before = std::fs::read_to_string(&path)?;
    let behavior = settings::configuration::behavior_text(&before)?.unwrap_or_default();
    let own = link_agent_spec::parse(&behavior)?;
    let existing: Vec<_> = identified(&own.schedules.unwrap_or_default(), &record(agent)?)
        .into_iter()
        .filter(|definition| !handoff.superseded.iter().any(|s| s.id == definition.id))
        .collect();
    let definitions = merge(&existing, &handoff.schedules.carried)?;
    let written: Vec<_> = definitions
        .iter()
        .map(link_agent_spec::Schedule::of)
        .collect();
    let mut changed = link_agent_spec::with_schedules(&behavior, &written)?;
    // Link's scheduler is off until a spec turns it on: what its owner had
    // it run would otherwise never run again, here or where it came from.
    if !handoff.schedules.carried.is_empty() {
        changed = link_agent_spec::with_tool_enabled(&changed, "scheduler", true)?;
    }
    let written = settings::configuration::with_behavior(&before, &changed)?;
    ensure!(
        std::fs::read_to_string(&path)? == before,
        "agent settings changed during schedule import; retry"
    );
    // The identities first: a spec schedule the record lacks is the
    // spec's own, so an import stopped between them keeps its native ones.
    keep_record(agent, &definitions)?;
    link_files::write_private(&path, written.as_bytes())?;
    Ok(written)
}

/// Persist a stage only after its effect succeeds. Both effects are
/// idempotent, including interruption between the effect and this save.
fn advance(
    handoff: &mut Handoff,
    record: impl FnOnce(&Handoff) -> anyhow::Result<()>,
    clear: impl FnOnce(&Handoff) -> anyhow::Result<()>,
    mut persist: impl FnMut(&Handoff) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if handoff.stage == Stage::Prepared {
        record(handoff)?;
        handoff.stage = Stage::Recorded;
        persist(handoff)?;
    }
    if handoff.stage == Stage::Recorded {
        clear(handoff)?;
        handoff.stage = Stage::NativeCleared;
        persist(handoff)?;
    }
    Ok(())
}

/// The scheduler's runner consumes this projection; it contains the same
/// canonical values as the spec. The tool cannot activate native sources.
pub fn publish(agent: &Settings) -> anyhow::Result<PathBuf> {
    match std::fs::read(pending(agent)) {
        Ok(bytes) => {
            let handoff: Handoff = link_files::saved::parse_json(&bytes)?;
            ensure!(
                handoff.stage == Stage::NativeCleared,
                "native schedule handoff is not cleared yet"
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("reading schedule handoff before publication"),
    }
    let definitions = identified(
        &agent.spec()?.spec.schedules.unwrap_or_default(),
        &record(agent)?,
    );
    keep_record(agent, &definitions)?;
    // A spec schedule gone from the set takes its held-mark, so a later
    // one of the same name is told it's held afresh, not silenced.
    let live: std::collections::HashSet<String> =
        definitions.iter().map(|s| s.id.0.clone()).collect();
    crate::bridge::forget_held_spec(&crate::bridge::held_dir(&agent.name), &live);
    let path = state(agent).join(DEFINITIONS);
    let definitions = link_scheduler_tool_contract::definitions::Definitions {
        schedules: definitions,
    };
    link_files::write_private(&path, &link_files::saved::print_json(&definitions)?)?;
    Ok(path)
}

#[cfg(test)]
mod tests;
