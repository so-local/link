//! `lnk agent memory`: a memory engine over the agent's files, served to
//! whichever harness runs it as a tool outside its sandbox (`lnk sandbox
//! tool add`), through its proxy, at `$LNK_MEMORY`.
//!
//! The engine is an adapter answering `link_memory_tool_contract` (Link Memory
//! by default, [`settings::MEMORIES`]). Its tool is the agent's
//! (`memory-<agent>`), defined again at a start when the settings, the
//! engine or Link changed, or the tool is gone, so it follows the agent
//! to another machine and a new release of the engine. The engine runs
//! confined too: it reads Home, the conversations and skills of the
//! agent's own folder, and its own program, and writes only its state
//! folder ([`Settings::memory_state`]), its HOME.
//! The embedding model it asks for is served for it outside, at each
//! start of its tool ([`serve`]), and its sandbox is given the address.
//!
//! A team with a shared folder may have a memory of its own over it,
//! once its owner turns it on (`lnk agent team-memory start`,
//! [`define_team`]): the same engine, one server for every member
//! (`lnk sandbox tool add --shared`), offered to members only.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use anyhow::{bail, ensure};
use link_agent::kept::{Kept, Restart, Watch};
use link_agent::settings::{self, Settings};
use link_format::{
    Done, Fields, Foreign, Name, Note, Out, Path as Where, Product, Question, Report, Value,
    WithinExt, cmd, prose, sentence,
};
use link_harness_contract::harness::layout;
use link_memory_tool_contract::{MODEL_ENV, declared::Progress};
mod connecting;
pub(crate) mod defining;
mod embedding;
mod engine;
pub(crate) mod recording;
mod relaying;
pub use connecting::{connect, service};
pub(crate) use defining::read_fingerprint;
use defining::{Defining, Store, define_tool, own_reads};
pub use defining::{define, store_drivers};
pub use embedding::serve;
use embedding::{Served, model_placeholder};
pub use engine::Engine;
pub(crate) use engine::confined;
use engine::{Serving, confined_writing};
use link_agent::constants::{MEANING_MODEL, MEANING_SIZE};
use recording::{
    Record, Whose, current_generation, generation, records, socket_name, stamps, working,
};

/// The tool team `id`'s memory is served as.
pub fn team_tool_of(id: &str) -> String {
    format!("team-{id}-memory")
}

/// Its record, beside the team's file: there while it's defined.
fn team_record(team: &str) -> PathBuf {
    link_files::layout::Hidden::TeamMemory
        .path()
        .join(format!("{team}.json"))
}

/// The tool of `team`'s memory, when it's defined.
pub fn team_tool(team: &link_agent_spec::Team) -> Option<String> {
    team_record(&team.name)
        .exists()
        .then(|| team_tool_of(&team.id))
}

/// Defines `team`'s memory as its tool, as it should be now: Link Memory
/// over its shared folder, its state with the team's
/// (`~/Link/Teams/<team>/memory`), its opinions the team's spec's over
/// Link's, confined, one server for every member. None, and forgotten,
/// for a team with no shared folder or its memory off (its spec's
/// `[settings.memory] enabled`).
pub fn define_team(out: &mut Out, team: &link_agent_spec::Team) -> Result<Option<String>, Report> {
    let Some(folder) = team
        .shared
        .as_ref()
        .filter(|_| team.settings.memory.enabled)
    else {
        forget_team(team);
        return Ok(None);
    };
    let known = link_agent_spec::Known {
        name: team.name.clone(),
    };
    let spec = link_agent_spec::resolve(None, std::slice::from_ref(team), &known)?;
    let whose = format!("Team {}'s memory", team.name);
    let engine = Engine::find_or_add(out, settings::DEFAULT_MEMORY, &whose, false)?;
    let defining = Defining {
        folder: folder.clone(),
        own: None,
        data: None,
        state: settings::team_dir(&team.name)
            .join("memory")
            .join(&engine.name),
        serving: Serving {
            spec: serde_json::to_string(&spec.tool("memory")).within("writing its memory spec")?,
            sandbox: true,
        },
        record: team_record(&team.name),
        shared: true,
        owner: None,
        agent: None,
        store: Store::default(),
        engine,
        tool: team_tool_of(&team.id),
    };
    Ok(define_tool(&defining).map(Some)?)
}

