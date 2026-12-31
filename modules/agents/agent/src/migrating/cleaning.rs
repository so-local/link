//! What `lnk agent migrate --clean` removes of an install a migration
//! kept: what was brought in, and nothing an agent left out still uses.

use std::collections::BTreeMap;

use link_harness_contract::harness::traces::OWN;

use super::*;
use crate::migrated::{Kept, Record};

/// What goes of what one record kept, and what stays of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cleaning {
    pub goes: Vec<PathBuf>,
    /// Each path that stays, and the agent of the install's that runs from
    /// it, not brought in or not cleaned yet.
    pub stays: BTreeMap<PathBuf, String>,
    /// Each of `goes` that's a link in place of the home, or in it: the
    /// link alone goes.
    pub linked: Vec<PathBuf>,
    /// Each link another agent brought in and not cleaned yet is behind: it
    /// goes when that one is cleaned too.
    pub waits: Vec<(PathBuf, Vec<String>)>,
    /// Each program left where it is, its install's home gone: nothing says
    /// whether an agent left out runs it still.
    pub unsure: Vec<PathBuf>,
}

impl Cleaning {
    /// Whether `at` goes, whole or but for what stays in it.
    pub(super) fn takes(&self, at: &Path) -> bool {
        !self.stays.keys().any(|kept| at.starts_with(kept))
            && (self.goes.iter()).any(|gone| at.starts_with(gone) || gone.starts_with(at))
    }
}

/// The programs harness `traces` name, and what their installer put down
/// beside them, in home folder `home`: every agent of an install runs them.
pub fn programs(traces: &[Trace], home: &Path, uid: &str) -> Vec<PathBuf> {
    (traces.iter())
        .filter(|trace| matches!(trace.kind, Kind::Program | Kind::Package))
        .map(|trace| trace.at(home, uid))
        .collect()
}

impl Cleaning {
    /// Leaves what harness `traces` name as its programs where they are, in
    /// home folder `home`, when the home they run on is gone from it.
    pub fn spare_programs(&mut self, traces: &[Trace], home: &Path, uid: &str) {
        let mut homes = traces.iter().filter(|trace| trace.kind == Kind::Home);
        if homes.any(|top| top.at(home, uid).exists()) {
            return;
        }
        let programs = programs(traces, home, uid);
        (self.unsure, self.goes) = std::mem::take(&mut self.goes)
            .into_iter()
            .partition(|path| programs.contains(path));
    }
}

/// A path that stays, but what's in `without`, and why.
struct Keeper {
    at: PathBuf,
    without: Vec<PathBuf>,
    needed: String,
}

impl Keeper {
    fn keeps(&self, path: &Path) -> bool {
        path.starts_with(&self.at) && !self.without.iter().any(|w| path.starts_with(w))
    }
}

/// What cleaning `record` does, `records` every one there is, `found` its
/// harness's install as it is now.
pub fn cleaning(
    record: &Record,
    records: &[Record],
    found: Option<&Found>,
    home: &Path,
) -> anyhow::Result<Cleaning> {
    let Kept::Install {
        places, services, ..
    } = &record.kept
    else {
        bail!("{} kept no install outside Link", record.agent);
    };
    let mut keepers: Vec<Keeper> = Vec::new();
    for agent in found.iter().flat_map(|f| &f.agents) {
        if brought_by(record, agent) {
            continue;
        }
        let name = agent.name.clone().unwrap_or_else(|| OWN.to_string());
        // Brought in too, and not cleaned yet: its own folders are its
        // record's to remove, and what the agents share is nobody's to keep.
        let brought = records.iter().any(|r| brought_by(r, agent));
        for place in &agent.places {
            if brought && !is_own(place) {
                continue;
            }
            let at = place.at.under(home);
            keepers.push(Keeper {
                without: agent
                    .leaving
                    .iter()
                    .map(|l| l.under(home))
                    .filter(|l| *l != at && l.starts_with(&at))
                    .collect(),
                at,
                needed: name.clone(),
            });
        }
    }
    let mut cleaning = Cleaning::default();
    for place in places {
        sort(&place.under(home), &keepers, &mut cleaning)
            .within(format!("reading {}", place.under(home).display()))?;
    }
    // A service may run several agents of the install: the last of them to be
    // cleaned takes it.
    let another = |service: &Relative| {
        let mut others = records.iter().filter(|other| *other != record);
        others.any(|other| match &other.kept {
            Kept::Install { services, .. } => services.contains(service),
            _ => false,
        })
    };
    // One left out that it runs too keeps it.
    let runs = |service: &Relative| {
        let mut left = found.iter().flat_map(|f| &f.agents).filter(|agent| {
            !brought_by(record, agent) && !records.iter().any(|r| brought_by(r, agent))
        });
        left.find(|agent| agent.services.contains(service))
            .map(|agent| agent.name.clone().unwrap_or_else(|| OWN.to_string()))
    };
    for service in services.iter().filter(|service| !another(service)) {
        let kept = stopped_service(service)?;
        if kept.symlink_metadata().is_err() {
            continue;
        }
        match runs(service) {
            Some(needed) => {
                cleaning.stays.insert(kept, needed);
            }
            None => cleaning.goes.push(kept),
        }
    }
    leave_behind_links(record, records, found, home, &mut cleaning);
    let goes = cleaning.goes.clone();
    cleaning.goes.retain(|path| {
        !goes
            .iter()
            .any(|other| other != path && path.starts_with(other))
    });
    cleaning.goes.sort();
    cleaning.goes.dedup();
    let stays: Vec<PathBuf> = cleaning.stays.keys().cloned().collect();
    cleaning.stays.retain(|path, _| {
        !stays
            .iter()
            .any(|other| other != path && path.starts_with(other))
    });
    Ok(cleaning)
}

