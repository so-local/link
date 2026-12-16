//! Import: an archive read and checked whole, then each thing named,
//! moved into place under that name and adopted by its owner as a new
//! thing, each thing another brings along before it. Nothing is
//! installed, connected or started.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};

use crate::names::{self, Ask};
use crate::{Missing, Owners, Pick, Roots, Selection, Setup, StagedThing, ThingFolders, stage};

/// One thing imported.
#[derive(Debug)]
pub struct ImportedThing {
    /// As the archive named it.
    pub was: Selection,
    /// The name it took here.
    pub name: String,
    /// What it still needs here, each with how it's set up.
    pub missing: Vec<Missing>,
    /// What its owner said of adopting it.
    pub notes: Vec<String>,
    /// What it is here, label by label, as its owner says, each value
    /// one list in its order: a team's `Lead` and `Members`.
    pub facts: Vec<(String, Vec<String>)>,
    /// What it may reach here, each as the flag that grants it.
    pub opens: Vec<String>,
    /// The command that takes back one of `opens`, given its flag.
    pub take_back: Option<String>,
    /// The command that starts it.
    pub next: String,
    /// The command that moves it to a cloud, `<cloud>` in the cloud's
    /// place.
    pub moves: Option<String>,
    /// Whether another thing imported with it brought it along, unpicked,
    /// whose command starts it too.
    pub brought: bool,
    /// The things it brought along, each as it's selected here
    /// (`agent.ceo`), in its owner's order.
    pub with: Vec<Selection>,
}

/// What an import brought, in the archive's order: each thing asked for,
/// then each thing it brings along in its owner's order
/// ([`crate::Owner::order`]), as a team's lead and then its members.
/// Its names were asked in the same order.
#[derive(Debug)]
pub struct Imported {
    pub things: Vec<ImportedThing>,
}

