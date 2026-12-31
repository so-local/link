//! Export: the things you select written to one archive, each thing's
//! folders under `~/Link` copied whole, and its folder in `~/.lnk/data`
//! where it has one, laid out at the default paths a new machine has,
//! whatever this machine's map says. A file its owner
//! carries in place of its own ([`crate::Owner::carry`]) goes instead,
//! and one it leaves out stays out, so the archive holds nothing of this
//! machine's.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail, ensure};
use link_files::layout::map::Entry;

use crate::{Location, Manifest, Owners, Replaced, Roots, Selection, Thing, ThingFolders, Writer};

mod copies;

/// What an export wrote.
#[derive(Debug)]
pub struct Exported {
    pub path: PathBuf,
    /// Each thing and the bytes of its files.
    pub things: Vec<(Selection, u64)>,
    /// What their owners say of what they carried.
    pub notes: Vec<String>,
    /// Whether one has something the archive doesn't hold, as `notes` says.
    pub missing: bool,
    /// Each file the archive holds, by its path in it.
    pub files: Vec<String>,
    /// What was left out as asked, by its path in its thing's folder.
    pub left_out: Vec<(Selection, String)>,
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
    write(roots, things, owners, out, description, deleted, &[])
}

/// [`export`], each file and folder of `without` left out: a path in a
/// thing's folder or in its files folder. One no thing holds is refused.
pub fn export_without(
    roots: &Roots,
    things: &[Selection],
    owners: &dyn Owners,
    out: &Path,
    description: &str,
    without: &[PathBuf],
) -> anyhow::Result<Exported> {
    write(roots, things, owners, out, description, None, without)
}

fn write(
    roots: &Roots,
    things: &[Selection],
    owners: &dyn Owners,
    out: &Path,
    description: &str,
    deleted: Option<&str>,
    without: &[PathBuf],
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
    let mut notes = Vec::new();
    let mut missing = false;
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
        notes.extend(carried.notes);
        missing |= carried.missing;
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
    let (left_out, asked) = leave_out(roots, &mut found, without)?;
    // The folders whose entries this makes: the archive's, and each one
    // made for it, with the one above the first of them.
    let mut changed = Vec::new();
    if let Some(parent) = out.parent() {
        for folder in parent.ancestors() {
            changed.push(folder);
            if folder.as_os_str().is_empty() || folder.is_dir() {
                break;
            }
        }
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
    let written = (|| -> anyhow::Result<Written> {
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
        writer.ensure_left_out(&asked)?;
        use std::io::Write;
        let files = writer.files()[1..].to_vec();
        let mut whole = writer.finish()?;
        whole.flush()?;
        // On the disk before it has its name: a deletion removes what it
        // holds once this returns, and the machine may stop right after.
        whole
            .get_ref()
            .sync_all()
            .with_context(|| format!("saving {} to the disk", out.display()))?;
        Ok((sizes, files))
    })();
    let linked = written.and_then(|written| match std::fs::hard_link(&beside, out) {
        Ok(()) => Ok(written),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => bail!(
            "{} is there already, and an archive never overwrites a file: name another with --to",
            out.display()
        ),
        Err(err) => Err(err).with_context(|| format!("writing {}", out.display())),
    });
    link_format::aside_unless_missing(&beside, std::fs::remove_file(&beside));
    let (things, files) = linked?;
    if let Err(err) = changed.into_iter().try_for_each(sync_folder) {
        // Not one to count on: gone, so the same command can be run again.
        link_format::aside_unless_missing(out, std::fs::remove_file(out));
        return Err(err);
    }
    Ok(Exported {
        path: out.into(),
        things,
        notes,
        missing,
        files,
        left_out,
    })
}

/// Each thing with its files' bytes, and each file written.
type Written = (Vec<(Selection, u64)>, Vec<String>);

/// A thing as an export found it: its folders, where each goes, and what
/// goes in place of its files.
type Found = (Selection, ThingFolders, Vec<Location>, Vec<Replaced>);

/// The folder of a thing's folder that holds its files.
const FILES: &str = "home";

/// Leaves each path of `without` out of the things `found`, wherever one
/// holds it; returns each left out. A path none holds is refused: what a
/// person thinks is left out never goes.
fn leave_out(roots: &Roots, found: &mut [Found], without: &[PathBuf]) -> anyhow::Result<LeftOut> {
    let mut left = Vec::new();
    let mut asked = Vec::new();
    for path in without {
        let shown = path.display();
        ensure!(
            path.components().next().is_some()
                && !path.components().any(|part| part == Component::ParentDir),
            "--without {shown:?} names no file or folder of a thing's: give its path there, \
             without '..'"
        );
        let held = left.len();
        let copied = copies::of(path);
        for (selection, thing, homes, replaced) in found.iter_mut() {
            for ((_, folder), location) in thing.folders.iter().zip(homes) {
                // Only its files and data: an archive without its
                // settings imports nowhere.
                if location.file || *folder != roots.folder(location, selection.name()) {
                    continue;
                }
                let control = [roots.link.join("Safe"), roots.hidden.join("safe")];
                if control.iter().any(|safe| folder.starts_with(safe)) {
                    continue;
                }
                let targets: Vec<PathBuf> = match copied.is_empty() {
                    false => copied
                        .iter()
                        .flat_map(|copied| copied.in_folder(folder, replaced))
                        // The agent's own folder goes whole, beside them.
                        .chain((copied.len() > 1).then(|| folder.join("agent")))
                        .collect(),
                    true => vec![folder.join(path), folder.join(FILES).join(path)],
                };
                for at in targets {
                    let Ok(within) = at.strip_prefix(folder) else {
                        continue;
                    };
                    let within: PathBuf = within.components().collect();
                    ensure!(
                        !within.as_os_str().is_empty(),
                        "--without {shown} is the whole of {selection}: leave it out of \
                         --select instead"
                    );
                    let on_disk = spelled(folder, &within, identity);
                    // What its owner carries there from a store is nowhere
                    // on the disk, and stays out all the same.
                    let carried = replaced
                        .iter()
                        .any(|r| r.file.starts_with(folder.join(&within)));
                    let Some(within) = on_disk
                        .clone()
                        .or_else(|| (!copied.is_empty() && carried).then(|| within.clone()))
                    else {
                        continue;
                    };
                    let at = folder.join(&within);
                    replaced.retain(|r| !r.file.starts_with(&at));
                    if on_disk.is_some() {
                        asked.push(at.clone());
                        replaced.insert(
                            0,
                            Replaced {
                                file: at,
                                with: None,
                            },
                        );
                    }
                    left.push((selection.clone(), within.display().to_string()));
                }
            }
        }
        // Chats or memory not there yet are no mistake: none goes.
        // A chat named must be one that's there: its jobs going too says
        // nothing of that.
        let found_it = match copied.as_slice() {
            [copies::Copied::Chats(Some(one))] => left[held..].iter().any(|(_, at)| {
                Path::new(at)
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(one.as_os_str()))
            }),
            [] => left.len() > held,
            named => left.len() > held || named.iter().all(copies::Copied::whole),
        };
        ensure!(
            found_it,
            "--without {shown} names nothing here: give a path as it is in the thing's folder \
             or its files folder"
        );
    }
    if !without.is_empty() {
        for (_, thing, _, replaced) in found.iter_mut() {
            for (_, folder) in &thing.folders {
                for at in copies::indexes(folder, replaced) {
                    replaced.retain(|r| !r.file.starts_with(&at));
                    if identity(&at).is_some() {
                        asked.push(at.clone());
                        replaced.insert(
                            0,
                            Replaced {
                                file: at,
                                with: None,
                            },
                        );
                    }
                }
            }
        }
    }
    Ok((left, asked))
}

