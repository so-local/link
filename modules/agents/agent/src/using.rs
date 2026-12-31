//! `lnk agent harness set <harness>`: the agent on another harness, what it may
//! do there agreed to, and its state brought along.

use std::sync::atomic::Ordering;

use link_agent::adapter::{Adapter, Boxed};
use link_agent::{service, settings::Settings};
use link_format::{Done, Name, Note, Out, Report, Sentence, Value, cmd, sentence};
use link_secretive::Duplicate;

use crate::confine::{sandbox_can_run, start_without};
use crate::launching::up;
use crate::model::{first_run, reach};
use crate::permissions::{YES, confirm_switch, is_declined};
use crate::switching;

pub(crate) async fn switch(
    out: &mut Out,
    agent: &mut Settings,
    name: String,
    model: Option<String>,
    foreground: bool,
) -> Result<Done, Report> {
    Adapter::find_or_add(&name)?;
    let spec = agent.spec()?;
    // Whether the harness reaches its model, before anything is asked: by
    // the name of one given, else the one it has.
    match &model {
        Some(model) => reach::check_wanted(agent, &spec, &name, model, reach::Asked::Switch)?,
        None => {
            if let Some(model) = &agent.model {
                reach::check(agent, &spec, &name, &model.provider, reach::Asked::Switch)?;
            }
        }
    }
    // What it had, which a switch that fails leaves it with.
    let had = agent.model.as_ref().map(Duplicate::duplicate);
    first_run(out, agent, &name, model, Some(&spec), None).await?;
    if let Some(model) = &agent.model {
        reach::check(agent, &spec, &name, &model.provider, reach::Asked::Switch)?;
    }
    if let Some(note) = agent.check_files()? {
        out.block(Note(Sentence::adopt(&note)));
    }
    // Whether it answered before the switch: one failing halfway
    // starts it again where it was.
    let was_running = service::running_anywhere(&agent.name);
    let before = agent.harness().to_string();
    agent.harness = Some(name.clone());
    // Saved once what it may do there is agreed (below): a Ctrl-C
    // at the question leaves it on the harness it had.
    if before == name {
        agent.save()?;
    }
    if before != name {
        out.block(Note(sentence!(
            "Switching from {} to {}, and your settings and files come along.",
            Name::new("harness", &before),
            Name::new("harness", &name)
        )));
        let speaks = Adapter::find(&name)?.speaks(agent);
        let lost: Vec<_> = agent
            .connections()
            .iter()
            .filter(|c| !speaks.speaks(agent, c))
            .map(|c| agent.title(c))
            .collect();
        if !lost.is_empty() {
            out.block(Note(sentence!(
                "{} doesn't speak {}, so it stops answering there, and answers again when \
                 you switch back with {}.",
                Name::new("harness", &name),
                Value::List(lost.into_iter().map(Value::from).collect()),
                cmd!("lnk agent harness set {}", Name::new("harness", &before))
            )));
        }
    }
    // What it may do on the new harness, agreed to before anything
    // of it changes; then what the harness it leaves holds, read
    // while it still runs; then up.
    let mark = link_connection_contract::arriving(&agent.name);
    // One an earlier switch left: conversations still to come into the
    // harness it has now, which a switch that fails leaves it on.
    let unfinished = mark.try_exists().map_err(anyhow::Error::from)?;
    let mut waiting = None;
    let mut switched = match before != name {
        true => leave(out, agent, (&before, &name), was_running)
            .await
            .map(|held| waiting = held),
        false => Ok(()),
    };
    // What went on elsewhere, into the new harness once it answers:
    // beside a start in this terminal, which runs until stopped. Marked as
    // arriving before it starts, so no message reaches it first.
    let mut arriving = None;
    if switched.is_ok() && (before != name || unfinished) {
        match Adapter::find(&name).and_then(|to| switching::arriving(agent, (&name, &to))) {
            Ok(marked) => arriving = marked,
            Err(err) => switched = Err(err.into()),
        }
    }
    if before == name
        && let Some(arriving) = &mut arriving
    {
        arriving.settled();
    }
    let agreed = switched.is_ok();
    let saved = switched.and_then(|()| agent.save().map_err(Report::from));
    // The mark, if any, has messages wait from here on: the harness it left
    // was stopped, or runs again below.
    drop(waiting);
    let mut carrying = None;
    let result: Result<Done, Report> = match saved {
        Ok(()) => {
            carrying = arriving.map(|mut arriving| {
                arriving.settled();
                let notes = out.notes();
                let (agent, name) = (link_secretive::Duplicate::duplicate(&*agent), name.clone());
                let key = match before == name {
                    true => None,
                    false => switching::key_now(&agent),
                };
                std::thread::spawn(move || switching::carry_in(notes, &agent, &name, arriving, key))
            });
            up(out, agent, &name, foreground).await
        }
        Err(err) => {
            drop(arriving);
            Err(err)
        }
    };
    // Taken in, or nothing was coming: a thread that panicked took
    // nothing in.
    let handed = |carrying: Option<std::thread::JoinHandle<bool>>| {
        carrying.is_none_or(|carrying| match carrying.join() {
            Ok(handed) => handed,
            Err(_) => {
                link_format::aside_failed("wait for a thread in switch", &"it panicked");
                false
            }
        })
    };
    let done = match result {
        Ok(done) => done,
        Err(err) => {
            // Not switched: keep the harness it had, so the next start
            // isn't another try at this one, and nothing waits for what
            // was coming into the new one.
            if before != name {
                // What it started of the new one, which may answer yet, ends
                // before the old one runs or a message goes on.
                if agreed && let Err(stopping) = stopped(&agent.name) {
                    return Err(Report::error(sentence!(
                        "{} didn't start on {}, and what was started couldn't be stopped.",
                        Name::new("agent", &agent.name),
                        Name::new("harness", &name)
                    ))
                    .why(Sentence::adopt(&format!("{}: {stopping:#}", err.headline)))
                    .next(
                        cmd!("lnk agent stop --agent {}", Name::new("agent", &agent.name)),
                        "stop it",
                    )
                    .next(
                        cmd!(
                            "lnk agent harness set {} --agent {}",
                            Name::new("harness", &before),
                            Name::new("agent", &agent.name)
                        ),
                        "go back to the harness it had",
                    ));
                }
                if agreed {
                    link_format::aside_unless_missing(&mark, std::fs::remove_file(&mark));
                    // Which it notices, before the harness it had runs.
                    handed(carrying);
                    if unfinished && let Err(err) = link_files::write_private(&mark, b"") {
                        link_format::aside_failed("have messages wait for earlier ones", &err);
                    }
                }
                // As its start left it saved: what it noted stays.
                if agreed {
                    *agent = Settings::load(&agent.name)?;
                }
                agent.harness = Some(before.clone());
                agent.model = had;
                agent.save()?;
                // Stopped halfway: answering again where it was.
                if was_running && !service::running_anywhere(&agent.name) {
                    out.block(
                        Report::warning(sentence!(
                            "Switching to {} failed, so it starts again on {}.",
                            Name::new("harness", &name),
                            Name::new("harness", &before)
                        ))
                        .why(Sentence::adopt(&err.headline.to_string())),
                    );
                    if let Err(again) = up(out, agent, &before, foreground).await {
                        out.block(
                            Report::warning(sentence!("It didn't start again."))
                                .why(Sentence::adopt(&again.headline.to_string())),
                        );
                    }
                }
                let state = match service::running_anywhere(&agent.name) {
                    true => "still running",
                    false => "stopped",
                };
                out.block(Note(sentence!(
                    "Still on {}, and {}.",
                    Name::new("harness", &before),
                    state
                )));
                if !is_declined(&err) {
                    out.block(Note(sentence!(
                        "{} tries again later.",
                        cmd!("lnk agent harness set {}", Name::new("harness", &name))
                    )));
                }
                if !service::running_anywhere(&agent.name) {
                    out.block(Note(sentence!("{} starts it.", cmd!("lnk agent start"))));
                }
            }
            return Err(err);
        }
    };
    // Running there, but what went on elsewhere didn't reach it: never a
    // switch said done, since messages wait for it.
    // One that ran here is over, or none was started: what isn't in by now
    // waits for the next try.
    let handed = match foreground || !link_service::managed() {
        true => !mark.try_exists().map_err(anyhow::Error::from)?,
        false => handed(carrying),
    };
    if !handed {
        return Err(Report::error(sentence!(
            "{} is on {}, but its conversations from elsewhere didn't reach it.",
            Name::new("agent", &agent.name),
            Name::new("harness", &name)
        ))
        .why(sentence!(
            "Messages to it wait until they do, and nothing of them is lost."
        ))
        .next(
            cmd!(
                "lnk agent harness set {} --agent {}",
                Name::new("harness", &name),
                Name::new("agent", &agent.name)
            ),
            "take them in again",
        ));
    }
    Ok(done)
}

