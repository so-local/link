//! A whole team's move to or from a box, as far as it got:
//! `~/.lnk/safe/agents/transfers/moving/teams/<team id>.toml`, one journal
//! for the team holding each member's own move, so a move cut off is
//! finished or taken back for every member together.

use link_format::WithinExt;
use serde::{Deserialize, Serialize};

use super::super::journal::{End, Journal, Step, Unfinished};
use super::super::sending::Source;

/// A whole team's move to or from one of your boxes, as far as it got.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TeamJournal {
    /// The team's name.
    pub(crate) team: String,
    /// The team's ID.
    pub(crate) team_id: String,
    /// The team's own stream's move.
    pub(crate) move_id: String,
    pub(crate) from: End,
    pub(crate) to: End,
    #[serde(default)]
    pub(crate) no_start: bool,
    pub(crate) step: Step,
    /// The team's file as it left where it was.
    pub(crate) file: String,
    /// Each member's own move, as one agent's move notes it.
    #[serde(default, rename = "member")]
    pub(crate) members: Vec<Journal>,
}

link_files::specification!(TeamJournal, include_str!("../journal/teams.schema.toml"));

/// Each whole team's move under way, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<TeamJournal>()
}

impl TeamJournal {
    pub(super) fn dir() -> std::path::PathBuf {
        link_files::layout::Hidden::Moving.path().join("teams")
    }

    pub(super) fn path(team_id: &str) -> std::path::PathBuf {
        Self::dir().join(format!("{team_id}.toml"))
    }

    /// Team `team_id`'s, if a move left one. One that can't be read
    /// refuses, never taken for none.
    pub(super) fn load(team_id: &str) -> anyhow::Result<Option<Self>> {
        let path = Self::path(team_id);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(
                link_files::saved::parse::<Self>(&text)
                    .within(format!("reading {}", path.display()))?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).within(format!("reading {}", path.display())),
        }
    }

    /// Every one a move left.
    pub(super) fn every() -> anyhow::Result<Vec<Self>> {
        let entries = match std::fs::read_dir(Self::dir()) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).within(format!("reading {}", Self::dir().display())),
        };
        let mut every = Vec::new();
        for entry in entries {
            let path = entry?.path();
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".toml"))
            else {
                continue;
            };
            if let Some(journal) = Self::load(id)? {
                every.push(journal);
            }
        }
        Ok(every)
    }

    pub(super) fn save(&self) -> anyhow::Result<()> {
        link_files::create_private_dir(&Self::dir())?;
        link_files::write_private(
            &Self::path(&self.team_id),
            link_files::saved::print(self)?.as_bytes(),
        )
        .within("noting how far the team's move got")
    }

    /// Step `step` reached by the whole team, noted before what comes
    /// after it.
    pub(super) fn reached(&mut self, step: Step) -> anyhow::Result<()> {
        self.step = step;
        for member in &mut self.members {
            member.step = step;
        }
        self.save()
    }

    pub(super) fn remove(&self) {
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&Self::path(&self.team_id)),
            std::fs::remove_file(Self::path(&self.team_id)),
        );
    }

    /// Where the team's own stream goes from and to, as a machine names
    /// it.
    pub(super) fn ends(&self) -> (Option<String>, Option<String>) {
        (machine_of(&self.from), machine_of(&self.to))
    }

    pub(super) fn source_of(&self, member: &Journal) -> Source {
        Source::Machine(machine_of(&member.from), member.move_id.clone())
    }
}

/// A box's name, or none for this computer.
pub(super) fn machine_of(end: &End) -> Option<String> {
    match end {
        End::Box(name) => Some(name.clone()),
        _ => None,
    }
}

/// Each member's own move, of every whole team's move to or from a box not
/// over yet.
pub(crate) fn members_moving() -> anyhow::Result<Vec<Journal>> {
    Ok(TeamJournal::every()?
        .into_iter()
        .flat_map(|journal| journal.members)
        .collect())
}

/// Whether agent `id` is a member of a whole team's move to or from a box
/// that has it paused or switching.
pub(crate) fn switching(id: &str) -> anyhow::Result<bool> {
    Ok(TeamJournal::every()?.iter().any(|journal| {
        matches!(journal.step, Step::Paused | Step::Switched | Step::Starting)
            && journal.members.iter().any(|m| m.id == id)
    }))
}

/// The whole team's move that keeps member `id` from running here, if one
/// does.
pub(crate) fn unfinished(id: &str) -> anyhow::Result<Option<Unfinished>> {
    Ok(TeamJournal::every()?
        .iter()
        .flat_map(|journal| &journal.members)
        .filter(|member| member.id == id)
        .find_map(Journal::unfinished))
}

/// Whether agent `id` is a member of a whole team's move not over yet.
pub(crate) fn under_way(id: &str) -> anyhow::Result<bool> {
    Ok(TeamJournal::every()?
        .iter()
        .any(|journal| journal.members.iter().any(|m| m.id == id)))
}

/// Whether a whole team's move holds agent `id` as its member's move
/// `move_id`: that move's own start of it, or its take-back's, is let
/// through while the team's move holds its lock.
pub(crate) fn holds(id: &str, move_id: &str) -> anyhow::Result<bool> {
    Ok(TeamJournal::every()?.iter().any(|journal| {
        journal
            .members
            .iter()
            .any(|m| m.id == id && m.move_id == move_id)
    }))
}

/// Whole team `team_id`'s move lock, held while it lives; none while
/// another move or recovery of the team holds it.
pub(crate) fn try_team_lock(
    team_id: &str,
) -> anyhow::Result<Option<super::super::lock::MovingLock>> {
    super::super::lock::try_lock_in(&TeamJournal::dir(), team_id)
}
