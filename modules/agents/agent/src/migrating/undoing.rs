//! A migration taken back: each step done undone, last first, and an
//! install's own service turned back on.

use super::*;

/// Undoes step `step`, done, of a migration from home folder `home`.
pub fn undo(step: &Step, journal: &Journal, home: &Path) -> anyhow::Result<()> {
    match step {
        Step::Schedules { .. } => Ok(()),
        Step::Agent => {
            for path in [
                Settings::path_of(&journal.agent),
                crate::settings::config_of(&journal.agent),
                crate::settings::agent_dir(&journal.agent),
            ] {
                remove(&path)?;
            }
            Ok(())
        }
        Step::Copy { to, .. } => match Settings::load_without_keys(&journal.agent) {
            Ok(agent) => {
                let harness_home = agent.box_of(&journal.harness);
                let copy = to.under(&harness_home);
                // Behind a link it's no copy, but the person's own: the link
                // goes with the copy of the folder it's in.
                match link_on_the_way(&harness_home, &copy) {
                    Some(_) => Ok(()),
                    None => remove(&copy),
                }
            }
            Err(_) => Ok(()),
        },
        Step::Sealed { name, before } => sealing::take_back(&journal.agent, name, *before),
        // Its copy goes with the agent; the original holds the secret,
        // and the agent's model key goes with its other keys, when it's
        // deleted ([`clear_beside`]).
        Step::Secret { .. } | Step::Model { .. } | Step::Connection { .. } => Ok(()),
        Step::Service { at } => match hand_on(&journal.agent, &journal.harness, at)? {
            Some(_) => Ok(()),
            None => turn_back_on(home, at).map(|_| ()),
        },
        Step::Beside { from, to } => {
            let (at, beside) = (from.under(home), to.under(home));
            // Not renamed: what's at the new name isn't this move's.
            let kept = at.symlink_metadata().is_ok() && !journal.wrote(from);
            if kept || beside.symlink_metadata().is_err() {
                return Ok(());
            }
            // What was written there since is gone by now, or kept aside.
            out::make_way(journal, from, home)?;
            std::fs::rename(&beside, &at).within(format!("putting {} back", at.display()))
        }
        // What it wrote goes: nothing was there, or the plan was refused.
        Step::Write { to, .. } => {
            out::turn_off(journal, home)?;
            out::make_way(journal, to, home)
        }
        // Its harness stays as switched, stopped, and a program it
        // installed stays: other homes may run it.
        Step::Switch { .. } | Step::Stop | Step::Native { .. } => Ok(()),
    }
}

/// Another agent the service `at` of an install of `harness` ran, by its
/// record, still under Link, here or on another machine, as agent `agent`
/// goes: the service stays off, and turns back on once the last of them here
/// is deleted. None when there's no other.
pub fn hand_on(agent: &str, harness: &str, at: &Relative) -> anyhow::Result<Option<String>> {
    use crate::migrated::{Kept, Record};
    let came = |record: &Record| match &record.kept {
        Kept::Install {
            harness: from,
            services,
            ..
        } => from == harness && services.contains(at),
        _ => false,
    };
    let mut away = None;
    for other in Record::all()? {
        if other.agent == agent || other.deleted || !came(&other) {
            continue;
        }
        if Settings::path_of(&other.agent).exists() {
            let mut settings = Settings::load(&other.agent)?;
            if !settings.stopped_services.iter().any(|k| k == at.as_str()) {
                settings.stopped_services.push(at.as_str().to_string());
                settings.save()?;
            }
            return Ok(Some(other.agent));
        }
        if crate::moved::of_name(&other.agent)?.is_some() {
            away.get_or_insert(other.agent);
        }
    }
    Ok(away)
}

/// Agent `agent`'s service `at`, as the agent goes: handed on to another
/// that came from the same install ([`hand_on`]), whose name is returned.
pub fn hand_on_from(agent: &str, at: &Relative) -> anyhow::Result<Option<String>> {
    use crate::migrated::{Kept, Record};
    for record in Record::of(agent)? {
        if let Kept::Install { harness, .. } = &record.kept
            && let Some(other) = hand_on(agent, harness, at)?
        {
            return Ok(Some(other));
        }
    }
    Ok(None)
}

