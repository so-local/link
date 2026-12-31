//! This process's limit of open files, raised for one that holds many.

use std::sync::OnceLock;

/// The most a Mac's limit takes.
const MAC_MOST: libc::rlim_t = 10240;

/// The limit before [`raise_open_files`].
static BEFORE: OnceLock<libc::rlimit> = OnceLock::new();

/// Raises this process's limit of open files to its hard limit, `most` at
/// the most. What it starts takes the limit as it is now, but where it's
/// given [`open_files_before`]. An error where the system refuses: the
/// limit stays as it was.
pub fn raise_open_files(most: libc::rlim_t) -> std::io::Result<()> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid rlimit for the call to fill.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let before = limit;
    let most = match cfg!(target_os = "macos") {
        true => most.min(MAC_MOST),
        false => most,
    };
    limit.rlim_cur = limit.rlim_max.min(most);
    if limit.rlim_cur <= before.rlim_cur {
        return Ok(());
    }
    // SAFETY: `limit` is a valid rlimit.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Raised twice, the first is what it had.
    BEFORE.get_or_init(|| before);
    Ok(())
}

/// The limit this process had before it was raised; none where it wasn't.
pub fn open_files_before() -> Option<libc::rlimit> {
    BEFORE.get().copied()
}
