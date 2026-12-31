//! What the clouds hold: the manifest rebuilt from their listings, and
//! the tree of each file, here and in each cloud.

use super::*;

/// What [`refresh`] found in a cloud.
#[derive(Debug, Default)]
pub struct Seen {
    /// How many files it holds.
    pub files: usize,
    /// The names there no file of a folder may have, left out of the
    /// manifest: one could climb out of the folder.
    pub refused: Vec<String>,
}

/// Lists `cloud` again and makes the manifest match: copies no longer
/// there are forgotten, new ones added (not checked yet), and a copy
/// whose size changed loses its check.
pub fn refresh(
    engine: &dyn Engine,
    manifest: &mut Manifest,
    cloud: &Cloud,
) -> anyhow::Result<Seen> {
    let (listed, refused): (Vec<_>, Vec<_>) = engine
        .list(cloud, "")?
        .into_iter()
        .partition(|l| files::safe_path(&l.path));
    let names: std::collections::HashSet<&str> = listed.iter().map(|l| l.path.as_str()).collect();
    manifest.files.retain(|path, entry| {
        if !names.contains(path.as_str()) {
            entry.clouds.remove(&cloud.name);
        }
        !entry.clouds.is_empty()
    });
    for item in &listed {
        let entry = manifest
            .files
            .entry(item.path.clone())
            .or_insert_with(|| Entry {
                size: item.size,
                ..Entry::default()
            });
        let copy = entry.clouds.entry(cloud.name.clone()).or_default();
        if copy.size != item.size {
            (copy.checked, copy.older, copy.proven) = (None, None, None);
        }
        // Listed otherwise than when it was checked: written again since,
        // it's no longer the copy that was checked.
        if copy.stamp.is_some() && item.stamp.is_some() && copy.stamp != item.stamp {
            copy.written_again();
        }
        copy.size = item.size;
        copy.class = item.class.clone();
    }
    Ok(Seen {
        files: listed.len(),
        refused: refused.into_iter().map(|l| l.path).collect(),
    })
}

/// Files whose only copy is in `cloud`, whose own copies `manifest`
/// already has as it lists them now: not here, and in none of `others`
/// ([`seen_now`]), as a check knows them to be the same.
pub fn only_in_now(
    engine: &dyn Engine,
    root: Option<&Path>,
    manifest: &mut Manifest,
    cloud: &str,
    others: &[Cloud],
) -> Vec<String> {
    let held = |_: &str, entry: &Entry| entry.clouds.contains_key(cloud);
    let unseen = seen_now(engine, manifest, others, &held);
    only_in(root, manifest, cloud, &unseen)
}

/// Lists each of `clouds` again that's said to hold a file `asked` picks
/// ([`refresh`]), and returns those that couldn't be: said, and holding
/// nothing as far as anyone can tell.
pub(super) fn seen_now<'a>(
    engine: &dyn Engine,
    manifest: &mut Manifest,
    clouds: &'a [Cloud],
    asked: &dyn Fn(&str, &Entry) -> bool,
) -> Vec<&'a str> {
    let mut unseen = Vec::new();
    for cloud in clouds {
        let counted = |(path, entry): (&String, &Entry)| {
            entry.clouds.contains_key(&cloud.name) && asked(path, entry)
        };
        if !manifest.files.iter().any(counted) {
            continue;
        }
        let listed = refresh(engine, manifest, cloud);
        if let Err(err) = listed {
            crate::said::warn(
                link_format::sentence!(
                    "{} couldn't be listed, so no copy there is counted.",
                    link_format::Name::new("storage", cloud.name.clone())
                ),
                &err,
            );
            unseen.push(cloud.name.as_str());
        }
    }
    unseen
}

