//! Each agent's owner told when its schedules are down and when they're
//! back ([`crate::bridge::schedules_down`]), by what the shared runners
//! say beside their lists.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use link_scheduler_tool_contract::health::{self, Health, Runs};

use super::Record;
use crate::bridge::schedules_down::{Spelled, mark, owed, tell};
use crate::bridge::{Plan, WayIn};
use crate::constants::SCHEDULES_LOOK;
use crate::settings::Settings;

/// Who's told, one round at a time, on a thread of its own: a connection
/// that's slow to answer holds up no agent's messages.
#[derive(Default)]
pub(super) struct Telling {
    looked: Option<Instant>,
    round: Option<std::thread::JoinHandle<()>>,
}

impl Telling {
    /// Looks how each of `agents`' schedules run, `zones` each zone's
    /// list and its runner, and tells the owners owed it.
    pub(super) fn tend<'a>(
        &mut self,
        zones: impl Iterator<Item = (&'a Path, &'a Spelled)>,
        agents: &BTreeMap<String, (Record, String)>,
    ) {
        if self
            .looked
            .is_some_and(|looked| looked.elapsed() < SCHEDULES_LOOK)
            || self
                .round
                .as_ref()
                .is_some_and(|round| !round.is_finished())
        {
            return;
        }
        self.looked = Some(Instant::now());
        let now = crate::moved::now();
        let mut due = Vec::new();
        for (listed, runner) in zones {
            for (name, runs) in running(listed, runner.runs(), agents) {
                if owed(runs, mark(&name).exists(), now).is_some() {
                    due.push((name, runs));
                }
            }
        }
        if due.is_empty() {
            return;
        }
        self.round = Some(std::thread::spawn(move || {
            for (name, runs) in due {
                let told = Settings::load(&name).and_then(|agent| {
                    let way_in = WayIn::new(&agent, &Plan::load(&name)?);
                    tell(&way_in, &mark(&name), runs, now)
                });
                if let Err(err) = told {
                    link_format::daemon::warn!(
                        "telling {name}'s owner how its schedules run: {err:#}"
                    );
                }
            }
        }));
    }
}

/// How the schedules of each of `agents` in the list `listed` run, by
/// name: all down where their runner is (`runner`), else as it says of
/// each. One nothing is known of yet is left out.
fn running(
    listed: &Path,
    runner: Option<Runs>,
    agents: &BTreeMap<String, (Record, String)>,
) -> Vec<(String, Runs)> {
    let read = |path: &Path| -> anyhow::Result<Vec<u8>> {
        match std::fs::read(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            read => Ok(read?),
        }
    };
    let said = || -> anyhow::Result<Vec<(std::path::PathBuf, Runs)>> {
        let down = matches!(runner, Some(Runs::Down { .. }));
        match (runner, down) {
            (Some(runs), true) => {
                let bytes = read(listed)?;
                if bytes.is_empty() {
                    return Ok(Vec::new());
                }
                let list: link_scheduler_tool_contract::listed::Listed =
                    link_files::saved::parse_json(&bytes)?;
                let states = list.agents.into_iter().filter_map(|flags| flags.state);
                Ok(states.map(|state| (state, runs)).collect())
            }
            _ => {
                let bytes = read(&health::beside(listed))?;
                if bytes.is_empty() {
                    return Ok(Vec::new());
                }
                let said: Health = link_files::saved::parse_json(&bytes)?;
                Ok(said.agents.into_iter().map(|a| (a.state, a.runs)).collect())
            }
        }
    };
    let said = said().unwrap_or_else(|err| {
        link_format::daemon::warn!("how the schedules in {} run: {err:#}", listed.display());
        Vec::new()
    });
    said.into_iter()
        .filter_map(|(state, runs)| {
            let (record, _) = agents.values().find(|(record, _)| {
                record
                    .runner
                    .as_ref()
                    .is_some_and(|runner| runner.flags.state.as_ref() == Some(&state))
            })?;
            Some((record.name.clone(), runs))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_scheduler_tool_contract::cli::{Flags, Runner};
    use link_scheduler_tool_contract::health::AgentHealth;
    use link_scheduler_tool_contract::listed::Listed;

    /// Each agent's schedules run as its runner says of it, and none do
    /// where that runner itself is down, whatever it said before.
    #[test]
    fn schedules_run_as_their_runner_says_unless_its_down() {
        let dir = link_test_kit::TempDir::new("telling");
        let listed = dir.join("zone.json");
        let flags = |state: &str| Flags {
            state: Some(state.into()),
            ..Flags::default()
        };
        let agents: BTreeMap<String, (Record, String)> = ["ada", "bea"]
            .map(|name| {
                let runner = Runner {
                    program: "/bin/lnk-scheduler-tool".into(),
                    flags: flags(&format!("/{name}")),
                };
                let record = Record {
                    name: name.into(),
                    runner: Some(runner),
                    foreground: false,
                    sleep: None,
                };
                (name.to_string(), (record, String::new()))
            })
            .into();
        assert_eq!(running(&listed, None, &agents), []);
        let list = Listed {
            agents: vec![flags("/ada"), flags("/bea")],
        };
        let print = link_files::saved::print_json(&list).unwrap();
        link_files::write_private(&listed, &print).unwrap();
        let down = Runs::Down { since: 5, tries: 2 };
        let said = Health {
            agents: vec![
                AgentHealth {
                    state: "/ada".into(),
                    runs: Runs::Steady,
                },
                AgentHealth {
                    state: "/bea".into(),
                    runs: down,
                },
            ],
        };
        let print = link_files::saved::print_json(&said).unwrap();
        link_files::write_private(&health::beside(&listed), &print).unwrap();
        assert_eq!(
            running(&listed, Some(Runs::Steady), &agents),
            [("ada".into(), Runs::Steady), ("bea".into(), down)]
        );
        assert_eq!(
            running(&listed, Some(down), &agents),
            [("ada".into(), down), ("bea".into(), down)]
        );
    }
}
