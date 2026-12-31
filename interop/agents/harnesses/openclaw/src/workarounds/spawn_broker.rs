//! Where OpenClaw's spawn broker makes its socket on a Mac. OpenClaw
//! 2026.12.18 starts every program through a broker, which listens on a
//! socket in a folder of its own, `oc-br-<random>`, in the temporary
//! folder (`TMPDIR`). Where the socket's path would be too long for macOS
//! it takes `/tmp/oc-br-<random>` instead, with no variable to name
//! another. Link's `TMPDIR` for a harness is in its home, always too long
//! for it, and Link's sandbox on a Mac lets OpenClaw write in `/tmp` only
//! under its own name, so the broker never starts, and neither does a
//! turn.
//!
//! The adapter gives OpenClaw's processes a short `TMPDIR` the sandbox
//! already allows, `/tmp/openclaw-<uid>-<its home's digest>`, readable by
//! its user alone ([`prepare`]), and removes it once the gateway stops
//! ([`clear`]) and as OpenClaw is uninstalled ([`clear_all`]). The sandbox stays as it is.
//!
//! Only on a Mac: on Linux the sandbox has a `/tmp` of its own. It goes
//! once OpenClaw names its broker's folder as its other temporary ones,
//! or lets a variable name it (the upstream report is not yet filed).

use link_format::{Foreign, Report, sentence};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

/// What `spawn_broker.toml` says.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Constants {
    root: PathBuf,
    prefix: String,
    digest: usize,
    broker: String,
    broker_random: usize,
    socket: String,
    longest: usize,
}

fn constants() -> &'static Constants {
    static CONSTANTS: OnceLock<Constants> = OnceLock::new();
    CONSTANTS.get_or_init(|| {
        toml::from_str(include_str!("spawn_broker.toml")).expect("the spawn broker's TOML")
    })
}

/// Whether OpenClaw's broker makes its socket in `folder`, by its own
/// measure, rather than in `/tmp` itself.
fn fits(folder: &Path) -> bool {
    let c = constants();
    let broker = format!("{}{}", c.broker, "0".repeat(c.broker_random));
    let socket = folder.join(broker).join(&c.socket);
    socket.as_os_str().len() <= c.longest
}

/// The short temporary folder of the OpenClaw whose home is `home`.
fn folder(home: &Path) -> PathBuf {
    let c = constants();
    let digest = link_digest::sha256(home.as_os_str().as_encoded_bytes());
    c.root.join(format!("{}{}", prefix(), &digest[..c.digest]))
}

/// What every one of this user's short temporary folders' names starts
/// with, before its home's digest.
fn prefix() -> String {
    // SAFETY: getuid only reads this process's user.
    let uid = unsafe { libc::getuid() };
    format!("{}-{uid}-", constants().prefix)
}

/// `command`, one of OpenClaw's programs, with a temporary folder its
/// broker's socket fits in: only on a Mac.
pub(crate) fn prepare(command: &mut Command) {
    if cfg!(target_os = "macos") {
        prepare_in(command, &folder(&link_files::home_dir()));
    }
}

/// [`prepare`], with `folder` made first. Where it can't be made, the
/// command is as it was, and why is said beside OpenClaw's own lines.
fn prepare_in(command: &mut Command, folder: &Path) {
    debug_assert!(fits(folder), "{} is too long", folder.display());
    match link_files::create_private_dir(folder) {
        Ok(()) => {
            command.env("TMPDIR", folder);
        }
        Err(err) => link_format::aside(
            Report::warning(sentence!(
                "OpenClaw has no short temporary folder, so it may not start its programs."
            ))
            .why(sentence!(
                "Making {} failed: {}.",
                folder.display().to_string(),
                Foreign::new(&err.to_string())
            )),
        ),
    }
}

