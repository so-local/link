//! A migration's journal, `~/.lnk/safe/agents/journal/<agent>.toml`: the whole plan,
//! written before anything is done, then each step marked as it ends.
//! Running the migration again resumes at the first step not done;
//! `lnk agent delete` clears a partial one, undoing each step done, last
//! first. Nothing is touched that the journal doesn't name. Every path
//! in it is relative to its folder: the home folder for the original
//! install, the agent's harness home for what it was copied to.

use link_format::WithinExt;
use std::path::PathBuf;

use link_files::Relative;
use serde::{Deserialize, Serialize};

/// One step of a migration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
// Flattened into its entry, so the entry, not each step, sets which
// fields there are.
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum Step {
    /// The agent made under Link, with the harness it had.
    Agent,
    /// Import schedules from the managed copy, retaining every omission:
    /// those of native agent `agent`, where the install's agents share
    /// them, else the install's own agent's.
    Schedules {
        at: Relative,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        names: Vec<String>,
        not_carried: Vec<String>,
    },
    /// The original an agent came from, in the way of a move back to its
    /// harness, renamed beside itself. Undone, it's renamed back.
    Beside {
        /// In the home folder.
        from: Relative,
        /// In the home folder.
        to: Relative,
    },
    /// A file or folder of the install copied into the agent's harness
    /// home, and checked there by its hash.
    Copy {
        /// In the home folder.
        from: Relative,
        /// In the agent's harness home.
        to: Relative,
        /// In the home folder, inside `from`: left out, other agents'.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        leaving: Vec<Relative>,
    },
    /// A secret of the install's, by its variable: taken out of the
    /// copy, left in the original for its owner to give sealed.
    Secret {
        name: String,
        /// Left as Link keeps another value by its name.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        kept: bool,
    },
    /// A hosted model's key of the install's, by its variable: the
    /// agent's model key, kept as `lnk agent start` keeps one.
    Model { name: String },
    /// A service's key of the install's, by its variable: given to the
    /// agent sealed as `variables.toml` says.
    Sealed {
        name: String,
        /// What Link kept by its name before; nothing, none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Before>,
    },
    /// A bot's token of the install's, by its variable: taken out of the
    /// copy, as Link's connection takes the bot from the original.
    Connection { name: String },
    /// The install's own service, stopped and kept from starting: never
    /// deleted, so clearing starts it again.
    Service {
        /// In the home folder.
        at: Relative,
    },
    /// Moving out: the agent's harness swapped under Link to the one it
    /// leaves as, as `lnk agent harness set` does.
    Switch { to: String },
    /// Moving out: the agent under Link stopped, kept.
    Stop,
    /// Moving out: a folder of the agent's harness home written into the
    /// home folder as the harness's own, every path in it rewritten.
    Write {
        /// In the agent's harness home.
        from: Relative,
        /// In the home folder.
        to: Relative,
    },
    /// Moving out: the harness's own program and service installed for
    /// its home outside Link, the agent's model key in its settings.
    Native {
        /// In the home folder.
        home: Relative,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
    },
}

/// What Link kept by the name of a key a step gives, before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Before {
    /// The same key.
    Same,
    /// Another value, replaced on its owner's yes.
    Replaced,
}

impl Step {
    /// Whether it's a step of a move out of Link.
    pub fn leaving(&self) -> bool {
        matches!(
            self,
            Self::Switch { .. }
                | Self::Stop
                | Self::Beside { .. }
                | Self::Write { .. }
                | Self::Native { .. }
        )
    }
}

/// A step of the plan, and whether it's done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub step: Step,
    #[serde(default)]
    pub done: bool,
    /// Of a folder a move out writes, whether any try began to: something
    /// of it may be there, though this try hasn't written it yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub begun: bool,
    /// Of a folder a move out wrote, what it held as that move failed, as
    /// one hash: holding anything else, it's no longer only Link's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
}

link_files::specification!(Journal, include_str!("journal.schema.toml"));

/// Each agent's migration under way, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Journal>()
}

/// A migration's plan and how far it went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    /// The agent it makes.
    pub agent: String,
    /// The harness it keeps.
    pub harness: String,
    /// Moving out: the harness whose install it came from in passing, its
    /// agent under Link gone once it's out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<String>,
    /// Coming in: the harness whose install it goes on to, passing through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onward: Option<String>,
    /// Moving out in passing: whether its agent under Link began to go,
    /// which nothing undoes, so the move can only end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub going: bool,
    /// When its first copy began, in Unix milliseconds: what changed in
    /// the source since may not be in the copy, however often it's
    /// carried on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<u64>,
    #[serde(default, rename = "steps")]
    pub entries: Vec<Entry>,
}

