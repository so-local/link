//! What an agent loses: a grant, a tool, a connection, a team's folder.
//!
//! Every change that takes something from an agent is saved through
//! [`losing`], and every start hands an agent what it read through
//! [`turn`]. Both hold the agent's one lock, so a start hands over what's
//! saved now or sets up again, however long it took to set up; and a
//! change waits for a start's last step at most, never for its setup.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crate::settings::{self, Settings};
use crate::{idle, service};
use anyhow::anyhow;
use link_files::saved::Held;
use link_format::{Name, Note, WithinExt, sentence};
use serde::{Deserialize, Serialize};

mod changing;
pub mod less;

pub use changing::Changing;

/// What an agent's `losses.toml` keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Losses {
    /// When it last lost something, in nanoseconds: each later than the
    /// one before, so a start tells whether another came since it read.
    last: u64,
    /// Whether it had a service then, and hasn't started or been stopped
    /// since: it may run with what it lost, or was stopped to be started
    /// again. One in a terminal is only its owner's to stop and start.
    behind: bool,
    /// Whether what it loses is being saved: still there once its lock is
    /// free, a command was cut short, and a start's turn comes anew.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    saving: bool,
    /// How many times its owner stopped it: a start tells whether it was
    /// stopped since it began.
    #[serde(default, skip_serializing_if = "never")]
    stops: u64,
}

fn never(stops: &u64) -> bool {
    *stops == 0
}

link_files::specification!(Losses, include_str!("losses/losses.schema.toml"));

/// Each agent's losses, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Losses>()
}

fn path(agent: &str) -> std::path::PathBuf {
    settings::config_of(agent).join(crate::constants::LOSSES)
}

/// What's kept of agent `agent`'s losses. One that can't be read may be
/// behind, and is said.
fn read(agent: &str) -> Losses {
    match link_files::saved::read_optional(&path(agent)) {
        Ok(kept) => kept.unwrap_or_default(),
        Err(err) => {
            // Once, however often a command looks.
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                link_format::aside_failed(
                    &format!("read what {agent} lost since it started"),
                    &format!("{err:#}"),
                );
            });
            Losses {
                behind: true,
                ..Losses::default()
            }
        }
    }
}

/// Agent `agent`'s lock, waited for as long as a start's last step takes
/// at most.
fn lock(agent: &str) -> anyhow::Result<Held> {
    let limit = limit();
    lock_until(agent, Instant::now() + limit)?.ok_or_else(|| busy(agent, limit))
}

/// The one start that sets agent `agent` up now, until it's dropped, and
/// whether another had to end first: what this one read may have changed
/// since. Two at once would each make a key, and could leave the harness
/// with one's and its bridge with the other's. Waited for however long an
/// install takes. Taken before the agent's own lock ([`turn`]), never after.
pub fn start_alone(agent: &str) -> anyhow::Result<(Held, bool)> {
    let file = settings::config_of(agent).join(crate::constants::STARTING);
    if let Some(held) = link_files::saved::try_lock(&file)? {
        return Ok((held, false));
    }
    link_format::aside(Note(sentence!(
        "Waiting for another start of {} to end.",
        Name::new("agent", agent)
    )));
    Ok((link_files::saved::lock(&file)?, true))
}

/// How long one command waits for others on the agents it changes.
fn limit() -> Duration {
    crate::waits::HarnessWaits::get().losing()
}

/// [`lock`], waited for only until `until`.
fn lock_until(agent: &str, until: Instant) -> anyhow::Result<Option<Held>> {
    let file = settings::config_of(agent).join(crate::constants::LOSING);
    waited(&file, &Name::new("agent", agent), until)
}

/// The lock of `file`, which changes to `whose` take one at a time, waited
/// for until `until`: none where another command holds it still. A wait
/// is said.
fn waited(file: &std::path::Path, whose: &Name, until: Instant) -> anyhow::Result<Option<Held>> {
    if let Some(held) = link_files::saved::try_lock(file)? {
        return Ok(Some(held));
    }
    link_format::aside(Note(sentence!(
        "Waiting for another command on {} to end.",
        whose
    )));
    link_files::saved::lock_until(file, until)
}