/// Service file `at`, in the home folder `home`, kept from starting as
/// its install was brought in, turned back on: whether it was off.
pub fn turn_back_on(home: &Path, at: &Relative) -> anyhow::Result<bool> {
    let path = at.under(home);
    if path.exists() {
        return Ok(false);
    }
    let Some(kept) = stopped_places(home, at)?.into_iter().find(|k| k.exists()) else {
        return Ok(false);
    };
    std::fs::rename(&kept, &path).within(format!("turning {} back on", path.display()))?;
    link_service::load_other(&path);
    Ok(true)
}

/// Every service file Link keeps off here ([`stopped_service`], the one
/// record of them) but `off`, turned back on, whichever agent it was turned
/// off for: what couldn't be, and why.
pub fn turn_every_back_on(off: &[PathBuf]) -> anyhow::Result<Vec<String>> {
    let home = link_files::try_home_dir()?;
    let root = link_files::layout::Hidden::StoppedServices.try_path()?;
    let mut failed = Vec::new();
    for path in stopped_services()? {
        if off.contains(&path) {
            continue;
        }
        let back = Relative::within(&root, &path)
            .ok_or_else(|| anyhow::anyhow!("it isn't in {}", root.display()))
            .and_then(|at| turn_back_on(&home, &at));
        if let Err(err) = back {
            failed.push(format!("{err:#}"));
        }
    }
    Ok(failed)
}

/// Every service file Link keeps off here, where it keeps it.
pub fn stopped_services() -> anyhow::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut todo = vec![link_files::layout::Hidden::StoppedServices.try_path()?];
    while let Some(dir) = todo.pop() {
        for path in crate::moved::aside::entries_of(&dir)? {
            match path.is_dir() && !path.is_symlink() {
                true => todo.push(path),
                false => found.push(path),
            }
        }
    }
    Ok(found)
}

/// Where service file `at`, in the home folder, is kept while it's off:
/// in `~/.lnk/safe/agents/stopped-services`, by its path in the home folder.
pub fn stopped_service(at: &Relative) -> anyhow::Result<PathBuf> {
    Ok(link_files::layout::Hidden::StoppedServices
        .try_path()?
        .join(at.as_str()))
}

/// Where Link keeps a disabled service file, under Hidden.
pub fn stopped_places(_home: &Path, at: &Relative) -> anyhow::Result<Vec<PathBuf>> {
    Ok(vec![stopped_service(at)?])
}

/// Undoes what a migration into Link that stopped, `journal`, changed
/// beside the agent it made: what it sealed, and the install's own
/// service, turned back on. The agent itself, its files and its model key
/// are its delete's (`lnk agent delete`), whose caller this is.
pub fn clear_beside(mut journal: Journal, home: &Path) -> anyhow::Result<()> {
    let plan = journal.clone();
    sealing::take_back_cut_off(&plan)?;
    journal.clear(|step| match step {
        Step::Sealed { .. } | Step::Service { .. } => undo(step, &plan, home),
        _ => Ok(()),
    })
}

/// Agent `agent`'s migration into Link, stopped partway, where the agent
/// it makes is here already: its settings, or its folder.
pub fn stopped_partway(agent: &str) -> anyhow::Result<Option<Journal>> {
    let here = Settings::path_of(agent).exists() || crate::settings::agent_dir(agent).is_dir();
    Ok(Journal::load(agent)?.filter(|journal| here && !journal.leaving()))
}

/// Clears agent `agent`'s partial migration, if there's one: each step
/// done undone, last first. Whether there was one.
pub fn clear_partial(agent: &str) -> anyhow::Result<bool> {
    let Some(mut journal) = Journal::load(agent)? else {
        return Ok(false);
    };
    let home = link_files::try_home_dir()?;
    // Nor is what a stop cut off took out of its home.
    if journal.leaving() {
        crate::adapter::set_aside::leaving::take_back(agent)?;
    }
    // A secret given as it was cut off isn't a step done.
    sealing::take_back_cut_off(&journal)?;
    let undone = journal.clone();
    journal.clear(|step| undo(step, &undone, &home))?;
    Ok(true)
}
