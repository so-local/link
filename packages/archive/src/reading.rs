//! Reading an archive as untrusted data: executing nothing, admitting
//! only `archive.toml` (its first entry), the root files beside it and
//! the folders it names, as plain files and folders, within the limits
//! and the space free here. An absolute path, `..`, a link, a device or
//! a duplicate entry is refused, naming the entry. It's staged in
//! `~/.lnk`, never in `~/Link`, and moved into place only once whole.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_files::layout::map::Entry;

use crate::{Manifest, Selection, limits};

/// One of a staged thing's folders, or its file where its kind keeps
/// each thing there as one.
#[derive(Clone, Debug)]
pub struct Folder {
    /// The location whose folder of a thing this is.
    pub(crate) location: crate::Location,
    /// Where it's staged.
    pub staged: PathBuf,
}

impl Folder {
    /// The location whose folder of a thing this is.
    pub fn entry(&self) -> Entry {
        self.location.entry
    }
}

/// A thing read from an archive, staged.
#[derive(Clone, Debug)]
pub struct StagedThing {
    pub selection: Selection,
    /// The word of its owner in `layout.toml`.
    pub owner: String,
    pub folders: Vec<Folder>,
}

/// An archive read whole into staging, removed when dropped.
#[derive(Debug)]
pub struct Staged {
    root: PathBuf,
    pub manifest: Manifest,
    pub things: Vec<StagedThing>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.root, std::fs::remove_dir_all(&self.root));
    }
}

/// A thing's folder in an archive, or its file: its location and its
/// path in the archive (`Agents/coder`, `.lnk/data/agents/coder`,
/// `Safe/Teams/suite.toml`).
type Planned = (crate::Location, String);

/// Where each thing's folders are in an archive, as its map says.
pub(crate) struct Plan {
    /// Each thing, its owner, and its folders.
    things: Vec<(Selection, String, Vec<Planned>)>,
}

impl Plan {
    /// Reads `manifest`: each thing's kind known here, each key of its map
    /// one this Link knows, each path inside the archive and apart from
    /// the others, and each thing a thing brings along one it holds.
    pub(crate) fn of(manifest: &Manifest) -> anyhow::Result<Self> {
        let limits = limits();
        let mut paths: BTreeMap<String, Entry> = BTreeMap::new();
        let mut homes = BTreeMap::new();
        // The locations an archive may carry a thing's folders of: each
        // owner's state.
        let carried: Vec<Entry> = link_files::layout::owners()
            .keys()
            .flat_map(|word| link_files::layout::state_locations(word))
            .map(|(_, entry)| entry)
            .collect();
        for (key, path) in &manifest.map {
            let home = match Entry::parse(key) {
                Ok(Entry::Home(home)) => Entry::Home(home),
                Ok(entry @ Entry::Hidden(_)) if carried.contains(&entry) => entry,
                Ok(_) => bail!(
                    "archive.toml maps {key}, which holds no thing's state: neither in the Link \
                     folder nor its data"
                ),
                Err(err) => bail!("archive.toml maps {key:?}, which this Link doesn't know: {err}"),
            };
            check_path(path).with_context(|| format!("archive.toml maps {key} to {path:?}"))?;
            ensure!(
                !limits.root_files.contains(path),
                "archive.toml maps {key} to {path}, the archive's own file"
            );
            for other in paths.keys() {
                ensure!(
                    !overlaps(path, other),
                    "archive.toml maps two locations where one is inside the other: {path} and {other}"
                );
            }
            paths.insert(path.clone(), home);
            homes.insert(home, path.clone());
        }
        let mut things = Vec::new();
        for key in manifest.things.keys() {
            let selection =
                Selection::parse(key).with_context(|| format!("in archive.toml's [{key:?}]"))?;
            let Some((owner, _)) = link_files::layout::owner_of_kind(selection.kind()) else {
                bail!(
                    "{selection} is a {}, which no kind here is",
                    selection.kind()
                );
            };
            let mut folders = Vec::new();
            for location in crate::locations(owner) {
                let Some(at) = homes.get(&location.entry) else {
                    // A folder it may have none of.
                    if location.optional {
                        continue;
                    }
                    bail!(
                        "archive.toml's map doesn't say where {} is, which holds {selection}",
                        location.entry.name()
                    );
                };
                folders.push((
                    location,
                    format!("{at}/{}", location.thing(selection.name())),
                ));
            }
            things.push((selection, owner.to_string(), folders));
        }
        ensure!(!things.is_empty(), "archive.toml names no thing");
        for (key, thing) in &manifest.things {
            for (label, brought) in &thing.with {
                let brought = Selection::parse(brought)
                    .with_context(|| format!("in archive.toml's [{key:?}] with.{label}"))?;
                ensure!(
                    brought.to_string() != *key
                        && manifest.things.contains_key(&brought.to_string()),
                    "archive.toml's [{key:?}] brings {brought}, which isn't another thing it holds"
                );
            }
        }
        let plan = Self { things };
        plan.listing(manifest)?;
        Ok(plan)
    }