/// A home that's a link, or a link in one, leads to a folder that is its
/// owner's to keep, their dotfiles or a synced folder: nothing behind it is
/// moved. The link alone goes, unless an agent left out runs from behind it.
fn leave_behind_links(
    record: &Record,
    records: &[Record],
    found: Option<&Found>,
    home: &Path,
    cleaning: &mut Cleaning,
) {
    let agents = found.map(|f| f.agents.as_slice()).unwrap_or_default();
    let tops: Vec<PathBuf> = agents
        .iter()
        .flat_map(|agent| &agent.places)
        .filter(|place| place.kind == Kind::Home)
        .map(|place| place.at.under(home))
        .collect();
    let link_of = |path: &Path| -> Option<PathBuf> {
        let top = tops.iter().find(|top| path.starts_with(top))?;
        let mut within: Vec<&Path> = path
            .ancestors()
            .take_while(|a| a.starts_with(top))
            .collect();
        within.reverse();
        within
            .into_iter()
            .find(|at| at.is_symlink())
            .map(Path::to_path_buf)
    };
    // The agent left out, if any, that runs from behind `link`.
    let needed = |link: &Path| -> Option<String> {
        agents
            .iter()
            .filter(|agent| {
                !brought_by(record, agent) && !records.iter().any(|r| brought_by(r, agent))
            })
            .find(|agent| (agent.places.iter()).any(|place| place.at.under(home).starts_with(link)))
            .map(|agent| agent.name.clone().unwrap_or_else(|| OWN.to_string()))
    };
    let behind: Vec<(PathBuf, PathBuf)> = cleaning
        .goes
        .iter()
        .chain(cleaning.stays.keys())
        .filter_map(|path| link_of(path).map(|link| (path.clone(), link)))
        .collect();
    for (path, link) in behind {
        cleaning.goes.retain(|gone| *gone != path);
        cleaning.stays.remove(&path);
        // Every other agent brought in and not cleaned yet, behind the link.
        let others: Vec<String> = (records.iter())
            .filter(|r| r.agent != record.agent)
            .filter(|r| {
                agents.iter().any(|agent| {
                    brought_by(r, agent)
                        && (agent.places.iter())
                            .any(|place| place.at.under(home).starts_with(&link))
                })
            })
            .map(|r| r.agent.clone())
            .collect();
        match (needed(&link), others.is_empty()) {
            (Some(by), _) => {
                cleaning.stays.insert(link, by);
            }
            (None, false) => {
                if !cleaning.waits.iter().any(|(at, _)| *at == link) {
                    cleaning.waits.push((link, others));
                }
            }
            (None, true) => {
                cleaning.goes.push(link.clone());
                if !cleaning.linked.contains(&link) {
                    cleaning.linked.push(link);
                }
            }
        }
    }
}

/// Whether `place` is its agent's alone, not one its install's agents share.
pub fn is_own(place: &Place) -> bool {
    matches!(place.kind, Kind::Agent | Kind::Profile) || place.at != place.lands
}

/// Whether `record` is of bringing agent `agent` of its install in.
pub fn brought_by(record: &Record, agent: &Agent) -> bool {
    let Kept::Install { places, .. } = &record.kept else {
        return false;
    };
    tells(agent).any(|place| places.contains(&place.at))
}

/// Whether `journal` is of bringing agent `agent` of its install in,
/// whatever its name is under Link. Every agent's copies may hold the
/// shared home, but only the install's own lands all of its where it was.
pub fn begun_by(journal: &Journal, agent: &Agent) -> bool {
    let copies = || {
        (journal.entries.iter()).filter_map(|entry| match &entry.step {
            Step::Copy { from, to, .. } => Some((from, to)),
            _ => None,
        })
    };
    let own = copies().all(|(from, to)| from == to);
    (agent.name.is_some() || own)
        && tells(agent).any(|place| copies().any(|(from, _)| *from == place.at))
}

/// The places that tell agent `agent` from the others of its install.
fn tells(agent: &Agent) -> impl Iterator<Item = &Place> {
    agent.places.iter().filter(|place| match agent.name {
        None => place.kind == Kind::Home,
        Some(_) => is_own(place),
    })
}

/// Sorts `path` into `cleaning`: whole, unless only part of it stays.
fn sort(path: &Path, keepers: &[Keeper], cleaning: &mut Cleaning) -> std::io::Result<()> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let keeper = keepers.iter().find(|k| k.keeps(path));
    if let Some(keeper) = keeper {
        cleaning
            .stays
            .insert(path.to_path_buf(), keeper.needed.clone());
    }
    let parted = keepers
        .iter()
        .flat_map(|k| std::iter::once(&k.at).chain(&k.without))
        .any(|edge| edge != path && edge.starts_with(path) && edge.symlink_metadata().is_ok());
    if !parted {
        if keeper.is_none() {
            cleaning.goes.push(path.to_path_buf());
        }
        return Ok(());
    }
    // A link to a folder is never cleaned through: what stays is behind it.
    if !meta.is_dir() {
        if keeper.is_none()
            && let Some(behind) = keepers.iter().find(|k| k.at.starts_with(path))
        {
            cleaning
                .stays
                .insert(path.to_path_buf(), behind.needed.clone());
        }
        return Ok(());
    }
    for entry in std::fs::read_dir(path)? {
        sort(&entry?.path(), keepers, cleaning)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
