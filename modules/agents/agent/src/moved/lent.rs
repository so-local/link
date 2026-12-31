//! Who else works in an agent's files folder. A harness's own install that
//! a move out of Link wrote goes on in the folder the agent had, from that
//! move until the install is gone, whether the agent under Link comes back,
//! moves out again or is deleted. This machine's records of the agent's
//! name say so ([`records::Here::lent`]), and whatever would take the
//! folder, or the name it's under, asks here first ([`of`]).

use link_files::Relative;
use link_format::WithinExt;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::migrated::Written;
use crate::settings::{self, Settings, records};

/// A folder of an agent's own that a harness's own install works in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lent {
    /// Whose install it is.
    pub harness: String,
    /// The folder in the agent's own that it works in, or under (`home`).
    pub folder: Relative,
    /// What the move wrote of the install, in the home folder: it works
    /// there for as long as any of it stands.
    pub install: Vec<Relative>,
}

impl Lent {
    /// Whether the install is here still.
    pub(crate) fn stands(&self, home: &Path) -> bool {
        let there = |at: &Relative| at.under(home).symlink_metadata().is_ok();
        self.install.iter().any(there)
    }

    /// The folder, of agent `name`.
    pub fn at(&self, name: &str) -> PathBuf {
        self.folder.under(&settings::agent_dir(name))
    }
}

/// Notes that install `written` works in the files folder of agent `agent`
/// from now on: nothing for a folder outside the agent's own, which nothing
/// of Link's takes.
pub fn note(agent: &Settings, written: &Written) -> anyhow::Result<()> {
    let files = Relative::within(&agent.dir(), &agent.files());
    let Some(top) = files.as_ref().and_then(|at| at.as_str().split('/').next()) else {
        return Ok(());
    };
    let folder = Relative::new(top)?;
    let install = match written.wrote.is_empty() {
        true => vec![written.home.clone()],
        false => written.wrote.clone(),
    };
    let new = Lent {
        harness: written.harness.clone(),
        folder,
        install,
    };
    let home = link_files::try_home_dir()?;
    records::lend(&agent.name, |lent| {
        lent.retain(|old| old.stands(&home) && *old != new);
        lent.push(new);
    })
}

/// The folders of agent `name` that installs work in now, whether or not
/// the agent is here.
pub fn of(name: &str) -> anyhow::Result<Vec<Lent>> {
    let home = link_files::try_home_dir()?;
    let mut lent = records::here(name)?.lent;
    lent.retain(|one| one.at(name).is_dir() && one.stands(&home));
    Ok(lent)
}

/// [`of`], for a name no agent here has now: its folder is the installs',
/// never taken for an agent.
pub fn left(name: &str) -> anyhow::Result<Vec<Lent>> {
    match Settings::path_of(name).exists() || !settings::agent_dir(name).is_dir() {
        true => Ok(Vec::new()),
        false => of(name),
    }
}

/// Every folder installs work in here, by the agent's name.
pub fn everywhere() -> anyhow::Result<Vec<(String, Lent)>> {
    let mut every = Vec::new();
    for dir in super::aside::entries_of(&settings::agents())? {
        let name = dir.file_name().and_then(std::ffi::OsStr::to_str);
        let Some(name) = name.filter(|name| link_machine::machine::check_shape(name).is_ok())
        else {
            continue;
        };
        every.extend(of(name)?.into_iter().map(|one| (name.to_string(), one)));
    }
    Ok(every)
}

/// The harnesses of `lent`, in words, each once.
pub fn harnesses(lent: &[Lent]) -> String {
    let mut names: Vec<&str> = lent.iter().map(|one| one.harness.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    names.join(" and ")
}

/// An error where a new agent can't be named `name`, since its folder is
/// another install's to work in.
pub fn check_free(name: &str) -> anyhow::Result<()> {
    let lent = left(name)?;
    let Some(one) = lent.first() else {
        return Ok(());
    };
    // Only away, the name is its own still: the folder makes way for it.
    if super::of_name(name)?.is_some() {
        return Err(link_format::refused(anyhow::anyhow!(
            "{name} is away, and {}'s own install works in the folder it comes back to, {}: \
             move or delete that folder first",
            harnesses(&lent),
            super::tilde(&one.at(name))
        )));
    }
    Err(link_format::refused(anyhow::anyhow!(
        "{name} left Link, and {}'s own install works in its files, {}: pick another name, or \
         free this one by moving or deleting that folder",
        harnesses(&lent),
        super::tilde(&one.at(name))
    )))
}

/// What goes with agent `agent` where `lent` stays: its settings, and
/// what's beside those folders in its own.
pub fn around(agent: &Settings, lent: &[Lent]) -> anyhow::Result<Vec<PathBuf>> {
    let mut goes = vec![agent.path()];
    goes.extend(but(vec![agent.dir()], &at(&agent.name, lent))?);
    Ok(goes)
}

/// Where the folders `lent` of agent `name` are.
pub(super) fn at(name: &str, lent: &[Lent]) -> Vec<PathBuf> {
    lent.iter().map(|one| one.at(name)).collect()
}

/// `paths` without `stays`: a folder that holds one is what's beside it
/// there, at each level down to it.
pub fn but(paths: Vec<PathBuf>, stays: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    let mut goes = Vec::new();
    let mut todo = paths;
    while let Some(path) = todo.pop() {
        if stays.iter().any(|stays| path.starts_with(stays)) {
            continue;
        }
        match stays.iter().any(|stays| stays.starts_with(&path)) && path.exists() {
            true => todo.extend(entries(&path)?),
            false => goes.push(path),
        }
    }
    goes.sort();
    Ok(goes)
}

/// All that's in folder `dir`, by its paths.
fn entries(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    std::fs::read_dir(dir)
        .and_then(|entries| entries.map(|entry| Ok(entry?.path())).collect())
        .within(format!("reading {}", dir.display()))
}

/// Removes each of `paths`, a folder with all in it, a file or a link: what
/// couldn't go is returned, by its path and why.
pub(super) fn remove_each(paths: &[PathBuf]) -> Vec<String> {
    let mut left = Vec::new();
    for path in paths {
        let gone = match path.is_dir() && !path.is_symlink() {
            true => std::fs::remove_dir_all(path),
            false => std::fs::remove_file(path),
        };
        match gone {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                left.push(format!("{}: {err}", path.display()));
            }
            _ => {}
        }
    }
    left
}
