//! A run of rclone that can write in one folder and nowhere else. rclone
//! opens each file by its path and has no option that keeps it from going
//! through a folder that is a link, so on a drive others write to, one
//! swapped in after Link looked would lead it anywhere this user may
//! write. The system holds the run instead, by the folder itself, which
//! Link opened and never through a link: with Landlock on Linux (5.13 and
//! newer), and with Seatbelt on macOS. A write a link leads out of that
//! folder is refused, whenever the link came.

use std::path::Path;
use std::process::Command;

use link_files::nofollow::Dir;

/// `program`, which can make, change and remove files only in `folder`,
/// and write to devices such as `/dev/null`. It reads what this user may.
pub(super) fn command(program: &Path, folder: &Dir) -> anyhow::Result<Command> {
    #[cfg(target_os = "linux")]
    return linux::command(program, folder);
    #[cfg(target_os = "macos")]
    return macos::command(program, folder);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;

    use link_format::{WithinExt, sentence};

    use super::*;

    /// Landlock's rights to a file: writing it (ABI 1), truncating it (3).
    const WRITE_FILE: u64 = 1 << 1;
    const TRUNCATE: u64 = 1 << 14;
    /// Its rights in a folder: removing a folder and a file, and making
    /// each kind of thing (ABI 1), `1 << 4` to `1 << 12`.
    const REMOVE_AND_MAKE: u64 = (1 << 13) - (1 << 4);
    /// And moving one from folder to folder (ABI 2).
    const REFER: u64 = 1 << 13;

    /// `LANDLOCK_CREATE_RULESET_VERSION`: asks for the version alone.
    const VERSION: u32 = 1;
    /// `LANDLOCK_RULE_PATH_BENEATH`: a rule about a folder and all in it.
    const PATH_BENEATH: u32 = 1;

    #[repr(C, packed)]
    struct PathBeneath {
        allowed_access: u64,
        parent_fd: i32,
    }

    pub fn command(program: &Path, folder: &Dir) -> anyhow::Result<Command> {
        let mut command = link_secretive::process::command(program);
        let holding = || "holding rclone to the bucket's folder";
        let Some(rules) = rules(folder).within(holding())? else {
            return Ok(command);
        };
        // SAFETY: between fork and exec it makes two system calls, with a
        // descriptor the closure owns, and allocates nothing.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                    || libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0u32) != 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(command)
    }

    /// What lets a program write in `folder` and in devices alone: none
    /// where the system has no Landlock, which is said, once.
    fn rules(folder: &Dir) -> io::Result<Option<OwnedFd>> {
        // SAFETY: asked for its version, it's given no pointer.
        let version = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<u8>(),
                0usize,
                VERSION,
            )
        };
        if version < 1 {
            let err = io::Error::last_os_error();
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                crate::said::warn(
                    sentence!(
                        "This system has no Landlock, so a link someone puts on the drive while files are sent or deleted could lead outside it."
                    ),
                    &err.into(),
                );
            });
            return Ok(None);
        }
        let mut file = WRITE_FILE;
        let mut all = WRITE_FILE | REMOVE_AND_MAKE;
        if version >= 2 {
            all |= REFER;
        }
        if version >= 3 {
            file |= TRUNCATE;
            all |= TRUNCATE;
        }
        // SAFETY: the attribute is its first field alone, of the size given.
        let made = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                &all as *const u64,
                std::mem::size_of::<u64>(),
                0u32,
            )
        };
        if made < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a new descriptor, which nothing else owns.
        let rules = unsafe { OwnedFd::from_raw_fd(made as i32) };
        allow(&rules, folder.as_fd(), all)?;
        allow(&rules, std::fs::File::open("/dev")?.as_fd(), file)?;
        Ok(Some(rules))
    }

    /// Adds to `rules` the `rights` in the folder `at`, and all it holds.
    fn allow(rules: &OwnedFd, at: BorrowedFd, rights: u64) -> io::Result<()> {
        let rule = PathBeneath {
            allowed_access: rights,
            parent_fd: at.as_raw_fd(),
        };
        // SAFETY: two open descriptors, and the rule laid out as asked.
        let added = unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                rules.as_raw_fd(),
                PATH_BENEATH,
                &rule as *const PathBeneath,
                0u32,
            )
        };
        match added {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::os::fd::{AsFd, AsRawFd};
    use std::os::unix::ffi::OsStrExt;

    use link_format::WithinExt;

    use super::*;

    /// What runs a program under a Seatbelt profile, in its own place.
    const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

    /// Every write refused but in the folder and in devices. Seatbelt
    /// judges where a path really leads, links followed.
    const PROFILE: &str = "(version 1)(allow default)(deny file-write*)\
        (allow file-write* (subpath (param \"FOLDER\")) (subpath \"/dev\"))";

    pub fn command(program: &Path, folder: &Dir) -> anyhow::Result<Command> {
        let mut at = [0u8; libc::PATH_MAX as usize];
        // SAFETY: an open descriptor, and room for the longest path.
        let named =
            unsafe { libc::fcntl(folder.as_fd().as_raw_fd(), libc::F_GETPATH, at.as_mut_ptr()) };
        if named != 0 {
            return Err(std::io::Error::last_os_error())
                .within("asking where the bucket's folder is");
        }
        let at = std::ffi::CStr::from_bytes_until_nul(&at)
            .within("asking where the bucket's folder is")?;
        let mut given = std::ffi::OsString::from("FOLDER=");
        given.push(std::ffi::OsStr::from_bytes(at.to_bytes()));
        let mut command = link_secretive::process::command(Path::new(SANDBOX_EXEC));
        command.args(["-p", PROFILE, "-D"]).arg(given).arg(program);
        Ok(command)
    }
}
