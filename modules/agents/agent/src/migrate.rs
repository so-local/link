//! `lnk agent migrate`: moves an agent between places, Link and the
//! installs of OpenClaw, Hermes or DeepSeek made outside it. Each stage
//! says the whole plan, and on a yes runs it through its journal, saying
//! each step as it ends; what it left is recorded until --clean.

mod cleaning;
mod leaving;
mod names;
mod schedules;
pub(crate) use cleaning::{clean, remind};
pub(crate) use leaving::{
    before_move, before_run, check_in, clear, come_back, leaves, moved_out, stayed,
};

use link_agent::adapter::Adapter;
use link_agent::journal::Journal;
use link_agent::journal::{Before, Step};
use link_agent::migrated::{Kept, Record};
use link_agent::migrating::cleaning::begun_by;
use link_agent::migrating::sealing::{self, Beside};
use link_agent::migrating::{self, Agent, Found, HARNESSES};
use link_agent::settings::{self, Settings};
use link_files::Relative;
use link_format::{
    Count, Done, Exit, Foreign, Name, Note, Out, Path, Product, Question, Report, Sentence, Table,
    Value, Version, WithinExt, cmd, prose, sentence,
};
use link_harness_contract::harness::traces::Kind;

/// The rest of a move between two installs, said for the agent passing
/// through before the one question of the whole move.
#[derive(Clone, Copy)]
pub(crate) struct Onward<'a> {
    /// The harness whose install it goes on to.
    to: &'a str,
    say: &'a dyn Fn(&mut Out, &str) -> Result<(), Report>,
}

