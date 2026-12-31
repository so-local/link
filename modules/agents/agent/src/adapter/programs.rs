//! Publish an install from its own staging, on disk, into immutable program storage.

use std::fs::File;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use link_files::layout::Hidden;
use link_files::nofollow::{Copying, Dir, Links};

use super::{Adapter, Boxed};

pub(super) fn directory(adapter: &Adapter, boxed: &Boxed) -> anyhow::Result<PathBuf> {
    if let Some(directory) = &boxed.programs {
        return Ok(directory.clone());
    }
    let key = boxed
        .identity
        .as_ref()
        .map(|(id, _)| id.as_str())
        .unwrap_or(&boxed.agent);
    ensure!(
        installs_key(key),
        "an installation needs one stable agent ID or name"
    );
    let version = link_digest::sha256_of(File::open(&adapter.program)?)?;
    Ok(link_files::layout::harness_exec(&adapter.name)?
        .join(key)
        .join(version))
}

/// Whether `key` names one agent's installs: its ID or its name, one
/// folder's name.
fn installs_key(key: &str) -> bool {
    !key.is_empty()
        && Path::new(key).components().count() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:".contains(&b))
}

/// Removes, of every harness here, the installs [`directory`] publishes
/// for one agent, by `keys`, its ID and its name, every version of each,
/// and their locks. No other agent's are named by them: each agent's
/// installs are its own. What can't go is returned, by its path and why,
/// for the person to remove; an error only when the folders can't be
/// found.
pub fn remove_installs(keys: &[&str]) -> anyhow::Result<Vec<String>> {
    let mut left = Vec::new();
    let roots = [
        link_files::layout::harnesses_exec()?,
        Hidden::Installations.try_path()?,
    ];
    for root in roots {
        let harnesses = match std::fs::read_dir(&root) {
            Ok(harnesses) => harnesses,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                left.push(format!("{}: {err}", root.display()));
                continue;
            }
        };
        for harness in harnesses {
            let harness = match harness.and_then(|entry| Ok((entry.file_type()?, entry))) {
                // A file or a link among them is no harness's folder.
                Ok((kind, _)) if !kind.is_dir() => continue,
                Ok((_, entry)) => root.join(entry.file_name()),
                Err(err) => {
                    left.push(format!("{}: {err}", root.display()));
                    continue;
                }
            };
            let dir = match Dir::open_unlinked(&harness) {
                Ok(dir) => dir,
                Err(err) => {
                    left.push(format!("{}: {err}", harness.display()));
                    continue;
                }
            };
            for key in keys.iter().filter(|key| installs_key(key)) {
                match dir.remove_all(std::ffi::OsStr::new(key)) {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        left.push(format!("{}/{err}", harness.display()));
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(left)
}

/// Where installs stage before they're published: on disk, in data, never
/// the runtime folder, a small tmpfs meant for sockets, which a harness of
/// a gigabyte or more fills.
fn staging_root() -> anyhow::Result<PathBuf> {
    Hidden::ProgramStaging.try_path()
}

/// The installer can write only staging. Link publishes its finished output
/// after it exits; no installed tree is ever handed to a run for writing.
pub(super) struct Installation {
    pub staged: PathBuf,
    target: PathBuf,
    _lock: File,
}

impl Installation {
    pub fn prepare(adapter: &Adapter, boxed: &Boxed) -> anyhow::Result<Option<Self>> {
        let target = directory(adapter, boxed)?;
        let lock = link_files::lock_file(&lock_of(adapter, &target)?)?;
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) => {
                ensure!(
                    metadata.is_dir(),
                    "{} is not an installed program tree",
                    target.display()
                );
                return Ok(None);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        // Named by its target and made under its lock: what a stopped
        // install left there is its own, removed before it starts again.
        let root = staging_root()?;
        link_files::create_private_dir(&root)?;
        let name = staged_name(&target);
        let staged = root.join(&name);
        remove_staged(&staged)?;
        Dir::open_unlinked(&root)?.create_new_folder(std::ffi::OsStr::new(&name), 0o700)?;
        Ok(Some(Self {
            staged,
            target,
            _lock: lock,
        }))
    }

    pub fn publish(self) -> anyhow::Result<()> {
        let source = Dir::open_unlinked(&self.staged)?;
        if source.names()?.is_empty() {
            // An adapter without a private runtime still receives install on
            // every start. It has no installed program tree to cache.
            return Ok(());
        }
        // A large program is minutes of copying, said before it starts.
        link_format::aside(link_format::Note(link_format::sentence!(
            "Putting the installed program in its place, which takes a few minutes where it's \
             large."
        )));
        publish(&source, &self.staged, &self.target)
    }
}

impl Drop for Installation {
    /// Published or failed, its staging goes: a harness's install is a
    /// gigabyte or more, never kept twice.
    fn drop(&mut self) {
        link_format::Reported::reported(
            remove_staged(&self.staged),
            &format!("remove {}", self.staged.display()),
        );
    }
}

/// The name of the folder an install into `target` stages in. Short: a path
/// an installer writes into its programs' first lines has a limit of its own.
pub(super) fn staged_name(target: &Path) -> String {
    let mut name = link_digest::sha256(target.as_os_str().as_encoded_bytes());
    name.truncate(crate::constants::STAGING_NAME);
    name
}

impl Adapter {
    /// Removes the agent's earlier installs of this harness that nothing
    /// runs any more, now that this one is there and the agent is stopped
    /// ([`old_installs::remove`]). What can't go is said and stops no
    /// start: it's tried at the next.
    ///
    /// [`old_installs::remove`]: super::old_installs::remove
    pub fn remove_earlier_installs(&self, boxed: &Boxed) {
        let removed = (|| {
            let target = directory(self, boxed)?;
            // Another folder it was given holds no install of Link's.
            let owned = link_files::layout::harness_exec(&self.name)?;
            if !target.starts_with(owned) || !target.try_exists()? {
                return Ok(0);
            }
            let lock = lock_of(self, &target)?;
            let locks = lock
                .parent()
                .context("an installation's lock has a folder")?;
            super::old_installs::remove(&target, locks, &staging_root()?)
        })();
        match removed {
            Ok(0) => {}
            Ok(_) => link_format::aside(link_format::Note(link_format::sentence!(
                "Removed {}'s earlier install, which nothing runs any more.",
                link_format::Name::new("harness", &self.name)
            ))),
            Err(err) => link_format::aside_failed("remove its earlier installs", &err),
        }
    }
}

/// The lock an install into `target` is made under.
fn lock_of(adapter: &Adapter, target: &Path) -> anyhow::Result<PathBuf> {
    let owner = link_files::layout::harness_exec(&adapter.name)?;
    Ok(Hidden::Installations
        .try_path()?
        .join(&adapter.name)
        .join(target.strip_prefix(owner)?))
}

/// Staging folder `staged` removed with all in it, never following a link;
/// nothing when it isn't there.
pub(super) fn remove_staged(staged: &Path) -> anyhow::Result<()> {
    match std::fs::symlink_metadata(staged) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(staged)?,
        Ok(_) => std::fs::remove_file(staged)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn publish(source: &Dir, staged: &Path, target: &Path) -> anyhow::Result<()> {
    let parent = target.parent().context("an installation has an owner")?;
    link_files::create_private_dir(parent)?;
    let name = link_files::layout::temporary_name();
    let destination =
        Dir::open_unlinked(parent)?.create_new_folder(std::ffi::OsStr::new(&name), 0o700)?;
    let candidate = parent.join(name);
    let published = fill(source, &destination, staged, &candidate, target);
    if published.is_err() {
        // A copy a full disk cut off would hold what it filled.
        link_format::Reported::reported(
            remove_staged(&candidate),
            &format!("remove {}", candidate.display()),
        );
    }
    published
}

/// Copies `source` into `destination`, the folder at `candidate`, and puts
/// it at `target` once it's whole.
fn fill(
    source: &Dir,
    destination: &Dir,
    staged: &Path,
    candidate: &Path,
    target: &Path,
) -> anyhow::Result<()> {
    let copied = source.copy_into(
        destination,
        &Copying {
            skip: &|_| false,
            links: Links::Keep,
            limit: None,
            private: false,
        },
    )?;
    ensure!(
        copied.left_out.is_empty(),
        "an installation contains a socket, device or pipe"
    );
    link_settings::folders::rewrite_tree(candidate, staged, target)?;
    finish_files(candidate, staged, target)?;
    // The locked target does not exist. Rename publishes only a complete tree,
    // without changing programs already used by a different adapter version.
    ensure!(
        !target.exists(),
        "the installation changed before publication"
    );
    std::fs::rename(candidate, target)?;
    Ok(())
}

fn finish_files(root: &Path, staged: &Path, target: &Path) -> anyhow::Result<()> {
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path)?;
            if metadata.is_dir() {
                folders.push(path);
            } else if metadata.file_type().is_symlink() {
                let link = std::fs::read_link(&path)?;
                if let Ok(rest) = link.strip_prefix(staged) {
                    let replacement = path.with_file_name(link_files::layout::temporary_name());
                    std::os::unix::fs::symlink(target.join(rest), &replacement)?;
                    std::fs::rename(replacement, path)?;
                }
            } else if metadata.permissions().mode() & 0o111 != 0 {
                // A parent's writer can be inherited by a concurrent child.
                // Install a fresh inode in a helper before making it runnable.
                let replacement = path.with_file_name(link_files::layout::temporary_name());
                link_files::copy_program(&path, &replacement)?;
                File::open(&replacement)?.set_modified(metadata.modified()?)?;
                std::fs::rename(replacement, path)?;
            }
        }
    }
    Ok(())
}

/// Of `write`, the folders step `step` may run what it writes in: all of
/// them for the install step of a harness that says its install runs what
/// it downloads ([`link_harness_contract::harness::Needs::install_runs_downloads`]),
/// whose `write` is the one folder it installs into; none for any other
/// step, or a harness that doesn't say so. Published, that folder is read
/// only to every run.
pub(super) fn runs_written<'a>(
    step: &str,
    needs: &link_harness_contract::harness::Needs,
    write: &'a [PathBuf],
) -> &'a [PathBuf] {
    match step == "install" && needs.install_runs_downloads {
        true => write,
        false => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the install step of a harness that says its install runs what
    /// it downloads runs what it writes, and only in the folder it
    /// installs into; no other step ever does.
    #[test]
    fn only_a_declared_install_runs_what_it_writes() {
        let staged = [PathBuf::from("/nowhere/staging/abc")];
        let mut needs = link_harness_contract::harness::Needs::default();
        for step in ["install", "configure", "run", "health"] {
            assert!(runs_written(step, &needs, &staged).is_empty(), "{step}");
        }
        needs.install_runs_downloads = true;
        assert_eq!(runs_written("install", &needs, &staged), staged);
        for step in ["configure", "run", "health", "connection"] {
            assert!(runs_written(step, &needs, &staged).is_empty(), "{step}");
        }
    }

    /// An install stages on disk, beside what it's published into, never in
    /// the runtime folder, a small tmpfs on Linux meant for sockets: a
    /// harness of a gigabyte or more fills it ("No space left on device").
    #[test]
    fn installs_stage_on_disk_never_in_the_runtime_folder() {
        let staging = staging_root().unwrap();
        let runtime = link_files::layout::Root::Runtime.try_path().unwrap();
        assert!(!staging.starts_with(&runtime), "{}", staging.display());
        let hidden = link_files::layout::Root::Hidden.try_path().unwrap();
        assert!(staging.starts_with(hidden), "{}", staging.display());
    }

    #[test]
    fn publication_preserves_programs_and_relocates_their_staged_paths() {
        let fixture = link_test_kit::TempDir::new("publish-programs");
        let root = fixture.canonicalize().unwrap();
        let stage = root.join("stage");
        std::fs::create_dir_all(stage.join("bin")).unwrap();
        link_test_kit::write_program(&stage.join("bin/hello"), "#!/bin/sh\necho ready\n").unwrap();
        std::fs::write(stage.join("asset"), stage.display().to_string()).unwrap();
        std::os::unix::fs::symlink(stage.join("bin/hello"), stage.join("hello")).unwrap();
        let target = root.join("programs/version");
        publish(&Dir::open_unlinked(&stage).unwrap(), &stage, &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("asset")).unwrap(),
            target.display().to_string()
        );
        assert_eq!(
            std::fs::read_link(target.join("hello")).unwrap(),
            target.join("bin/hello")
        );
        let output = link_test_kit::env::command(target.join("hello"), &fixture)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"ready\n");
        assert!(stage.join("bin/hello").is_file());
    }

    /// Python takes compiled code as its source's only while the source's
    /// time is the one it was compiled at: published with new times, all an
    /// install compiled would be compiled again at every start, as no run
    /// may write there.
    #[test]
    fn publication_keeps_when_each_file_was_last_changed() {
        let fixture = link_test_kit::TempDir::new("publish-times");
        let stage = fixture.canonicalize().unwrap().join("stage");
        std::fs::create_dir(&stage).unwrap();
        std::fs::write(stage.join("library.py"), "x = 1\n").unwrap();
        link_test_kit::write_program(&stage.join("program"), "#!/bin/sh\n").unwrap();
        let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for name in ["library.py", "program"] {
            let file = File::open(stage.join(name)).unwrap();
            file.set_modified(then).unwrap();
        }
        let target = fixture.canonicalize().unwrap().join("programs/version");
        publish(&Dir::open_unlinked(&stage).unwrap(), &stage, &target).unwrap();
        for name in ["library.py", "program"] {
            let published = std::fs::metadata(target.join(name)).unwrap();
            assert_eq!(published.modified().unwrap(), then, "{name}");
        }
    }

    /// A publication that fails leaves nothing of its copy, a gigabyte or
    /// more, beside the installs.
    #[test]
    fn a_failed_publication_leaves_no_copy() {
        let fixture = link_test_kit::TempDir::new("publish-failed");
        let stage = fixture.canonicalize().unwrap().join("stage");
        std::fs::create_dir(&stage).unwrap();
        std::fs::write(stage.join("asset"), "staged").unwrap();
        // What no install may hold.
        let _socket = std::os::unix::net::UnixListener::bind(stage.join("socket")).unwrap();
        let programs = fixture.canonicalize().unwrap().join("programs");
        let source = Dir::open_unlinked(&stage).unwrap();
        publish(&source, &stage, &programs.join("version")).unwrap_err();
        assert_eq!(std::fs::read_dir(&programs).unwrap().count(), 0);
    }

    #[test]
    fn publication_uses_its_pinned_source_after_a_name_is_replaced() {
        let fixture = link_test_kit::TempDir::new("publish-pinned");
        let stage = fixture.join("stage");
        let elsewhere = fixture.join("private");
        std::fs::create_dir(&stage).unwrap();
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::write(stage.join("asset"), "staged").unwrap();
        std::fs::write(elsewhere.join("credential"), "never copied").unwrap();
        let source = Dir::open_unlinked(&stage).unwrap();
        std::fs::rename(&stage, fixture.join("held")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &stage).unwrap();
        let target = fixture.join("programs/version");
        publish(&source, &stage, &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("asset")).unwrap(),
            "staged"
        );
        assert!(!target.join("credential").exists());
        assert!(Dir::open_unlinked(&stage).is_err());
    }
}
