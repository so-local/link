//! A user with no systemd to ask: none of their own, or none on the
//! machine at all.

use super::{listens, runtime_dir};

/// Whether systemd's error says this user has no systemd of their own
/// (over SSH, in WSL or a container), or this machine has none at all
/// ([`no_systemctl`]): its services run detached then
/// ([`start_detached`]).
pub(super) fn no_user_systemd(err: &anyhow::Error) -> bool {
    no_systemctl(err) || format!("{err:#}").contains("Failed to connect to bus")
}

/// Whether `systemctl` couldn't be run for not being there, and no
/// systemd of this user's listens ([`listens`]), as in a plain container.
/// Where one does, a short `PATH` hides it: that stays an error.
pub(super) fn no_systemctl(err: &anyhow::Error) -> bool {
    not_found(err) && !listens(&runtime_dir())
}

fn not_found(err: &anyhow::Error) -> bool {
    err.downcast_ref::<std::io::Error>()
        .is_some_and(|why| why.kind() == std::io::ErrorKind::NotFound)
}

/// `done`, what a `systemctl` call came to, saying why one that couldn't
/// be run is a failure where systemd listens.
pub(super) fn named(done: anyhow::Result<()>) -> anyhow::Result<()> {
    match done {
        Err(err) if not_found(&err) && listens(&runtime_dir()) => {
            Err(err.context("systemd runs here, but systemctl isn't on the PATH"))
        }
        done => done,
    }
}

/// `done`, for a change that leaves nothing to do where this user has no
/// systemd ([`no_user_systemd`]): logged there, never said.
pub(super) fn unless_no_systemd(done: anyhow::Result<()>) -> anyhow::Result<()> {
    match done {
        Err(err) if no_user_systemd(&err) => {
            link_format::daemon::debug!("{err:#}");
            Ok(())
        }
        done => done,
    }
}
