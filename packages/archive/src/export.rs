//! Export: the things you select written to one archive, each thing's
//! folders under `~/Link` copied whole, and its folder in `~/.lnk/data`
//! where it has one, laid out at the default paths a new machine has,
//! whatever this machine's map says. A file its owner
//! carries in place of its own ([`crate::Owner::carry`]) goes instead,
//! and one it leaves out stays out, so the archive holds nothing of this
//! machine's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_files::layout::map::Entry;

use crate::{Location, Manifest, Owners, Roots, Selection, Thing, ThingFolders, Writer};

/// What an export wrote.
#[derive(Debug)]
pub struct Exported {
    pub path: PathBuf,
    /// Each thing and the bytes of its files.
    pub things: Vec<(Selection, u64)>,
}

/// Where an export of `things` goes when no file is named:
/// `~/Link/Archive/<name>.tar.gz` for one, `<date>.tar.gz` for several.
pub fn default_name(roots: &Roots, things: &[Selection], today: &str) -> PathBuf {
    let base = match things {
        [one] => one.name().to_string(),
        _ => today.to_string(),
    };
    roots.archive().join(format!("{base}.tar.gz"))
}

/// Every thing here of every kind an owner here exports, sorted.
pub fn everything(roots: &Roots, owners: &dyn Owners) -> anyhow::Result<Vec<Selection>> {
    let mut found = Vec::new();
    for (word, owner) in link_files::layout::owners() {
        let Some(kind) = &owner.kind else { continue };
        if owners.of(kind).is_none() {
            continue;
        }
        let mut names = std::collections::BTreeSet::new();
        // A thing is here while its folders under `~/Link` are, or, where
        // its kind keeps each thing as one file, while that file is.
        let locations = crate::locations(word);
        let by_file = locations.iter().any(|l| l.file);
        for location in locations {
            let Entry::Home(home) = location.entry else {
                continue;
            };
            if by_file && !location.file {
                continue;
            }
            let dir = home.at(&roots.link);
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let file = entry.file_name().to_string_lossy().into_owned();
                let name = match location.file {
                    true => link_files::layout::thing_of_file(&file)
                        .filter(|_| entry.file_type().is_ok_and(|t| t.is_file())),
                    false => entry
                        .file_type()
                        .is_ok_and(|t| t.is_dir())
                        .then_some(file.as_str()),
                };
                if let Some(name) = name
                    && link_machine::machine::check_name(name).is_ok()
                    && !link_files::layout::reserved(word).contains(name)
                {
                    names.insert(name.to_string());
                }
            }
        }
        for name in names {
            found.push(Selection::new(kind, &name)?);
        }
    }
    Ok(found)
}

/// Thing `selection`'s folders here, each under `~/Link` there as a
/// folder, or a file where its kind keeps each thing there as one, its
/// data where it has one.
fn here(roots: &Roots, selection: &Selection) -> anyhow::Result<(ThingFolders, Vec<Location>)> {
    let Some((word, _)) = link_files::layout::owner_of_kind(selection.kind()) else {
        bail!(
            "{selection} is a {}, which no kind here is",
            selection.kind()
        );
    };
    let mut folders = Vec::new();
    let mut homes = Vec::new();
    for location in crate::locations(word) {
        let folder = roots.folder(&location, selection.name());
        let there = folder.symlink_metadata().is_ok_and(|m| {
            if location.file {
                m.is_file()
            } else {
                m.is_dir()
            }
        });
        if !there && location.optional {
            // No data yet, as a thing that never ran has none, or no
            // folder of a thing that is its file.
            continue;
        }
        ensure!(
            there,
            "{selection} isn't here: {} isn't a {}",
            folder.display(),
            if location.file { "file" } else { "folder" }
        );
        folders.push((location.entry, folder));
        homes.push(location);
    }
    Ok((
        ThingFolders {
            kind: selection.kind().into(),
            name: selection.name().into(),
            folders,
        },
        homes,
    ))
}