/// An install of `harness` (else the one found) brought under Link, the
/// agent `named` alone where one is ([`names::of`]): one of its others, or
/// its own, called that. With none named they all come, each by its name,
/// but one an agent here has.
/// `passing` on, only the agent `named` (else the install's own) comes,
/// on its way to another install: the rest of the move said before the
/// question, no bot handed over, nothing started. The agents brought in,
/// with what's said once it's done.
pub(crate) fn bring_in(
    out: &mut Out,
    named: Option<&str>,
    harness: Option<&str>,
    yes: bool,
    onward: Option<Onward>,
) -> Result<(Done, Vec<String>), Report> {
    let passing = onward.is_some();
    let to = onward.map(|onward| onward.to);
    let home = link_files::try_home_dir()?;
    link_files::try_installation_dir()?;
    let mut found = found(harness, &home)?;
    let adapter = Adapter::find_or_add(&found.harness)?;
    // Whatever version wrote it, it migrates: said, never refused.
    let mut versions = Vec::new();
    let mut left = Vec::new();
    for agent in 0..found.agents.len() {
        let Some(at) = found.agents[agent].home().map(|p| p.at.under(&home)) else {
            continue;
        };
        let written = adapter.written(&at)?;
        if written.alone {
            found.runs_alone(agent);
        }
        versions.extend(written.version);
        for folder in written.left {
            if !left.contains(&folder) {
                left.push(folder);
            }
        }
    }
    let name = name_of(&found.harness);
    let own_home = found
        .own()
        .home()
        .map(|p| p.at.under(&home))
        .unwrap_or_default();
    let (names, member) = names::of(&found, named, to)?;
    out.block(Note(sentence!(
        "Found {} at {}.",
        Product::new(name),
        Path::new(&own_home)
    )));
    if let Some(version) = versions.first() {
        out.block(Note(sentence!(
            "Its state was written by version {}.",
            Version::new(version)
        )));
    }
    for folder in &left {
        out.block(Note(sentence!(
            "Not copied: {}, which its settings name outside its home. Move what you want of it into the agent's files.",
            Path::new(folder)
        )));
    }
    for copy in &found.copies {
        out.block(Note(sentence!(
            "Passed over {}: its settings are this install's own to the byte, so it's a copy someone kept.",
            Path::new(copy.under(&home))
        )));
    }
    // Several agents: each named, any left out.
    let mut chosen = vec![true; names.len()];
    if passing || member.is_some() {
        let wanted = member.unwrap_or(0);
        chosen = (0..names.len()).map(|at| at == wanted).collect();
    }
    for (agent, _) in names.iter().zip(&chosen).filter(|(_, chosen)| **chosen) {
        if let Some(taken) = &agent.taken {
            out.block(Note(sentence!(
                "{} comes in as {}: its own name is taken here.",
                Name::new("agent", taken),
                Name::new("agent", &agent.name)
            )));
        }
    }
    if !passing && member.is_none() && names.len() > 1 {
        out.block(Note(sentence!(
            "It holds {} agents, each one of Link's: {}.",
            names.len(),
            Value::List(
                names
                    .iter()
                    .map(|n| Name::new("agent", &n.name).into())
                    .collect()
            )
        )));
        // With no one to ask, the plan of those that would come in is shown
        // whole, up to the question that goes ahead.
        let given = yes || !out.can_ask();
        for (at, agent) in names.iter().enumerate() {
            // Said below, never asked.
            if agent.there {
                continue;
            }
            let shown = Name::new("agent", &agent.name);
            // One that may be a copy is brought in only where its owner
            // says: asked here, or named.
            let unsure = found.agents[at].unsure;
            if unsure {
                out.block(Note(sentence!(
                    "{} has no service of its own, so it may be a copy you kept.",
                    shown.clone()
                )));
            }
            if unsure && given {
                out.block(Note(sentence!(
                    "Not brought in: {}, which --yes doesn't. In a terminal without --yes, you're asked.",
                    shown
                )));
                chosen[at] = false;
                continue;
            }
            chosen[at] =
                out.ask(Question::confirm(sentence!("Bring in {}?", shown), !unsure).yes(given))?;
        }
    }
    let mut runs: Vec<(usize, Journal, Vec<String>)> = Vec::new();
    // The services the plans so far stop: each is one plan's to stop.
    let mut stopped = Vec::new();
    // The services of `agent` that are on: one an earlier migration turned
    // off is on again once the agent it came in with is deleted.
    let on = |agent: &Agent| -> Vec<Relative> {
        let services = agent.places.iter().filter(|p| p.kind == Kind::Service);
        let on = services.filter(|p| p.at.under(&home).exists());
        on.map(|p| p.at.clone()).collect()
    };
    // The keys the agents before each bring, which it may bring too.
    let mut coming = Vec::new();
    // Whether an agent already under Link was given something left behind.
    let mut brought = false;
    for (
        at,
        names::Named {
            name: agent, there, ..
        },
    ) in names.iter().enumerate().filter(|(at, _)| chosen[*at])
    {
        link_machine::machine::check_name(agent)?;
        let shown = Name::new("agent", agent);
        let from = &found.agents[at];
        // The keys its harness's own store keeps, beside its `.env`.
        let (stored, sent) = match from.home() {
            Some(place) => adapter.stored(&place.at.under(&home))?,
            None => Default::default(),
        };
        // Begun before: resumed, the plan it wrote.
        let (mut journal, resumed) = match Journal::load(agent)? {
            // In already, and stopped on its way out: only that is left.
            Some(journal) if journal.leaving() => {
                let here = journal.through.as_deref() == Some(found.harness.as_str());
                if let Some(onward) = onward.filter(|_| here) {
                    (onward.say)(out, agent)?;
                    return Ok((Done::shown(), vec![agent.clone()]));
                }
                return Err(Report::error(sentence!(
                    "The move of {} to {} isn't finished.",
                    &shown,
                    Product::new(name_of(&journal.harness))
                ))
                .next(leaving::carry_on(&journal), "carry it on first"));
            }
            Some(mut journal) => {
                let on = on(from);
                if !on.is_empty() && journal.copy_again() {
                    out.block(Note(sentence!(
                        "The original of {} ran again since it was copied, so it's copied again.",
                        &shown
                    )));
                }
                journal.stop_again(on.into_iter().filter(|at| !stopped.contains(at)));
                // What Link keeps by a secret's name may have changed since.
                let value_of = |name: &str| migrating::value_of(from, &home, &stored, name);
                for entry in journal.entries.iter_mut().filter(|e| !e.done) {
                    let step = std::slice::from_mut(&mut entry.step);
                    beside_kept(out, step, agent, value_of, (yes, true), &mut coming)?;
                }
                (journal, true)
            }
            None if let (true, Some(to)) = (*there, to) => {
                return Err(
                    Report::error(sentence!("{} is under Link already.", &shown))
                        .exit(Exit::Usage)
                        .next(
                            cmd!(
                                "lnk agent migrate --from link --to {} --agent {}",
                                to.to_string(),
                                &shown
                            ),
                            "move it on from there",
                        ),
                );
            }
            None if *there => {
                brought |= schedules::offer_left(out, &adapter, from, agent, yes)?;
                out.block(Note(sentence!(
                    "{} is under Link already: left as it is.",
                    &shown
                )));
                continue;
            }
            None if Settings::path_of(agent).exists() => {
                return Err(names::another(&found.harness, to, agent));
            }
            None => {
                settings::check_new_name("agents", agent).map_err(|err| {
                    Report::from(err)
                        .exit(Exit::Usage)
                        .next(names::name_it(&found.harness, to), "name another")
                })?;
                let mut steps = migrating::plan(from, &home, true, &stored, &sent)?;
                steps.retain(|step| !matches!(step, Step::Service { at } if stopped.contains(at)));
                let value_of = |name: &str| migrating::value_of(from, &home, &stored, name);
                beside_kept(out, &mut steps, agent, value_of, (yes, false), &mut coming)?;
                let adapter = link_agent::adapter::Adapter::find(&found.harness)?;
                if adapter
                    .contract()?
                    .state
                    .export
                    .contains(&link_harness_contract::asp::Kind::Schedules)
                    && let Some(place) = from.home()
                {
                    let schedules =
                        adapter.native_schedules(&place.at.under(&home), from.native.as_deref())?;
                    if schedules.source_revision.is_some()
                        && crate::switching::confirm_schedules(
                            out,
                            agent.as_ref(),
                            &[],
                            &schedules,
                            yes,
                            // One only passing through isn't here to migrate.
                            match passing {
                                false => schedules::later(&found.harness),
                                true => (
                                    cmd!("lnk agent harness set link --agent {}", &shown),
                                    "while it's under Link, in a terminal without --yes",
                                ),
                            },
                        )?
                    {
                        let before_secrets = steps
                            .iter()
                            .position(|step| {
                                matches!(
                                    step,
                                    Step::Secret { .. }
                                        | Step::Model { .. }
                                        | Step::Sealed { .. }
                                        | Step::Connection { .. }
                                )
                            })
                            .unwrap_or(steps.len());
                        steps.insert(
                            before_secrets,
                            Step::Schedules {
                                at: place.lands.clone(),
                                agent: from.native.clone(),
                                names: link_agent::schedules::offered(&[], &schedules.carried)?
                                    .iter()
                                    .map(link_agent::schedules::said)
                                    .collect(),
                                not_carried: schedules
                                    .not_carried
                                    .iter()
                                    .map(|s| format!("{}: {}", s.name, s.reason))
                                    .collect(),
                            },
                        );
                    }
                }
                (Journal::plan(agent, &found.harness, steps), false)
            }
        };
        journal.onward = to.map(String::from);
        stopped.extend(journal.entries.iter().filter_map(|e| match &e.step {
            Step::Service { at } => Some(at.clone()),
            _ => None,
        }));
        let harness_home = settings::boxes(agent).join(&journal.harness);
        if resumed {
            let done = journal.entries.iter().filter(|e| e.done).count();
            out.block(Note(sentence!(
                "Its migration stopped partway ({} of {} steps done): carrying on.",
                done,
                journal.entries.len()
            )));
        }
        let steps: Vec<_> = journal.entries.iter().map(|e| e.step.clone()).collect();
        let words = migrating::words(
            &found.harness,
            from,
            &steps,
            agent,
            &harness_home,
            &home,
            (&stored, &sent),
        );
        let unread = match from.home() {
            Some(place) => adapter.unread(&place.at.under(&home))?,
            None => Vec::new(),
        };
        let spool = link_files::layout::Hidden::Sending.path();
        let as_is = migrating::unread::words(&steps, &home, &unread, &spool)?;
        for line in words.iter().chain(&as_is) {
            out.block(Note(Sentence::adopt(line)));
        }
        // Each variable whole, where it goes: a name may say less than its use.
        let handed = migrating::handed(from, &home, agent, (&stored, &sent), &steps);
        if !handed.is_empty() {
            out.block(Note(sentence!(
                "Its variables, what Link makes of each, and where it's sent: check each goes where you expect."
            )));
            let mut table = Table::new(
                ["Variable", "Link makes it", "Sent to"],
                sentence!("It has no variables."),
            );
            for row in handed {
                table.row(row);
            }
            out.now(table);
        }
        runs.push((at, journal, words));
    }
    if runs.is_empty() {
        let is_one = |named: &str| {
            names.iter().any(|n| n.name == named) || found.agents.iter().any(|a| a.called(named))
        };
        if let Some(named) = named.filter(|named| !is_one(named)) {
            out.block(Note(sentence!(
                "No agent of it is called {}.",
                Name::new("agent", named)
            )));
        }
        if !brought {
            out.block(Note(sentence!("Nothing to bring in.")));
        }
        return Ok((Done::shown(), Vec::new()));
    }
    if let Some(onward) = onward {
        for (_, journal, _) in &runs {
            (onward.say)(out, &journal.agent)?;
        }
    }
    // One service may run several, so it isn't only theirs that stops.
    let stops: Vec<&Relative> = (runs.iter())
        .flat_map(|(_, journal, _)| journal.entries.iter().filter(|e| !e.done))
        .filter_map(|e| match &e.step {
            Step::Service { at } => Some(at),
            _ => None,
        })
        .collect();
    let stays = |at: usize| {
        let runs_by = on(&found.agents[at]);
        !runs.iter().any(|(run, ..)| *run == at)
            && !names[at].there
            && !runs_by.is_empty()
            && runs_by.iter().all(|service| stops.contains(&service))
    };
    if (0..names.len()).any(stays) {
        out.block(Note(sentence!(
            "With its service off, the agents left in it stop too, until they come in: {}.",
            cmd!("lnk agent migrate --from {}", found.harness.clone())
        )));
    } else if !passing && (0..names.len()).any(|at| !chosen[at] && !names[at].there) {
        out.block(Note(sentence!(
            "It holds others, left as they are: {} brings them in too.",
            cmd!("lnk agent migrate --from {}", found.harness.clone())
        )));
    }
    if !out.ask(Question::confirm(sentence!("Go ahead?"), false).yes(yes))? {
        out.block(Note(sentence!("Nothing changed.")));
        return Ok((Done::shown(), Vec::new()));
    }
    // Before any service goes off: once it's off, nothing tells that what was
    // copied before is old, of those left out now too.
    let running: Vec<&Agent> = (found.agents.iter())
        .filter(|agent| !on(agent).is_empty())
        .collect();
    for mut begun in Journal::of_harness(&found.harness)? {
        let ran = running.iter().any(|agent| begun_by(&begun, agent));
        if ran && begun.copy_again() {
            begun.save()?;
        }
    }
    let stop = test_stop();
    let mut said_all = 0;
    for (at, journal, words) in &mut runs {
        let plan = journal.clone();
        let agent = journal.agent.clone();
        let mut said = journal.entries.iter().filter(|e| e.done).count();
        // A counted flow: Ctrl-C, a stop or a hang-up says the step it
        // stopped at and the command that carries on.
        let mut steps = link_format::Steps::resumed(said, journal.entries.len());
        let ran = journal.run(|step| {
            if stop == Some(said_all) {
                anyhow::bail!("stopped before step {said_all}, as LNK_TEST_MIGRATE_STOP says");
            }
            // Said once: the plan above holds the whole of it.
            out.step(&mut steps, migrating::step_phrase(&words[said]));
            take_step(out, step, &plan, &home)?;
            said += 1;
            said_all += 1;
            Ok(())
        });
        if let Err(err) = ran {
            let agent = Name::new("agent", &agent);
            // All that's left of it, unless only this one was to come.
            let again = match passing || named.is_some() {
                true => leaving::carry_on(&plan),
                false => cmd!("lnk agent migrate --from {}", found.harness.clone()),
            };
            return Err(
                Report::error(sentence!("The migration of {} stopped.", &agent))
                    .why(Sentence::adopt(&format!("{err:#}")))
                    .cause(err)
                    .next(again, "carry on")
                    .next(cmd!("lnk agent delete {}", &agent), "clear what it did"),
            );
        }
        // Then no file of the copy may hold a secret Link took: one Link
        // can't take out stops the migration, each file said.
        let held = migrating::left_in_copy(&plan, &home)
            .within("checking the copy holds no secret Link took")?;
        if !held.is_empty() {
            let mut table = Table::new(["File", "Holds"], sentence!("No file holds one."));
            for (file, name) in &held {
                table.row([link_settings::folders::tilde(file), name.clone()]);
            }
            out.now(table);
            let agent = Name::new("agent", &agent);
            return Err(Report::error(sentence!(
                "The migration of {} stopped: {} a secret Link took.",
                &agent,
                Count::new(held.len() as u64, "file of its copy holds", "files of its copy hold")
            ))
            .why(sentence!(
                "Link can't take a secret out of a file in a form it can't edit, such as a binary, and leaves no secret in the copy."
            ))
            .next(cmd!("lnk agent delete {}", &agent), "clear what it did"));
        }
        // Finished: what it kept is recorded, for --clean now or later.
        let copied = journal.copied.unwrap_or_else(link_agent::migrated::now);
        let kept = kept_install(&agent, &found, *at, copied)?;
        keep_off(&agent, &kept).within("keeping its install's service off")?;
        record_kept(kept, &found.agents[*at]).within("recording what the migration kept")?;
        journal.forget()?;
    }
    out.flow_over();
    let brought: Vec<String> = runs.iter().map(|(_, j, _)| j.agent.clone()).collect();
    if passing {
        return Ok((Done::shown(), brought));
    }
    // It may have come in under another name than the one typed.
    if named.is_some() {
        crate::naming::nexts_name(out, &brought[0], None);
    }
    let terminal = std::io::IsTerminal::is_terminal(&std::io::stdin());
    let mut done = Done::success(sentence!(
        "{} under Link, run by {}.",
        Count::new(runs.len() as u64, "agent is", "agents are"),
        Product::new(name)
    ));
    for (at, journal, _) in &runs {
        let agent = &journal.agent;
        let shown = Name::new("agent", agent);
        done = done.changed("Under Link", &shown);
        let stored = match found.agents[*at].home() {
            Some(place) => adapter.stored(&place.at.under(&home))?.0,
            None => Vec::new(),
        };
        hand_over(
            out,
            agent,
            &found.harness,
            &found.agents[*at],
            &stored,
            &home,
            terminal && !yes,
        );
        // Started under Link, in a terminal, on a yes: its harness
        // installed in its home, the model asked for if Link has none for
        // it yet.
        let wanted = terminal
            && !yes
            && out.ask(Question::confirm(sentence!("Start {} now?", &shown), true))?;
        let started = wanted && {
            out.hand_over();
            link_core::lnk()
                .args(["agent", "-a", agent, "start"])
                .status()
                .is_ok_and(|s| s.success())
        };
        if !started {
            done = done.next(cmd!("lnk agent start --agent {}", &shown), "start it");
        }
    }
    let first = Name::new("agent", &runs[0].1.agent);
    Ok((
        done.next(
            cmd!("lnk agent migrate --clean"),
            "remove the original install once it answers, naming every file first",
        )
        .next(
            cmd!("lnk agent harness set link --agent {}", &first),
            "switch it to Link Harness",
        ),
        brought,
    ))
}

