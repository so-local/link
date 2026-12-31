//! Whose umask a program makes things under. Link's own programs make
//! nothing a group or anyone else may write, as Link's trust check asks of
//! what it reads; a person's or an agent's program, a shell or a build or
//! git, keeps the umask Link was started with.

use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

/// The bits Link's own programs never give: group and others writing.
const OTHERS_WRITE: libc::mode_t = 0o022;

/// The umask this process was started with.
static PERSONS: OnceLock<libc::mode_t> = OnceLock::new();

/// Adds [`OTHERS_WRITE`] to this process's umask, keeping what it was.
pub(super) fn tighten() {
    PERSONS.get_or_init(|| {
        // SAFETY: umask can't fail, and only swaps this process's mask.
        unsafe {
            let was = libc::umask(OTHERS_WRITE);
            libc::umask(was | OTHERS_WRITE);
            was
        }
    });
}

/// Starts `command` under the umask this process was started with.
pub fn persons(command: &mut Command) -> &mut Command {
    if let Some(&was) = PERSONS.get()
        && was & OTHERS_WRITE != OTHERS_WRITE
    {
        // SAFETY: umask is async-signal-safe, as pre_exec needs.
        unsafe {
            command.pre_exec(move || {
                libc::umask(was);
                Ok(())
            });
        }
    }
    command
}

/// [`persons`] for a `command` that runs one of Link's programs, `lnk` or a
/// `lnk-<module>`: it tightens its own, and hands the person's on.
pub(super) fn persons_for_links(command: &mut Command) {
    let links = Path::new(command.get_program())
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name == "lnk" || name.starts_with("lnk-"));
    if links {
        persons(command);
    }
}
