//! `lnk agent migrate --clean`: what a finished migration kept, from its
//! record, named, then removed on a yes, with what only it holds named
//! first. `--yes` never answers for that: its source stays. So does what
//! an agent left out runs from.

use super::name_of;
use link_agent::journal::Journal;
use link_agent::migrated::{Kept, Record};
use link_agent::migrating;
use link_agent::migrating::cleaning::{self, Cleaning};
use link_agent::migrating::only_there::{self, OnlyThere};
use link_agent::moved::{self, lent};
use link_agent::settings::Settings;
use link_format::{
    Count, Done, Name, Note, Out, Path, Product, Question, Report, Table, Value, WithinExt, cmd,
    prose, sentence,
};

/// The records of what's kept, of agent `named` or of any. One of a home
/// put aside that went since, as it does by itself, goes too.
fn kept(named: Option<&str>, home: &std::path::Path) -> anyhow::Result<Vec<Record>> {
    let mut records = Record::all()?;
    records.retain(|r| named.is_none_or(|n| r.agent == n));
    for over in records.iter().filter(|r| r.over(home)) {
        over.forget()?;
    }
    records.retain(|r| !r.over(home));
    Ok(records)
}

/// `lnk agent migrate --clean`: each source a finished migration kept,
/// from its record, named, then removed on a yes: a harness's own install,
/// an agent under Link that moved out, or a home put aside. Found whatever
/// harness its agent runs now. What an agent left out still runs from
/// stays, with the record of it. Refused while a migration of its agent is
/// unfinished.
pub(crate) fn clean(out: &mut Out, named: Option<&str>, yes: bool) -> Result<Done, Report> {
    let home = link_files::try_home_dir()?;
    let mut records = kept(named, &home)?;
    if records.is_empty() {
        return Err(
            Report::error(sentence!("No migration here kept anything to clean."))
                .next(cmd!("lnk agent migrate"), "migrate an agent"),
        );
    }
    // An agent's own folders before the home it shares, which is then
    // nobody's but the install's own agent's.
    records.sort_by_key(|record| std::cmp::Reverse(depth(record)));
    // Every source not cleaned yet, whosever it is, but those `cleaned`.
    let mut cleaned: Vec<Record> = Vec::new();
    let not_cleaned = |cleaned: &[Record]| -> anyhow::Result<Vec<Record>> {
        let mut left = Record::all()?;
        left.retain(|record| !cleaned.contains(record));
        Ok(left)
    };
    let mut left = not_cleaned(&cleaned)?;
    let (mut removed, mut unanswered, mut stayed, mut changed) = (0, false, false, false);
    // Each link with the records waiting on it, and who else each waits on.
    let mut waiting: std::collections::BTreeMap<_, Vec<(Record, Vec<String>)>> = Default::default();
    let mut done_next = false;
    let mut spared = std::collections::BTreeSet::new();
    for record in &records {
        let shown = Name::new("agent", &record.agent);
        if Journal::load(&record.agent)?.is_some() {
            out.block(Note(sentence!(
                "The migration of {} isn't finished: carry it on before cleaning.",
                &shown
            )));
            continue;
        }
        let (cleaning, only) = source(record, &left, &home)?;
        // An install's original is set aside, not deleted. A live one, where
        // another record's agent runs now, is never moved, even on `--yes`:
        // it's named with how to stop it. What's only in it still gates
        // `--yes` and is named, since the aside is deleted for good later.
        let aside_kept = matches!(record.kept, Kept::Install { .. });
        if let Kept::Install { harness, .. } = &record.kept
            && let Some(who) = runs_in(&cleaning.goes, &left, &home, record)
        {
            stayed = true;
            out.block(Note(sentence!(
                "The original {} of {} is where {} runs now, so --clean leaves it. Move {} out or stop it, then clean again.",
                Product::new(name_of(harness)),
                &shown,
                Name::new("agent", &who),
                Name::new("agent", &who)
            )));
            continue;
        }
        // A gateway turned back on by hand makes the install live again: its
        // service file is at its own place now, not kept off in Link's safe,
        // so --clean leaves it, even on --yes, rather than set a running
        // install aside. (Once the gateway writes, a changed file makes --yes
        // refrain on its own.)
        if let Kept::Install {
            harness, services, ..
        } = &record.kept
            && (services.iter()).any(|s| s.under(&home).symlink_metadata().is_ok())
        {
            stayed = true;
            out.block(Note(sentence!(
                "The service of the original {} of {} is on again, so it's live and --clean leaves it. Stop its service, then clean again.",
                Product::new(name_of(harness)),
                &shown
            )));
            continue;
        }
        for path in &cleaning.unsure {
            if spared.insert(path.clone()) {
                out.block(Note(sentence!(
                    "{} stays, since the home it ran on is gone and another agent may still run it. If none does, delete it yourself.",
                    Path::new(path)
                )));
            }
        }
        if !cleaning.stays.is_empty() {
            stayed = true;
            let mut table = Table::new(["Stays", "Needed for"], sentence!("Nothing stays."));
            for (path, agent) in &cleaning.stays {
                table.row([
                    Value::from(Path::new(path)),
                    Value::from(format!("its agent {agent}")),
                ]);
            }
            out.now(table);
            if cleaning.goes.is_empty() {
                out.block(Note(sentence!(
                    "Nothing else of what {} left is removed: it's inside the install its other agent uses, and --clean doesn't take one agent out of it. Once every agent of that install is in Link, clean them all together.",
                    &shown
                )));
                continue;
            }
        }
        for (link, others) in &cleaning.waits {
            waiting
                .entry(link.clone())
                .or_default()
                .push((record.clone(), others.clone()));
        }
        // The link goes once, for every agent behind it, below.
        if !cleaning.waits.is_empty() && cleaning.goes.is_empty() {
            continue;
        }
        // Gone already, by its owner's hand: nothing to ask about or keep.
        if cleaning.stays.is_empty()
            && !cleaning.goes.iter().any(|at| at.symlink_metadata().is_ok())
        {
            record.forget()?;
            left.retain(|other| other != record);
            // Where a link of its own led isn't known, so only its place is said.
            out.block(Note(match &record.kept {
                Kept::Install { places, .. } if !places.is_empty() => {
                    let places: Vec<String> = (places.iter())
                        .map(|at| at.under(&home))
                        .filter(|at| !cleaning.unsure.contains(at))
                        .map(|at| link_settings::folders::tilde(&at))
                        .collect();
                    sentence!(
                        "The original of {} is gone from {}, so there's nothing there to clean. If that was a link, Link left the folder it led to alone.",
                        &shown,
                        link_format::clean(&places.join(", "))
                    )
                }
                _ => sentence!("Nothing is left of what {} left.", &shown),
            }));
            continue;
        }
        let mut table = Table::new(["Goes"], sentence!("Nothing is left of it."));
        for path in &cleaning.goes {
            table.row([Path::new(path)]);
        }
        out.now(table);
        for link in &cleaning.linked {
            out.block(Note(sentence!(
                "{} is a link: only the link goes, and the folder it leads to is left as it is.",
                Path::new(link)
            )));
        }
        if !only.is_empty() {
            out.block(Note(match aside_kept {
                true => sentence!(
                    "These are only in the original, so they go aside with it and are gone from here once it's deleted."
                ),
                false => sentence!("These are only there, so they go for good with it."),
            }));
            let mut table = Table::new(
                ["Only there", "At", "Can go to"],
                sentence!("Nothing is only there."),
            );
            for one in &only {
                table.row([
                    one.what.clone(),
                    link_settings::folders::tilde(&one.at),
                    one.to.clone(),
                ]);
            }
            out.now(table);
        }
        if record.kept == Kept::Agent {
            super::stayed(out, &record.agent, &record.to);
        }
        if let Kept::Install { harness, .. } = &record.kept {
            super::schedules::say_left(out, record, harness, &home)?;
        }
        let why = match &record.kept {
            Kept::Install { harness, .. } => prose!(
                "{} left {} for {}. This sets the original aside in Link's keeping, where it can be moved back.",
                &shown,
                Product::new(name_of(harness)),
                Product::new(name_of(&record.to))
            ),
            Kept::Agent => prose!(
                "{} left Link for {}. This deletes it under Link. Its files stay where they are, since it works in them there.",
                &shown,
                Product::new(name_of(&record.to))
            ),
            Kept::Aside { harness, .. } => prose!(
                "A move of {} to {} that stopped wrote it, and it changed since. The agent's model key may be in it.",
                &shown,
                Product::new(name_of(harness))
            ),
        };
        let ask = match aside_kept {
            true => sentence!("Set the original aside?"),
            false => sentence!("Remove them for good?"),
        };
        let sure = Question::confirm(ask, false).why(why);
        // A yes given before the list was seen is no yes to it.
        let sure = match only.is_empty() {
            true => out.ask(sure.yes(yes))?,
            false if yes || !out.can_ask() => {
                unanswered = true;
                false
            }
            false => out.ask(sure)?,
        };
        if !sure {
            out.block(Note(sentence!("Kept what {} left.", &shown)));
            continue;
        }
        // Looked at again, no start or move of the agent beside it from
        // here: the yes was to what was there as it was asked.
        let _held = super::leaving::hold(&record.agent)?;
        if Journal::load(&record.agent)?.is_some() || not_cleaned(&cleaned)? != left || {
            let (now, alone) = source(record, &left, &home)?;
            now != cleaning || alone != only
        } {
            changed = true;
            out.block(Note(sentence!(
                "What {} left changed while you were asked, so nothing of it was removed.",
                &shown
            )));
            left = not_cleaned(&cleaned)?;
            continue;
        }
        match &record.kept {
            Kept::Install { harness, .. } => {
                let aside = set_aside(&record.agent, harness, &cleaning.goes, &home)?;
                drop_empty(harness, &cleaning.goes, &home)?;
                out.block(Note(match moved::keep_days() {
                    Some(_) => sentence!(
                        "The original {} of {} is set aside in {}, to be deleted for good on {}: move it back there to put it back, though its service stays off.",
                        Product::new(name_of(harness)),
                        &shown,
                        Path::new(&aside),
                        moved::kept_until(&aside)
                    ),
                    None => sentence!(
                        "The original {} of {} is set aside in {}, kept until you delete it: move it back there to put it back, though its service stays off.",
                        Product::new(name_of(harness)),
                        &shown,
                        Path::new(&aside)
                    ),
                }));
            }
            Kept::Aside { .. } => {
                for path in &cleaning.goes {
                    remove(path)?;
                }
            }
            Kept::Agent => super::leaving::delete_kept(out, &record.agent)?,
        }
        // What stays is the record's still, for the next time, and what went
        // isn't: another install may be there by then.
        // One waiting on a link keeps its record whole until the link goes.
        match (cleaning.waits.is_empty(), cleaning.stays.is_empty()) {
            (false, _) => {}
            (true, true) => record.forget()?,
            (true, false) => stays_of(record, &cleaning, &home)?.save()?,
        }
        cleaned.push(record.clone());
        left.retain(|other| other != record);
        removed += 1;
    }
    for (link, behind) in waiting {
        let here = |agent: &String| behind.iter().any(|(record, _)| record.agent == *agent);
        let agents: Vec<String> = behind.iter().map(|(r, _)| r.agent.clone()).collect();
        let agents = link_format::clean(&agents.join(", "));
        if !behind.iter().all(|(_, others)| others.iter().all(here)) {
            out.block(Note(sentence!(
                "The link {} stays: it goes once every agent behind it is cleaned together.",
                Path::new(&link)
            )));
            done_next = true;
            continue;
        }
        let why = prose!(
            "{} all sit behind it. Only the link is set aside, and the folder it leads to is left \
             as it is.",
            agents
        );
        let question =
            Question::confirm(sentence!("Set aside the link {}?", Path::new(&link)), false);
        if !out.ask(question.why(why).yes(yes))? {
            out.block(Note(sentence!("Kept the link {}.", Path::new(&link))));
            continue;
        }
        for (record, _) in &behind {
            let Kept::Install { harness, .. } = &record.kept else {
                continue;
            };
            let _held = super::leaving::hold(&record.agent)?;
            if link.symlink_metadata().is_ok() {
                let aside = set_aside(&record.agent, harness, std::slice::from_ref(&link), &home)?;
                out.block(Note(sentence!(
                    "The link {} is set aside in {}.",
                    Path::new(&link),
                    Path::new(&aside)
                )));
            }
            record.forget()?;
            removed += 1;
        }
    }
    back_on(out, &home)?;
    let mut done = match removed {
        0 => Done::shown(),
        _ => {
            let kept = Count::new(removed, "migration", "migrations");
            Done::success(match stayed {
                true => sentence!("Cleaned what {} kept, except what's still needed.", kept),
                false => sentence!("Cleaned what {} kept.", kept),
            })
        }
    };
    if done_next {
        done = done.next(
            cmd!("lnk agent migrate --clean"),
            "clean every agent behind the link together",
        );
    }
    if unanswered {
        done = done.next(
            cmd!("lnk agent migrate --clean"),
            "answer for what's only there, which --yes doesn't",
        );
    }
    if changed {
        done = done.next(
            cmd!("lnk agent migrate --clean"),
            "see what's there now, and answer for it",
        );
    }
    Ok(done)
}

