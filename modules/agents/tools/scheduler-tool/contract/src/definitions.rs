//! The portable schedules a runner projects into its job store
//! (`run --definitions <file>`), as the agent module publishes them from
//! the agent's spec: one file, naming its schema, which both read through
//! this type. And what the runner keeps of each it took up, which goes with
//! the agent when it moves.

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_agent_state_protocol::schedules::{Origin, Schedule, ScheduleId};
use serde::{Deserialize, Serialize};

/// A `--definitions` file: the agent's canonical portable schedules.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definitions {
    pub schedules: Vec<Schedule>,
}

link_files::specification!(Definitions, include_str!("definitions.schema.toml"));

/// A schedule's identity in the agent's saved record: its id, the
/// revision its runner last had, the native job it came from, and the
/// definition that revision was of, so a changed one is a newer revision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    pub id: ScheduleId,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    pub definition: link_agent_spec::Schedule,
}

/// The schedules a runner fires: each of the spec's with its identity
/// from the record, a newer revision where its definition changed, and
/// one the record lacks named for its spec (`spec:<name>`) at revision 1.
pub fn identified(definitions: &[link_agent_spec::Schedule], record: &[Kept]) -> Vec<Schedule> {
    definitions
        .iter()
        .map(
            |definition| match record.iter().find(|k| k.definition.name == definition.name) {
                Some(kept) => definition.with(
                    kept.id.clone(),
                    kept.revision + u64::from(kept.definition != *definition),
                    kept.origin.clone(),
                ),
                None => definition.with(ScheduleId(format!("spec:{}", definition.name)), 1, None),
            },
        )
        .collect()
}

/// Where a scheduler's state keeps its activation records.
const ACTIVATIONS: &str = "definitions";

/// A definition a runner took up, `ready` once its job is made: with it, a
/// job that's gone fired or was cancelled, and is never made again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Activation {
    pub definition: Schedule,
    pub ready: bool,
}

link_files::specification!(Activation, include_str!("activation.schema.toml"));

/// The ID of the job definition `id` makes.
pub fn job_id(id: &ScheduleId) -> String {
    link_files::reading::ContentDigest::of(id.0.as_bytes()).sha256[..12].to_string()
}

/// The activation record of job `id`, in the scheduler's folder `state`.
pub fn activation_path(state: &Path, id: &str) -> PathBuf {
    state.join(ACTIVATIONS).join(format!("{id}.json"))
}

/// The record at `path`: none when there is none.
pub fn activation(path: &Path) -> anyhow::Result<Option<Activation>> {
    let reading = || format!("reading schedule activation {}", path.display());
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(
            link_files::saved::parse_json(&bytes).with_context(reading)?,
        )),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(reading),
    }
}

/// Every activation the scheduler's folder `state` keeps, by its job's ID.
pub fn activations(state: &Path) -> anyhow::Result<Vec<Activation>> {
    let dir = state.join(ACTIVATIONS);
    let reading = || format!("reading {}", dir.display());
    let entries = match std::fs::read_dir(&dir) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.with_context(reading)?,
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.with_context(reading)?.path();
        if path.extension().is_some_and(|e| e == "json") {
            paths.push(path);
        }
    }
    paths.sort();
    let mut kept = Vec::new();
    for path in paths {
        kept.extend(activation(&path)?);
    }
    Ok(kept)
}

/// Keeps `activations` in the scheduler's folder `state`, in place of any
/// there: as a move lands them, before its runner starts.
pub fn put_activations(state: &Path, activations: &[Activation]) -> anyhow::Result<()> {
    let dir = state.join(ACTIVATIONS);
    match std::fs::remove_dir_all(&dir) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(err).with_context(|| format!("removing {}", dir.display()));
        }
        _ => {}
    }
    for activation in activations {
        let path = activation_path(state, &job_id(&activation.definition.id));
        link_files::write_private(&path, &link_files::saved::print_json(activation)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}
