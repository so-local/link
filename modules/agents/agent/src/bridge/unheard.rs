//! A schedule whose answer no chat would hear: its connection is gone, or
//! no longer lets its person in. It's held rather than run, and its owner
//! told once: a mark for each such schedule, beside the agent's settings
//! where no harness reaches, keeps that they were told, until it runs.
//!
//! The mark remembers the schedule's id and the revision it was told for,
//! so a schedule whose definition changed (its destination among it) is a
//! new hold, told afresh; and a spec schedule gone from the agent's set
//! has its mark forgotten ([`forget_spec`]) when the set is next
//! published, so a later schedule of the same name is told again, not
//! silenced by the old mark.

use link_connection_contract::{AnswerTo, Firing};

use super::schedules_down::keep;
use super::*;
use crate::constants::schedule_held;

/// That an agent's owner was told a schedule is held: the schedule's id
/// and the revision it was told for.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Told {
    schedule: String,
    revision: u64,
}

link_files::specification!(Told, include_str!("told.schema.toml"));

/// Where an agent's marks are: `~/.lnk/safe/agents/<agent>/schedules-held`.
pub(crate) fn dir(agent: &str) -> PathBuf {
    settings::config_of(agent).join("schedules-held")
}

/// The mark `at`, as it was last written, or none where it's absent,
/// empty or no longer readable as one: that counts as never told, so a
/// held schedule's owner is told again. A read that fails for any other
/// reason is logged, never dropped in silence, and counts as never told.
fn read_told(at: &std::path::Path) -> Option<Told> {
    let bytes = match std::fs::read(at) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            link_format::daemon::warn!("reading the held-schedule mark {}: {err:#}", at.display());
            return None;
        }
    };
    // An empty mark is passed over as never told, not refused: the owner
    // is told afresh and the stale mark overwritten.
    if bytes.is_empty() {
        return None;
    }
    match link_files::saved::parse_json::<Told>(&bytes) {
        Ok(told) => Some(told),
        // Bytes that aren't a mark of any shape are logged, not dropped in
        // silence, and passed over the same way.
        Err(err) => {
            link_format::daemon::warn!(
                "the held-schedule mark {} couldn't be read: {err:#}",
                at.display()
            );
            None
        }
    }
}

/// Writes the mark `at`, in `dir`, that the owner was `told`.
fn write_told(dir: &std::path::Path, at: &std::path::Path, told: &Told) -> anyhow::Result<()> {
    link_files::create_private_dir(dir)?;
    Ok(link_files::write_private(
        at,
        &link_files::saved::print_json(told)?,
    )?)
}

/// Forgets the held-marks in `dir` for the agent's own spec schedules its
/// set no longer has (`live`, each live schedule's id): a spec schedule
/// gone takes its mark, so a later one of the same name is told afresh
/// instead of silenced by the old one. A subagent's or a native
/// schedule's mark is left, its id being no spec's.
pub(crate) fn forget_spec(dir: &std::path::Path, live: &std::collections::HashSet<String>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            link_format::daemon::warn!("reading held-schedule marks in {}: {err:#}", dir.display());
            return;
        }
    };
    for entry in entries {
        let at = match entry {
            Ok(entry) => entry.path(),
            Err(err) => {
                link_format::daemon::warn!("a held-schedule mark in {}: {err:#}", dir.display());
                continue;
            }
        };
        if let Some(told) = read_told(&at)
            && told.schedule.starts_with("spec:")
            && !live.contains(&told.schedule)
        {
            // A mark that can't be cleaned is left with a warning, not a
            // failed publish; already gone (NotFound) counts as removed.
            match std::fs::remove_file(&at) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => link_format::daemon::warn!(
                    "removing the held-schedule mark {}: {err:#}",
                    at.display()
                ),
            }
        }
    }
}