/// `record` once `cleaning` is done, of what stays alone.
fn stays_of(
    record: &Record,
    cleaning: &Cleaning,
    home: &std::path::Path,
) -> anyhow::Result<Record> {
    let mut record = record.clone();
    // Deleted meanwhile with its agent, whose own delete says so.
    if let Some(now) = (Record::all()?.into_iter())
        .find(|now| now.agent == record.agent && now.from == record.from)
    {
        record = now;
    }
    if let Kept::Install { places, .. } = &mut record.kept {
        places.retain(|place| {
            let at = place.under(home);
            cleaning
                .stays
                .keys()
                .any(|kept| kept.starts_with(&at) || at.starts_with(kept))
        });
    }
    Ok(record)
}

/// Turns each service back on that Link keeps off for nobody anymore: an
/// agent left out runs by it, and each it ran that came in is gone from
/// Link, its original cleaned, so nothing would run twice.
fn back_on(out: &mut Out, home: &std::path::Path) -> anyhow::Result<()> {
    let records = Record::all()?;
    let gone = |record: &Record| -> anyhow::Result<bool> {
        let left = record.deleted
            || !Settings::path_of(&record.agent).exists()
                && moved::of_name(&record.agent)?.is_none();
        Ok(left && Journal::load(&record.agent)?.is_none())
    };
    for record in &records {
        let Kept::Install {
            harness, services, ..
        } = &record.kept
        else {
            continue;
        };
        for service in services {
            let kept = migrating::stopped_service(service)?;
            if !kept.exists() {
                continue;
            }
            let mut runs = None;
            for other in &records {
                let its = matches!(&other.kept, Kept::Install { services, .. } if services.contains(service));
                if !its {
                    continue;
                }
                let mut others = records.clone();
                others.retain(|one| one == other);
                let (cleaning, _) = source(other, &others, home)?;
                runs = match cleaning.stays.get(&kept) {
                    Some(needed) if gone(other)? && cleaning.goes.is_empty() => {
                        Some(needed.clone())
                    }
                    _ => None,
                };
                if runs.is_none() {
                    break;
                }
            }
            if let Some(needed) = runs
                && migrating::turn_back_on(home, service)?
            {
                out.block(Note(sentence!(
                    "Turned {}'s own service back on, {}: its agent {} runs by it, and none of the others it ran is under Link.",
                    Product::new(name_of(harness)),
                    Path::new(service.under(home)),
                    needed
                )));
            }
        }
    }
    // Nothing stays of one whose service is on again.
    for record in records
        .iter()
        .filter(|r| matches!(r.kept, Kept::Install { .. }))
    {
        if gone(record)? && source(record, &records, home)?.0 == Cleaning::default() {
            record.forget()?;
        }
    }
    Ok(())
}