/// Each service's key of `steps`, agent `agent`'s plan, beside what Link
/// keeps by its name: another value, or the same sent to another host,
/// which others may use, is replaced only on a yes of its own, and
/// otherwise the install's stays there. Carried on, a step keeps what was
/// before it where the key is the same: it may have been given already.
fn beside_kept(
    out: &mut Out,
    steps: &mut [Step],
    agent: &str,
    value_of: impl Fn(&str) -> anyhow::Result<link_secretive::Secret>,
    (yes, carried_on): (bool, bool),
    coming: &mut Vec<(String, String, link_secretive::Secret)>,
) -> Result<(), Report> {
    for step in steps {
        let Step::Sealed { name, before } = step else {
            continue;
        };
        let value = value_of(name)?;
        let others = match sealing::beside(name, &value, coming)? {
            Beside::Nothing => {
                coming.push((agent.to_string(), name.clone(), value));
                continue;
            }
            Beside::Same => {
                if !carried_on {
                    *before = Some(Before::Same);
                }
                continue;
            }
            Beside::Other(others) => others,
        };
        // `--yes` answers the plan, never this.
        let replace = !yes
            && out.can_ask()
            && out.ask(
                Question::confirm(
                    sentence!(
                        "Replace the {} Link keeps with this install's?",
                        name.clone()
                    ),
                    false,
                )
                .why(match others.is_empty() {
                    true => prose!("Link keeps another value by that name, or sends it elsewhere."),
                    false => prose!(
                        "Link keeps another value by that name, or sends it elsewhere, for {}. They would use this one.",
                        Value::List(others.into_iter().map(Value::from).collect())
                    ),
                }),
            )?;
        *step = match replace {
            true => Step::Sealed {
                name: name.clone(),
                before: Some(Before::Replaced),
            },
            false => Step::Secret {
                name: name.clone(),
                kept: true,
            },
        };
    }
    Ok(())
}

