//! `lnk agent migrate`: moves an agent between places, Link and the
//! installs of OpenClaw, Hermes or DeepSeek made outside it. Each stage
//! says the whole plan, and on a yes runs it through its journal, saying
//! each step as it ends; what it left is recorded until --clean.

mod leaving;
pub(crate) use leaving::come_back;

use link_agent::adapter::Adapter;
use link_agent::journal::Journal;
use link_agent::journal::Step;
use link_agent::migrated::{Kept, Record};
use link_agent::migrating::{self, Agent, Found, HARNESSES};
use link_agent::settings::{self, Settings};
use link_format::{
    Count, Done, Exit, Name, Note, Out, Path, Product, Question, Report, Sentence, Table, Value,
    Version, WithinExt, cmd, prose, sentence,
};

/// The rest of a move between two installs, said for the agent passing
/// through before the one question of the whole move.
pub(crate) type Onward<'a> = &'a dyn Fn(&mut Out, &str) -> Result<(), Report>;

/// An install of `harness` (else the one found) brought under Link, the
/// install's own agent `named`; its other agents keep their names.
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
    let home = link_files::try_home_dir()?;
    link_files::try_installation_dir()?;
    let found = found(harness, &home)?;
    let adapter = Adapter::find_or_add(&found.harness)?;
    let name = name_of(&found.harness);
    let own_home = found
        .own()
        .home()
        .map(|p| p.at.under(&home))
        .unwrap_or_default();
    // Whatever version wrote it, it migrates: said, never refused.
    let mut versions = Vec::new();
    for agent in &found.agents {
        let Some(at) = agent.home().map(|p| p.at.under(&home)) else {
            continue;
        };
        versions.extend(adapter.written(&at)?.version);
    }
    let members: Vec<&str> = found
        .agents
        .iter()
        .filter_map(|a| a.name.as_deref())
        .collect();
    let begun =
        Journal::of_harness(&found.harness)?.filter(|j| !members.contains(&j.agent.as_str()));
    let own = match (named, &begun) {
        (Some(name), _) => name.to_string(),
        (None, Some(journal)) => journal.agent.clone(),
        (None, None) => found.harness.clone(),
    };
    let names: Vec<String> = found
        .agents
        .iter()
        .map(|a| a.name.clone().unwrap_or_else(|| own.clone()))
        .collect();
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
    // Several agents: each named, any left out.
    let mut chosen = vec![true; names.len()];
    if passing {
        let wanted = named
            .and_then(|n| {
                found
                    .agents
                    .iter()
                    .position(|a| a.name.as_deref() == Some(n))
            })
            .unwrap_or(0);
        chosen = (0..names.len()).map(|at| at == wanted).collect();
    } else if names.len() > 1 {
        out.block(Note(sentence!(
            "It holds {} agents, each one of Link's: {}.",
            names.len(),
            Value::List(names.iter().map(|n| Name::new("agent", n).into()).collect())
        )));
        for (at, agent) in names.iter().enumerate() {
            chosen[at] = out.ask(
                Question::confirm(sentence!("Bring in {}?", Name::new("agent", agent)), true)
                    .yes(yes),
            )?;
        }
    }
    let mut runs: Vec<(usize, Journal, Vec<String>)> = Vec::new();
    let mut service = true;
    for (at, agent) in names.iter().enumerate().filter(|(at, _)| chosen[*at]) {
        link_machine::machine::check_name(agent)?;
        let shown = Name::new("agent", agent);
        let from = &found.agents[at];
        // The keys its harness's own store keeps, beside its `.env`.
        let stored = match from.home() {
            Some(place) => adapter.stored(&place.at.under(&home))?,
            None => Vec::new(),
        };
        // Begun before: resumed, the plan it wrote.
        let (journal, resumed) = match Journal::load(agent)? {
            Some(journal) => (journal, true),
            None if Settings::path_of(agent).exists() => {
                if Settings::load_without_keys(agent).is_ok_and(|s| s.harness() == found.harness)
                    && from.name.is_some()
                {
                    out.block(Note(sentence!(
                        "{} is under Link already: left as it is.",
                        &shown
                    )));
                    continue;
                }
                return Err(Report::error(sentence!(
                    "There is an agent named {} here already.",
                    &shown
                ))
                .exit(Exit::Usage)
                .next(cmd!("lnk agent migrate --agent <name>"), "name another"));
            }
            None => {
                let mut steps = migrating::plan(from, &home, service, &stored)?;
                let adapter = link_agent::adapter::Adapter::find(&found.harness)?;
                if adapter
                    .contract()?
                    .state
                    .export
                    .contains(&link_harness_contract::asp::Kind::Schedules)
                    && let Some(place) = from.home()
                {
                    let schedules =
                        adapter.native_schedules(&place.at.under(&home), from.name.as_deref())?;
                    if schedules.source_revision.is_some() {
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
                                agent: from.name.clone(),
                                names: schedules
                                    .carried
                                    .iter()
                                    .map(link_agent::schedules::words)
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
        service &= !journal
            .entries
            .iter()
            .any(|e| matches!(e.step, Step::Service { .. }));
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
            &stored,
        );
        for line in &words {
            out.block(Note(Sentence::adopt(line)));
        }
        // Each variable whole, where it goes: a name may say less than its use.
        let handed = migrating::handed(from, &home, agent, &stored);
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
        out.block(Note(sentence!("Nothing to bring in.")));
        return Ok((Done::shown(), Vec::new()));
    }
    if let Some(onward) = onward {
        for (_, journal, _) in &runs {
            onward(out, &journal.agent)?;
        }
    }
    if !out.ask(Question::confirm(sentence!("Go ahead?"), false).yes(yes))? {
        out.block(Note(sentence!("Nothing changed.")));
        return Ok((Done::shown(), Vec::new()));
    }
    let stop = link_secretive::test_var("LNK_TEST_MIGRATE_STOP")
        .and_then(|v| v.to_str().and_then(|v| v.parse::<usize>().ok()));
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
            out.step(&mut steps, migrating::step_phrase(&words[said]));
            migrating::run(step, &plan, &home)?;
            out.block(Note(Sentence::adopt(&format!("Done: {}", words[said]))));
            said += 1;
            said_all += 1;
            Ok(())
        });
        if let Err(err) = ran {
            let agent = Name::new("agent", &agent);
            let again = match named {
                Some(n) => cmd!("lnk agent migrate --agent {}", Name::new("agent", n)),
                None => cmd!("lnk agent migrate"),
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
        kept_install(&agent, &found.harness, &found.agents[*at])
            .save()
            .within("recording what the migration kept")?;
    }
    out.flow_over();
    let brought: Vec<String> = runs.iter().map(|(_, j, _)| j.agent.clone()).collect();
    if passing {
        return Ok((Done::shown(), brought));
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
        hand_over(
            out,
            agent,
            &found.harness,
            &found.agents[*at],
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

/// What bringing agent `from`, of an install of `harness`, in as agent
/// `agent` kept: the install's own agent keeps the whole install, any
/// other its own folders, and each its services, off.
fn kept_install(agent: &str, harness: &str, from: &Agent) -> Record {
    use link_harness_contract::harness::traces::Kind;
    let own = from.name.is_none();
    let places = from
        .places
        .iter()
        .filter(|p| p.kind != Kind::Service)
        .filter(|p| own || matches!(p.kind, Kind::Agent | Kind::Profile))
        .map(|p| p.at.clone())
        .collect();
    let services = from
        .places
        .iter()
        .filter(|p| p.kind == Kind::Service)
        .map(|p| p.at.clone())
        .collect();
    Record {
        agent: agent.to_string(),
        from: harness.to_string(),
        to: "link".into(),
        kept: Kept::Install {
            harness: harness.to_string(),
            places,
            services,
        },
        written: None,
    }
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
    home: &std::path::Path,
    connect: bool,
) {
    for connection in migrating::connections(from, home) {
        if connect {
            let mut command = link_core::lnk();
            command.args(["agent", "-a", agent, "connect", connection]);
            for (var, value) in migrating::tokens_for(connection, from, home) {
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

/// `lnk agent migrate --clean`: each source a finished migration kept,
/// from its record, every file of it named, then removed on a yes: a
/// harness's own install, or an agent under Link that moved out. Found
/// whatever harness its agent runs now. Refused while a migration of
/// its agent is unfinished.
pub(crate) fn clean(out: &mut Out, named: Option<&str>, yes: bool) -> Result<Done, Report> {
    let home = link_files::try_home_dir()?;
    let records: Vec<Record> = Record::all()?
        .into_iter()
        .filter(|r| named.is_none_or(|n| r.agent == n))
        .collect();
    if records.is_empty() {
        return Err(
            Report::error(sentence!("No migration here kept anything to clean."))
                .next(cmd!("lnk agent migrate"), "migrate an agent"),
        );
    }
    let mut removed = 0;
    for record in &records {
        let shown = Name::new("agent", &record.agent);
        if Journal::load(&record.agent)?.is_some() {
            out.block(Note(sentence!(
                "The migration of {} isn't finished: carry it on before cleaning.",
                &shown
            )));
            continue;
        }
        let goes = match &record.kept {
            Kept::Install {
                places, services, ..
            } => {
                let mut goes: Vec<std::path::PathBuf> = Vec::new();
                let kept = services
                    .iter()
                    .map(migrating::stopped_service)
                    .collect::<anyhow::Result<Vec<_>>>()?;
                for path in places.iter().map(|p| p.under(&home)).chain(kept) {
                    if path.symlink_metadata().is_ok() && !goes.iter().any(|d| path.starts_with(d))
                    {
                        goes.retain(|d| !d.starts_with(&path));
                        goes.push(path);
                    }
                }
                goes
            }
            Kept::Agent => vec![settings::agent_dir(&record.agent)],
        };
        let mut table = Table::new(["Goes"], sentence!("Nothing is left of it."));
        for path in &goes {
            table.row([Path::new(path)]);
        }
        out.now(table);
        let why = match &record.kept {
            Kept::Install { harness, .. } => prose!(
                "{} left {} for {}. This removes what it left.",
                &shown,
                Product::new(name_of(harness)),
                Product::new(name_of(&record.to))
            ),
            Kept::Agent => prose!(
                "{} left Link for {}. This deletes it under Link, its files kept.",
                &shown,
                Product::new(name_of(&record.to))
            ),
        };
        let sure = Question::confirm(sentence!("Remove them for good?"), false)
            .why(why)
            .yes(yes);
        if !out.ask(sure)? {
            out.block(Note(sentence!("Kept what {} left.", &shown)));
            continue;
        }
        match &record.kept {
            Kept::Install { .. } => {
                for path in &goes {
                    let gone = match path.symlink_metadata() {
                        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
                        Ok(_) => std::fs::remove_file(path),
                        Err(_) => Ok(()),
                    };
                    gone.within(format!("removing {}", path.display()))?;
                }
            }
            Kept::Agent => leaving::delete_kept(out, &record.agent)?,
        }
        record.forget()?;
        removed += 1;
    }
    if removed == 0 {
        return Ok(Done::shown());
    }
    Ok(Done::success(sentence!(
        "Removed what {} kept.",
        Count::new(removed, "migration", "migrations")
    )))
}

/// Each source a finished migration kept, of agent `named` or of any,
/// said: whether any was.
pub(crate) fn remind(out: &mut Out, named: Option<&str>) -> Result<bool, Report> {
    let home = link_files::try_home_dir()?;
    let records: Vec<Record> = Record::all()?
        .into_iter()
        .filter(|r| named.is_none_or(|n| r.agent == n))
        .collect();
    for record in &records {
        let shown = Name::new("agent", &record.agent);
        match &record.kept {
            Kept::Install {
                harness, places, ..
            } => {
                let at = places
                    .first()
                    .map(|p| p.under(&home))
                    .unwrap_or_else(|| home.clone());
                out.block(Note(sentence!(
                    "The original {} of {} is kept at {}, with its service off.",
                    Product::new(name_of(harness)),
                    &shown,
                    Path::new(at)
                )));
            }
            Kept::Agent => out.block(Note(sentence!(
                "{} is kept under Link, stopped, since it left for {}.",
                &shown,
                Product::new(name_of(&record.to))
            ))),
        }
    }
    Ok(!records.is_empty())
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
    let leaving_agent = || -> Result<(String, Settings), Report> {
        let agent = named.map(str::to_string).unwrap_or_else(|| "main".into());
        let settings = Settings::load_without_keys(&agent).map_err(|_| {
            Report::error(sentence!(
                "There's no agent {} here.",
                Name::new("agent", &agent)
            ))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent list"), "see your agents")
        })?;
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
                    let onward =
                        |out: &mut Out, agent: &str| leaving::preview(out, agent, to, switch);
                    let (_, brought) = bring_in(out, named, Some(from), yes, Some(&onward))?;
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
    if reminded {
        done = done.next(
            cmd!("lnk agent migrate --clean"),
            "remove what a migration kept, naming every file first",
        );
    }
    Ok(done)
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
