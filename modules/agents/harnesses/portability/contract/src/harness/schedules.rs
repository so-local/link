//! Revision-checked handoff of a stopped native schedule source.
use anyhow::{Context, ensure};
use link_files::nofollow::Dir;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Component, Path};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    source_max: u64,
}
static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("schedules.toml")).expect("built-in native schedule limits")
});

/// Read a native source without treating corruption or unreadability as empty.
/// Discovery permits the owner's native home to be a symlink. Clearing the
/// managed copy below refuses links at every path component.
pub fn read(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    super::home_files::read_through(path).with_context(|| format!("reading {}", path.display()))
}

/// An export result, or — when the whole native source can't be read or
/// parsed — the source named as one not-carried schedule, with a revision,
/// so a migration or a clean names the file `jobs` and goes on rather than
/// failing outright on a source it can't read. A per-job fault the export
/// already names; this is for a source it can't open or parse at all.
pub fn or_named(
    export: anyhow::Result<crate::asp::schedules::Schedules>,
    jobs: &Path,
) -> crate::asp::schedules::Schedules {
    use crate::asp::schedules::{NotCarried, Schedules};
    export.unwrap_or_else(|err| {
        // A revision from the bytes where they read, else from the path, so
        // the source is named (never taken for none) and a reread matches.
        let revision = read(jobs)
            .ok()
            .flatten()
            .map(|bytes| link_digest::sha256(&bytes))
            .unwrap_or_else(|| link_digest::sha256(jobs.to_string_lossy().as_bytes()));
        Schedules {
            source_revision: Some(revision),
            not_carried: vec![NotCarried {
                job: jobs.display().to_string(),
                name: jobs.display().to_string(),
                reason: format!("{err:#}"),
            }],
            ..Default::default()
        }
    })
}

/// This machine's time zone by its IANA name, which a harness's cron
/// runs by where a job or its settings name none. `None` where the
/// machine's zone has no name.
pub fn machine_zone() -> Option<String> {
    jiff::tz::TimeZone::system().iana_name().map(str::to_owned)
}

fn directory(path: &Path, create: bool) -> anyhow::Result<Dir> {
    ensure!(
        path.is_absolute(),
        "managed schedule paths must be absolute"
    );
    // Passed through to its parent, then opened: a sandbox grants no read
    // of the folders above the managed copy (`Dir::passing`).
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => names.push(name),
            _ => anyhow::bail!("managed schedule paths cannot traverse a parent or link"),
        }
    }
    let last = names
        .pop()
        .context("managed schedule paths need a folder")?;
    let mut parent = Dir::root_to_pass()?;
    for name in names {
        parent = parent.passing(name, create, 0o700)?;
    }
    Ok(match create {
        true => parent.create_folder(last, 0o700)?,
        false => parent.folder(last)?,
    })
}

fn replace(dir: &Dir, name: &OsStr, bytes: &[u8]) -> anyhow::Result<()> {
    let temporary = link_files::random_token()?;
    let temporary = OsStr::new(&temporary);
    let mut file = dir.create_new(temporary, 0o600)?;
    let written = (|| -> anyhow::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        dir.rename(temporary, name)?;
        dir.sync_all()?;
        Ok(())
    })();
    if written.is_err() {
        link_format::aside_unless_missing(
            std::path::Path::new(temporary),
            dir.remove_file(temporary),
        );
    }
    written
}

