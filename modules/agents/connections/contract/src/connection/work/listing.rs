//! What the owner reads of the agent's conversations and jobs.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use link_interactions::stops::Stop;

use super::command::{Command, Reach};
use super::jobs::{self, Job};
use super::steps::Work;
use super::untold;
use crate::{acp, warn};

/// Everything there is to list.
struct There {
    conversations: BTreeSet<String>,
    stops: BTreeMap<String, Stop>,
    jobs: Vec<Job>,
    /// What couldn't be read, or holds all of it.
    notes: Vec<String>,
}

impl Work<'_> {
    async fn there(&self) -> anyhow::Result<There> {
        let stops = self.place.stops()?;
        let agents = stops.agents()?;
        let all = stops.all()?;
        let mut notes = Vec::new();
        if agents.lost.is_some() {
            notes.push(super::lost_words(&self.bridge.agent));
            if let Some(lost) = untold(&agents) {
                stops.told(lost)?;
            }
        }
        if !all.newer.is_empty() {
            notes.push("A newer Link stopped a chat here. Upgrade Link to go on there".into());
        }
        let (named, jobs) = tokio::join!(
            acp::conversations(self.bridge),
            jobs::listed(self.jobs, None)
        );
        let named = named.unwrap_or_else(|err| {
            warn(&format!("listing the harness's conversations: {err:#}"));
            notes.push(format!(
                "The harness didn't list its conversations: {err:#}"
            ));
            Vec::new()
        });
        let jobs = jobs.unwrap_or_else(|err| {
            warn(&format!("listing the scheduler's jobs: {err:#}"));
            notes.push(format!("The scheduler didn't list its jobs: {err:#}"));
            jobs::Listed::default()
        });
        if jobs.cut > 0 {
            notes.push(format!("{} more jobs aren't shown", jobs.cut));
        }
        let stops: BTreeMap<_, _> = (all.stops.into_iter())
            .map(|stop| (stop.conversation.clone(), stop))
            .collect();
        let held = stops.values().filter(|stop| holds(stop).is_some());
        let conversations = (named.into_iter())
            .chain(held.map(|stop| stop.conversation.clone()))
            .chain(jobs.jobs.iter().map(|job| job.thread.clone()))
            .collect();
        Ok(There {
            conversations,
            stops,
            jobs: jobs.jobs,
            notes,
        })
    }

    /// Every conversation and job, each with what holds it.
    pub(super) async fn list(&self) -> anyhow::Result<String> {
        let there = self.there().await?;
        there.said(&there.conversations)
    }

    /// The same, of what `command` names alone.
    pub(super) async fn status(&self, command: &Command) -> anyhow::Result<String> {
        let targets = self.targets(command).await?;
        let mut shown = BTreeSet::new();
        if command.reach != Reach::Alone {
            shown.extend(self.below(&targets[0]).await?);
        }
        if command.reach != Reach::Descendants {
            shown.extend(targets);
        }
        self.there().await?.said(&shown)
    }
}

impl There {
    fn said(&self, shown: &BTreeSet<String>) -> anyhow::Result<String> {
        let mut said = String::new();
        for conversation in shown {
            let stop = self.stops.get(conversation);
            let state = stop.and_then(holds).unwrap_or("open");
            writeln!(said, "{}: {state}", link_format::clean(conversation))?;
            for job in self.jobs.iter().filter(|job| job.thread == *conversation) {
                writeln!(said, "- {}", line(job))?;
            }
        }
        if said.is_empty() {
            said.push_str("No conversations or jobs.\n");
        }
        for note in &self.notes {
            writeln!(said, "{note}")?;
        }
        Ok(said.trim_end().to_string())
    }
}

/// What holds in the conversation `stop` is of, or happened to it last.
fn holds(stop: &Stop) -> Option<&'static str> {
    if stop.deletion.is_some_and(|deletion| !deletion.done) {
        Some("being deleted")
    } else if stop.archived {
        Some("archived")
    } else if stop.paused {
        Some("paused")
    } else if stop.stopped == stop.changed && stop.deletion.is_none() {
        Some("stopped, and your next message starts it")
    } else {
        None
    }
}

fn line(job: &Job) -> String {
    let kind = match job.kind.as_str() {
        "task" => "subagent",
        kind => kind,
    };
    let when = match (&job.ended, job.next.as_str()) {
        (ended, _) if ended.is_string() => format!(", {}", ended.as_str().unwrap_or_default()),
        (ended, _) if ended["failed"].is_string() => ", failed".into(),
        (ended, _) if ended["cancelled"].is_string() => ", cancelled".into(),
        (_, Some(next)) => format!(", next {next}"),
        _ => String::new(),
    };
    link_format::clean(&format!("{} ({kind}{when}): {}", job.id, job.text))
}
