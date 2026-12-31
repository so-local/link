//! Projection into the existing scheduler. Definition activation is journaled
//! beside its jobs and guarded at dispatch, never inferred from missing jobs.
use crate::{Job, Kind, Place, Store};
use anyhow::{Context, ensure};
use link_agent_state_protocol::schedules::{Destination, Schedule, ScheduledOccurrence, When};
use link_agent_state_protocol::schedules::{DestinationOwner, DestinationThread, WhenAt};
use link_format::sentence;
use link_scheduler_tool_contract::definitions::{Activation, job_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const LOCK: &str = "definitions.lock";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planned {
    pub definition: Schedule,
    pub occurrence: ScheduledOccurrence,
}

/// The next occurrence strictly after `at`; initial intervals also preserve
/// the supplied phase. An at schedule has exactly its recorded instant.
pub use link_scheduler_tool_contract::timing::next;

fn path(store: &Store, id: &str) -> std::path::PathBuf {
    link_scheduler_tool_contract::definitions::activation_path(store.dir(), id)
}

fn read(store: &Store, id: &str) -> anyhow::Result<Option<Activation>> {
    link_scheduler_tool_contract::definitions::activation(&path(store, id))
}

pub(crate) fn lock(store: &Store) -> anyhow::Result<std::fs::File> {
    link_files::lock_file(&store.dir().join(LOCK))
}

/// Refuse dispatch while an interrupted projection is still pending.
pub(crate) fn ready(store: &Store, job: &Job) -> anyhow::Result<bool> {
    let Some(planned) = &job.portable else {
        return Ok(true);
    };
    Ok(match read(store, &job.id)? {
        Some(a) => a.ready && a.definition == planned.definition && a.definition.enabled,
        None => store.taken_up,
    })
}

/// What an agent's scheduler keeps, whichever machine runs it next: each
/// job, by its place and ID, and the record of each definition taken up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub jobs: BTreeMap<(Place, String), link_store_contract::store::Job>,
    pub activations: Vec<Activation>,
}

/// `carried` once `definitions` are taken up at `at`, as [`install`] does:
/// for an agent landing where its runner is given no definitions
/// ([`Store::taken_up_elsewhere`]). A schedule that fired once or was
/// cancelled stays over, and any job it doesn't change is as it came.
pub fn taken_up(carried: Carried, definitions: &[Schedule], at: u64) -> anyhow::Result<Carried> {
    let mut whole = BTreeMap::new();
    let mut read = Vec::new();
    for (key, job) in &carried.jobs {
        // A job that names nothing the scheduler can read never fires: it
        // stays as it came.
        match serde_json::from_value::<Job>(job.spec.clone()) {
            Ok(job) => {
                read.push((key.0, job.clone()));
                whole.insert(key.clone(), job);
            }
            Err(err) => crate::warn_why(
                sentence!(
                    "Job {} couldn't be read, so it stays as it came.",
                    link_format::Name::new("job", &key.1)
                ),
                &err.into(),
            ),
        }
    }
    let scratch = Scratch::new()?;
    link_scheduler_tool_contract::definitions::put_activations(&scratch.0, &carried.activations)?;
    let memory = std::sync::Arc::new(crate::store::Memory::holding(read));
    let store = Store::with(&scratch.0, memory.clone())?;
    // One cut off as it fired waits again, as at any runner's start, so
    // none is being fired while its schedule changes.
    store.recover();
    ensure!(
        install(&store, definitions, at)?,
        "a schedule was being fired as it was taken up"
    );
    let mut jobs = carried.jobs;
    jobs.retain(|key, _| !whole.contains_key(key));
    for (key, job) in memory.all() {
        jobs.insert(key, crate::store::kept(&job)?);
    }
    Ok(Carried {
        jobs,
        activations: link_scheduler_tool_contract::definitions::activations(&scratch.0)?,
    })
}

/// A private folder of its own, gone with it.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> anyhow::Result<Self> {
        let dir = std::env::temp_dir().join(format!("lnk-schedules-{}", link_id::candidate()?));
        link_files::create_private_dir(&dir)
            .with_context(|| format!("creating {}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.0, std::fs::remove_dir_all(&self.0));
    }
}

