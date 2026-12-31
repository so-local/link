//! A run's own folder for temporary files, on macOS. There the shared one
//! (`/var/folders/.../T`) holds every program's, so the sandbox closes it, and
//! a compiler that can't make a file fails. Linux gives each sandbox a `/tmp`
//! of its own.

use std::path::{Path, PathBuf};

use link_sandbox::spec::Resolved;

use link_sandbox::constants::{SCRATCH_PREFIX, SCRATCH_SUFFIX_VAR, STARTED_CHARS};

/// The folder, removed as this is dropped. macOS clears one left by a run that
/// was killed.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// `policy` with such a folder to write, on macOS.
    pub(crate) fn of(policy: &Resolved) -> anyhow::Result<Option<(Resolved, Self)>> {
        let Some(shared) = shared()? else {
            return Ok(None);
        };
        // Root's sandboxes write nothing among the system's folders.
        if link_sandbox_confine::never_written(std::slice::from_ref(&shared)).is_err() {
            return Ok(None);
        }
        Self::given(policy, &shared).map(Some)
    }

    /// `policy` with a new folder in `shared` to write.
    fn given(policy: &Resolved, shared: &Path) -> anyhow::Result<(Resolved, Self)> {
        use std::os::unix::fs::DirBuilderExt;
        // Short, since a socket's path holds 104 bytes there.
        let word = &link_files::random_token()?[..STARTED_CHARS];
        let name = format!("{SCRATCH_PREFIX}{word}");
        let scratch = Self(shared.join(name));
        std::fs::DirBuilder::new().mode(0o700).create(&scratch.0)?;
        let mut policy = link_secretive::Duplicate::duplicate(policy);
        policy.scratch(&scratch.0)?;
        Ok((policy, scratch))
    }

    /// What tells a program of it: `TMPDIR`, and for Apple's own library the
    /// name it adds to the shared folder's, which some programs go by alone.
    pub(crate) fn env(&self) -> impl Iterator<Item = (String, String)> {
        let name = self.0.file_name().unwrap_or_default();
        [
            ("TMPDIR", self.0.display().to_string()),
            (SCRATCH_SUFFIX_VAR, name.to_string_lossy().into_owned()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.0, std::fs::remove_dir_all(&self.0));
    }
}

/// The user's shared folder for temporary files, by its real path.
#[cfg(target_os = "macos")]
fn shared() -> anyhow::Result<Option<PathBuf>> {
    use std::os::unix::ffi::OsStrExt;
    let mut path = [0u8; libc::PATH_MAX as usize];
    let name = libc::_CS_DARWIN_USER_TEMP_DIR;
    // SAFETY: a buffer this owns, written to its length at most.
    let long = unsafe { libc::confstr(name, path.as_mut_ptr().cast(), path.len()) };
    // Its length with the NUL that ends it, or 0.
    anyhow::ensure!(
        (1..=path.len()).contains(&long),
        "macOS didn't say where this user's temporary files are"
    );
    let path = Path::new(std::ffi::OsStr::from_bytes(&path[..long - 1]));
    Ok(Some(path.canonicalize()?))
}

#[cfg(not(target_os = "macos"))]
fn shared() -> anyhow::Result<Option<PathBuf>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// The folder is new, the user's alone and the program's to write; what
    /// was granted is as it was, and it goes with all in it.
    #[test]
    fn a_run_has_a_folder_of_its_own_for_temporary_files() {
        let temp = link_test_kit::TempDir::new("scratch");
        let shared = temp.canonicalize().unwrap();
        let policy = serde_json::from_value(serde_json::json!({
            "name":"scratch", "write":[], "read":[], "commands":"any", "net":"closed"
        }));
        let policy = Resolved::new(policy.unwrap()).unwrap();
        let (given, scratch) = Scratch::given(&policy, &shared).unwrap();
        let (_, other) = Scratch::given(&policy, &shared).unwrap();
        let at = scratch.0.clone();
        assert_ne!(at, other.0);
        assert_eq!(at.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(given.write, std::slice::from_ref(&at));
        assert_eq!(given.write_dot_files, given.write);
        assert!(policy.write.is_empty());
        let env: std::collections::BTreeMap<_, _> = scratch.env().collect();
        assert_eq!(Path::new(&env["TMPDIR"]), at);
        assert_eq!(shared.join(&env[SCRATCH_SUFFIX_VAR]), at);
        std::fs::create_dir(at.join("in")).unwrap();
        std::fs::write(at.join("in/file"), "").unwrap();
        drop(scratch);
        assert!(!at.exists() && other.0.exists());
    }
}