    /// Reads what a list shows of `manifest`: its job and needs short
    /// single lines, and its picture a file of an admitted kind in one of
    /// its things' folders.
    fn listing(&self, manifest: &Manifest) -> anyhow::Result<()> {
        let limits = limits();
        let line = |what: &str, text: &str| -> anyhow::Result<()> {
            ensure!(
                !text.trim().is_empty()
                    && !text.contains('\n')
                    && text.chars().count() <= limits.max_listing_chars,
                "archive.toml's {what} {text:?} isn't one line of at most {} characters",
                limits.max_listing_chars
            );
            Ok(())
        };
        if !manifest.job.is_empty() {
            line("job", &manifest.job)?;
        }
        ensure!(
            manifest.needs.len() <= limits.max_needs,
            "archive.toml names {} needs, more than {}",
            manifest.needs.len(),
            limits.max_needs
        );
        for need in &manifest.needs {
            line("need", need)?;
        }
        if let Some(picture) = &manifest.picture {
            check_path(picture).with_context(|| format!("archive.toml's picture {picture:?}"))?;
            let kind = Path::new(picture)
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            ensure!(
                limits.picture_extensions.contains(&kind),
                "archive.toml's picture {picture} isn't one of {}",
                limits.picture_extensions.join(" or ")
            );
            ensure!(
                self.admits(picture, false),
                "archive.toml's picture {picture} isn't in one of its things' folders"
            );
        }
        Ok(())
    }

    /// Each thing's folders, by their paths in the archive, each with its
    /// location.
    pub(crate) fn folders(&self) -> impl Iterator<Item = (&str, crate::Location)> {
        self.things
            .iter()
            .flat_map(|(_, _, f)| f)
            .map(|(location, at)| (at.as_str(), *location))
    }

    /// Whether `path` may be in the archive: in one of its things'
    /// folders, or a folder leading to one.
    fn admits(&self, path: &str, dir: bool) -> bool {
        self.things
            .iter()
            .flat_map(|(_, _, f)| f)
            .any(|(location, at)| {
                (path == at && dir != location.file)
                    || (!location.file && path.starts_with(&format!("{at}/")))
                    || (dir && at.starts_with(&format!("{path}/")))
            })
    }
}

/// Whether one of two archive paths is the other or inside it.
fn overlaps(a: &str, b: &str) -> bool {
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

/// A path in the archive: relative, plain names only, within its limit.
pub(crate) fn check_path(path: &str) -> anyhow::Result<()> {
    ensure!(
        path.len() <= limits().max_path_bytes,
        "its path is longer than {} bytes",
        limits().max_path_bytes
    );
    ensure!(!path.is_empty(), "its path is empty");
    for component in Path::new(path).components() {
        match component {
            Component::Normal(name) if name != "." && !name.is_empty() => {}
            _ => bail!("{path:?} isn't a plain path inside the archive"),
        }
    }
    ensure!(
        !path.contains('\\') && !path.contains("//"),
        "{path:?} isn't a plain path inside the archive"
    );
    Ok(())
}

/// An archive's decompressed bytes, never more than an archive may hold
/// with its headers, however small the file.
pub(crate) fn decoded(file: std::fs::File) -> impl Read {
    let limits = limits();
    let most = limits
        .max_bytes
        .saturating_add(limits.max_entries.saturating_mul(2048));
    flate2::read::GzDecoder::new(file).take(most)
}

/// A GNU long name's text: the next entry's path, within the limit.
fn long_name<R: Read>(entry: &mut tar::Entry<R>) -> anyhow::Result<String> {
    let most = limits().max_path_bytes as u64 + 1;
    ensure!(
        entry.size() <= most,
        "a long name longer than {} bytes",
        limits().max_path_bytes
    );
    let mut bytes = Vec::new();
    entry.take(most).read_to_end(&mut bytes)?;
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    let text =
        String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("an entry's path isn't UTF-8"))?;
    Ok(text.trim_end_matches('/').to_string())
}