/// Removes the short temporary folder, once nothing of OpenClaw's runs:
/// only on a Mac.
pub(crate) fn clear() {
    if cfg!(target_os = "macos") {
        clear_in(&folder(&link_files::home_dir()));
    }
}

/// Every home's short temporary folder, removed as OpenClaw is
/// uninstalled: a `configure` with no start after it, a kill or a deleted
/// agent leaves its own. Only on a Mac.
pub(crate) fn clear_all() -> std::io::Result<()> {
    match cfg!(target_os = "macos") {
        true => clear_all_in(&constants().root),
        false => Ok(()),
    }
}

/// [`clear_all`], of those in `root`: only names [`folder`] gives this user.
fn clear_all_in(root: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_ours) {
            clear_in(&entry.path());
        }
    }
    Ok(())
}

/// Whether [`folder`] names a home's `name`, for this user.
fn is_ours(name: &str) -> bool {
    name.strip_prefix(&prefix()).is_some_and(|digest| {
        digest.len() == constants().digest
            && digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// [`clear`], of `folder`: one that's gone already is as wanted.
fn clear_in(folder: &Path) {
    match std::fs::remove_dir_all(folder) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => link_format::aside(
            Report::warning(sentence!(
                "OpenClaw's temporary folder, {}, is still there.",
                folder.display().to_string()
            ))
            .why(sentence!(
                "The system said: {}.",
                Foreign::new(&err.to_string())
            )),
        ),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// The broker's socket fits in the folder of any home, under the name
    /// the sandbox allows OpenClaw, and two homes share none. Link's own
    /// temporary folder for a harness never fits.
    #[test]
    fn its_folder_fits_the_socket_under_openclaw_s_name() {
        let home = Path::new("/Users/somebody/.lnk/data/agents/main/harnesses/openclaw");
        let own = folder(home);
        assert!(!fits(&home.join("tmp")));
        assert!(fits(&own), "{}", own.display());
        let c = constants();
        assert_eq!(own.parent(), Some(c.root.as_path()));
        let name = own.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(&format!("{}-", c.prefix)));
        assert_eq!(own, folder(home));
        assert_ne!(own, folder(&home.with_file_name("other")));
    }

    /// The command's temporary folder is one only its user reads, made
    /// again where it's there already, and gone once cleared.
    #[test]
    fn its_folder_is_made_private_and_cleared() {
        let home = link_test_kit::TempDir::short("broker");
        let own = home.join("t");
        for _ in 0..2 {
            let mut command = link_test_kit::env::command("node", &home);
            prepare_in(&mut command, &own);
            let set = command.get_envs().find(|(name, _)| *name == "TMPDIR");
            assert_eq!(set.and_then(|(_, dir)| dir), Some(own.as_os_str()));
        }
        let mode = std::fs::metadata(&own).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        std::fs::create_dir(own.join("oc-br-left")).unwrap();
        clear_in(&own);
        assert!(!own.exists());
        clear_in(&own);
    }

    /// An uninstall removes every home's folder, and no other name: not
    /// OpenClaw's own, another user's or one that only starts the same.
    #[test]
    fn an_uninstall_clears_every_home_s_folder_and_nothing_else() {
        let root = link_test_kit::TempDir::new("broker-all");
        let named = |home: &str| {
            let own = folder(Path::new(home));
            own.file_name().unwrap().to_str().unwrap().to_owned()
        };
        let (one, two) = (named("/Users/a/one"), named("/Users/a/two"));
        let others = [
            "openclaw".to_string(),
            "openclaw-4294967294-0123456789ab".to_string(),
            format!("{one}x"),
            format!("{}notes-of-mine", prefix()),
        ];
        for name in others.iter().chain([&one, &two]) {
            std::fs::create_dir(root.join(name)).unwrap();
        }
        clear_all_in(&root).unwrap();
        assert!(!root.join(one).exists() && !root.join(two).exists());
        for name in &others {
            assert!(root.join(name).exists(), "{name}");
        }
    }
}
