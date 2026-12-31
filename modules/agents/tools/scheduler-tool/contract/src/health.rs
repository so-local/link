//! Whether agents' schedules run: what one runner for many agents says of
//! each beside its list ([`Health`]), and how whoever keeps a runner going
//! tells one that's down from one that's back ([`Spell`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::constants::STEADY_SECS;

/// Whether an agent's schedules run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Runs {
    /// For [`STEADY_SECS`] at least.
    Steady,
    /// Not since `since`, tried `tries` times.
    Down { since: u64, tries: u32 },
}

/// One agent's, by the folder its schedules are in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentHealth {
    pub state: PathBuf,
    pub runs: Runs,
}

/// What a runner says of the agents it lists: one that only just started
/// for the first time isn't here yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Health {
    pub agents: Vec<AgentHealth>,
}

link_files::specification!(Health, include_str!("health.schema.toml"));

/// What each runner says, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Health>()
}

/// Where the runner of the agents `listed` lists says it.
pub fn beside(listed: &Path) -> PathBuf {
    listed.with_extension("health")
}

/// A runner's starts and ends as they come, each at its time in seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spell {
    started: Option<u64>,
    down: Option<(u64, u32)>,
}

impl Spell {
    /// It started, and goes on until [`Self::failed`].
    pub fn started(&mut self, now: u64) {
        self.started = Some(now);
    }

    /// It ended, or didn't start.
    pub fn failed(&mut self, now: u64) {
        let (since, tries) = match self.runs(now) {
            Some(Runs::Down { since, tries }) => (since, tries),
            _ => (now, 0),
        };
        self.started = None;
        self.down = Some((since, tries.saturating_add(1)));
    }

    /// How it runs at `now`; none while its first start is too new to say.
    pub fn runs(&self, now: u64) -> Option<Runs> {
        match (self.started, self.down) {
            (Some(at), _) if now.saturating_sub(at) >= STEADY_SECS => Some(Runs::Steady),
            (_, Some((since, tries))) => Some(Runs::Down { since, tries }),
            (_, None) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One that starts only to stop is down since its first end, and it's
    /// back once it went on for a while, when a later end counts anew.
    #[test]
    fn a_runner_is_back_only_once_it_goes_on() {
        let mut spell = Spell::default();
        spell.started(100);
        assert_eq!(spell.runs(101), None);
        spell.failed(102);
        spell.started(103);
        spell.failed(104);
        spell.started(110);
        let down = Runs::Down {
            since: 102,
            tries: 2,
        };
        assert_eq!(spell.runs(110 + STEADY_SECS - 1), Some(down));
        assert_eq!(spell.runs(110 + STEADY_SECS), Some(Runs::Steady));
        spell.failed(900);
        assert_eq!(
            spell.runs(900),
            Some(Runs::Down {
                since: 900,
                tries: 1
            })
        );
    }
}