/// What bringing the agent of `found` at `at` in as agent `agent` kept,
/// copied from Unix millisecond `copied` on: the install's own agent keeps
/// the whole install, any other only what's its alone, and each every
/// service that ran it, off now or before.
fn kept_install(agent: &str, found: &Found, at: usize, copied: u64) -> anyhow::Result<Record> {
    let own = found.own();
    let from = &found.agents[at];
    let mut services = Vec::new();
    for service in &from.services {
        let was_on = from.places.iter().any(|p| p.at == *service);
        if was_on || migrating::stopped_service(service)?.exists() {
            services.push(service.clone());
        }
    }
    let mine = (from.places.iter())
        .filter(|p| p.kind != Kind::Service)
        // Never kept to be cleaned: other programs use it too.
        .filter(|p| p.kind != Kind::Shared)
        .filter(|p| at == 0 || !own.places.iter().any(|o| o.at == p.at));
    Ok(Record {
        agent: agent.to_string(),
        from: found.harness.clone(),
        to: "link".into(),
        kept: Kept::Install {
            harness: found.harness.clone(),
            places: mine.map(|p| p.at.clone()).collect(),
            services,
        },
        written: None,
        copied: Some(copied),
        deleted: false,
    })
}

/// Notes each service of `record`'s install with agent `agent`, one that went
/// off before it came in too: deleting it turns them back on.
fn keep_off(agent: &str, record: &Record) -> anyhow::Result<()> {
    let Kept::Install { services, .. } = &record.kept else {
        return Ok(());
    };
    let mut settings = Settings::load(agent)?;
    let was = settings.stopped_services.len();
    for service in services {
        if !settings
            .stopped_services
            .iter()
            .any(|s| s == service.as_str())
        {
            settings.stopped_services.push(service.as_str().to_string());
        }
    }
    match settings.stopped_services.len() == was {
        true => Ok(()),
        false => settings.save(),
    }
}

