//! Where this process's program is, once another was put in its place.

use std::path::PathBuf;

/// This process's program, where it's installed: the one answer to "where
/// am I" for every program of Link's, to start itself again or find what's
/// beside it. Installing a module or an upgrade puts another file at that
/// path while this one runs, and Linux then names the path with a word
/// after it, where nothing is: this is still the path, and what's
/// installed there now.
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that asks the system"
)]
pub fn program() -> std::io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        use std::os::unix::fs::MetadataExt;
        if let Some(installed) = path.as_os_str().as_bytes().strip_suffix(b" (deleted)") {
            // One may really be named so: then it's the file that runs.
            let running = std::fs::metadata("/proc/self/exe")?;
            let named = std::fs::metadata(&path)
                .is_ok_and(|at| (at.dev(), at.ino()) == (running.dev(), running.ino()));
            if !named {
                return Ok(std::ffi::OsString::from_vec(installed.to_vec()).into());
            }
        }
    }
    Ok(path)
}