/// What cleaning `record`'s source does, and what of it is there alone,
/// `left` the records of every source not cleaned yet.
fn source(
    record: &Record,
    left: &[Record],
    home: &std::path::Path,
) -> anyhow::Result<(Cleaning, Vec<OnlyThere>)> {
    let whole = |goes| Cleaning {
        goes: vec![goes],
        ..Cleaning::default()
    };
    Ok(match &record.kept {
        Kept::Install { harness, .. } => {
            let adapter = link_agent::adapter::Adapter::find_or_add(harness)?;
            let found = migrating::find_of(&adapter, home)?;
            let mut cleaning = cleaning::cleaning(record, left, found.as_ref(), home)?;
            let uid = link_service::user_id().unwrap_or_default();
            cleaning.spare_programs(&adapter.traces(), home, &uid);
            let mut only = only_there::of_install(record, left, found.as_ref(), &cleaning, home)?;
            // Behind a link that goes alone, a file stays where it is.
            only.retain(|one| !(cleaning.linked.iter()).any(|link| one.at.starts_with(link)));
            (cleaning, only)
        }
        Kept::Agent => (
            Cleaning {
                goes: {
                    let agent = Settings::load_without_keys(&record.agent)?;
                    lent::around(&agent, &lent::of(&agent.name)?)?
                },
                ..Cleaning::default()
            },
            only_there::of_agent(record)?,
        ),
        Kept::Aside { at, .. } => (
            whole(at.under(home)),
            vec![OnlyThere {
                what: "What was done there since Link wrote it".into(),
                at: at.under(home),
                to: "the harness's own home".into(),
            }],
        ),
    })
}