/// Saves `record`, of bringing agent `from` in, in place of those of agents
/// it came in as before that are deleted since, whose services, off already,
/// it keeps too.
fn record_kept(mut record: Record, from: &Agent) -> anyhow::Result<()> {
    let mut before = Record::all()?;
    before.retain(|old| old.deleted && migrating::cleaning::brought_by(old, from));
    if let Kept::Install { services, .. } = &mut record.kept {
        for old in &before {
            if let Kept::Install { services: off, .. } = &old.kept {
                let new = off.iter().filter(|at| !services.contains(at)).cloned();
                let new: Vec<_> = new.collect();
                services.extend(new);
            }
        }
    }
    record.save()?;
    for old in before {
        if (&old.agent, &old.from) != (&record.agent, &record.from) {
            old.forget()?;
        }
    }
    Ok(())
}

/// The one install found here of harness `harness`, or of any Link
/// migrates when it's none.
fn found(harness: Option<&str>, home: &std::path::Path) -> Result<Found, Report> {
    found_among(wanted(harness)?, home)
}

/// The one install found here of any harness Link migrates but `skip`.
fn found_except(skip: Option<&str>, home: &std::path::Path) -> Result<Found, Report> {
    let wanted = HARNESSES
        .iter()
        .copied()
        .filter(|h| Some(*h) != skip)
        .collect();
    found_among(wanted, home)
}