/// The lock of harness `name`'s grants, kept in `file`: a change to them
/// may hold it as long as it waits for its agents.
pub(crate) fn lock_grants(name: &str, file: &std::path::Path) -> anyhow::Result<Held> {
    let limit = limit();
    waited(file, &Name::new("harness", name), Instant::now() + limit)?.ok_or_else(|| {
        link_format::refused(anyhow!(
            "another command on {name}'s grants hasn't ended in {} seconds, so nothing was \
             changed: run this again once it has",
            limit.as_secs()
        ))
    })
}

/// Why nothing was done to agent `agent`, another command holding its
/// lock past `limit`: a start of it, whose last step a stop ends.
fn busy(agent: &str, limit: Duration) -> anyhow::Error {
    link_format::refused(anyhow!(
        "another command on {agent} hasn't ended in {} seconds: lnk agent stop --agent {agent} \
         ends its start, then run this again",
        limit.as_secs()
    ))
}

/// Agent `agent`'s lock, for a change to it; none where it can't be
/// locked here and nothing of the agent runs ([`unless_it_runs`]). Waited
/// for until `until`, `limit` after the command began to.
fn held(agent: &str, until: Instant, limit: Duration) -> anyhow::Result<Option<Held>> {
    match lock_until(agent, until) {
        // A start may hold it: one never misses what's changed.
        Ok(None) => Err(busy(agent, limit)),
        Ok(held) => Ok(held),
        Err(err) => unless_it_runs(agent, Err(err)),
    }
}

/// What was `noted` of agent `agent`. Where that failed, an agent that
/// runs would run on with what it had, so nothing of it is changed; one
/// that doesn't has nothing to be told, and that's said.
fn unless_it_runs<T>(agent: &str, noted: anyhow::Result<T>) -> anyhow::Result<Option<T>> {
    match noted {
        Ok(noted) => Ok(Some(noted)),
        Err(err) if serves(agent) || service::foreground_running(agent) => {
            Err(link_format::refused(anyhow!(
                "nothing of {agent} was changed, since it runs and couldn't be told: \
                 lnk agent stop --agent {agent} stops it, then run this again ({err:#})"
            )))
        }
        Err(err) => {
            link_format::aside_failed(&format!("note what {agent} loses"), &format!("{err:#}"));
            Ok(None)
        }
    }
}

/// When agent `agent` last lost something; 0, never.
pub(crate) fn last(agent: &str) -> u64 {
    read(agent).last
}

/// When agent `agent` last lost something, and how many times it was
/// stopped ([`count_stop`]), read together.
pub(crate) fn seen(agent: &str) -> (u64, u64) {
    let kept = read(agent);
    (kept.last, kept.stops)
}

/// How many times agent `agent` was stopped ([`count_stop`]).
pub fn stops(agent: &str) -> u64 {
    read(agent).stops
}

/// Counts a stop of agent `agent` its owner asked for: a start under way
/// that hasn't had its turn starts nothing, and one that has is over. One
/// with no folder here is started by nothing. The stop comes before this,
/// since it ends a start's last step, which holds the lock, and again
/// after, where that start got through.
pub fn count_stop(agent: &str) {
    if !settings::config_of(agent).exists() {
        return;
    }
    let counted = lock(agent).and_then(|_lock| {
        let losses = read(agent);
        let stops = losses.stops + 1;
        write(agent, &Losses { stops, ..losses })
    });
    if let Err(err) = counted {
        link_format::aside_failed(
            &format!("tell a start of {agent} under way that it's stopped"),
            &format!("{err:#}"),
        );
    }
}

/// Whether agent `agent`'s service lost something and hasn't started
/// since: what a command cut short leaves for the next to finish.
pub fn behind(agent: &str) -> bool {
    read(agent).behind
}

