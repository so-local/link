//! `[files] keep`: folders in those a sandbox writes that it only reads,
//! such as one on a person's `PATH`. Each is one of what's outside
//! ([`crate::dotfiles::Entry`]), so Linux mounts it read only, holds each
//! folder above it in place, and refuses a link there, as macOS's rules do.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::dotfiles::{Entry, Kind, below_the_top, holder, shared};
use crate::links::resolve_grant;

/// Each of `keep` where it really is, for a sandbox that writes `write`,
/// resolved. An error for one that's in none of them, or is reached through
/// a link in one, which the sandbox could point elsewhere.
pub(crate) fn resolved(keep: &[PathBuf], write: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    let one = |named: &PathBuf| {
        let at = resolve_grant(named)?;
        let refused = |why: String| {
            link_format::refused(anyhow::anyhow!("[files] keep {}: {why}", named.display()))
        };
        let Some((_, rel)) = holder(write, &at) else {
            return Err(refused(
                "not in a folder of its write, which is all it could keep one in".into(),
            ));
        };
        match named.ends_with(rel) {
            true => Ok(at),
            false => Err(refused(format!(
                "it leads to {} through a link the sandbox could point elsewhere: keep that one",
                at.display()
            ))),
        }
    };
    keep.iter().map(one).collect()
}

/// Adds each of `keep`, resolved, to `entries`, for a sandbox that writes
/// `write`. `data`: Link's data folders ([`Entry::swept`]). An error for one
/// that isn't there in a folder that's everyone's, where nothing is made.
pub(crate) fn add(
    entries: &mut Vec<Entry>,
    write: &[PathBuf],
    keep: &[PathBuf],
    data: &[PathBuf],
) -> anyhow::Result<()> {
    let mut kept = Vec::new();
    for place in keep {
        // By no folder's tools: opening a folder's dot files opens none.
        if let Some((folder, rel)) = holder(write, place) {
            below_the_top(&mut kept, folder, rel, Kind::Folder, &BTreeSet::new());
        }
    }
    let unmade = |entry: &&Entry| !entry.exists && shared(&entry.folder);
    if let Some(entry) = kept.iter().find(unmade) {
        return Err(link_format::refused(anyhow::anyhow!(
            "[files] keep: {} isn't there, and Link makes nothing in {}, a folder everyone \
             writes, to keep it. Make it first: {}",
            entry.path().display(),
            entry.folder.display(),
            link_format::cmd!("mkdir {}", entry.path().display().to_string().as_str()).text()
        )));
    }
    for mut entry in kept {
        entry.swept = link_sandbox_contract::dot_files::in_swept(&entry.folder, data);
        crate::dotfiles::push(entries, entry);
    }
    Ok(())
}

/// Whether `path` is in one of `keep`.
pub fn keeps(keep: &[PathBuf], path: &Path) -> bool {
    keep.iter().any(|kept| path.starts_with(kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_folder_is_read_only_and_each_above_it_stays() {
        let root = link_test_kit::TempDir::new("keeping");
        let root = root.canonicalize().unwrap();
        let app = root.join("app");
        std::fs::create_dir_all(app.join(".venv/bin")).unwrap();
        let write = [app.clone()];
        let keep = resolved(&[app.join(".venv/bin")], &write).unwrap();
        let mut entries = Vec::new();
        add(&mut entries, &write, &keep, &[]).unwrap();
        let said: Vec<_> = entries
            .iter()
            .map(|entry| (entry.rel.to_str().unwrap(), entry.pin))
            .collect();
        assert_eq!(said, [(".venv", true), (".venv/bin", false)]);
    }

    /// Nothing is made in `/tmp`, so one that isn't there is refused there,
    /// never left written.
    #[test]
    fn one_not_there_in_a_folder_everyone_writes_is_refused() {
        let tmp = Path::new("/tmp").canonicalize().unwrap();
        let keep = [tmp.join("lnk-never-made-to-keep")];
        let why = add(&mut Vec::new(), &[tmp], &keep, &[]).unwrap_err();
        assert!(why.to_string().contains("mkdir"), "{why}");
    }

    #[test]
    fn one_outside_or_through_a_link_is_refused() {
        let root = link_test_kit::TempDir::new("keeping-links");
        let root = root.canonicalize().unwrap();
        let app = root.join("app");
        std::fs::create_dir_all(app.join("real/bin")).unwrap();
        std::os::unix::fs::symlink(app.join("real"), app.join("link")).unwrap();
        let write = [app.clone()];
        for outside in [&root.join("other"), &app] {
            let why = resolved(std::slice::from_ref(outside), &write).unwrap_err();
            assert!(why.to_string().contains("not in a folder"), "{why}");
        }
        // Root refuses another's link itself, and so does a grant through one.
        let why = resolved(&[app.join("link/bin")], &write).unwrap_err();
        assert!(why.to_string().contains("real/bin"), "{why}");
    }
}
