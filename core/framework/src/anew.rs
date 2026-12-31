//! A program of Link's that runs on by itself, once an upgrade puts
//! another in its place: it starts anew as that one when it can, so its
//! owner has nothing to start again.

use std::path::{Path, PathBuf};

/// The program this process runs, and the file it was as it started.
pub struct Program {
    path: PathBuf,
    file: Option<File>,
}

/// One file, told from another put at its path.
type File = (u64, u64);

impl Program {
    /// This process's own, asked as it starts: later its path may be
    /// another program's.
    pub fn here() -> std::io::Result<Self> {
        let path = link_secretive::process::program()?;
        Ok(Self {
            file: file(&path)?,
            path,
        })
    }

    /// Whether another program is at its path now. None there, removed or
    /// about to be put in place, is not another.
    pub fn replaced(&self) -> std::io::Result<bool> {
        Ok(file(&self.path)?.is_some_and(|now| Some(now) != self.file))
    }

    /// Becomes the program at its path, given what this process was: the
    /// same process to whoever started it. What it holds open closes, and
    /// what it started must have ended. What it was started with goes on
    /// with it, each secret on a pipe. Returns only why it couldn't.
    #[expect(
        clippy::disallowed_methods,
        reason = "the same program goes on with the arguments it was given"
    )]
    pub fn start(&self) -> std::io::Error {
        link_secretive::process::become_program(
            link_secretive::process::ours(&self.path)
                .args(std::env::args_os().skip(1))
                // Said of the program this was, by the `lnk` it came with.
                .env_remove(crate::matching::CORE)
                .env_remove(crate::modules::LNK_MODULES),
        )
    }
}

fn file(path: &Path) -> std::io::Result<Option<File>> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::metadata(path) {
        Ok(at) => Ok(Some((at.dev(), at.ino()))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_secretive::Secret;

    /// Set to the program it goes on as, in the copy of this test that
    /// does.
    const GOES_ON_AS: &str = "LNK_TEST_ANEW";

    /// What it was started with goes on with it, but a secret only on the
    /// pipe Link's own programs are handed theirs on: one in the new
    /// program's environment would be every program's it starts.
    #[test]
    fn a_secret_goes_on_with_it_and_never_in_its_environment() {
        if let Some(program) = std::env::var_os(GOES_ON_AS) {
            // Read with other threads running, it stays in the environment.
            assert!(Secret::from_env("MADE_UP_WORD").is_some());
            let program = Program {
                path: program.into(),
                file: None,
            };
            panic!("it didn't go on: {}", program.start());
        }
        let home = link_test_kit::TempDir::new("anew-secret");
        let program = home.join("new");
        link_test_kit::write_program(
            &program,
            "#!/bin/sh\nenv\necho \"handed:\"\ncat /dev/fd/60\n",
        )
        .unwrap();
        let named = "anew::tests::a_secret_goes_on_with_it_and_never_in_its_environment";
        let ran = link_test_kit::env::command(link_secretive::process::program().unwrap(), &home)
            .args(["--exact", named, "--nocapture"])
            .env(GOES_ON_AS, &program)
            .env("MADE_UP_WORD", "made-up-secret")
            .env("MADE_UP_PLACE", "a-setting")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout).into_owned();
        let (environment, handed) = said
            .split_once("handed:")
            .unwrap_or_else(|| panic!("the new program never ran: {ran:?}"));
        assert!(environment.contains("MADE_UP_PLACE=a-setting"));
        assert!(
            !environment.contains("made-up-secret"),
            "it's in its environment"
        );
        assert!(
            handed.contains("MADE_UP_WORD\0made-up-secret"),
            "it wasn't handed it: {}",
            String::from_utf8_lossy(&ran.stderr)
        );
    }

    /// Where the new program can't start, this one goes on, and what it
    /// would have been handed is open to nobody.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_start_that_fails_leaves_no_secret_open() {
        if std::env::var_os(GOES_ON_AS).is_some() {
            assert!(Secret::from_env("MADE_UP_WORD").is_some());
            let gone = Program {
                path: "/nowhere/made-up".into(),
                file: None,
            };
            let why = gone.start();
            assert_eq!(why.kind(), std::io::ErrorKind::NotFound, "{why}");
            let handed_on = std::fs::read_link("/proc/self/fd/60").unwrap();
            assert_eq!(handed_on, Path::new("/dev/null"));
            let flags = std::fs::read_to_string("/proc/self/fdinfo/60").unwrap();
            let flags = flags
                .lines()
                .find_map(|l| l.strip_prefix("flags:"))
                .unwrap();
            let flags = i32::from_str_radix(flags.trim(), 8).unwrap();
            assert_ne!(flags & libc::O_CLOEXEC, 0, "{flags:o}");
            return;
        }
        let home = link_test_kit::TempDir::new("anew-gone");
        let named = "anew::tests::a_start_that_fails_leaves_no_secret_open";
        let ran = link_test_kit::env::command(link_secretive::process::program().unwrap(), &home)
            .args(["--exact", named, "--nocapture"])
            .env(GOES_ON_AS, "nowhere")
            .env("MADE_UP_WORD", "made-up-secret")
            .output()
            .unwrap();
        assert!(ran.status.success(), "{ran:?}");
    }
}