/// Whether each of `agents` has a service to restart for a change: one
/// that runs, one asleep, which wakes as its service was last made, or
/// one that crashed and waits to start again, which comes back so too.
pub fn serves_each(agents: &[String]) -> Vec<bool> {
    service::running_each(agents)
        .into_iter()
        .zip(agents)
        .map(|(running, agent)| running || waits(agent))
        .collect()
}

/// [`serves_each`], of agent `agent`.
pub fn serves(agent: &str) -> bool {
    waits(agent) || service::running(agent)
}

/// Whether agent `agent`'s service, not running, starts again by itself.
fn waits(agent: &str) -> bool {
    service::installed(agent) || idle::asleep(&settings::key_of(agent))
}

/// Agent `agent`'s lock, to look at how it stands and end what's left of
/// it: no start of it hands anything over meanwhile. None, and said, where
/// it can't be had: what's to end is ended all the same.
pub fn still(agent: &str) -> Option<Held> {
    match lock(agent) {
        Ok(held) => Some(held),
        Err(err) => {
            link_format::aside_failed(
                &format!("wait for other commands on {agent}"),
                &format!("{err:#}"),
            );
            None
        }
    }
}

/// Saves with `save` a change that takes something from `agents`: each
/// one's lock held, then noted, then saved, then noted again. So a command
/// cut short leaves the next to finish ([`behind`]), and a start that read
/// anything before the save sees it ([`turn`]). Everything that can refuse
/// the change comes before this. Where one can't be locked, or a running
/// one's can't be noted, nothing is saved, and none is behind for it.
pub fn losing<T, E: From<anyhow::Error>>(
    agents: &[String],
    save: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    losing_held(agents, std::iter::empty(), save)
}

/// [`losing`], with the settings of some of `agents` in hand: they hold
/// what they lose here, and stay behind any loss they missed.
pub fn losing_held<'a, T, E: From<anyhow::Error>>(
    agents: &[String],
    held: impl Iterator<Item = &'a mut Settings>,
    save: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let mut noted = Noted::of(agents, limit())?;
    let mut held: Vec<&mut Settings> = held.collect();
    held.iter_mut().for_each(|settings| noted.hold(settings));
    let saved = save()?;
    noted.saved();
    held.iter_mut().for_each(|settings| noted.hold(settings));
    Ok(saved)
}

/// Agents noted to lose something, then each one's lock, let go last.
struct Noted(Vec<Noting>, Vec<Held>);

impl Noted {
    /// `agents`, all locked before any is noted, within `limit` together.
    fn of(agents: &[String], limit: Duration) -> anyhow::Result<Self> {
        let until = Instant::now() + limit;
        // In one order, so two commands never wait for each other.
        let agents: BTreeSet<&String> = agents.iter().collect();
        let mut locked = Vec::new();
        for agent in agents {
            if let Some(lock) = held(agent, until, limit)? {
                locked.push((agent, lock));
            }
        }
        let mut noted = Self(Vec::new(), Vec::new());
        for (agent, lock) in locked {
            noted.1.push(lock);
            noted.0.extend(unless_it_runs(agent, Noting::of(agent))?);
        }
        Ok(noted)
    }

    /// Has `settings` hold what its agent loses here ([`Noting::hold`]).
    fn hold(&self, settings: &mut Settings) {
        self.0.iter().for_each(|noting| noting.hold(settings));
    }

    /// What they lose is saved.
    fn saved(&mut self) {
        self.0.iter_mut().for_each(Noting::saved);
    }
}

/// What's noted of one agent as it loses something, its lock held: put
/// back as this is dropped, unless what it loses was saved.
struct Noting {
    agent: String,
    before: Losses,
    now: Losses,
    saved: bool,
}

impl Noting {
    fn of(agent: &str) -> anyhow::Result<Self> {
        let before = read(agent);
        let now = Losses {
            last: later(before.last)?,
            behind: before.behind || serves(agent),
            saving: true,
            ..before
        };
        write(agent, &now)?;
        Ok(Self {
            agent: agent.to_string(),
            before,
            now,
            saved: false,
        })
    }