/// How deep in the home folder the shallowest place `record` kept is: the
/// agent kept under Link before each install it came from.
fn depth(record: &Record) -> usize {
    match &record.kept {
        Kept::Install { places, .. } => places
            .iter()
            .map(|p| std::path::Path::new(p.as_str()).components().count())
            .min()
            .unwrap_or_default(),
        Kept::Agent | Kept::Aside { .. } => usize::MAX,
    }
}

/// The agent of another record whose written-out install sits in `goes`:
/// the original is where that agent runs now, so `--clean` must leave it,
/// never set it aside under a running install.
fn runs_in(
    goes: &[std::path::PathBuf],
    left: &[Record],
    home: &std::path::Path,
    me: &Record,
) -> Option<String> {
    left.iter().find_map(|other| {
        if other == me {
            return None;
        }
        let written = other.written.as_ref()?;
        let wrote = std::iter::once(&written.home).chain(&written.wrote);
        wrote
            .map(|rel| rel.under(home))
            .any(|at| goes.iter().any(|g| at.starts_with(g) || g.starts_with(&at)))
            .then(|| other.agent.clone())
    })
}

/// Removes `path`, a folder with all in it or a file, if it's there.
fn remove(path: &std::path::Path) -> anyhow::Result<()> {
    let gone = match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    };
    gone.within(format!("removing {}", path.display()))
}