/// The one install found here of harnesses `wanted`.
fn found_among(wanted: Vec<&str>, home: &std::path::Path) -> Result<Found, Report> {
    let uid = link_service::user_id().unwrap_or_default();
    let mut found: Vec<Found> = Vec::new();
    for name in &wanted {
        let adapter = Adapter::find_or_add(name)?;
        found.extend(migrating::find(name, &adapter.traces(), home, &uid));
    }
    match found.as_slice() {
        [] => Err(Report::error(sentence!(
            "Found no install of {} here outside Link.",
            and_or(&wanted)
        ))),
        [one] => Ok(one.clone()),
        many => Err(several(
            &many.iter().map(|f| f.harness.as_str()).collect::<Vec<_>>(),
        )),
    }
}

/// The harnesses `--from` allows: the one named, else every one Link
/// migrates.
fn wanted(harness: Option<&str>) -> Result<Vec<&str>, Report> {
    match harness {
        Some(h) if HARNESSES.contains(&h) => Ok(vec![h]),
        Some(h) => Err(Report::error(sentence!(
            "Link migrates OpenClaw, Hermes or DeepSeek, not {}.",
            h.to_string()
        ))
        .exit(Exit::Usage)),
        None => Ok(HARNESSES.to_vec()),
    }
}

/// Several installs found, where one is wanted.
fn several(harnesses: &[&str]) -> Report {
    Report::error(sentence!("Found {} here.", and_or(harnesses)))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent migrate --from <harness>"), "pick one")
}