    /// Has `settings`, if this agent's, hold it, where they missed none
    /// before.
    fn hold(&self, settings: &mut Settings) {
        if settings.name == self.agent && settings.losses == self.before.last {
            settings.losses = self.now.last;
        }
    }

    /// What it loses is saved: whatever was read of the agent until now is
    /// older. Where that can't be kept, it stays as one cut short, which
    /// the next start's turn puts right.
    fn saved(&mut self) {
        self.saved = true;
        let after = later(self.now.last).map(|last| Losses {
            last,
            saving: false,
            ..self.now
        });
        match after.and_then(|after| write(&self.agent, &after).map(|()| after)) {
            Ok(after) => (self.before, self.now) = (self.now, after),
            Err(err) => link_format::aside_failed(
                &format!("note what {} lost", self.agent),
                &format!("{err:#}"),
            ),
        }
    }
}

impl Drop for Noting {
    fn drop(&mut self) {
        if self.saved {
            return;
        }
        // Its number stays: one read meanwhile is only read again.
        let kept = Losses {
            behind: self.before.behind,
            saving: false,
            ..self.now
        };
        if let Err(err) = write(&self.agent, &kept) {
            link_format::aside_failed(
                &format!("note that {} lost nothing", self.agent),
                &format!("{err:#}"),
            );
        }
    }
}

/// A loss's number, after `last`.
fn later(last: u64) -> anyhow::Result<u64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .within("reading the clock")?;
    Ok(u64::try_from(now.as_nanos())?.max(last + 1))
}

fn write(agent: &str, losses: &Losses) -> anyhow::Result<()> {
    link_files::create_private_dir(&settings::config_of(agent))?;
    let path = path(agent);
    link_files::saved::write(&path, losses).within(format!("writing {}", path.display()))
}

/// Notes that nothing of agent `agent` runs with what it lost: it was
/// stopped for good, by its owner or with its owner told.
pub fn stopped(agent: &str) {
    if !behind(agent) {
        return;
    }
    let done = lock(agent).and_then(|_lock| catch_up(agent));
    if let Err(err) = done {
        link_format::aside_failed(
            &format!("note that {agent} is stopped"),
            &format!("{err:#}"),
        );
    }
}

fn catch_up(agent: &str) -> anyhow::Result<()> {
    let losses = read(agent);
    match losses.behind {
        true => write(
            agent,
            &Losses {
                behind: false,
                ..losses
            },
        ),
        false => Ok(()),
    }
}

/// A start's turn to hand its agent what it read: nothing is taken from
/// the agent while it's held.
#[must_use]
pub struct Turn {
    agent: String,
    _lock: Held,
}

/// The turn of a start of `settings`, everything it hands over read since
/// they were loaded; none, where the agent lost something since then: it
/// loads them and sets up again.
pub fn turn(settings: &Settings) -> anyhow::Result<Option<Turn>> {
    let lock = lock(&settings.name)?;
    let kept = read(&settings.name);
    if kept.saving {
        // Cut short as it saved what the agent loses: that may be saved.
        let losses = Losses {
            last: later(kept.last)?,
            saving: false,
            ..kept
        };
        write(&settings.name, &losses)?;
        return Ok(None);
    }
    Ok((!settings.lost_since()).then(|| Turn {
        agent: settings.name.clone(),
        _lock: lock,
    }))
}

/// Waits for a start of agent `agent` that has its turn to have it running.
pub fn turn_over(agent: &str) -> anyhow::Result<()> {
    lock(agent).map(drop)
}

impl Turn {
    /// The agent started with all it has now, and nothing it lost.
    pub fn started(self) {
        if let Err(err) = catch_up(&self.agent) {
            link_format::aside_failed(
                &format!("note that {} started", self.agent),
                &format!("{err:#}"),
            );
        }
    }
}

impl Settings {
    /// Whether the agent's owner stopped it since the start these are of
    /// began.
    pub fn stopped_since(&self) -> bool {
        stops(&self.name) != self.stops
    }