impl WayIn {
    /// Refuses `firing`, a schedule's, for now ([`Why::Held`]) where its
    /// answer can go nowhere; its owner told the first time, and again
    /// whenever the schedule's id or revision isn't the mark's.
    ///
    /// [`Why::Held`]: link_sandbox_binding::Why::Held
    pub(super) fn hold_unheard(&self, firing: &Firing) -> anyhow::Result<()> {
        let Some(schedule) = firing.from.strip_prefix("schedule:") else {
            return Ok(());
        };
        let name: String = schedule.bytes().map(|b| format!("{b:02x}")).collect();
        let mark = self.unheard.join(name);
        let Err(unheard) = self.heard(&firing.thread, &firing.answer) else {
            if mark.exists() {
                std::fs::remove_file(&mark).within(format!("removing {}", mark.display()))?;
            }
            return Ok(());
        };
        let now = firing.occurrence.as_ref().map(|occurrence| Told {
            schedule: occurrence.schedule.0.clone(),
            revision: occurrence.revision,
        });
        // No mark means never told; no occurrence to compare means its
        // shape says nothing new, so a schedule already told stays quiet.
        let fresh = match (read_told(&mark), &now) {
            (None, _) => true,
            (Some(was), Some(now)) => was.schedule != now.schedule || was.revision != now.revision,
            (Some(_), None) => false,
        };
        if fresh {
            let told = now.unwrap_or(Told {
                schedule: firing.from.clone(),
                revision: 0,
            });
            if let Err(err) = self.tell_once(
                &mark,
                || write_told(&self.unheard, &mark, &told),
                || self.tell_owner(&schedule_held(&firing.text, &unheard)),
            ) {
                link_format::daemon::warn!("telling the owner a schedule is held: {err:#}");
            }
        }
        Err(link_sandbox_binding::Failure::new(
            link_sandbox_binding::Why::Held,
            format!("nobody would hear its answer: {unheard:#}"),
        )
        .into())
    }

    /// Tells the owner by `tell`, `mark` kept first that they were told, and
    /// taken back where they couldn't be, so they're told later.
    pub(super) fn tell_marked(
        &self,
        mark: &std::path::Path,
        tell: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let kept = || {
            link_files::create_private_dir(&self.unheard)?;
            keep(mark, true)
        };
        self.tell_once(mark, kept, tell)
    }

    /// [`Self::tell_marked`], `mark` written by `kept`.
    fn tell_once(
        &self,
        mark: &std::path::Path,
        kept: impl FnOnce() -> anyhow::Result<()>,
        tell: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        kept()?;
        tell().map_err(|err| match keep(mark, false) {
            Ok(()) => err,
            Err(back) => err.context(format!("and it isn't tried again: {back:#}")),
        })
    }

    /// Whether an answer of conversation `thread` that goes where `to` says
    /// can go there, as its connection says now; why not, where it can't.
    fn heard(&self, thread: &str, to: &AnswerTo) -> anyhow::Result<()> {
        let chat = match to {
            AnswerTo::Nowhere | AnswerTo::Thread(_) => return Ok(()),
            AnswerTo::Chat => thread,
            AnswerTo::OwnerThread(destination) => destination,
            AnswerTo::Connection(connection) => {
                if [crate::chat::TERMINAL, crate::chat::CONNECTION].contains(&connection.as_str()) {
                    return Ok(());
                }
                let (program, request) = self.carried(connection)?;
                anyhow::ensure!(
                    !super::asking::owner_chats(program, request)?.is_empty(),
                    "{connection} has no direct chat of the owner's"
                );
                return Ok(());
            }
        };
        match chat.split_once(':') {
            Some((connection, _)) if !crate::chat::is_chat(chat) => {
                self.carried(connection)?;
                // Empty, it sends nothing and says whether it would.
                self.deliver(chat, "")
            }
            _ => Ok(()),
        }
    }

    fn carried(
        &self,
        connection: &str,
    ) -> anyhow::Result<&(PathBuf, link_connection_contract::Bridge)> {
        self.connections.get(connection).within(format!(
            "{} isn't connected",
            link_format::clean(connection)
        ))
    }
}