/// Install/update spec definitions while their managed native source is
/// stopped and cleared. Repeated starts never recreate completed/cancelled jobs.
///
/// One whose times can't be worked out here (a zone this machine lacks)
/// waits, said, until they can. One being fired as it changed is left to
/// that firing: false when any was, to be installed again.
pub fn install(store: &Store, definitions: &[Schedule], at: u64) -> anyhow::Result<bool> {
    let _lock = lock(store)?;
    for definition in definitions {
        definition.check()?;
    }
    let mut whole = true;
    let mut wanted = std::collections::BTreeSet::new();
    for definition in definitions {
        let id = job_id(&definition.id);
        ensure!(
            wanted.insert(id.clone()),
            "duplicate schedule identity or job hash collision"
        );
        ensure!(
            store.get(&id).is_none_or(|j| j.portable.is_some())
                && store
                    .firing()
                    .iter()
                    .all(|j| j.id != id || j.portable.is_some()),
            "schedule identity collides with a tool-created job"
        );
        let previous = read(store, &id)?;
        if let Some(previous) = &previous {
            ensure!(
                previous.definition.id == definition.id,
                "schedule job identity collision"
            );
            if previous.definition == *definition && previous.ready {
                continue;
            }
            ensure!(
                previous.definition == *definition
                    || definition.revision > previous.definition.revision,
                "changed schedule needs a newer revision"
            );
        }
        if store.firing().iter().any(|j| j.id == id) {
            whole = false;
            continue;
        }
        let activation = Activation {
            definition: definition.clone(),
            ready: false,
        };
        link_files::write_private(
            &path(store, &id),
            &link_files::saved::print_json(&activation)?,
        )?;
        store.cancel(&id)?;
        if definition.enabled {
            let timed = link_scheduler_tool_contract::timing::check(definition).and_then(|()| {
                match &definition.when {
                    When::At(WhenAt { at }) => Ok(Some(*at)),
                    _ => next(&definition.when, at),
                }
            });
            let due = match timed {
                Ok(due) => Some(due.context("schedule has no representable next occurrence")?),
                Err(err) => {
                    crate::warn_why(
                        sentence!(
                            "The next time of schedule {} can't be worked out, so it waits, and the agent's other schedules run.",
                            link_format::Foreign::new(&definition.name)
                        ),
                        &err,
                    );
                    None
                }
            };
            let (thread, answer) = match &definition.to {
                Destination::Thread(DestinationThread { thread }) => {
                    (thread.clone(), link_connection_contract::AnswerTo::Chat)
                }
                Destination::Owner(DestinationOwner { connection }) => (
                    format!("schedule-{id}"),
                    link_connection_contract::AnswerTo::Connection(
                        connection
                            .clone()
                            .unwrap_or_else(|| link_connection_contract::COMMAND_LINE.into()),
                    ),
                ),
            };
            let job = Job {
                number: Default::default(),
                owners: false,
                made: None,
                firing: None,
                occurrence: None,
                id: id.clone(),
                kind: Kind::Schedule,
                thread,
                text: definition.message.clone(),
                answer,
                due: due.unwrap_or(at),
                cron: None,
                zone: None,
                untimed: false,
                origin: None,
                hops: 1,
                created: at,
                tries: 0,
                tools: None,
                // The owner wrote the agent's spec.
                standing: link_connection_contract::access::Standing::Owner,
                model: None,
                to: None,
                portable: Some(Planned {
                    definition: definition.clone(),
                    occurrence: ScheduledOccurrence {
                        schedule: definition.id.clone(),
                        revision: definition.revision,
                        scheduled_at: due.unwrap_or(at),
                    },
                }),
                parent: None,
                after: Vec::new(),
                description: None,
                outcome: None,
                failed: None,
                delayed: None,
            };
            store.put(&match due {
                Some(_) => job,
                None => job.untimed_at(at),
            })?;
        }
        link_files::write_private(
            &path(store, &id),
            &link_files::saved::print_json(&Activation {
                ready: true,
                ..activation
            })?,
        )?;
    }
    // Only jobs installed from a spec are removed. Tool-created jobs survive.
    for job in store.jobs().into_iter().chain(store.firing()) {
        if job.portable.is_some() && !wanted.contains(&job.id) {
            store.cancel(&job.id)?;
        }
    }
    Ok(whole)
}

#[cfg(test)]
mod tests;
