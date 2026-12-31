//! One place runs an agent. Whatever starts one here passes through this:
//! it holds the lock a move, a migration and a deletion of the agent hold
//! too, looks again whether the agent is still here to start, and lets go
//! once it runs.

use std::collections::BTreeSet;
use std::sync::Mutex;

use link_agent::journal::{Journal, Step};
use link_agent::moved;
use link_agent::settings::Settings;
use link_format::{Name, Out, Report, WithinExt, cmd, prose, sentence};

use super::holding::{Holder, what_holds};
use crate::moving::lock::{MovingLock, being_moved};

/// The agents this process acts on as a part of a move or a migration,
/// which holds the lock for it.
static PARTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn parts() -> std::sync::MutexGuard<'static, BTreeSet<String>> {
    PARTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// This process acts on agent `name` as a part of the move or migration
/// that holds it.
pub(crate) fn part_of_move(name: &str) {
    parts().insert(name.to_string());
}

/// Whether it does ([`part_of_move`]).
pub(crate) fn is_part(name: &str) -> bool {
    parts().contains(name)
}

/// Before `lnk agent harness set` of `agent` to `to`: refused while a move
/// or a migration of it runs, or anything else holds it, but the switch
/// that migration makes itself (`during_migration`), which its journal
/// names.
pub(crate) fn check_switch(
    agent: &Settings,
    to: &str,
    during_migration: bool,
) -> Result<(), Report> {
    let own = |journal: Journal| {
        let is = |step: &Step| matches!(step, Step::Switch { to: named } if named == to);
        journal.leaving() && journal.entries.iter().any(|e| !e.done && is(&e.step))
    };
    if during_migration && Journal::load(&agent.name)?.is_some_and(own) {
        part_of_move(&agent.name);
        return Ok(());
    }
    super::holding::to_restart(agent).map(drop)
}

/// An agent as its start began, to look at again before it runs.
pub(crate) struct Looked<'a> {
    agent: &'a Settings,
}

/// Looks at `agent` as its start begins: refused while a move or a
/// migration holds its lock, or while a move from here, a restore or an
/// arrival hasn't ended, but for that move's own start. A pause and another computer's hold end here,
/// under the lock, so one taken after this is seen by [`Looked::hold`].
pub(crate) fn look(agent: &Settings) -> Result<Looked<'_>, Report> {
    let asked = what_holds(agent)?;
    let looked = Looked { agent };
    let _lock = looked.lock(asked.lock)?;
    if let Some(by @ (Holder::Move { .. } | Holder::Restore | Holder::Arrival)) = asked.by
        && !is_part(&agent.name)
    {
        return Err(by.refusal(&agent.name));
    }
    link_agent::bridge::unpause(&agent.name);
    if let Some(id) = agent.agent_id() {
        crate::moving::claim::end(id);
    }
    Ok(looked)
}

impl Looked<'_> {
    /// The agent's lock, `had` for this start or not: none for a part of
    /// the move that holds it, and for an agent with no ID.
    fn lock(&self, had: Option<MovingLock>) -> anyhow::Result<Option<MovingLock>> {
        let name = &self.agent.name;
        if had.is_some() || self.agent.agent_id().is_none() || is_part(name) {
            return Ok(had);
        }
        Err(being_moved(name))
    }

    /// The agent held to be started, until what's returned is dropped, once
    /// it runs. Refused where it was moved, claimed by a move, migrated or
    /// deleted since [`look`]: it may run there by now. A migration that
    /// stopped since runs nothing beside it
    /// ([`crate::migrate::before_run`]).
    pub(crate) fn hold(&self, out: &mut Out) -> Result<Option<MovingLock>, Report> {
        let asked = what_holds(self.agent)?;
        let lock = self.lock(asked.lock)?;
        let name = &self.agent.name;
        if is_part(name) {
            return Ok(lock);
        }
        let shown = Name::new("agent", name);
        if !self.agent.path().exists() {
            return Err(Report::error(sentence!(
                "{} was deleted while it was starting.",
                &shown
            )));
        }
        if crate::migrate::moved_out(name)
            .within("looking whether it's here still")?
            .is_some()
        {
            return Err(moved_out(name));
        }
        crate::migrate::check_in(name)?;
        crate::migrate::before_run(out, name)?;
        let elsewhere = match self.agent.agent_id() {
            Some(id) => moved::of_id(id)?.is_some(),
            None => false,
        };
        if elsewhere || asked.by.is_some() {
            return Err(
                Report::error(sentence!("{} was moved while it was starting.", &shown))
                    .why(prose!("One place runs the agent at a time."))
                    .next(
                        cmd!("lnk agent start --agent {}", &shown),
                        "start it from where it is now",
                    ),
            );
        }
        Ok(lock)
    }
}

/// The report for agent `name`, which a move out of Link took meanwhile.
pub(super) fn moved_out(name: &str) -> Report {
    let shown = Name::new("agent", name);
    Report::error(sentence!("{} moved out of Link as it started.", &shown))
        .why(prose!("One place runs the agent at a time."))
        .next(
            cmd!("lnk agent start --agent {}", &shown),
            "bring it back under Link, its own install's service turned off",
        )
}
