//! The original an agent came from, in the way of a move back to its harness:
//! a step of the move renames it beside itself, where nothing deletes it.

use super::*;

/// The original agent `agent` came from, where harness `to` refuses to write
/// beside it and the whole of it came in as this agent's: where it is, and the
/// free name beside it that it takes, in the home folder.
pub(super) fn in_the_way(agent: &str, to: &str) -> anyhow::Result<Option<(Relative, Relative)>> {
    if Journal::load(agent)?.is_some() {
        return Ok(None);
    }
    let adapter = Adapter::find_or_add(to)?;
    let Some(native) = adapter.contract()?.native else {
        return Ok(None);
    };
    let home = link_files::try_home_dir()?;
    let uid = link_service::user_id().unwrap_or_default();
    let Some(own) = (adapter.traces().iter())
        .find(|trace| trace.kind == link_harness_contract::harness::traces::Kind::Home)
        .and_then(|trace| Relative::within(&home, &trace.at(&home, &uid)))
    else {
        return Ok(None);
    };
    let (records, others): (Vec<Record>, Vec<Record>) = (Record::all()?.into_iter())
        .filter(|record| came_from(std::slice::from_ref(record), &own) || under(record, &own))
        .partition(|record| record.agent == agent);
    if records.is_empty() || !others.is_empty() || !came_from(&records, &own) {
        return Ok(None);
    }
    // Its own service back on: it's live.
    let live = records.iter().any(|record| match &record.kept {
        Kept::Install { services, .. } => {
            (services.iter()).any(|at| at.under(&home).symlink_metadata().is_ok())
        }
        _ => false,
    });
    let found = migrating::find_of(&adapter, &home)?;
    let left_out = found
        .iter()
        .flat_map(|found| &found.agents)
        .any(|one| !(records.iter()).any(|record| migrating::cleaning::brought_by(record, one)));
    if live || left_out || own.under(&home).symlink_metadata().is_err() {
        return Ok(None);
    }
    let Ok(dest) =
        migrating::out::destination(&adapter.traces(), &native.reserved, &home, &uid, agent)
    else {
        return Ok(None);
    };
    let check = adapter.native_check(&dest.home.under(&home), dest.profile.as_deref())?;
    if dest.profile.is_none() || check.refused.is_none() {
        return Ok(None);
    }
    let beside = |n: u32| {
        let number = match n {
            1 => String::new(),
            n => format!("-{n}"),
        };
        Relative::new(&format!("{}.before-link{number}", own.as_str()))
    };
    for n in 1.. {
        let to = beside(n)?;
        if to.under(&home).symlink_metadata().is_err() {
            return Ok(Some((own, to)));
        }
    }
    Ok(None)
}

/// Whether `record` keeps an original with a place in `folder`.
fn under(record: &Record, folder: &Relative) -> bool {
    match &record.kept {
        Kept::Install { places, .. } => places
            .iter()
            .any(|place| std::path::Path::new(place.as_str()).starts_with(folder.as_str())),
        _ => false,
    }
}

/// Forgets the records of the original `journal`'s move renamed, and where it
/// is now. None for a move that renamed none.
pub(super) fn forgotten(journal: &Journal) -> anyhow::Result<Option<Relative>> {
    let Some((from, to)) = journal.entries.iter().find_map(|e| match &e.step {
        Step::Beside { from, to } => Some((from, to)),
        _ => None,
    }) else {
        return Ok(None);
    };
    for record in Record::of(&journal.agent)? {
        if under(&record, from) {
            record.forget()?;
        }
    }
    Ok(Some(to.clone()))
}