impl Journal {
    /// A new plan, nothing done.
    pub fn plan(agent: &str, harness: &str, steps: Vec<Step>) -> Self {
        Self {
            agent: agent.to_string(),
            harness: harness.to_string(),
            through: None,
            onward: None,
            going: false,
            copied: None,
            entries: steps
                .into_iter()
                .map(|step| Entry {
                    step,
                    done: false,
                    begun: false,
                    left: None,
                })
                .collect(),
        }
    }

    /// `~/.lnk/safe/agents/journal`.
    pub fn dir() -> anyhow::Result<PathBuf> {
        link_files::layout::Hidden::MigrationJournal.try_path()
    }

    /// Where agent `agent`'s journal is.
    pub fn path_of(agent: &str) -> anyhow::Result<PathBuf> {
        link_machine::machine::check_name(agent)?;
        Ok(Self::dir()?.join(format!("{agent}.toml")))
    }

    /// Agent `agent`'s journal: a migration begun and not finished.
    pub fn load(agent: &str) -> anyhow::Result<Option<Self>> {
        let path = Self::path_of(agent)?;
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let journal: Self = link_files::saved::parse(&text)
                    .within(format!("reading {}", path.display()))?;
                anyhow::ensure!(
                    journal.agent == agent,
                    "{} is {}'s journal, not {agent}'s",
                    path.display(),
                    journal.agent
                );
                Ok(Some(journal))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).within(format!("reading {}", path.display())),
        }
    }

    /// The migrations into Link of harness `harness` begun and not finished,
    /// by agent. A journal it can't read is said, as it may be one.
    pub fn of_harness(harness: &str) -> anyhow::Result<Vec<Self>> {
        let mut begun = Vec::new();
        let dir = Self::dir()?;
        let reading = || format!("reading {}", dir.display());
        let entries = match std::fs::read_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(begun),
            entries => entries.within(reading())?,
        };
        for entry in entries {
            let name = entry.within(reading())?.file_name();
            let name = name.to_string_lossy();
            let Some(agent) = name.strip_suffix(".toml") else {
                continue;
            };
            match Self::load(agent) {
                Ok(Some(journal)) if journal.harness == harness && !journal.leaving() => {
                    begun.push(journal);
                }
                Ok(_) => {}
                Err(err) => link_format::aside_failed(
                    &format!("read {agent}'s migration, which may be of {harness} too"),
                    &format!("{err:#}"),
                ),
            }
        }
        begun.sort_by(|a, b| a.agent.cmp(&b.agent));
        Ok(begun)
    }

    /// Writes it whole, at once.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path_of(&self.agent)?;
        link_files::saved::write(&path, self).within(format!("writing {}", path.display()))
    }

    /// Whether it moves the agent out of Link, rather than in.
    pub fn leaving(&self) -> bool {
        self.entries.iter().all(|e| e.step.leaving())
    }

    /// Of a move out carried on, has the agent stopped and written out
    /// again: it may have run since, and what it did is in its home under
    /// Link alone. One whose every step is done stays so.
    pub fn write_again(&mut self) {
        if self.finished() {
            return;
        }
        for entry in &mut self.entries {
            if matches!(entry.step, Step::Stop | Step::Write { .. }) {
                entry.done = false;
            }
        }
    }

    /// Of a move out carried on whose agent runs another harness since, has
    /// it switched again and all of it done again: what it did meanwhile is
    /// in that harness's home.
    pub fn switch_again(&mut self) {
        let to = self.harness.clone();
        if !matches!(
            self.entries.first(),
            Some(Entry {
                step: Step::Switch { .. },
                ..
            })
        ) {
            let switch = Self::plan(&self.agent, &self.harness, vec![Step::Switch { to }]);
            self.entries.splice(0..0, switch.entries);
        }
        for entry in &mut self.entries {
            entry.done = false;
        }
    }

    /// Of a migration into Link carried on, has it stop each of the
    /// install's `services` that's on: another agent of the install stopped
    /// it, and turned it back on as it was deleted.
    pub fn stop_again(&mut self, services: impl IntoIterator<Item = Relative>) {
        for at in services {
            let stops = |entry: &Entry| matches!(&entry.step, Step::Service { at: s } if *s == at);
            if self.entries.iter().any(|e| stops(e) && !e.done) {
                continue;
            }
            self.entries.retain(|e| !stops(e));
            // As its agent is made, whose settings keep it.
            let next = self.entries.iter().position(|e| !e.done);
            let next = next.unwrap_or(self.entries.len()).max(1);
            let stop = Self::plan(&self.agent, &self.harness, vec![Step::Service { at }]);
            self.entries.splice(next..next, stop.entries);
        }
    }

    /// Of a migration into Link whose install ran since its files were
    /// copied, has them copied again, and each step on the copy done again:
    /// what the install did meanwhile is only there. Whether any was.
    pub fn copy_again(&mut self) -> bool {
        let copies = |entry: &Entry| matches!(entry.step, Step::Copy { .. });
        if !self.entries.iter().any(|e| e.done && copies(e)) {
            return false;
        }
        for entry in &mut self.entries {
            // The agent stays as it was made, and what's off stays off.
            if !matches!(entry.step, Step::Agent | Step::Service { .. }) {
                entry.done = false;
            }
        }
        self.copied = None;
        true
    }

    /// Of a move out that stopped, notes that the agent starts under Link
    /// again: its harness's own install is set up again when it's carried
    /// on, though every step was done, as what's written out is old by then.
    pub fn started_since(&mut self) {
        for entry in &mut self.entries {
            if matches!(entry.step, Step::Native { .. }) {
                entry.done = false;
            }
        }
    }

    /// Whether a move out began to write folder `to`.
    pub fn wrote(&self, to: &Relative) -> bool {
        self.entries.iter().any(|entry| {
            matches!(&entry.step, Step::Write { to: at, .. } if at == to)
                && (entry.begun || entry.done)
        })
    }

    /// What the folder a move out writes to `to` held as an earlier try
    /// failed ([`Entry::left`]).
    pub fn left(&self, to: &Relative) -> Option<&str> {
        self.entries.iter().find_map(|entry| match &entry.step {
            Step::Write { to: at, .. } if at == to => entry.left.as_deref(),
            _ => None,
        })
    }

    /// Whether every step is done.
    pub fn finished(&self) -> bool {
        self.entries.iter().all(|e| e.done)
    }

    /// Runs each step not done yet, in order, with `run`, marking and
    /// saving it as it ends; the first that fails stops it there, and
    /// running it again resumes at that step. The journal stays until what
    /// follows the steps is done too ([`Journal::forget`]).
    pub fn run(&mut self, mut run: impl FnMut(&Step) -> anyhow::Result<()>) -> anyhow::Result<()> {
        // One whose copy is made and says no time: any change may be later.
        if self.copied.is_none()
            && (self.entries.iter()).any(|e| e.done && matches!(e.step, Step::Copy { .. }))
        {
            self.copied = Some(0);
        }
        self.save()?;
        if self.finished() {
            return Ok(());
        }
        for i in 0..self.entries.len() {
            if self.entries[i].done {
                continue;
            }
            if self.copied.is_none() && matches!(self.entries[i].step, Step::Copy { .. }) {
                self.copied = Some(crate::migrated::now());
                self.save()?;
            }
            if let (Step::Write { to, .. } | Step::Beside { to, .. }, false) =
                (&self.entries[i].step, self.entries[i].begun)
            {
                // Made since it was planned: another's.
                let at = to.under(&link_files::try_home_dir()?);
                anyhow::ensure!(
                    at.symlink_metadata().is_err(),
                    "{} is there already, and this move didn't write it: an install is never \
                     written over. Move it aside to carry on",
                    at.display()
                );
                self.entries[i].begun = true;
                self.save()?;
            }
            run(&self.entries[i].step)?;
            self.entries[i].done = true;
            self.save()?;
        }
        Ok(())
    }

    /// Undoes each step done, and each folder any try began to write, last
    /// first, with `undo`, saving after each, then forgets the journal: a
    /// partial migration cleared. A step that can't be undone stops it
    /// there, kept for the next try.
    pub fn clear(
        &mut self,
        mut undo: impl FnMut(&Step) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        for i in (0..self.entries.len()).rev() {
            if !self.entries[i].done && !self.entries[i].begun {
                continue;
            }
            undo(&self.entries[i].step)?;
            self.entries[i].done = false;
            self.entries[i].begun = false;
            self.entries[i].left = None;
            self.save()?;
        }
        self.forget()
    }

    /// Deletes the journal: its migration is over, its record kept, or it
    /// was cleared.
    pub fn forget(&self) -> anyhow::Result<()> {
        let path = Self::path_of(&self.agent)?;
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).within(format!("removing {}", path.display()))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