/// Files whose copy in `cloud` is the only one of its version: not here,
/// and in no other cloud, those of `unseen` not counted. One no check
/// knows the version of is always its own only one ([`Entry::version`]).
/// Without the folder's `root`, where it is here isn't known, so a file no
/// other cloud has counts, here or not.
pub fn only_in(
    root: Option<&Path>,
    manifest: &Manifest,
    cloud: &str,
    unseen: &[&str],
) -> Vec<String> {
    manifest
        .files
        .iter()
        .filter(|(path, entry)| {
            let here = root.is_some_and(|root| {
                entry
                    .version(cloud)
                    .is_some_and(|version| is_here(root, path, &version))
            });
            entry.clouds.contains_key(cloud) && !here && !entry.has_another(cloud, unseen)
        })
        .map(|(path, _)| path.clone())
        .collect()
}

/// Whether the file at `path` in `root` is `version`: as long, and not
/// written since.
pub(super) fn is_here(root: &Path, path: &str, version: &Version) -> bool {
    use std::os::unix::fs::MetadataExt;
    files::parents_are_real(root, path)
        && std::fs::symlink_metadata(root.join(path)).is_ok_and(|here| {
            let modified = u64::try_from(here.mtime()).unwrap_or(0);
            let nanos = u32::try_from(here.mtime_nsec()).unwrap_or(0);
            here.is_file() && version.is(here.len(), modified, nanos)
        })
}

/// Where a file is, on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Here {
    /// Here, as it was last checked.
    Here,
    /// Here, but changed since it was last pushed.
    Changed,
    /// Here, never pushed.
    New,
    /// Only in the clouds.
    Offloaded,
}

/// A copy in one cloud, as `tree` shows it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Checked,
    Archived,
    Unchecked,
    Differs,
    Missing,
}

impl Mark {
    pub fn symbol(self) -> &'static str {
        match self {
            Mark::Checked => "✓",
            Mark::Archived => "A",
            Mark::Unchecked => "?",
            Mark::Differs => "≠",
            Mark::Missing => "✗",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub path: String,
    pub size: u64,
    pub here: Here,
    /// By cloud, in the order they were connected.
    pub clouds: Vec<(String, Mark)>,
}

/// `lnk storage list --tree`: every file under `prefix`, here or in a cloud.
pub fn tree(
    root: &Path,
    manifest: &Manifest,
    clouds: &[Cloud],
    prefix: &str,
) -> anyhow::Result<Vec<Row>> {
    let locals = files::walk(root, prefix)?;
    let here: std::collections::HashSet<&str> = locals.iter().map(|l| l.path.as_str()).collect();
    let mut rows = Vec::new();
    // A copy checked against what a file here was, before it changed,
    // differs from what it is; so does one of another size.
    let marks = |entry: Option<&Entry>, changed: Option<u64>| -> Vec<(String, Mark)> {
        clouds
            .iter()
            .map(|cloud| {
                let mark = match entry.and_then(|e| e.clouds.get(&cloud.name)) {
                    None => Mark::Missing,
                    Some(copy) if copy.differs => Mark::Differs,
                    Some(copy)
                        if changed
                            .is_some_and(|size| copy.checked.is_some() || copy.size != size) =>
                    {
                        Mark::Differs
                    }
                    Some(copy) if copy.checked.is_none() => Mark::Unchecked,
                    Some(copy) if copy.class.as_deref().is_some_and(is_archive) => Mark::Archived,
                    Some(_) => Mark::Checked,
                };
                (cloud.name.clone(), mark)
            })
            .collect()
    };
    for local in &locals {
        let entry = manifest.files.get(&local.path);
        // A copy only seen in a listing (`connect`, `tree --refresh`) has
        // no modification time to compare: only its size says it changed.
        let here = match entry {
            None => Here::New,
            Some(e)
                if e.size == local.size && (e.modified == local.modified || e.modified == 0) =>
            {
                Here::Here
            }
            Some(_) => Here::Changed,
        };
        rows.push(Row {
            path: local.path.clone(),
            size: local.size,
            here,
            clouds: marks(entry, (here == Here::Changed).then_some(local.size)),
        });
    }
    for (path, entry) in &manifest.files {
        if matches(prefix, path) && !here.contains(path.as_str()) {
            rows.push(Row {
                path: path.clone(),
                size: entry.size,
                here: Here::Offloaded,
                clouds: marks(Some(entry), None),
            });
        }
    }
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(rows)
}