/// Imports archive `archive`: the things `picks` name, else all of them,
/// with each thing one of them brings along.
pub fn import(
    archive: &Path,
    roots: &Roots,
    picks: Option<&[Pick]>,
    owners: &dyn Owners,
    mut ask: Option<&mut dyn Ask>,
) -> anyhow::Result<Imported> {
    let staged = stage(archive, &roots.staging())?;
    let picked: Vec<(&StagedThing, Option<&str>)> = match picks {
        None => staged.things.iter().map(|t| (t, None)).collect(),
        Some(picks) => picks
            .iter()
            .map(|pick| match staged.thing(&pick.thing) {
                Some(thing) => Ok((thing, pick.to.as_deref())),
                None => bail!("{} isn't in {}", pick.thing, archive.display()),
            })
            .collect::<anyhow::Result<_>>()?,
    };
    // Those `--select` names; none when it names none.
    let selected: Vec<Selection> = picks
        .into_iter()
        .flatten()
        .map(|pick| pick.thing.clone())
        .collect();
    let all = with_brought(&staged, picked)?;
    let adoption = adoption_order(&staged, &all)?;
    // Every thing checked before anything is asked or moved, each owner
    // saying the order of what it brings.
    let mut orders: BTreeMap<Selection, Vec<String>> = BTreeMap::new();
    for (thing, _) in &all {
        let Some(owner) = owners.of(thing.selection.kind()) else {
            bail!(
                "no module here imports {}s, so {} can't be imported",
                thing.selection.kind(),
                thing.selection
            );
        };
        let folders = staged_folders(thing);
        owner.check(&folders).with_context(|| {
            format!(
                "{} in {} can't be imported",
                thing.selection,
                archive.display()
            )
        })?;
        if !brought(&staged, &thing.selection).is_empty() {
            let order = owner.order(&folders).with_context(|| {
                format!(
                    "{} in {} can't be imported",
                    thing.selection,
                    archive.display()
                )
            })?;
            orders.insert(thing.selection.clone(), order);
        }
    }
    let order = presented(&staged, &all, &orders);
    let mut names: Vec<(Selection, String)> = Vec::new();
    for (thing, given) in &order {
        let kind = thing.selection.kind();
        let reserved = link_files::layout::reserved(&thing.owner);
        let taken = |name: &str| {
            reserved.contains(name)
                || roots.taken(&thing.owner, name)
                || names.iter().any(|(s, n)| s.kind() == kind && n == name)
        };
        let name = names::choose(
            kind,
            thing.selection.name(),
            *given,
            &taken,
            ask.as_mut().map(|a| &mut **a as &mut dyn Ask),
        )?;
        names.push((thing.selection.clone(), name));
    }
    let name_of = |selection: &Selection| {
        names
            .iter()
            .find(|(s, _)| s == selection)
            .map(|(_, n)| n.as_str())
            .expect("every thing is named above")
    };
    let mut things: Vec<ImportedThing> = Vec::new();
    // What's imported stays when a later thing fails, and the error says
    // which.
    let so_far = |things: &[ImportedThing], err: anyhow::Error| match things {
        [] => err,
        done => err.context(format!(
            "imported {} before it stopped",
            done.iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    };
    for thing in &adoption {
        let name = name_of(&thing.selection).to_string();
        let owner = owners.of(thing.selection.kind()).expect("checked above");
        // Each thing it brings, as it's selected here, adopted before it.
        let with: Vec<(String, Selection)> = in_order(
            brought(&staged, &thing.selection),
            orders
                .get(&thing.selection)
                .map(Vec::as_slice)
                .unwrap_or_default(),
        )
        .into_iter()
        .filter_map(|(label, other)| Some((label, other.named(name_of(&other)).ok()?)))
        .collect();
        let placed = place(roots, thing, &name).map_err(|e| so_far(&things, e))?;
        let folders = ThingFolders {
            kind: thing.selection.kind().into(),
            name: name.clone(),
            folders: placed.clone(),
        };
        let told = with
            .iter()
            .map(|(label, here)| (label.clone(), here.to_string()))
            .collect();
        let (adopted, shown) = match owner.adopt_shown(&folders, thing.selection.name(), &told) {
            Ok(adopted) => adopted,
            Err(err) => {
                for (_, folder) in &placed {
                    let _ = match folder.is_dir() {
                        true => std::fs::remove_dir_all(folder),
                        false => std::fs::remove_file(folder),
                    };
                }
                return Err(so_far(
                    &things,
                    err.context(format!("{} wasn't imported", thing.selection)),
                ));
            }
        };
        let missing = owner.missing(&folders).unwrap_or_else(|err| {
            vec![Missing {
                what: format!("What it needs couldn't be read: {err:#}"),
                setup: Setup::Start,
            }]
        });
        // Brought along, and not picked by name: the bringer's command
        // starts it.
        let was_brought = !selected.contains(&thing.selection)
            && all.iter().any(|(other, _)| {
                brought(&staged, &other.selection)
                    .iter()
                    .any(|(_, s)| *s == thing.selection)
            });
        things.push(ImportedThing {
            brought: was_brought,
            was: thing.selection.clone(),
            name,
            missing,
            notes: adopted.notes,
            facts: shown.facts,
            opens: shown.opens,
            take_back: shown.take_back,
            moves: shown.moves,
            next: adopted.next,
            with: with.into_iter().map(|(_, here)| here).collect(),
        });
    }
    things.sort_by_key(|imported| {
        order
            .iter()
            .position(|(thing, _)| thing.selection == imported.was)
    });
    Ok(Imported { things })
}

/// The things thing `selection` brings along, by its owner's label for
/// each, as the archive's `archive.toml` says: [`crate::reading::Plan`]
/// checked each is one it holds.
fn brought(staged: &crate::Staged, selection: &Selection) -> Vec<(String, Selection)> {
    staged
        .manifest
        .things
        .get(&selection.to_string())
        .into_iter()
        .flat_map(|thing| &thing.with)
        .filter_map(|(label, other)| Some((label.clone(), Selection::parse(other).ok()?)))
        .collect()
}

/// `with`, labelled things a thing brings, in its owner's `order`: those
/// it names first, as it names them, then the rest as they came.
pub(crate) fn in_order<T>(with: Vec<(String, T)>, order: &[String]) -> Vec<(String, T)> {
    let mut with = with;
    with.sort_by_key(|(label, _)| {
        order
            .iter()
            .position(|named| named == label)
            .unwrap_or(order.len())
    });
    with
}

/// The things `picked` with each one they bring along, under its own
/// name unless picked.
fn with_brought<'a>(
    staged: &'a crate::Staged,
    picked: Vec<(&'a StagedThing, Option<&'a str>)>,
) -> anyhow::Result<Vec<(&'a StagedThing, Option<&'a str>)>> {
    let mut all = picked;
    let mut next = 0;
    while let Some((thing, _)) = all.get(next).copied() {
        next += 1;
        for (_, other) in brought(staged, &thing.selection) {
            if all.iter().any(|(t, _)| t.selection == other) {
                continue;
            }
            let found = staged.thing(&other).with_context(|| {
                format!("{} brings {other}, which isn't there", thing.selection)
            })?;
            all.push((found, None));
        }
    }
    Ok(all)
}

/// `all` in the order they're adopted: each after every thing it brings.
fn adoption_order<'a>(
    staged: &crate::Staged,
    all: &[(&'a StagedThing, Option<&str>)],
) -> anyhow::Result<Vec<&'a StagedThing>> {
    let mut ordered: Vec<&StagedThing> = Vec::new();
    while ordered.len() < all.len() {
        let before = ordered.len();
        for (thing, _) in all {
            let done = |s: &Selection| ordered.iter().any(|t| &t.selection == s);
            if !done(&thing.selection)
                && brought(staged, &thing.selection)
                    .iter()
                    .all(|(_, o)| done(o))
            {
                ordered.push(thing);
            }
        }
        ensure!(
            ordered.len() > before,
            "the things in the archive bring each other along in a circle"
        );
    }
    Ok(ordered)
}

/// `all` in the archive's order, the one its names are asked in and its
/// result lists: each thing no other brings, as it was asked for, then
/// what it brings in its owner's order (`orders`), each followed by what
/// that brings in turn.
fn presented<'a, 'b>(
    staged: &crate::Staged,
    all: &[(&'a StagedThing, Option<&'b str>)],
    orders: &BTreeMap<Selection, Vec<String>>,
) -> Vec<(&'a StagedThing, Option<&'b str>)> {
    let brings = |selection: &Selection| -> Vec<Selection> {
        let order = orders.get(selection).map(Vec::as_slice).unwrap_or_default();
        in_order(brought(staged, selection), order)
            .into_iter()
            .map(|(_, other)| other)
            .collect()
    };
    let roots = all.iter().filter(|(thing, _)| {
        !all.iter()
            .any(|(other, _)| brings(&other.selection).contains(&thing.selection))
    });
    let mut shown: Vec<(&StagedThing, Option<&str>)> = Vec::new();
    let mut stack: Vec<&(&StagedThing, Option<&str>)> = roots.rev().collect();
    while let Some(entry) = stack.pop() {
        if shown.iter().any(|(t, _)| t.selection == entry.0.selection) {
            continue;
        }
        shown.push(*entry);
        for other in brings(&entry.0.selection).iter().rev() {
            if let Some(found) = all.iter().find(|(t, _)| t.selection == *other) {
                stack.push(found);
            }
        }
    }
    shown
}

fn staged_folders(thing: &StagedThing) -> ThingFolders {
    ThingFolders {
        kind: thing.selection.kind().into(),
        name: thing.selection.name().into(),
        folders: thing
            .folders
            .iter()
            .map(|f| (f.entry(), f.staged.clone()))
            .collect(),
    }
}

/// Moves staged `thing`'s folders to their places here under `name`, all
/// or none: a folder already there refuses it, and what moved is moved
/// back.
fn place(
    roots: &Roots,
    thing: &StagedThing,
    name: &str,
) -> anyhow::Result<Vec<(link_files::layout::map::Entry, PathBuf)>> {
    let mut placed: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut out = Vec::new();
    for folder in &thing.folders {
        let to = roots.folder(&folder.location, name);
        let moved = (|| -> anyhow::Result<()> {
            ensure!(
                to.symlink_metadata().is_err(),
                "{} is there already: nothing is ever overwritten or merged",
                to.display()
            );
            if let Some(parent) = to.parent() {
                crate::reading::make_dirs(parent)?;
            }
            move_tree(&folder.staged, &to)
        })();
        if let Err(err) = moved {
            for (from, to) in placed.iter().rev() {
                let _ = move_tree(to, from);
            }
            return Err(err);
        }
        placed.push((folder.staged.clone(), to.clone()));
        out.push((folder.entry(), to));
    }
    Ok(out)
}

/// Moves folder `from` to `to`, or a thing's one file, copying it when
/// they're on two disks.
fn move_tree(from: &Path, to: &Path) -> anyhow::Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(err) if err.raw_os_error() == Some(libc::EXDEV) && from.is_file() => {
            let beside = to.with_file_name(link_files::layout::temporary_name());
            let copied = std::fs::copy(from, &beside)
                .with_context(|| format!("copying to {}", beside.display()))
                .and_then(|_| {
                    std::fs::rename(&beside, to)
                        .with_context(|| format!("moving {} to {}", beside.display(), to.display()))
                });
            if let Err(err) = copied {
                let _ = std::fs::remove_file(&beside);
                return Err(err);
            }
            std::fs::remove_file(from).with_context(|| format!("removing {}", from.display()))
        }
        Err(err) if err.raw_os_error() == Some(libc::EXDEV) => {
            // Copied beside its place under a name of Link's own, then
            // renamed into it: never a folder copied in part in its place.
            let beside = to.with_file_name(link_files::layout::temporary_name());
            let copied = copy_tree(from, &beside).and_then(|()| {
                std::fs::rename(&beside, to)
                    .with_context(|| format!("moving {} to {}", beside.display(), to.display()))
            });
            if let Err(err) = copied {
                let _ = std::fs::remove_dir_all(&beside);
                return Err(err);
            }
            std::fs::remove_dir_all(from).with_context(|| format!("removing {}", from.display()))
        }
        Err(err) => {
            Err(err).with_context(|| format!("moving {} to {}", from.display(), to.display()))
        }
    }
}

fn copy_tree(from: &Path, to: &Path) -> anyhow::Result<()> {
    crate::reading::make_dirs(to)?;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)
                .with_context(|| format!("copying to {}", target.display()))?;
        } else {
            bail!("{} isn't a plain file", entry.path().display());
        }
    }
    Ok(())
}