/// Forgets `team`'s memory, its tool too, if it was defined.
pub fn forget_team(team: &link_agent_spec::Team) {
    if std::fs::remove_file(team_record(&team.name)).is_ok() {
        crate::answered::run_noted(
            link_core::lnk().args(["sandbox", "tool", "remove", &team_tool_of(&team.id)]),
            "forget the memory tool",
        );
        crate::defined::forget_listed();
    }
}

/// The warning for team `team`'s memory, unserved for `err`. A start
/// again meets the same engine, so its next steps are what helps: the
/// engine from the build `lnk` came from, or the team's memory off.
pub fn team_warning(team: &str, err: &Report) -> Report {
    let shown = Name::new("team", team);
    let engine = Name::new(
        "module",
        settings::memory_module_of(settings::DEFAULT_MEMORY),
    );
    Report::warning(sentence!("The memory of team {} isn't served.", &shown))
        .why(link_format::Sentence::adopt(&err.headline.to_string()))
        .next(
            cmd!("lnk up --source <checkout> --module {}", &engine),
            "install its engine from the build lnk came from",
        )
        .next(
            cmd!("lnk agent team-memory stop {}", &shown),
            "turn the team's memory off",
        )
}

/// `lnk agent memory start`: `engine` (else Link Memory) for `agent`,
/// installed and defined. Whether it changed, and how it ended.
pub fn start_engine(
    out: &mut Out,
    agent: &mut Settings,
    engine: Option<&str>,
) -> Result<crate::tools::Changed, Report> {
    let engine = engine.unwrap_or(settings::DEFAULT_MEMORY).to_string();
    let before = agent.memory.replace(engine.clone());
    match define(out, agent) {
        Ok(tool) => tool.within("no memory")?,
        Err(err) => {
            agent.memory = before;
            return Err(err);
        }
    };
    agent.save()?;
    let done = Done::success(sentence!(
        "Your agent's memory is on: {}, over {}.",
        Product::new(about(&engine)),
        Where::new(agent.files())
    ));
    offer_meaning(out, agent)?;
    Ok((before.as_deref() != Some(engine.as_str()), done))
}

/// Memory's embedding model (its spec's `[tool.memory] model`), when it
/// isn't here: asked for once, in a terminal, and installed (`lnk model
/// install`) on a yes; without a terminal, or refused, it says memory
/// searches by words only, and what adds meaning.
fn offer_meaning(out: &mut Out, agent: &mut Settings) -> Result<(), Report> {
    let Some((model, here)) = meaning(agent)? else {
        return Ok(());
    };
    if here || agent.meaning_offered {
        return Ok(());
    }
    let shown = Name::new("model", &model);
    let words = Note(sentence!(
        "Your agent's memory searches by words only, and {} adds search by meaning.",
        cmd!("lnk model install {}", &shown)
    ));
    if !crate::tools::may_ask() {
        out.block(words);
        return Ok(());
    }
    // Another model's size only its library knows.
    let download = match model == MEANING_MODEL {
        true => format!("a download of {MEANING_SIZE}"),
        false => "a download".into(),
    };
    let install = out.ask(
        Question::confirm(sentence!("Install {} for memory?", &shown), true).why(prose!(
            "Memory searches by meaning with it, a model on this computer: {}, with the \
             models module. A computer with nothing to run it gets Ollama, whose installer may \
             ask for your password to set it up as a system service. Ctrl-C skips just this.",
            Foreign::new(&download)
        )),
    )?;
    agent.meaning_offered = true;
    agent.save()?;
    if !install {
        out.block(words);
        return Ok(());
    }
    link_core::ensure("model", "Searching memory by meaning")?;
    out.hand_over();
    // Skipping it with Ctrl-C ends the install alone, not this command.
    let installed = link_secretive::process::run_past_interrupt(
        link_core::lnk().args(["model", "install", &model, "--yes"]),
    )
    .within("running lnk model install")?;
    if !installed.success() {
        out.block(
            Report::warning(sentence!("{} didn't install.", &shown))
                .why(prose!("Memory searches by words until it is."))
                .next(cmd!("lnk model install {}", &shown), "try again"),
        );
    }
    Ok(())
}

