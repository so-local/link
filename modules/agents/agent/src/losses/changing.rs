//! A change to what an agent has: what's there is read, changed and saved
//! under the agent's lock, so two commands at once each change what the
//! other left.

use std::time::Instant;

use super::{Held, Noting, held, limit, unless_it_runs};
use crate::sandbox_file::{self, Sandbox};
use crate::settings::Settings;

/// An agent held while a change to it reads what's there and saves.
pub struct Changing {
    /// What's noted of what it loses: put back before the lock goes,
    /// unless [`Changing::saved`].
    noting: Option<Noting>,
    /// None where it can't be locked, and nothing of the agent runs.
    held: Option<Held>,
}

impl Changing {
    /// Agent `agent`'s: nothing held already takes it again.
    pub fn of(agent: &str) -> anyhow::Result<Self> {
        let limit = limit();
        Ok(Self {
            noting: None,
            held: held(agent, Instant::now() + limit, limit)?,
        })
    }

    /// Notes that the change takes something from `settings`' agent,
    /// before it's saved, as [`super::losing`] does.
    pub fn takes(&mut self, settings: &mut Settings) -> anyhow::Result<()> {
        if self.held.is_some() {
            self.noting = unless_it_runs(&settings.name, Noting::of(&settings.name))?;
        }
        if let Some(noting) = &self.noting {
            noting.hold(settings);
        }
        Ok(())
    }

    /// The change to `settings`' agent is saved.
    pub fn saved(mut self, settings: &mut Settings) {
        if let Some(noting) = &mut self.noting {
            noting.saved();
            noting.hold(settings);
        }
    }
}

impl Settings {
    /// Changes the agent's sandbox file as `change` says: given the file
    /// as it is now, or why it can't be read, it answers the file to save,
    /// or none, and what it has to say. The one way to change a grant, so
    /// no copy read earlier is ever saved. Also whether it took something:
    /// it `takes`, the file grants less than it did, or what it granted
    /// couldn't be read.
    pub fn regrant<T, E: From<anyhow::Error>>(
        &mut self,
        takes: bool,
        change: impl FnOnce(anyhow::Result<Sandbox>) -> Result<(Option<Sandbox>, T), E>,
    ) -> Result<(T, bool), E> {
        let mut changing = Changing::of(&self.name)?;
        let mut took = false;
        let agent = self.name.clone();
        let said = sandbox_file::change(&agent, change, |before, after| {
            took = takes
                || match before {
                    Some(before) => super::less::sandbox_gives_less(before, after)?,
                    None => true,
                };
            match took {
                true => changing.takes(self),
                false => Ok(()),
            }
        })?;
        changing.saved(self);
        Ok((said, took))
    }
}
