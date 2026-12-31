//! A move's hold on an agent, on the machine it leaves:
//! `~/.lnk/safe/agents/transfers/moving/<id>.claim`, beside the journals
//! of moves this machine runs, holding the ID of the one move whose
//! switch has the agent. `lnk agent pause --move <id>` takes it, and
//! `pause`, `state-send`, `left` and `resume` of any other move are
//! refused while it's held, so two computers moving one agent at once
//! never both switch it: the second is refused at its pause, and its
//! take-back never starts the agent the first is switching. `resume` and
//! `left` of its own move let go of it, and so does any start of the
//! agent here, which ends a pause.

use std::path::{Path, PathBuf};

use anyhow::anyhow;
use link_format::WithinExt;

/// Where agent `id`'s hold is kept.
pub(super) fn path(id: &str) -> PathBuf {
    link_files::layout::Hidden::Moving
        .path()
        .join(format!("{id}.claim"))
}

/// The move holding the agent at hold `path`, if one does. A hold that
/// names no move is still one, no move's own, so only a start ends it.
fn held(path: &Path) -> anyhow::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(text) => Ok(Some(String::from_utf8_lossy(&text).trim().to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).within(format!("reading {}", path.display())),
    }
}

/// The move that holds agent `id` here, if one does.
pub(crate) fn holder(id: &str) -> anyhow::Result<Option<String>> {
    held(&path(id))
}

/// An error unless agent `name` (`id`) is held here by no move, or by
/// `move_id`'s.
pub(crate) fn check(id: &str, name: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    check_at(&path(id), name, move_id)
}

fn check_at(path: &Path, name: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    match held(path)? {
        Some(holder) if Some(holder.as_str()) != move_id => Err(link_format::refused(anyhow!(
            "{name} is held here by another move ({holder}), from another lnk agent move: \
                 that move finishes or takes it back, or a start of {name} here ends it"
        ))),
        _ => Ok(()),
    }
}

/// Agent `name` (`id`) held here by move `move_id` (`lnk agent pause
/// --move`): taken once, by one move alone, whose caller holds the agent's
/// lock. With no move, only checked: held by none.
fn take(id: &str, name: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    if move_id.is_some() {
        link_files::create_private_dir(&link_files::layout::Hidden::Moving.path())?;
    }
    take_at(&path(id), name, move_id)
}

/// How long a pause waits for a start or a wake of the agent to end.
const STARTS_END: std::time::Duration = super::sending::TURN_WAIT;

/// [`take`], under the agent's [`lock`].
pub(crate) fn hold(
    id: &str,
    name: &str,
    move_id: Option<&str>,
) -> anyhow::Result<Option<super::lock::MovingLock>> {
    let lock = lock(id, name, move_id)?;
    super::journal::check_whole(id, name)?;
    take(id, name, move_id)?;
    Ok(lock)
}

/// Agent `name`'s (`id`) lock for a step of move `move_id` here, once
/// whatever has it, a start or a wake of it, has ended: none for a move
/// from this computer, which holds it.
pub(crate) fn lock(
    id: &str,
    name: &str,
    move_id: Option<&str>,
) -> anyhow::Result<Option<super::lock::MovingLock>> {
    let held = waited(|| {
        if let Some(lock) = super::lock::try_moving_lock(id)? {
            return Ok(Some(Some(lock)));
        }
        let own = move_id.map_or(Ok(false), |by| super::journal::moves(id, by))?;
        Ok(own.then_some(None))
    })?;
    held.ok_or_else(|| super::lock::being_moved(name))
}

/// What `taken` takes, tried until it does or [`STARTS_END`] is over.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock, which nothing announces"
)]
fn waited<T>(taken: impl Fn() -> anyhow::Result<Option<T>>) -> anyhow::Result<Option<T>> {
    let asked = std::time::Instant::now();
    loop {
        let held = taken()?;
        if held.is_some() || asked.elapsed() > STARTS_END {
            return Ok(held);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// What a receive puts agent `id` in place here under, once no other does,
/// whichever computer's move holds the agent itself.
pub(crate) fn landing(id: &str) -> anyhow::Result<super::lock::MovingLock> {
    let dir = link_files::layout::Hidden::Moving.path();
    let landing = format!("{id}.landing");
    let held = waited(|| super::lock::try_lock_in(&dir, &landing))?;
    held.within("it's still being put in place there")
}

fn take_at(path: &Path, name: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    let Some(move_id) = move_id else {
        return check_at(path, name, None);
    };
    link_agent_contract::moving::check_move_id(move_id)?;
    check_at(path, name, Some(move_id))?;
    // Whole or not at all, wherever this is cut.
    link_files::write_private(path, move_id.as_bytes())
        .within(format!("writing {}", path.display()))
}

/// Move `move_id`'s hold on agent `name` (`id`) let go of (`resume`,
/// `left`): an error, changing nothing, while another move holds it.
pub(crate) fn release(id: &str, name: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    release_at(&path(id), name, move_id)
}

fn release_at(path: &Path, name: &str, move_id: Option<&str>) -> anyhow::Result<()> {
    check_at(path, name, move_id)?;
    link_format::aside_unless_missing(path, std::fs::remove_file(path));
    Ok(())
}

/// Move `move_id` of agent `name` (`id`), run from this computer, taken
/// back: its hold here and its pause end with it, never another move's.
pub(super) fn taken_back(id: &str, name: &str, move_id: &str) -> anyhow::Result<()> {
    if holder(id)?.is_none_or(|by| by == move_id) {
        end(id);
        link_agent::bridge::unpause(name);
    }
    Ok(())
}

/// Whatever holds agent `id` here let go of: a start ends a pause.
pub(crate) fn end(id: &str) {
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&path(id)),
        std::fs::remove_file(path(id)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "0123456789abcdef0123456789abcdef";
    const TWO: &str = "fedcba9876543210fedcba9876543210";

    /// One move holds an agent: another's pause, send, left and resume
    /// are refused while it does, its own pass, and its resume lets go.
    #[test]
    fn one_move_holds_an_agent_at_a_time() {
        let fixture = link_test_kit::TempDir::new("claim-one");
        let path = fixture.canonicalize().unwrap().join("a1.claim");
        take_at(&path, "main", None).unwrap();
        take_at(&path, "main", Some(ONE)).unwrap();
        take_at(&path, "main", Some(ONE)).unwrap();
        let refused = take_at(&path, "main", Some(TWO)).unwrap_err();
        assert!(format!("{refused:#}").contains(ONE), "{refused:#}");
        assert!(take_at(&path, "main", None).is_err());
        assert!(check_at(&path, "main", Some(TWO)).is_err());
        assert!(release_at(&path, "main", Some(TWO)).is_err());
        assert!(path.exists());
        check_at(&path, "main", Some(ONE)).unwrap();
        release_at(&path, "main", Some(ONE)).unwrap();
        take_at(&path, "main", Some(TWO)).unwrap();
        // One naming no move is refused, never taken for none.
        std::fs::write(&path, "not a move").unwrap();
        assert!(check_at(&path, "main", None).is_err());
        assert!(take_at(&path, "main", Some(TWO)).is_err());
    }
}
