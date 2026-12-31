//! The folders a run's placeholders and sweeps are in, held while it goes on:
//! one that's moved meanwhile is taken care of where it is then.

use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use link_files::nofollow::Dir;

use super::list::{Listed, Record};
use super::names::open_folder;

/// Each folder by the path it had.
pub(super) struct Folders(Vec<(PathBuf, Dir)>);

impl Folders {
    /// Those that what run `me` holds in `listed` is in.
    pub(super) fn of(listed: &Listed, me: &str) -> std::io::Result<Self> {
        let mut folders: Vec<_> = listed
            .records
            .iter()
            .filter(|record| record.held_by(me))
            .map(|record| record.folder.clone())
            .collect();
        folders.sort();
        folders.dedup();
        let opened = folders.into_iter().map(|at| {
            let folder = open_folder(&at)?;
            Ok((at, folder))
        });
        Ok(Self(opened.collect::<std::io::Result<_>>()?))
    }

    /// Has `listed` say where each folder is now, for what run `me` holds in
    /// it. What another run sweeps by the old path is swept there too, since
    /// it may have started in the folder that's there now.
    pub(super) fn follow(&self, listed: &mut Listed, me: &str) {
        for (was, folder) in &self.0 {
            let Some(now) = now(was, folder) else {
                continue;
            };
            let mut moved = Vec::new();
            for record in &mut listed.records {
                if record.folder != *was || !record.held_by(me) {
                    continue;
                }
                let Ok(rel) = record.path.strip_prefix(was) else {
                    continue;
                };
                let there = Record {
                    path: now.join(rel),
                    folder: now.clone(),
                    ..record.clone()
                };
                if record.sweep {
                    record.holders.retain(|holder| holder != me);
                    moved.push(Record {
                        holders: vec![me.to_string()],
                        ..there
                    });
                } else if there.keeps(&there.path) {
                    // Whoever holds it, it's this one.
                    *record = there;
                }
            }
            let of_theirs = |r: &Record| !(r.sweep && r.folder == *was && r.holders.is_empty());
            listed.records.retain(of_theirs);
            listed.records.extend(moved);
        }
    }
}

/// Where `folder` is, if no longer at `was`. None where it's gone, or can't be
/// reached by a name.
fn now(was: &Path, folder: &Dir) -> Option<PathBuf> {
    let is = |meta: std::fs::Metadata| (meta.dev(), meta.ino());
    let held = folder.metadata().map(is).ok()?; // not to be told, so left as it was
    let at = |path: &Path| path.symlink_metadata().is_ok_and(|meta| is(meta) == held);
    if at(was) {
        return None;
    }
    let named = format!("/proc/self/fd/{}", folder.as_fd().as_raw_fd());
    let now = std::fs::read_link(named).ok()?; // as above
    at(&now).then_some(now)
}
