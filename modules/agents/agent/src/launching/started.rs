//! What a start hands back once its service runs: how it's waited for,
//! and what it then says.

use std::time::Duration;

use link_agent::{adapter::Adapter, settings::Settings};
use link_format::{Done, Name, Out, Report, cmd, phrase, prose, sentence};

use super::{answers_within, next::running_next};
use crate::status::{AgentState, fields, small_model_warning};

/// A harness whose service started, until it answers its health check:
/// what's left of [`up`].
pub(crate) struct Started {
    pub(super) adapter: Adapter,
    pub(super) health: link_agent::adapter::Step,
    pub(super) ports: Vec<u16>,
    pub(super) wait: Duration,
    pub(super) timed: link_agent::times::Starting,
    /// Whether its provider takes its key, asked since its start began.
    pub(super) key: Option<super::key::Asked>,
}

impl Started {
    /// Waits for it to answer, as [`up`] does: then the table `lnk agent
    /// status` shows, and what's next.
    pub(crate) fn answer(
        self,
        out: &mut Out,
        settings: &Settings,
        name: &str,
        machine: Option<&str>,
    ) -> Result<Done, Report> {
        let agent = Name::new("agent", &settings.name);
        let waiting = out.activity(phrase!("Waiting for {} to answer", &agent));
        let answered = answers_within(|| self.health.succeeds(), &self.ports, self.wait);
        drop(waiting);
        if !answered {
            return Err(
                Report::error(sentence!("{} started but isn't answering yet.", &agent))
                    .why(prose!("Its harness is {}.", Name::new("harness", name)))
                    .next(cmd!("lnk agent log show"), "see why"),
            );
        }
        self.timed.answered(settings);
        let state = fields(out, settings, machine, AgentState::Running)?;
        out.block(state);
        if let Some(small) = small_model_warning(settings) {
            out.block(small);
        }
        // It runs, but can't answer: never said as a success.
        if let Some(refused) = self.key.and_then(super::key::Asked::refused) {
            return Err(refused);
        }
        let speaks = self.adapter.speaks(settings);
        let on = settings
            .connections()
            .iter()
            .any(|c| speaks.speaks(settings, c));
        let done = Done::success(sentence!("{} is running.", &agent));
        Ok(running_next(
            done,
            on,
            crate::tools::has(settings, "run"),
            crate::tools::has(settings, "mcp"),
            crate::tools::has(settings, "web"),
        ))
    }

    /// Waits for it to answer, saying nothing: whether it did, or that
    /// its provider refuses its key. For agents restarted together, each
    /// waited for at once.
    pub(crate) fn answered(self, settings: &Settings) -> Result<bool, Report> {
        let answered = answers_within(|| self.health.succeeds(), &self.ports, self.wait);
        if answered {
            self.timed.answered(settings);
            if let Some(refused) = self.key.and_then(super::key::Asked::refused) {
                return Err(refused);
            }
        }
        Ok(answered)
    }
}
