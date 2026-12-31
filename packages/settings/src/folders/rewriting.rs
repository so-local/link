//! Rewrite data through held directories; names never redirect an outside write.

use anyhow::{Context, ensure};
use link_files::{
    fs::Trust,
    nofollow::{Dir, Kind},
};
use serde::Deserialize;
use std::os::unix::fs::PermissionsExt;
use std::{
    ffi::OsStr,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Format {
    max_text_bytes: u64,
    max_depth: usize,
    max_left_bytes: usize,
    database_header: String,
    wal_prefixes: Vec<Vec<u8>>,
    companions: Vec<String>,
}

impl Format {
    fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            self.max_text_bytes > 0 && self.max_text_bytes < u64::MAX,
            "a positive bounded rewrite limit"
        );
        ensure!(self.max_depth > 0, "a positive depth limit");
        ensure!(!self.database_header.is_empty(), "a database has a header");
        ensure!(
            self.wal_prefixes
                .iter()
                .all(|prefix| !prefix.is_empty() && prefix.len() <= self.database_header.len()),
            "bounded database prefixes"
        );
        ensure!(
            self.companions
                .iter()
                .all(|suffix| suffix.starts_with('-') && !suffix.contains('/')),
            "database companion suffixes"
        );
        Ok(())
    }
}

static FORMAT: LazyLock<Format> = LazyLock::new(|| {
    let format: Format =
        toml::from_str(include_str!("../../relocation.toml")).expect("built-in relocation format");
    format.validate().expect("checked relocation settings");
    format
});

fn parent(path: &Path) -> anyhow::Result<Dir> {
    let trust = Trust {
        owners: &[],
        deny_mode: 0,
        group: None,
        ancestors: true,
        no_link: true,
    };
    let (dir, _) = link_files::fs::checked_parent(path, trust)?;
    Ok(dir.readable()?)
}

fn header(bytes: &[u8]) -> bool {
    bytes.starts_with(FORMAT.database_header.as_bytes())
        || FORMAT
            .wal_prefixes
            .iter()
            .any(|prefix| bytes.starts_with(prefix))
}

fn database(dir: &Dir, name: &OsStr, bytes: &[u8]) -> bool {
    if header(bytes) {
        return true;
    }
    let Some(name) = name.to_str() else {
        return false;
    };
    FORMAT.companions.iter().any(|suffix| {
        let Some(base) = name.strip_suffix(suffix) else {
            return false;
        };
        if base.is_empty() {
            return false;
        }
        let Ok(file) = dir.open_entry(OsStr::new(base)) else {
            return false;
        };
        if !file.metadata().is_ok_and(|meta| meta.is_file()) {
            return false;
        }
        let mut bytes = Vec::new();
        file.take(FORMAT.database_header.len() as u64)
            .read_to_end(&mut bytes)
            .is_ok()
            && header(&bytes)
    })
}

/// SQLite and companion files are recognized from bounded opened snapshots.
pub fn is_database(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let Ok(dir) = parent(path) else {
        return false;
    };
    let Ok(file) = dir.open_entry(name) else {
        return false;
    };
    if !file.metadata().is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let mut bytes = Vec::new();
    file.take(FORMAT.database_header.len() as u64)
        .read_to_end(&mut bytes)
        .is_ok()
        && database(&dir, name, &bytes)
}

struct Stage<'a> {
    dir: &'a Dir,
    name: std::ffi::OsString,
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        // Gone already once it was renamed into place.
        if let Err(why) = self.dir.remove_file(&self.name)
            && why.kind() != std::io::ErrorKind::NotFound
        {
            link_format::aside_failed(&format!("remove {}", self.name.to_string_lossy()), &why);
        }
    }
}