    /// These as they are now, for the same start of the agent: a stop
    /// since it began still ends it.
    pub fn again(&self) -> anyhow::Result<Self> {
        let mut again = Self::load(&self.name)?;
        again.stops = self.stops;
        Ok(again)
    }

    /// These, for a start asked for when the agent had been stopped `stops`
    /// times ([`stops`]): one since ends it.
    pub fn asked_at(&mut self, stops: u64) {
        self.stops = stops;
    }

    /// Whether the agent lost something since these were loaded.
    pub fn lost_since(&self) -> bool {
        last(&self.name) != self.losses
    }

    /// [`losing_held`], of this agent alone, `save` keeping its settings.
    pub fn losing<T, E: From<anyhow::Error>>(
        &mut self,
        save: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        self.losing_if(true, save)
    }

    /// [`Settings::losing`] where the change `takes` something from the
    /// agent; the agent is only held where it doesn't.
    pub fn losing_if<T, E: From<anyhow::Error>>(
        &mut self,
        takes: bool,
        save: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        if !takes {
            let _held = self.hold_here()?;
            return save(self);
        }
        let mut noted = Noted::of(std::slice::from_ref(&self.name), limit())?;
        noted.hold(self);
        let saved = save(self)?;
        noted.saved();
        noted.hold(self);
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command that holds an agent's lock and never ends is waited for
    /// no longer than the limit, and what's said then ends it.
    #[test]
    fn a_lock_another_command_keeps_is_not_waited_for_forever() {
        let agent = "losses-busy";
        let short = Duration::from_millis(50);
        let soon = || lock_until(agent, Instant::now() + short).unwrap();
        let first = soon();
        assert!(first.is_some());
        assert!(soon().is_none());
        let said = busy(agent, short).to_string();
        assert!(
            said.contains("lnk agent stop --agent losses-busy"),
            "{said}"
        );
        drop(first);
        assert!(soon().is_some());
    }

    /// Where one of several agents is busy, none of the others is noted:
    /// what comes next would take each to have lost something.
    #[test]
    fn a_busy_agent_leaves_the_others_as_they_were() {
        let agents = ["losses-first", "losses-second"].map(String::from);
        let _busy = lock(&agents[1]).unwrap();
        let before = read(&agents[0]);
        assert!(Noted::of(&agents, Duration::from_millis(50)).is_err());
        assert_eq!(read(&agents[0]), before);
    }

    /// Whatever was read of an agent before what it loses is saved is
    /// read again, though read once it was noted.
    #[test]
    fn what_was_read_before_the_save_is_read_again() {
        let agents = ["losses-older".to_string()];
        let mut read_meanwhile = Settings::default();
        read_meanwhile.name = agents[0].clone();
        losing(&agents, || {
            read_meanwhile.losses = last(&agents[0]);
            anyhow::Ok(())
        })
        .unwrap();
        assert!(turn(&read_meanwhile).unwrap().is_none());
        read_meanwhile.losses = last(&agents[0]);
        assert!(turn(&read_meanwhile).unwrap().is_some());
    }

    /// A save that fails leaves nothing to finish, and one cut short has
    /// the next start read everything again, once.
    #[test]
    fn a_save_that_fails_or_is_cut_short_is_told_apart() {
        let agent = "losses-failed".to_string();
        let agents = [agent.clone()];
        let behind = Losses {
            behind: true,
            ..Losses::default()
        };
        for before in [Losses::default(), behind] {
            write(&agent, &before).unwrap();
            let failed: anyhow::Result<()> = losing(&agents, || anyhow::bail!("full"));
            assert!(failed.is_err());
            assert_eq!(read(&agent).behind, before.behind);
            assert!(!read(&agent).saving);
        }
        let mut noted = Noted::of(&agents, limit()).unwrap();
        // Killed here, nothing is put back.
        noted.0.drain(..).for_each(std::mem::forget);
        drop(noted);
        let mut starting = Settings::default();
        starting.name = agent.clone();
        starting.losses = last(&agent);
        assert!(turn(&starting).unwrap().is_none());
        starting.losses = last(&agent);
        assert!(turn(&starting).unwrap().is_some());
    }
}