/// Writes `things` to a new archive at `out`, refusing a file already
/// there, with each thing their owners say they bring along. Each is
/// checked by its owner and refused while it runs, before anything is
/// written.
pub fn export(
    roots: &Roots,
    things: &[Selection],
    owners: &dyn Owners,
    out: &Path,
    description: &str,
    deleted: Option<&str>,
) -> anyhow::Result<Exported> {
    ensure!(!things.is_empty(), "nothing to export");
    // Where each owner writes the files it carries in place of its own,
    // removed however the export ends.
    let staging = Carrying::new(roots)?;
    let mut found = Vec::new();
    let mut manifest = Manifest {
        title: String::new(),
        description: description.into(),
        deleted: deleted.map(str::to_string),
        map: BTreeMap::new(),
        things: BTreeMap::new(),
        ..Manifest::default()
    };
    // Those selected, then each one a thing brings along, once.
    let mut queue: Vec<Selection> = Vec::new();
    for selection in things {
        if !queue.contains(selection) {
            queue.push(selection.clone());
        }
    }
    let mut next = 0;
    while let Some(selection) = queue.get(next).cloned() {
        next += 1;
        let selection = &selection;
        let Some(owner) = owners.of(selection.kind()) else {
            bail!(
                "no module here exports {}s, so {selection} can't be exported",
                selection.kind()
            );
        };
        let (thing, homes) = here(roots, selection)?;
        owner
            .check(&thing)
            .with_context(|| format!("{selection} can't be exported"))?;
        if let Some(running) = owner.running(&thing)? {
            bail!(
                "{selection} is running, so its files may change while they're copied: {} stops it",
                running.stop
            );
        }
        let carried = staging.ask(owner, &thing, selection)?;
        for location in &homes {
            manifest
                .map
                .insert(location.entry.name(), crate::archived(location.entry));
        }
        // What it brings goes next, in its owner's order, as import
        // lists it.
        let with: Vec<(String, Selection)> = carried.with.clone().into_iter().collect();
        let order = match with.is_empty() {
            true => Vec::new(),
            false => owner.order(&thing)?,
        };
        for (_, brought) in crate::import::in_order(with, &order) {
            if !queue.contains(&brought) {
                queue.push(brought);
            }
        }
        manifest.things.insert(
            selection.to_string(),
            Thing {
                with: carried
                    .with
                    .iter()
                    .map(|(label, brought)| (label.clone(), brought.to_string()))
                    .collect(),
            },
        );
        found.push((selection.clone(), thing, homes, carried.replaced));
    }
    if let Some(parent) = out.parent() {
        crate::reading::make_dirs(parent)?;
    }
    // Written beside it under a name of Link's own, then linked to its
    // name, which refuses one there: never an archive written in part
    // under its name.
    if out.symlink_metadata().is_ok() {
        bail!(
            "{} is there already, and an archive never overwrites a file: name another with --to",
            out.display()
        );
    }
    let beside = out.with_file_name(link_files::layout::temporary_name());
    let file = create_new(&beside)?;
    let written = (|| -> anyhow::Result<Vec<(Selection, u64)>> {
        let mut writer = Writer::new(std::io::BufWriter::new(file));
        writer.file(
            &crate::limits().manifest,
            link_files::saved::print(&manifest)?.as_bytes(),
        )?;
        let mut sizes = Vec::new();
        for (selection, thing, homes, replaced) in &found {
            let mut bytes = 0;
            for ((_, folder), location) in thing.folders.iter().zip(homes) {
                let at = format!(
                    "{}/{}",
                    crate::archived(location.entry),
                    location.thing(selection.name())
                );
                bytes += match location.file {
                    true => writer.file_replacing(&at, folder, replaced)?,
                    false => writer.tree_replacing(&at, folder, replaced)?,
                };
            }
            sizes.push((selection.clone(), bytes));
        }
        use std::io::Write;
        writer.finish()?.flush()?;
        Ok(sizes)
    })();
    let linked = written.and_then(|things| match std::fs::hard_link(&beside, out) {
        Ok(()) => Ok(things),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => bail!(
            "{} is there already, and an archive never overwrites a file: name another with --to",
            out.display()
        ),
        Err(err) => Err(err).with_context(|| format!("writing {}", out.display())),
    });
    let _ = std::fs::remove_file(&beside);
    linked.map(|things| Exported {
        path: out.into(),
        things,
    })
}

/// An export's staging folder in `~/.lnk`, a folder in it for each thing
/// whose owner carries files in place of its own: removed when
/// dropped.
struct Carrying {
    root: PathBuf,
}

impl Carrying {
    fn new(roots: &Roots) -> anyhow::Result<Self> {
        let root = roots.staging().join(link_files::layout::temporary_name());
        crate::reading::make_dirs(&root)?;
        Ok(Self { root })
    }

    /// What `owner` carries in place of `thing`'s own folders: each
    /// inside one of its folders, each replacement inside the folder it
    /// was given, else refused.
    fn ask(
        &self,
        owner: &dyn crate::Owner,
        thing: &ThingFolders,
        selection: &Selection,
    ) -> anyhow::Result<crate::Carried> {
        let given = self.root.join(selection.to_string());
        crate::reading::make_dirs(&given)?;
        let carried = owner
            .carry(thing, &given)
            .with_context(|| format!("{selection} can't be exported"))?;
        for r in &carried.replaced {
            // A file of its own, inside one of its folders, or the one
            // file a thing is where its kind keeps it as one.
            ensure!(
                thing.folders.iter().any(|(_, folder)| {
                    (r.file.starts_with(folder) && &r.file != folder)
                        || (&r.file == folder && folder.is_file() && r.with.is_some())
                }),
                "{selection}'s owner carries a file in place of {}, which isn't one of its own",
                r.file.display()
            );
            if let Some(with) = &r.with {
                ensure!(
                    with.starts_with(&given) && with != &given,
                    "{selection}'s owner carries {}, which isn't in the folder it was given",
                    with.display()
                );
            }
        }
        Ok(carried)
    }
}

impl Drop for Carrying {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A new file at `path`, refusing one already there.
fn create_new(path: &Path) -> anyhow::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(file) => Ok(file),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => bail!(
            "{} is there already, and an archive never overwrites a file: name another with --to",
            path.display()
        ),
        Err(err) => Err(err).with_context(|| format!("creating {}", path.display())),
    }
}