/// An archive's `archive.toml` alone: its first entry, read within its
/// limit, nothing else read.
pub fn read_manifest(archive: &Path) -> anyhow::Result<Manifest> {
    let file =
        std::fs::File::open(archive).with_context(|| format!("reading {}", archive.display()))?;
    let mut tar = tar::Archive::new(decoded(file));
    let mut entries = tar
        .entries()
        .with_context(|| format!("reading {}", archive.display()))?
        .raw(true);
    let entry = entries
        .next()
        .with_context(|| format!("{} is empty", archive.display()))?
        .with_context(|| format!("reading {}", archive.display()))?;
    manifest_of(entry).with_context(|| format!("in {}", archive.display()))
}

fn manifest_of<R: Read>(mut entry: tar::Entry<R>) -> anyhow::Result<Manifest> {
    let limits = limits();
    let path = entry_path(&entry)?;
    ensure!(
        path == limits.manifest && entry.header().entry_type() == tar::EntryType::Regular,
        "its first entry is {path}, not {}: it isn't an archive",
        limits.manifest
    );
    ensure!(
        entry.size() <= limits.max_manifest_bytes,
        "{} is larger than {} bytes",
        limits.manifest,
        limits.max_manifest_bytes
    );
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .with_context(|| format!("reading {}", limits.manifest))?;
    link_files::saved::parse(&text).with_context(|| format!("reading {}", limits.manifest))
}

fn entry_path<R: Read>(entry: &tar::Entry<R>) -> anyhow::Result<String> {
    let bytes = entry.path_bytes();
    let path = std::str::from_utf8(&bytes)
        .map_err(|_| anyhow::anyhow!("an entry's path isn't UTF-8"))?
        .trim_end_matches('/')
        .to_string();
    check_path(&path).with_context(|| format!("entry {:?}", link_format::clean(&path)))?;
    Ok(path)
}

/// Reads archive `archive` whole into a new folder in `staging`, checking
/// every entry as it goes: what it holds is staged only when all of it
/// is admitted, and its things' folders are all there. Its files may
/// hold `max_bytes` in all, counted as they're written, whatever its
/// entries say of themselves, and never more than any archive may or
/// than the space free here.
pub fn stage(archive: &Path, staging: &Path, max_bytes: u64) -> anyhow::Result<Staged> {
    stage_within(archive, staging, max_bytes, limits(), &|root| {
        link_files::fs::free_bytes(root)
    })
}