/// Agent `agent`'s bots, from agent `from` of an install of `harness`,
/// handed over: when `connect`, the connection's connect with the token
/// given, so only confirming the bot is left to the owner; else said.
fn hand_over(
    out: &mut Out,
    agent: &str,
    harness: &str,
    from: &Agent,
    stored: &[(String, link_secretive::Secret)],
    home: &std::path::Path,
    connect: bool,
) {
    for connection in migrating::connections(from, home, stored) {
        if connect {
            let mut command = link_core::lnk();
            command.args(["agent", "-a", agent, "connect", connection]);
            for (var, value) in migrating::tokens_for(connection, from, home, stored) {
                link_secretive::process::give(&mut command, var, &value);
            }
            out.hand_over();
            if command.status().is_ok_and(|s| s.success()) {
                continue;
            }
        }
        out.block(Note(sentence!(
            "Its {} bot isn't handed to Link yet: {} does it, with the token in {}'s settings.",
            connection.to_string(),
            cmd!(
                "lnk agent connect {} --agent {}",
                connection.to_string(),
                Name::new("agent", agent)
            ),
            Product::new(name_of(harness))
        )));
    }
}

/// `lnk agent migrate [--from <place>] [--to <place>]`: the stages from
/// one place to the other, each run in turn. With no `--from`, the one
/// install found here outside Link; with no `--to`, Link.
pub(crate) fn run(
    out: &mut Out,
    named: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    yes: bool,
) -> Result<Done, Report> {
    use migrating::route::{self, Place, Stage};
    let reminded = remind(out, None)?;
    let place = |name: &str| {
        Place::named(name)
            .map_err(|e| Report::error(Sentence::adopt(&e.to_string())).exit(Exit::Usage))
    };
    let to = place(to.unwrap_or("link"))?;
    let from = match from {
        Some(from) => place(from)?,
        None => {
            let home = link_files::try_home_dir()?;
            let skip = match &to {
                Place::Native(h) => Some(h.as_str()),
                Place::Link => None,
            };
            Place::Native(found_except(skip, &home)?.harness)
        }
    };
    // Unnamed, `main`, else the agent named for the harness at the other end.
    let for_harness = match (&to, &from) {
        (Place::Native(h), _) | (_, Place::Native(h)) => Some(h.as_str()),
        _ => None,
    };
    let leaving_agent = || -> Result<(String, Settings), Report> {
        let here = link_agent::settings::names()
            .map_err(|e| Report::error(Sentence::adopt(&format!("{e:#}"))))?;
        let is_here = |name: &str| here.iter().any(|n| n == name);
        let agent = named.unwrap_or_else(|| match for_harness {
            Some(harness) if !is_here("main") && is_here(harness) => harness,
            _ => "main",
        });
        let agent = agent.to_string();
        let none = || {
            Report::error(sentence!(
                "There's no agent {} here.",
                Name::new("agent", &agent)
            ))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent list"), "see your agents")
        };
        // Its settings read as an agent's yet to be made where it has none,
        // so what finds it by its name says whether there's one.
        crate::naming::lookup(&agent).map_err(|why| none().why(Sentence::adopt(&why)))?;
        let settings = Settings::load_without_keys(&agent).map_err(|_| none())?;
        Ok((agent, settings))
    };
    let running = match &from {
        Place::Link => Some(leaving_agent()?.1.harness().to_string()),
        Place::Native(_) => None,
    };
    let stages =
        route::stages(&from, &to, running.as_deref()).map_err(|refused| match refused {
            route::Refused::Same(Place::Link) => Report::error(sentence!(
                "The agent is under Link already: migrate moves it between places."
            ))
            .exit(Exit::Usage)
            .next(
                cmd!("lnk agent harness set <harness>"),
                "swap its harness under Link",
            ),
            route::Refused::Same(Place::Native(h)) => Report::error(sentence!(
                "From and to are both {}.",
                Product::new(name_of(&h))
            ))
            .exit(Exit::Usage),
        })?;
    let mut done = match stages.as_slice() {
        [Stage::In { harness }] => bring_in(out, named, Some(harness), yes, None)?.0,
        [.., Stage::Out { harness: to }] => {
            let switch = stages.iter().any(|s| matches!(s, Stage::Switch { .. }));
            match stages.first() {
                Some(Stage::In { harness: from }) => {
                    let say = |out: &mut Out, agent: &str| leaving::preview(out, agent, to, switch);
                    let onward = Onward { to, say: &say };
                    let (_, brought) = bring_in(out, named, Some(from), yes, Some(onward))?;
                    let Some(agent) = brought.first() else {
                        return Ok(Done::shown());
                    };
                    leaving::leave(out, agent, to, switch, Some(from), yes)?
                }
                _ => leaving::leave(out, &leaving_agent()?.0, to, switch, None, yes)?,
            }
        }
        _ => unreachable!("every route ends in or out of Link"),
    };
    let why = "remove what a migration kept, naming every file first";
    match named {
        None if reminded.is_empty() => {}
        None => done = done.next(cmd!("lnk agent migrate --clean"), why),
        // Each named: the one typed may be nobody here.
        Some(_) => {
            for agent in &reminded {
                let agent = Name::new("agent", agent);
                done = done.next(cmd!("lnk agent migrate --clean --agent {}", agent), why);
            }
        }
    }
    Ok(done)
}