/// Each path left out: as listed, and where it is here.
type LeftOut = (Vec<(Selection, String)>, Vec<PathBuf>);

/// `path` in `folder` as the disk spells it, a name at a time, or none
/// where nothing is. A disk may find a name whatever its case or an
/// accent's form: the one it finds is the entry with the same `identity`.
pub(crate) fn spelled(
    folder: &Path,
    path: &Path,
    identity: impl Fn(&Path) -> Option<(u64, u64)>,
) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for part in path.components() {
        let names: Vec<_> = std::fs::read_dir(&at)
            .ok()?
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        let name = match names.iter().find(|name| *name == part.as_os_str()) {
            Some(name) => name,
            None => {
                let found = identity(&at.join(part))?;
                names
                    .iter()
                    .find(|name| identity(&at.join(name)) == Some(found))?
            }
        };
        at.push(name);
    }
    at.strip_prefix(folder).ok().map(Path::to_path_buf)
}

/// What the disk has at `path`: its device and inode, no link followed.
pub(crate) fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    path.symlink_metadata()
        .ok()
        .map(|meta| (meta.dev(), meta.ino()))
}

/// An export's staging folder in `~/.lnk`, a folder in it for each thing
/// whose owner carries files in place of its own: removed when
/// dropped.
pub(crate) struct Carrying {
    root: PathBuf,
}

impl Carrying {
    pub(crate) fn new(roots: &Roots) -> anyhow::Result<Self> {
        let root = roots.staging().join(link_files::layout::temporary_name());
        crate::reading::make_dirs(&root)?;
        Ok(Self { root })
    }

    /// What `owner` carries in place of `thing`'s own folders: each
    /// inside one of its folders, each replacement inside the folder it
    /// was given, else refused.
    pub(crate) fn ask(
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
        link_format::aside_unless_missing(&self.root, std::fs::remove_dir_all(&self.root));
    }
}

/// The names in `folder` as they are now, on the disk.
fn sync_folder(folder: &Path) -> anyhow::Result<()> {
    let folder = match folder.as_os_str().is_empty() {
        true => Path::new("."),
        false => folder,
    };
    std::fs::File::open(folder)
        .and_then(|folder| folder.sync_all())
        .with_context(|| format!("saving {} to the disk", folder.display()))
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