/// [`stage`], within `limits`, with the bytes `free` says are free where
/// it's staged.
pub(crate) fn stage_within(
    archive: &Path,
    staging: &Path,
    max_bytes: u64,
    limits: &crate::limits::Limits,
    free: &dyn Fn(&Path) -> anyhow::Result<u64>,
) -> anyhow::Result<Staged> {
    link_files::create_private_dir(staging)
        .with_context(|| format!("creating {}", staging.display()))?;
    let root = staging.join(link_files::layout::temporary_name());
    link_files::create_private_dir(&root)
        .with_context(|| format!("creating {}", root.display()))?;
    let mut staged = Staged {
        root: root.clone(),
        manifest: Manifest::default(),
        things: Vec::new(),
    };
    let (most, free) = (limits.max_bytes.min(max_bytes), free(&root)?);
    let budget = most.min(free);
    let file =
        std::fs::File::open(archive).with_context(|| format!("reading {}", archive.display()))?;
    let mut tar = tar::Archive::new(decoded(file));
    let mut entries = tar
        .entries()
        .with_context(|| format!("reading {}", archive.display()))?
        .raw(true);
    let within = || format!("in {}", archive.display());
    let first = entries
        .next()
        .with_context(|| format!("{} is empty", archive.display()))?
        .with_context(within)?;
    staged.manifest = manifest_of(first).with_context(within)?;
    let plan = Plan::of(&staged.manifest).with_context(within)?;
    let mut seen = BTreeSet::from([limits.manifest.clone()]);
    let (mut count, mut bytes) = (1u64, 0u64);
    let counted = |count: u64| {
        ensure!(
            count <= limits.max_entries,
            "{} holds more than {} entries, the folders its paths make among them",
            archive.display(),
            limits.max_entries
        );
        Ok(())
    };
    // The folders made for a path under them, which no entry named first.
    let mut made = BTreeSet::new();
    let mut long: Option<String> = None;
    for entry in entries {
        let mut entry = entry.with_context(within)?;
        count += 1;
        counted(count)?;
        let kind = entry.header().entry_type();
        if kind == tar::EntryType::GNULongName {
            ensure!(
                long.is_none(),
                "{} holds two long names for one entry",
                archive.display()
            );
            long = Some(long_name(&mut entry).with_context(within)?);
            continue;
        }
        let path = match long.take() {
            Some(path) => {
                check_path(&path)
                    .with_context(|| format!("entry {:?}", link_format::clean(&path)))
                    .with_context(within)?;
                path
            }
            None => entry_path(&entry).with_context(within)?,
        };
        let dir = match kind {
            tar::EntryType::Regular | tar::EntryType::Continuous => false,
            tar::EntryType::Directory => true,
            other => bail!(
                "{} holds {path}, a {}, which an archive never does: only plain files and folders",
                archive.display(),
                describe(other)
            ),
        };
        ensure!(
            seen.insert(path.clone()),
            "{} holds {path} twice",
            archive.display()
        );
        let root_file = !dir && limits.root_files.contains(&path);
        ensure!(
            root_file || plan.admits(&path, dir),
            "{} holds {path}, which isn't in a thing archive.toml names",
            archive.display()
        );
        // Each folder on its way, before any is made.
        for (at, _) in path.match_indices('/') {
            let folder = &path[..at];
            if !seen.contains(folder) && !made.contains(folder) {
                made.insert(folder.to_string());
                count += 1;
                counted(count)?;
            }
        }
        let to = root.join(&path);
        if dir {
            make_dirs(&to)?;
            continue;
        }
        if let Some(parent) = to.parent() {
            make_dirs(parent)?;
        }
        let mut out = create_new_private(&to)?;
        let size = entry.size();
        // One past what's left tells more than it from exactly it.
        let left = budget - bytes;
        let copied = std::io::copy(
            &mut (&mut entry).take(size.min(left.saturating_add(1))),
            &mut out,
        )
        .with_context(|| format!("staging {path}"))?;
        if copied > left {
            match free < most {
                true => bail!(
                    "{} holds more than the {free} bytes free here",
                    archive.display()
                ),
                false => bail!(
                    "{} holds more than {most} bytes, the most it may hold here",
                    archive.display()
                ),
            }
        }
        bytes += copied;
        ensure!(copied == size, "{} ends inside {path}", archive.display());
    }
    for (selection, owner, folders) in plan.things {
        let mut staged_folders = Vec::new();
        for (location, at) in folders {
            let folder = root.join(&at);
            let there = match location.file {
                true => folder.is_file(),
                false => folder.is_dir(),
            };
            if !there && location.optional {
                continue;
            }
            ensure!(
                there,
                "{} names {selection}, but doesn't hold its {} {at}",
                archive.display(),
                if location.file { "file" } else { "folder" }
            );
            staged_folders.push(Folder {
                location,
                staged: folder,
            });
        }
        staged.things.push(StagedThing {
            selection,
            owner,
            folders: staged_folders,
        });
    }
    Ok(staged)
}

fn describe(kind: tar::EntryType) -> &'static str {
    match kind {
        tar::EntryType::Symlink => "symbolic link",
        tar::EntryType::Link => "hard link",
        tar::EntryType::Char | tar::EntryType::Block => "device",
        tar::EntryType::Fifo => "named pipe",
        _ => "special entry",
    }
}

/// Folder `path` and those leading to it, each only this user's.
pub(crate) fn make_dirs(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .with_context(|| format!("creating {}", path.display()))
}

/// A new file only this user reads, never one already there.
fn create_new_private(path: &Path) -> anyhow::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))
}

impl Staged {
    /// The staged thing selected as `selection`.
    pub fn thing(&self, selection: &Selection) -> Option<&StagedThing> {
        self.things.iter().find(|t| &t.selection == selection)
    }
}
