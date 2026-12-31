//! A program of Link's own asked to end, by a signal: it ends its work, and
//! then itself.

use std::sync::atomic::{AtomicBool, Ordering};

static ENDING: AtomicBool = AtomicBool::new(false);

extern "C" fn asked(_: libc::c_int) {
    ENDING.store(true, Ordering::Relaxed);
}

/// Catches SIGTERM, SIGINT and SIGHUP from now, in this process alone: true
/// once one came.
pub(crate) fn catch() -> &'static AtomicBool {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: `asked` only stores an atomic.
        unsafe { libc::signal(signal, asked as *const () as libc::sighandler_t) };
    }
    &ENDING
}
