//! Whether an archive already holds what's left of a thing here, so that a
//! deletion that stopped after making one finishes with it: a second
//! would hold only what the first try hadn't removed yet.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::Context;
use link_files::nofollow::{Dir, Kind};

use crate::{Owner, Replaced, Roots, Selection, ThingFolders};

/// Whether `archive` holds every file thing `selection` still has here,
/// each as `owner` would carry it now, whatever else it holds. Never when
/// nothing of the thing is here, or when one of its files is a link or a
/// device.
pub fn holds(
    archive: &Path,
    roots: &Roots,
    selection: &Selection,
    owner: &dyn Owner,
) -> anyhow::Result<bool> {
    let Some((word, _)) = link_files::layout::owner_of_kind(selection.kind()) else {
        return Ok(false);
    };
    let mut thing = ThingFolders {
        kind: selection.kind().into(),
        name: selection.name().into(),
        folders: Vec::new(),
    };
    let mut places = Vec::new();
    for location in crate::locations(word) {
        let folder = roots.folder(&location, selection.name());
        if folder.symlink_metadata().is_ok() {
            let at = format!(
                "{}/{}",
                crate::archived(location.entry),
                location.thing(selection.name())
            );
            thing.folders.push((location.entry, folder.clone()));
            places.push((at, folder, location.file));
        }
    }
    let staging = crate::export::Carrying::new(roots)?;
    let replaced = staging.ask(owner, &thing, selection)?.replaced;
    // Each file here, by its path in the archive.
    let mut here = BTreeMap::new();
    for (at, folder, _) in &places {
        for (file, with) in replaced
            .iter()
            .filter_map(|r| Some((&r.file, r.with.as_ref()?)))
        {
            let Ok(within) = file.strip_prefix(folder) else {
                continue;
            };
            let within = within.to_str().context("a name no archive carries")?;
            let path = match within {
                "" => at.clone(),
                _ => format!("{at}/{within}"),
            };
            here.insert(path, with.clone());
        }
    }
    for (at, folder, file) in places {
        if file {
            here.entry(at).or_insert(folder);
            continue;
        }
        let dir = match Dir::open_unlinked(&folder) {
            Ok(dir) => dir,
            Err(err) if link_files::nofollow::is_link(&err) => return Ok(false),
            Err(err) => return Err(err).with_context(|| format!("reading {}", folder.display())),
        };
        if !files_in(&at, &dir, &folder, &replaced, &mut here)? {
            return Ok(false);
        }
    }
    if here.is_empty() {
        return Ok(false);
    }
    let within = || format!("reading {}", archive.display());
    let file = std::fs::File::open(archive).with_context(within)?;
    let mut tar = tar::Archive::new(crate::reading::decoded(file));
    for entry in tar.entries().with_context(within)? {
        let entry = entry.with_context(within)?;
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let path = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let Some(ours) = here.remove(&path) else {
            continue;
        };
        let file = crate::writing::open_unlinked_file(&ours)
            .with_context(|| format!("reading {}", ours.display()))?;
        if entry.size() != file.metadata()?.len() || !same(entry, file)? {
            return Ok(false);
        }
    }
    Ok(here.is_empty())
}

/// Adds each file in `dir`, at `at` in an archive, to `here`: false when
/// one is no plain file, or has a name no archive carries.
fn files_in(
    at: &str,
    dir: &Dir,
    shown: &Path,
    replaced: &[Replaced],
    here: &mut BTreeMap<String, PathBuf>,
) -> anyhow::Result<bool> {
    let reading = || format!("reading {}", shown.display());
    for name in dir.names().with_context(reading)? {
        let path = shown.join(&name);
        let Some(text) = name.to_str() else {
            return Ok(false);
        };
        let stat = dir.stat(&name).with_context(reading)?;
        if crate::writing::meeting_point(&stat) || replaced.iter().any(|r| r.file == path) {
            continue;
        }
        let child = format!("{at}/{text}");
        match stat.kind {
            Kind::File => {
                here.insert(child, path);
            }
            Kind::Folder => {
                let folder = dir
                    .folder(&name)
                    .with_context(|| format!("reading {}", path.display()))?;
                if !files_in(&child, &folder, &path, replaced, here)? {
                    return Ok(false);
                }
            }
            Kind::Link | Kind::Other => return Ok(false),
        }
    }
    Ok(true)
}

/// Whether two files of one size hold the same.
fn same(one: impl Read, other: impl Read) -> std::io::Result<bool> {
    let mut one = std::io::BufReader::with_capacity(1 << 16, one);
    let mut other = std::io::BufReader::with_capacity(1 << 16, other);
    loop {
        use std::io::BufRead;
        let (a, b) = (one.fill_buf()?, other.fill_buf()?);
        let most = a.len().min(b.len());
        if most == 0 {
            return Ok(a.len() == b.len());
        }
        if a[..most] != b[..most] {
            return Ok(false);
        }
        one.consume(most);
        other.consume(most);
    }
}