/// Sets the install's parts `goes` aside in one folder of Link's keeping,
/// each at its path relative to the home folder so it can be moved back.
/// Returns the folder, named `<agent>-<harness>` and dated, where prune
/// removes it after [`moved::keep_days`]. Each is moved whole (a rename on
/// one disk, a copy checked then removed across two), so a read-only folder
/// is no bar and a stop leaves it whole at one end or both.
fn set_aside(
    agent: &str,
    harness: &str,
    goes: &[std::path::PathBuf],
    home: &std::path::Path,
) -> anyhow::Result<std::path::PathBuf> {
    let aside = moved::aside_for(&format!("{agent}-{harness}"))?;
    for path in goes {
        if path.symlink_metadata().is_err() {
            continue;
        }
        let rel = path.strip_prefix(home).unwrap_or(path.as_path());
        let to = aside.join(rel);
        if let Some(parent) = to.parent() {
            link_files::create_private_dir(parent)?;
        }
        link_files::moving::move_whole(path, &to)
            .within(format!("setting {} aside", path.display()))?;
    }
    Ok(aside)
}

/// Removes the folders of the home of harness `harness` that the going of
/// `gone` left empty, that home too, as `~/.hermes/profiles` is once its
/// last profile went and the rest went before it.
fn drop_empty(
    harness: &str,
    gone: &[std::path::PathBuf],
    home: &std::path::Path,
) -> anyhow::Result<()> {
    use link_harness_contract::harness::traces::Kind;
    let traces = link_agent::adapter::Adapter::find_or_add(harness)?.traces();
    let Some(top) = traces.iter().find(|t| t.kind == Kind::Home) else {
        return Ok(());
    };
    let top = top.at(home, "");
    for path in gone.iter().filter(|p| p.symlink_metadata().is_err()) {
        for at in path
            .ancestors()
            .skip(1)
            .take_while(|at| at.starts_with(&top))
        {
            // A link is its owner's way to a folder of theirs, not an
            // empty folder of the harness's.
            if at.is_symlink() {
                break;
            }
            match std::fs::remove_dir(at) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::DirectoryNotEmpty => break,
                Err(err) => return Err(err).within(format!("removing {}", at.display())),
            }
        }
    }
    Ok(())
}