/// How much of `agent`'s memory can be searched by meaning, as its engine
/// says, while some can't yet: none once all can, or where it has no memory
/// set up here or its spec turns meaning off.
pub(crate) fn reading(agent: &Settings) -> anyhow::Result<Option<Progress>> {
    let Some(name) = &agent.memory else {
        return Ok(None);
    };
    let state = agent.memory_state(name);
    if embedder(agent)?.is_none() || !state.is_dir() {
        return Ok(None);
    }
    let Some(engine) = Engine::here(name) else {
        return Ok(None);
    };
    let progress = engine.progress(&Serving::of(agent)?, &state)?;
    Ok((progress.embedded < progress.passages).then_some(progress))
}

/// `progress` as a person reads it.
fn reading_said(progress: &Progress) -> String {
    let so_far = format!(
        "{} of {} passages so far",
        progress.embedded, progress.passages
    );
    match progress.seconds_left {
        Some(left) => format!(
            "{so_far}, the rest in {}",
            link_memory_tool_contract::about(Duration::from_secs(left))
        ),
        None => so_far,
    }
}

/// The agents here whose memory reads with `model` and isn't through, for
/// `lnk model install`. One that can't be told is said, and the rest are.
pub(crate) fn readers(model: &str) -> anyhow::Result<link_model_contract::readers::Readers> {
    let mut readers = link_model_contract::readers::Readers::default();
    for name in settings::names()? {
        let read = Settings::load_to_answer(&name).and_then(|agent| {
            let wanted = embedder(&agent)?;
            match wanted.is_some_and(|wanted| link_model_contract::readers::is_same(model, &wanted))
            {
                true => reading(&agent),
                false => Ok(None),
            }
        });
        match read {
            Ok(Some(progress)) => readers.reading.push(link_model_contract::readers::Reader {
                agent: name,
                passages: progress.passages,
                embedded: progress.embedded,
            }),
            Ok(None) => {}
            Err(err) => readers.unread.push(format!("agent {name}: {err:#}")),
        }
    }
    Ok(readers)
}

/// The embedding model `agent`'s spec has memory search with: none when it
/// turns meaning off (`none`).
fn embedder(agent: &Settings) -> anyhow::Result<Option<String>> {
    let model = agent.spec()?.tool("memory").model.clone();
    let model = model.unwrap_or_else(|| MEANING_MODEL.into());
    Ok((model != "none").then_some(model))
}

/// The embedding model memory searches by meaning with (its spec's
/// `[tool.memory] model`) and whether a runtime on this machine has it;
/// none when the agent's spec turns meaning off (`none`).
fn meaning(agent: &Settings) -> Result<Option<(String, bool)>, Report> {
    let Some(model) = embedder(agent)? else {
        return Ok(None);
    };
    let here = link_core::find_module("model").is_some()
        && crate::model::local_runtimes()
            .ok()
            .and_then(|runtimes| crate::model::find_local(&runtimes, &model))
            .is_some();
    Ok(Some((model, here)))
}

/// What `lnk agent memory show` says of how memory searches: by words
/// and meaning when the embedding model is here, by words alone, and
/// what turns meaning on, when it isn't or the agent's spec says `none`.
fn search_said(agent: &Settings) -> Result<String, Report> {
    Ok(match meaning(agent)? {
        None => "by words only: its specification sets [tool.memory] model = \"none\"".into(),
        Some((model, true)) => {
            let both = format!("by words and by meaning, with {model}");
            match reading(agent) {
                Ok(Some(progress)) => format!("{both}: {}", reading_said(&progress)),
                Ok(None) => both,
                // The rest is still shown: this is where a person looks for
                // what's wrong.
                Err(err) => format!("{both}: how far it is isn't known: {err:#}"),
            }
        }
        Some((model, false)) => words_only(&model),
    })
}

/// What's said where no runtime on this machine has `model`.
fn words_only(model: &str) -> String {
    format!(
        "by words only: no model runtime on this machine has {model}; run \
         lnk model install {model} in a terminal and meaning turns on at the agent's next message"
    )
}

/// `progress` of `agent`'s memory as a person reads it: with none read, its
/// model may not be here at all, which is said instead.
pub(crate) fn unread_said(agent: &Settings, progress: &Progress) -> Result<String, Report> {
    if progress.embedded == 0
        && let Some((model, false)) = meaning(agent)?
    {
        return Ok(words_only(&model));
    }
    Ok(reading_said(progress))
}

