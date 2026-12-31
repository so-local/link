//! A sandbox run's own folder in the system's temporary folder: where its
//! proxy's sockets are, their paths short. Named for this installation, so
//! an uninstall finds what a run that was killed left there, and never
//! another installation's.

use std::path::{Path, PathBuf};

/// What a run's folder is named with, before its installation and its own
/// part.
const NAMED: &str = "lnk-sandbox-";
/// The hex characters that name the installation.
const INSTALLATION: usize = 8;
/// The hex characters of a run's own, 96 bits: nobody can guess them.
const OWN: usize = 24;
/// What the folder of a run's own `/etc` files ends with, beside its own.
pub const ETC: &str = "etc";
/// What the name of a socket in a run's folder ends with.
const SOCKET: &str = "sock";

/// What this installation's run folders begin with.
fn prefix() -> anyhow::Result<String> {
    let installation = crate::try_installation_dir()?;
    let named = link_digest::sha256(installation.as_os_str().as_encoded_bytes());
    Ok(format!("{NAMED}{}", &named[..INSTALLATION]))
}

/// A folder for one run, under a name that no other user can guess and
/// make first. Not made here: the run makes it as it starts, only this
/// user's.
pub fn new() -> anyhow::Result<PathBuf> {
    let own = crate::random_token()?;
    Ok(std::env::temp_dir().join(format!("{}{}", prefix()?, &own[..OWN])))
}

/// This installation's run folders that are there, this user's own.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// Of runs that were killed: each run takes its own away as it ends.
    pub ended: Vec<PathBuf>,
    /// Of runs that go on: a socket there answers.
    pub running: Vec<PathBuf>,
}

/// The run folders [`new`] named that are still there.
pub fn left() -> anyhow::Result<Left> {
    let mut temporary = vec![std::env::temp_dir()];
    // A service's runs, or another terminal's, may have had no TMPDIR.
    if temporary[0] != Path::new("/tmp") {
        temporary.push("/tmp".into());
    }
    left_in(&temporary, &prefix()?)
}

fn left_in(temporary: &[PathBuf], prefix: &str) -> anyhow::Result<Left> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid can't fail.
    let me = unsafe { libc::geteuid() };
    let mut found = Vec::new();
    for folder in temporary {
        let entries = match std::fs::read_dir(folder) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let own = name.to_str().and_then(|name| name.strip_prefix(prefix));
            let own = own.map(|own| own.strip_suffix(&format!(".{ETC}")).unwrap_or(own));
            let ours = own
                .is_some_and(|own| own.len() == OWN && own.bytes().all(|b| b.is_ascii_hexdigit()));
            if !ours {
                continue;
            }
            match entry.path().symlink_metadata() {
                Ok(at) if at.is_dir() && at.uid() == me => found.push(entry.path()),
                Ok(_) => {}
                // Its run ended as this looked.
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
    }
    found.sort();
    found.dedup();
    let mut left = Left::default();
    for folder in found {
        // The one of its `/etc` files is as its sockets' beside it.
        match answers(&folder.with_extension(""))? {
            true => left.running.push(folder),
            false => left.ended.push(folder),
        }
    }
    Ok(left)
}

/// Whether a socket in `folder` answers: its run goes on. One that a killed
/// run left refuses.
fn answers(folder: &Path) -> anyhow::Result<bool> {
    let entries = match std::fs::read_dir(folder) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        entries => entries?,
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|ends| ends == SOCKET)
            && std::os::unix::net::UnixStream::connect(&path).is_ok()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only this installation's folders are found, never another's, a link
    /// or a name that only looks like one.
    #[test]
    fn only_this_installations_run_folders_are_found() {
        let temporary = link_test_kit::TempDir::new("run-folders");
        let own = "0123456789abcdef01234567";
        let ours = temporary.join(format!("lnk-sandbox-aaaaaaaa{own}"));
        std::fs::create_dir(&ours).unwrap();
        std::fs::write(ours.join("proxy.sock"), "").unwrap();
        let etc = ours.with_extension(ETC);
        std::fs::create_dir(&etc).unwrap();
        for other in [
            format!("lnk-sandbox-bbbbbbbb{own}"),
            format!("lnk-sandbox-aaaaaaaa{own}-mine"),
            "lnk-sandbox-aaaaaaaanotes".into(),
        ] {
            std::fs::create_dir(temporary.join(other)).unwrap();
        }
        let link = temporary.join(format!("lnk-sandbox-aaaaaaaa{}", own.replace('0', "f")));
        std::os::unix::fs::symlink(&ours, link).unwrap();
        let looked = [temporary.path().to_path_buf(), temporary.join("none")];
        let left = left_in(&looked, "lnk-sandbox-aaaaaaaa").unwrap();
        assert_eq!(left.ended, [ours, etc]);
        assert!(left.running.is_empty(), "{left:?}");
    }

    /// A run that goes on, in another terminal, keeps both its folders:
    /// taking them ends what it reaches.
    #[test]
    fn a_run_that_goes_on_is_told_apart() {
        let temporary = link_test_kit::TempDir::new("run-going");
        let folder = temporary.join("lnk-sandbox-aaaaaaaa0123456789abcdef01234567");
        let etc = folder.with_extension(ETC);
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir(&etc).unwrap();
        let look = || left_in(&[temporary.path().into()], "lnk-sandbox-aaaaaaaa").unwrap();
        let listening = std::os::unix::net::UnixListener::bind(folder.join("out.sock")).unwrap();
        let left = look();
        assert_eq!(left.running, [folder.clone(), etc.clone()]);
        assert!(left.ended.is_empty(), "{left:?}");
        // Killed: its socket is there, and nothing answers.
        drop(listening);
        assert_eq!(look().ended, [folder, etc]);
    }

    /// A run's folder is one its installation finds again.
    #[test]
    fn a_new_run_folder_is_this_installations() {
        let folder = new().unwrap();
        let name = folder.file_name().unwrap().to_str().unwrap();
        let own = name.strip_prefix(&prefix().unwrap()).unwrap();
        assert_eq!(own.len(), OWN);
        assert_ne!(folder, new().unwrap());
    }
}