/// Each source a finished migration kept, of agent `named` or of any,
/// said: whether any was.
pub(crate) fn remind(out: &mut Out, named: Option<&str>) -> Result<Vec<String>, Report> {
    let home = link_files::try_home_dir()?;
    let records = kept(named, &home)?;
    for record in &records {
        let shown = Name::new("agent", &record.agent);
        match &record.kept {
            Kept::Install {
                harness, places, ..
            } => out.block(Note(match places.first() {
                Some(at) => sentence!(
                    "The original {} of {} is kept at {}, with its service off.",
                    Product::new(name_of(harness)),
                    &shown,
                    Path::new(at.under(&home))
                ),
                // Only its service is left, off in Link's safe.
                None => sentence!(
                    "The service {} first ran {} by is kept, off.",
                    Product::new(name_of(harness)),
                    &shown
                ),
            })),
            Kept::Agent => out.block(Note(sentence!(
                "{} is kept under Link, stopped, since it left for {}.",
                &shown,
                Product::new(name_of(&record.to))
            ))),
            Kept::Aside { harness, at } => out.block(Note(sentence!(
                "A home of {} that a move of {} wrote, and that changed since, is kept at {}.",
                Product::new(name_of(harness)),
                &shown,
                Path::new(at.under(&home))
            ))),
        }
    }
    let mut agents: Vec<String> = records.into_iter().map(|record| record.agent).collect();
    agents.sort();
    agents.dedup();
    Ok(agents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_agent::migrated::Written;
    use link_files::Relative;

    fn rel(p: &str) -> Relative {
        Relative::new(p).unwrap()
    }

    fn install() -> Record {
        Record {
            agent: "work".into(),
            from: "openclaw".into(),
            to: "link".into(),
            kept: Kept::Install {
                harness: "openclaw".into(),
                places: vec![rel(".openclaw")],
                services: vec![],
            },
            written: None,
            copied: Some(0),
            deleted: false,
        }
    }

    fn moved_out(home: &str) -> Record {
        Record {
            agent: "work".into(),
            from: "link".into(),
            to: "openclaw".into(),
            kept: Kept::Agent,
            written: Some(Written {
                harness: "openclaw".into(),
                home: rel(home),
                service: None,
                wrote: vec![],
            }),
            copied: Some(0),
            deleted: false,
        }
    }

    #[test]
    fn a_home_another_records_write_names_is_where_it_runs() {
        let home = std::path::Path::new("/home/me");
        let goes = vec![home.join(".openclaw")];
        let (install, out) = (install(), moved_out(".openclaw"));
        // The move-out record writes the install's original place: that's
        // where its agent runs now, so --clean must leave the original.
        assert_eq!(
            runs_in(&goes, &[install.clone(), out.clone()], home, &install),
            Some("work".into())
        );
        // With no other record writing there, nothing runs in it.
        assert_eq!(
            runs_in(&goes, std::slice::from_ref(&install), home, &install),
            None
        );
        // A move out that wrote another home doesn't name this place.
        assert_eq!(
            runs_in(
                &goes,
                &[install.clone(), moved_out(".hermes")],
                home,
                &install
            ),
            None
        );
    }
}