fn rewrite(dir: &Dir, name: &OsStr, replace: &dyn Fn(&str) -> String) -> anyhow::Result<bool> {
    let source = match dir.open_entry(name) {
        Ok(file) => file,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || link_files::nofollow::is_link(&error) =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = source.metadata()?;
    if !metadata.is_file() || metadata.len() > FORMAT.max_text_bytes {
        return Ok(false);
    }
    let bytes = match link_files::nofollow::read_open(source, FORMAT.max_text_bytes) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    if database(dir, name, &bytes) {
        return Ok(false);
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(false);
    };
    let output = replace(text);
    if output == text {
        return Ok(false);
    }
    let name_of_stage: std::ffi::OsString = link_files::layout::temporary_name().into();
    let mut file = dir.create_new(&name_of_stage, metadata.permissions().mode())?;
    let stage = Stage {
        dir,
        name: name_of_stage,
    };
    file.write_all(output.as_bytes())?;
    file.set_permissions(metadata.permissions())?;
    file.sync_all()?;
    drop(file);
    dir.rename(&stage.name, name)?;
    dir.sync_all()?;
    Ok(true)
}

/// What a walk does with what it couldn't rewrite, at a path and why: an
/// error ends it, and `Ok` goes on with the rest.
type Unreached<'a> = &'a mut dyn FnMut(&Path, anyhow::Error) -> anyhow::Result<()>;

/// Rewrites each text in `dir`, the open folder at `at`: how many changed.
fn walk(
    dir: &Dir,
    at: &Path,
    replace: &dyn Fn(&Path, &str) -> String,
    depth: usize,
    unreached: Unreached<'_>,
) -> anyhow::Result<usize> {
    if depth > FORMAT.max_depth {
        let err = anyhow::anyhow!("more than {} folders deep", FORMAT.max_depth);
        unreached(at, err)?;
        return Ok(0);
    }
    let names = match dir.names() {
        Ok(names) => names,
        Err(error) => {
            unreached(at, error.into())?;
            return Ok(0);
        }
    };
    let mut changed = 0;
    for name in names {
        let path = at.join(&name);
        let done = match dir.kind(&name) {
            Ok(Kind::Folder) => match dir.folder(&name) {
                Ok(child) => {
                    changed += walk(&child, &path, replace, depth + 1, unreached)?;
                    Ok(false)
                }
                Err(error) => Err(error.into()),
            },
            Ok(Kind::File) => rewrite(dir, &name, &|text| replace(&path, text)),
            Ok(_) => Ok(false),
            Err(error) => Err(error.into()),
        };
        match done {
            Ok(rewritten) => changed += usize::from(rewritten),
            // Gone, or a link now, which is never followed.
            Err(error)
                if error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                    error.kind() == std::io::ErrorKind::NotFound
                        || link_files::nofollow::is_link(error)
                }) => {}
            Err(error) => unreached(&path, error)?,
        }
    }
    Ok(changed)
}

fn tree(
    path: &Path,
    replace: &dyn Fn(&Path, &str) -> String,
    unreached: Unreached<'_>,
) -> anyhow::Result<usize> {
    // The last component is only a placeholder for opening the directory's
    // checked parent; it is never looked up or created.
    let dir = match parent(&path.join(link_files::layout::temporary_name())) {
        Ok(dir) => dir,
        Err(error) if link_files::fs::missing(&error) => return Ok(0),
        Err(error) => {
            unreached(path, error)?;
            return Ok(0);
        }
    };
    walk(&dir, path, replace, 0, unreached)
}

/// An [`Unreached`] that ends the walk.
fn ends(path: &Path, error: anyhow::Error) -> anyhow::Result<()> {
    Err(error.context(format!("rewriting {}", path.display())))
}

/// Rewrite one text file while holding its real parent and original file.
pub fn rewrite_paths(path: &Path, was: &Path, now: &Path) -> anyhow::Result<bool> {
    let dir = match parent(path) {
        Ok(dir) => dir,
        Err(error) if link_files::fs::missing(&error) => return Ok(false),
        Err(error) => return Err(error),
    };
    let name = path.file_name().context("a rewrite file has a name")?;
    rewrite(&dir, name, &|text| {
        super::replace_paths(text, &was.display().to_string(), &now.display().to_string())
    })
}

/// Rewrite bounded text files through no links, preserving their modes.
pub fn rewrite_tree(path: &Path, was: &Path, now: &Path) -> anyhow::Result<usize> {
    tree(path, &moved(was, now), &mut ends)
}

/// Rewrites each text in the file or folder `path` with `replace`, given
/// its path too, as [`rewrite_tree`] does, going on past what it can't
/// read, write or reach: how many files changed, and each path left with
/// why.
pub(super) fn rewrite_reachable(
    path: &Path,
    replace: &dyn Fn(&Path, &str) -> String,
) -> anyhow::Result<(usize, Vec<(PathBuf, anyhow::Error)>)> {
    let mut left = Vec::new();
    if path.symlink_metadata().is_ok_and(|at| !at.is_dir()) {
        let name = path.file_name().context("a rewrite file has a name")?;
        let done = parent(path).and_then(|dir| rewrite(&dir, name, &|text| replace(path, text)));
        return Ok(match done {
            Ok(changed) => (usize::from(changed), left),
            Err(error) => (0, vec![(path.to_path_buf(), error)]),
        });
    }
    let changed = tree(path, replace, &mut |path, error| {
        left.push((path.to_path_buf(), error));
        Ok(())
    })?;
    Ok((changed, left))
}

/// The most the paths moves left take in the settings.
pub(super) fn max_left_bytes() -> usize {
    FORMAT.max_left_bytes
}

fn moved(was: &Path, now: &Path) -> impl Fn(&Path, &str) -> String {
    let (was, now) = (was.display().to_string(), now.display().to_string());
    move |_, text| super::replace_paths(text, &was, &now)
}

/// Rewrite every bounded text file under `path` with `replace`, through no
/// links, preserving their modes: databases and other binaries are left.
/// How many files changed.
pub fn rewrite_texts(path: &Path, replace: &dyn Fn(&str) -> String) -> anyhow::Result<usize> {
    tree(path, &|_, text| replace(text), &mut ends)
}

/// Rewrite transferred-home paths through the same pinned traversal.
pub fn rewrite_arrived(path: &Path, tail: &str, now: &Path) -> anyhow::Result<usize> {
    tree(
        path,
        &|_, text| super::replace_arrived(text, tail, &now.display().to_string()),
        &mut ends,
    )
}

#[cfg(test)]
mod tests;
