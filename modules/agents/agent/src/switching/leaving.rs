//! What a switch does with the harness it leaves, while that one still
//! answers: what it holds read and asked about, then, with messages
//! waiting, read again, so what was said meanwhile comes along too.

use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use link_agent::adapter::{Adapter, Boxed};
use link_agent::{schedules, settings::Settings};
use link_connection_contract::Leaving;
use link_format::{Name, Out, Report, cmd};
use link_harness_contract::asp::{self, schedules::Schedule};
use link_harness_contract::harness::Contract;

use super::{confirm_content, confirm_schedules, omitted, reported, running};
use crate::permissions::YES;

/// What the harness a switch leaves held, agreed to whole.
pub(crate) struct Read {
    pub(crate) state: asp::State,
    /// Whether the schedules it holds may come.
    pub(crate) schedules: bool,
    /// Messages to the agent wait while it's held. None: it wasn't
    /// running, so nothing was said to it meanwhile.
    pub(crate) waiting: Option<Leaving>,
}

/// What the person was asked about, so only what's new is asked again.
#[derive(Default)]
struct Asked {
    /// What the next harness can't use ([`omitted`]).
    omitted: BTreeSet<String>,
    /// Each schedule shown. None: none was looked at.
    schedules: Option<Vec<Schedule>>,
    schedules_come: bool,
}

impl Asked {
    fn of_content(&self, to: &Contract, state: &asp::State) -> bool {
        omitted(to, state).all.is_subset(&self.omitted)
    }

    /// Whether every schedule of `state` that `agent` doesn't have was
    /// shown as it is.
    fn of_schedules(&self, agent: &Settings, state: &asp::State) -> anyhow::Result<bool> {
        let Some(held) = &state.schedules else {
            return Ok(true);
        };
        let Some(shown) = &self.schedules else {
            return Ok(false);
        };
        let new = schedules::offered(&schedules::known(agent)?, &held.carried)?;
        Ok(new.iter().all(|new| shown.contains(new)))
    }

    /// Asks about what `state` holds that wasn't asked about.
    fn about(
        &mut self,
        out: &mut Out,
        agent: &Settings,
        (from, to, contract): (&str, &str, &Contract),
        state: &asp::State,
    ) -> Result<(), Report> {
        if !self.of_content(contract, state) {
            confirm_content(out, agent, to, contract, state)?;
            self.omitted.extend(omitted(contract, state).all);
        }
        let Some(held) = &state.schedules else {
            return Ok(());
        };
        if !self.of_schedules(agent, state)? {
            let known = schedules::known(agent)?;
            self.schedules_come = confirm_schedules(
                out,
                agent.name.as_str(),
                &known,
                held,
                YES.load(Ordering::Relaxed),
                (
                    cmd!("lnk agent harness set {}", Name::new("harness", from)),
                    "switch back, then away again in a terminal without --yes",
                ),
            )?;
            self.schedules = Some(schedules::offered(&known, &held.carried)?);
        }
        Ok(())
    }
}

/// What harness `from` holds of `agent`, each part `to` can't use and each
/// schedule agreed to. The questions come, and `to` is installed, while it
/// goes on answering; then messages wait, a turn under way ends, and it's read again. Messages go
/// on again while anything it came to hold since is asked about. None:
/// nothing can be read of it.
pub(crate) async fn read(
    out: &mut Out,
    agent: &Settings,
    from: (&str, &Adapter),
    to: (&str, &Adapter),
) -> Result<Option<Read>, Report> {
    let contract = to.1.contract()?;
    let names = (from.0, to.0, &contract);
    let mut said = BTreeSet::new();
    let Some(mut state) = reported(out, agent, from, &mut said).await? else {
        return Ok(None);
    };
    let mut asked = Asked::default();
    let mut installed = false;
    loop {
        asked.about(out, agent, names, &state)?;
        let mut waiting = None;
        if running(agent, from.0)?.is_some() {
            // Which may download for minutes: the old one answers meanwhile,
            // and goes on if it fails.
            if !installed {
                let boxed = Boxed::new(agent, to.0)?;
                to.1.install(&boxed, &to.1.needs(agent)?, YES.load(Ordering::Relaxed))?;
                installed = true;
            }
            waiting = Some(link_connection_contract::leaving(&agent.name)?);
            if let Some(again) = reported(out, agent, from, &mut said).await? {
                // One that stopped meanwhile may give no conversations:
                // those it gave while it ran are its last.
                let before = state.sessions.take();
                state = again;
                state.sessions = state.sessions.or(before);
            }
        }
        if asked.of_content(&contract, &state) && asked.of_schedules(agent, &state)? {
            return Ok(Some(Read {
                state,
                schedules: asked.schedules_come,
                waiting,
            }));
        }
    }
}
