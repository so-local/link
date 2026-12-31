//! What a start gives an agent that runs less of: taken from it before
//! anything that can fail, as any other removal is.

use link_agent::{
    losses::{self, less},
    sandbox_file::Sandbox,
    settings::Settings,
};
use link_format::Report;

use crate::restarting::{self, Change};

/// One start's.
pub(super) struct Taking {
    /// Whether the agent runs, or starts again by itself.
    serves: bool,
    /// Whether this start took something from it, and stopped it.
    took: bool,
}

impl Taking {
    pub(super) fn of(agent: &str) -> Self {
        Self {
            serves: losses::serves(agent),
            took: false,
        }
    }

    /// Whether `spec`, as agent `agent`'s own, gives it less.
    pub(super) fn spec_takes(
        &self,
        agent: &Settings,
        spec: &link_agent_spec::Spec,
    ) -> anyhow::Result<bool> {
        if !self.serves {
            return Ok(false);
        }
        link_agent_spec::check(spec)?;
        less::spec_gives_less(&agent.spec()?.spec, &agent.resolve_spec(Some(spec))?.spec)
    }

    /// Saves `sandbox` as `agent`'s grants; where it grants it less, the
    /// agent stops at once. One whose own can't be read may have had
    /// anything.
    pub(super) fn grants(&mut self, agent: &mut Settings, sandbox: &Sandbox) -> anyhow::Result<()> {
        let name = agent.name.clone();
        let ((), took) = agent.regrant(false, |read| {
            if let Err(err) = read {
                link_format::aside_failed(
                    &format!("read what {name} was granted"),
                    &format!("{err:#}"),
                );
            }
            anyhow::Ok((Some(sandbox.clone()), ()))
        })?;
        if took {
            self.lose(&name);
        }
        Ok(())
    }

    fn lose(&mut self, agent: &str) {
        restarting::lose(&[agent.to_string()]);
        self.took |= self.serves;
    }

    /// Saves with `save` what the start gives `agent`; where that `takes`
    /// something from it, it stops at once.
    pub(super) fn save(
        &mut self,
        agent: &mut Settings,
        takes: bool,
        save: impl FnOnce(&mut Settings) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        if !(takes && self.serves) {
            return agent.losing_if(false, save);
        }
        agent.losing(save)?;
        self.lose(&agent.name);
        Ok(())
    }

    /// What `err`, which ended the start of agent `agent`, says.
    pub(super) fn stopped_for(&self, agent: &str, err: Report) -> Report {
        match self.took {
            true => restarting::stopped_for(agent, Change::Took, err),
            false => err,
        }
    }
}