/// Agent `agent` off harness `before`, for harness `name`: what stays
/// behind and what it may do there agreed to, what `before` holds read and
/// kept ([`switching::leaving::read`]), and `before` stopped, before
/// anything is said to it that wasn't read. Messages wait while what it
/// returns is held.
async fn leave(
    out: &mut Out,
    agent: &mut Settings,
    (before, name): (&str, &str),
    was_running: bool,
) -> Result<Option<link_connection_contract::Leaving>, Report> {
    let to = Adapter::find(name)?;
    // One that's gone: nothing it kept is read.
    let leaving = Adapter::find(before).ok();
    if let Some(leaving) = &leaving {
        switching::confirm_left_behind(out, agent, (before, leaving), (name, &to))?;
    }
    confirm_switch(out, agent, before, name, &to)?;
    let read = match &leaving {
        Some(leaving) => {
            switching::leaving::read(out, agent, (before, leaving), (name, &to)).await?
        }
        None => None,
    };
    // Which may download for minutes: installed before the old one stops or
    // the switch is saved, so one cut off meanwhile leaves the agent as it
    // was. There already where the old one ran as it was read.
    let boxed = Boxed::new(agent, name)?;
    if boxed.sandbox {
        sandbox_can_run(start_without(&agent.name))?;
    }
    to.install(&boxed, &to.needs(agent)?, YES.load(Ordering::Relaxed))?;
    // It answers nothing more, by its own connections either: what it held
    // was read.
    if was_running || read.is_some() {
        stopped(&agent.name)?;
    }
    let Some(read) = read else { return Ok(None) };
    switching::tools_left(out, before, name, &read.state);
    switching::left(out, agent, before, &read.state, read.schedules)?;
    Ok(read.waiting)
}

/// Agent `agent` stopped, in the background and in a terminal.
fn stopped(agent: &str) -> anyhow::Result<()> {
    service::stop(agent)?;
    service::stop_foreground(agent).map(|_| ())
}
