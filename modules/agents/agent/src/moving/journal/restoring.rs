//! A restore's mark in its agent's journal (`lnk agent restore`): made
//! before anything of the agent is put here, gone once all of it is. One
//! cut short leaves it, so nothing runs, moves or backs up an agent half
//! put back, and the same restore run again goes on with it. A move that
//! puts an agent in place here marks it the same way.

use anyhow::anyhow;
use serde::{Deserialize, Serialize};

use super::Journals;

/// What a restore puts back.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Restore {
    /// An agent that wasn't here: its files and its state.
    Agent,
    /// The state of one that is.
    State,
}

/// The restore of agent `id` here that hasn't finished, if one hasn't.
pub(crate) fn restoring(id: &str) -> anyhow::Result<Option<Restore>> {
    Ok(Journals::load(id)?.restoring)
}

/// Agent `id`'s restore begun, or over.
pub(crate) fn note_restore(id: &str, restore: Option<Restore>) -> anyhow::Result<()> {
    let mut journals = Journals::load(id)?;
    journals.restoring = restore;
    // What a restore puts back was gone from here, whatever had come.
    if restore == Some(Restore::Agent) {
        journals.arriving = None;
    }
    journals.save(id)
}

/// Agent `id`'s arrival here by a move begun, before anything of it is put
/// in place, or over: the ID of that move.
pub(crate) fn note_arrival(id: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    let mut journals = Journals::load(id)?;
    if journals.arriving.as_deref() == move_id {
        return Ok(());
    }
    journals.arriving = move_id.map(str::to_string);
    journals.save(id)
}

/// Move `move_id` is over: where agent `id` isn't here, its copy removed by
/// a leave cut just before its end, that move's arrival and hold go too.
pub(crate) fn gone_with(id: &str, move_id: &str) -> anyhow::Result<()> {
    for name in link_agent::settings::names()? {
        if link_agent::settings::Settings::load(&name)?.agent_id() == Some(id) {
            return Ok(());
        }
    }
    if Journals::load(id)?.arriving.as_deref() == Some(move_id) {
        note_arrival(id, None)?;
    }
    if crate::moving::claim::holder(id)?.as_deref() == Some(move_id) {
        crate::moving::claim::end(id);
    }
    Ok(())
}

/// Whether a move is still putting agent `id` in place here, or was cut as
/// it did.
pub(crate) fn arriving(id: &str) -> anyhow::Result<bool> {
    Ok(Journals::load(id)?.arriving.is_some())
}

/// Whether agent `id` only half arrived here by a move from another
/// computer: one of this computer's own is ended by its journal.
pub(crate) fn half_arrived(id: &str) -> anyhow::Result<bool> {
    match Journals::load(id)?.arriving {
        Some(move_id) => Ok(!super::moves(id, &move_id)?),
        None => Ok(false),
    }
}

/// Refused while a restore of agent `name` (`id`), or its arrival here,
/// hasn't finished.
pub(crate) fn check_whole(id: &str, name: &str) -> anyhow::Result<()> {
    if restoring(id)?.is_some() {
        return Err(half_restored(name));
    }
    match half_arrived(id)? {
        true => Err(not_arrived(name)),
        false => Ok(()),
    }
}

/// Why nothing is done with agent `name` until the move that brings it ends.
pub(crate) fn not_arrived(name: &str) -> anyhow::Error {
    link_format::refused(anyhow!(
        "{name}'s move here didn't finish, so not all of it is here: lnk agent start --agent \
         {name} on the computer that moved it finishes the move or takes it back. If that \
         computer is lost, lnk agent delete {name} here removes what came"
    ))
}

/// Why nothing is done with agent `name` until its restore is run again.
pub(crate) fn half_restored(name: &str) -> anyhow::Error {
    link_format::refused(anyhow!(
        "{name}'s restore didn't finish, so not all of it is here: lnk agent restore {name} goes \
         on with it"
    ))
}
