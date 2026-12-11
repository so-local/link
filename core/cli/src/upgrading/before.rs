//! What an upgrade puts back when a step after the person's yes fails:
//! each file the plan changes and each program the release replaces,
//! kept as it was before anything changed, so a failed upgrade leaves
//! the older release and every file as they were.

use std::path::{Path, PathBuf};

use link_files::upgrade::Change;

use super::*;

/// Paths kept as they were, each with its copy in a folder of the
/// upgrade's work folder, or none where it didn't exist.
pub(super) struct Before {
    kept: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Before {
    /// Keeps a copy of each of `paths` in `folder`, which it makes.
    pub(super) fn keep(paths: &[PathBuf], folder: &Path) -> anyhow::Result<Before> {
        std::fs::create_dir_all(folder).within(format!("making {}", folder.display()))?;
        let mut kept = Vec::new();
        for (index, path) in paths.iter().enumerate() {
            if kept.iter().any(|(was, _): &(PathBuf, _)| was == path) {
                continue;
            }
            let copy = match path.symlink_metadata() {
                Ok(_) => {
                    let copy = folder.join(index.to_string());
                    std::fs::copy(path, &copy).within(format!("keeping {}", path.display()))?;
                    Some(copy)
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(err) => {
                    return Err(err).within(format!("reading {}", path.display()));
                }
            };
            kept.push((path.clone(), copy));
        }
        Ok(Before { kept })
    }

    /// Puts each path back as it was: its copy in its place, by a rename
    /// beside it so a running program is replaced whole, or removed
    /// where it didn't exist. Each is tried; what couldn't be put back
    /// is named.
    pub(super) fn restore(&self) -> anyhow::Result<()> {
        let mut failed = Vec::new();
        for (path, copy) in &self.kept {
            let back = match copy {
                // A file no step changed is left as it is.
                Some(copy) if same(copy, path) => Ok(()),
                Some(copy) => {
                    let beside = path.with_file_name(format!(
                        "{}.lnk-before",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    std::fs::copy(copy, &beside).and_then(|_| std::fs::rename(&beside, path))
                }
                None => match std::fs::remove_file(path) {
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    other => other,
                },
            };
            if let Err(err) = back {
                failed.push(format!("{}: {err}", path.display()));
            }
        }
        ensure!(
            failed.is_empty(),
            "couldn't put back as they were: {}",
            failed.join("; ")
        );
        Ok(())
    }
}

/// Whether `path` holds what `copy` does, its permissions too.
fn same(copy: &Path, path: &Path) -> bool {
    let mode = |path: &Path| path.metadata().map(|meta| meta.permissions());
    matches!((std::fs::read(copy), std::fs::read(path)), (Ok(a), Ok(b)) if a == b)
        && matches!((mode(copy), mode(path)), (Ok(a), Ok(b)) if a == b)
}

/// Every file `plan` writes: each it converts, each transfer's source
/// and destination, and the transfers' journal.
pub(super) fn written(plan: &[Change]) -> anyhow::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = plan
        .iter()
        .flat_map(|change| match change {
            Change::Convert { file, .. } => vec![file.clone()],
            Change::Transfer { source, into, .. } => vec![source.clone(), into.clone()],
            Change::Kept { .. } | Change::Unread { .. } | Change::Offer { .. } => Vec::new(),
        })
        .collect();
    if plan
        .iter()
        .any(|change| matches!(change, Change::Transfer { .. }))
    {
        files.push(link_files::upgrade::journal(&link_files::upgrade::roots()?)?);
    }
    Ok(files)
}