/// `lnk agent memory start`, `stop` and `show`. Restarted only once you say
/// so, which a stop asks first; one in a terminal keeps what it had until
/// it's started again there, and is told so.
pub(crate) async fn command(
    out: &mut Out,
    agent: &mut Settings,
    command: link_agent::cli::Command,
) -> Result<Done, Report> {
    use crate::{granting, restarting::Change};
    use link_agent::cli::Command;
    match command {
        Command::MemoryStart(args) => {
            let (changed, done) = start_engine(out, agent, args.engine.as_deref())?;
            if changed {
                granting::restart_agent(out, agent, Change::Gave).await?;
            }
            Ok(done)
        }
        Command::MemoryStop(_) => {
            let taking = granting::taking(out, agent, "memory")?;
            let (changed, done) = off(out, agent)?;
            granting::finish(out, agent, Change::Took, changed, taking).await?;
            Ok(done)
        }
        _ => {
            let harness = agent.harness().to_string();
            status(out, agent, &harness)
        }
    }
}

/// `lnk agent memory stop`. Whether it had one, and how it ended.
pub fn off(out: &mut Out, agent: &mut Settings) -> Result<crate::tools::Changed, Report> {
    let Some(engine) = agent.memory.take() else {
        out.block(Note(sentence!("Your agent has no memory on.")));
        return Ok((
            false,
            Done::shown().next(cmd!("lnk agent memory start"), "set one up"),
        ));
    };
    agent.losing(|agent| agent.save_held())?;
    let tool = settings::memory_tool_of(&agent.key());
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&settings::config_of(&agent.name).join("memory.json")),
        std::fs::remove_file(settings::config_of(&agent.name).join("memory.json")),
    );
    if let Ok(owner) = agent.owner() {
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&settings::memory_record_of(&owner, &agent.key())),
            std::fs::remove_file(settings::memory_record_of(&owner, &agent.key())),
        );
    }
    crate::answered::run_noted(
        link_core::lnk().args(["sandbox", "tool", "remove", &tool]),
        "forget the memory tool",
    );
    crate::defined::forget_listed();
    Ok((
        true,
        Done::success(sentence!(
            "Your agent's memory is off, and its files stay as they are."
        ))
        .changed(
            "What it kept is in",
            Where::new(agent.memory_state(&engine)),
        )
        .next(
            cmd!("lnk agent memory start {}", Name::new("engine", &engine)),
            "use it again",
        ),
    ))
}

/// `lnk agent memory show`.
pub fn status(out: &mut Out, agent: &Settings, harness: &str) -> Result<Done, Report> {
    let Some(engine) = &agent.memory else {
        out.block(Note(sentence!("There is no memory.")));
        return Ok(Done::shown().next(
            cmd!("lnk agent memory start"),
            "give your agent Link Memory over its files",
        ));
    };
    let tool = settings::memory_tool_of(&agent.key());
    let reach = format!(
        "at ${} in {harness}'s environment (MCP over HTTP, tool {tool})",
        link_memory_tool_contract::MEMORY_ENV
    );
    out.block(
        Fields::new()
            .row("Engine", Product::new(about(engine)))
            .row("Over", Where::new(agent.files()))
            .row("Kept in", Where::new(agent.memory_state(engine)))
            .row("Searches", search_said(agent)?)
            .row("Reached", reach),
    );
    Ok(Done::shown())
}

/// Engine `name` as people read it.
fn about(name: &str) -> String {
    settings::MEMORIES
        .iter()
        .find(|(k, _, _)| *k == name)
        .map(|(_, _, about)| about.split(':').next().unwrap_or(name).to_string())
        .unwrap_or_else(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A team memory that isn't served names what helps, never a start
    /// again, which meets the same engine.
    #[test]
    fn a_team_memory_warning_names_what_helps() {
        let err = Report::error(sentence!("Couldn't install the memory-tool module."));
        let warned = team_warning("research", &err);
        let next = serde_json::to_string(&warned.next).unwrap();
        assert!(
            next.contains("team-memory") && next.contains("research"),
            "{next}"
        );
        assert!(
            next.contains("--module") && next.contains("memory-tool"),
            "{next}"
        );
        assert!(!next.contains("try again"), "{next}");
    }
}