/// Preserve the complete original in the managed home's Link state, then
/// replace its stopped native source. A retry proves that archive exists.
/// The caller must stop the native runner before entering this boundary.
pub fn clear(path: &Path, archive: &Path, expected: &str, empty: &[u8]) -> anyhow::Result<()> {
    ensure!(
        expected.len() == 64 && expected.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid native schedule revision"
    );
    let parent = directory(
        path.parent().context("native source needs a parent")?,
        false,
    )?;
    let name = path
        .file_name()
        .context("native source needs a file name")?;
    let bytes = parent.read(name, LIMITS.source_max)?;
    let archive = directory(archive, true)?;
    let _lock = archive.lock(libc::LOCK_EX)?;
    let saved_name = format!("{expected}.json");
    let saved_name = OsStr::new(&saved_name);
    if bytes == empty
        && let Ok(saved) = archive.read(saved_name, LIMITS.source_max)
    {
        ensure!(
            link_digest::sha256(&saved) == expected,
            "native schedule archive changed"
        );
        return Ok(());
    }
    ensure!(
        link_digest::sha256(&bytes) == expected,
        "native schedules changed after export; export again before clearing"
    );
    replace(&archive, saved_name, &bytes)?;
    replace(&parent, name, empty)
}

/// Whether an error is only a missing file or folder.
fn is_missing(err: &anyhow::Error) -> bool {
    err.downcast_ref::<std::io::Error>()
        .is_some_and(|err| err.kind() == std::io::ErrorKind::NotFound)
}

/// Rewrite the native file `path` through folders opened without following
/// links, so settling a brought-in copy never writes into the person's own
/// install when the copy's folder is a link out to it. `edit(bytes)`
/// returns the new bytes, or `None` to leave the file unchanged. A folder
/// or file that is a link out, or that can't be opened, is left as it is
/// and said; a missing one is left silently. The caller must have stopped
/// the native runner before entering this boundary.
pub fn rewrite_within(
    path: &Path,
    edit: impl FnOnce(Vec<u8>) -> anyhow::Result<Option<Vec<u8>>>,
) -> anyhow::Result<()> {
    let name = path
        .file_name()
        .context("native source needs a file name")?;
    let parent = path.parent().context("native source needs a parent")?;
    let parent = match directory(parent, false) {
        Ok(parent) => parent,
        Err(err) if is_missing(&err) => return Ok(()),
        Err(err) => {
            // A folder that is a link out of the copy, so not the copy's own.
            link_format::aside_failed(&format!("settle {}", path.display()), &err);
            return Ok(());
        }
    };
    let bytes = match parent.read(name, LIMITS.source_max) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => {
            // A file that is a link out, or otherwise can't be read in place.
            link_format::aside_failed(
                &format!("settle {}", path.display()),
                &anyhow::Error::from(err),
            );
            return Ok(());
        }
    };
    if let Some(new) = edit(bytes)? {
        replace(&parent, name, &new)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_source_limits_are_valid() {
        assert!(LIMITS.source_max > 0 && LIMITS.source_max < u64::MAX);
    }

    #[test]
    fn an_unreadable_source_is_named_not_carried() {
        let jobs = Path::new("/made/up/.openclaw/cron/jobs.json");
        let named = or_named(Err(anyhow::anyhow!("broken source")), jobs);
        assert!(named.carried.is_empty());
        assert_eq!(named.not_carried.len(), 1);
        assert_eq!(named.not_carried[0].job, jobs.display().to_string());
        assert!(named.not_carried[0].reason.contains("broken source"));
        // Named, never taken for a source of none, so a migration shows it.
        assert!(named.source_revision.is_some());
        // An export that read is returned unchanged.
        let read = or_named(Ok(crate::asp::schedules::Schedules::default()), jobs);
        assert!(read.not_carried.is_empty() && read.source_revision.is_none());
    }
    #[test]
    fn a_link_to_the_original_is_never_cleared() {
        let root = link_test_kit::TempDir::new("schedule-copy-link");
        let original = root.join("original.json");
        let copied = root.join("copied.json");
        let bytes = b"{\"jobs\":[{\"id\":\"inbox\"}]}";
        std::fs::write(&original, bytes).unwrap();
        std::os::unix::fs::symlink(&original, &copied).unwrap();
        assert!(
            clear(
                &copied,
                &root.join("archive"),
                &link_digest::sha256(bytes),
                b"{\"jobs\":[]}"
            )
            .is_err()
        );
        assert_eq!(std::fs::read(original).unwrap(), bytes);
    }
}