/// Runs step `step` of the migration `journal` ([`migrating::run`]), saying
/// each schedule that changed since its owner agreed to it, and where it is.
fn take_step(
    out: &mut Out,
    step: &Step,
    journal: &Journal,
    home: &std::path::Path,
) -> anyhow::Result<()> {
    for schedule in migrating::run(step, journal, home)? {
        out.block(
            Report::warning(sentence!(
                "Schedule {} changed since the plan was shown, so it wasn't brought in.",
                Foreign::new(&schedule)
            ))
            .why(prose!(
                "The {} it came from still has it.",
                Product::new(name_of(&journal.harness))
            )),
        );
    }
    Ok(())
}

/// How a harness is named to a person.
pub(crate) fn name_of(harness: &str) -> &str {
    match harness {
        "openclaw" => "OpenClaw",
        "hermes" => "Hermes",
        "deepseek" => "DeepSeek",
        "link" => "Local Link",
        other => other,
    }
}

fn and_or(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => name_of(one).to_string(),
        [rest @ .., last] => format!(
            "{} or {}",
            rest.iter()
                .map(|n| name_of(n))
                .collect::<Vec<_>>()
                .join(", "),
            name_of(last)
        ),
    }
}

/// How many steps a test lets a migration take before it stops, as
/// `LNK_TEST_MIGRATE_STOP` says.
fn test_stop() -> Option<usize> {
    link_secretive::test_var("LNK_TEST_MIGRATE_STOP")
        .and_then(|v| v.to_str().and_then(|v| v.parse::<usize>().ok()))
}
