//! An agent's environment on this machine, set up natively as `lnk env
//! setup --here` does: no VM box is made for it. Its stages run each in
//! its sandbox, or directly while the agent runs with no sandbox, and its
//! services start with the agent and stop with it: at its stop, as its run
//! in a terminal ends, and when a start fails.
//!
//! The environment is captured once, when the agent is created (`lnk box
//! machine`, Box's), and kept in `~/.lnk/safe/agents/environments`: what
//! it runs is never read from its source again.

use link_agent::cli::Starting;
use link_agent::service;
use link_box_contract::{EnvironmentInput, HereOperation, HereResponse, InputReferences};
use link_env_contract::file::Read;
use link_env_contract::here::{self, Owner};
use link_format::{Out, Report, WithinExt, sentence};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What an agent keeps of its environment.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Kept {
    environment: EnvironmentInput,
    /// Whether the stages an image would save ran: once, at its first
    /// start, and again only if that didn't finish.
    set_up: bool,
}

link_files::specification!(Kept, include_str!("environment.schema.toml"));

/// Each agent's environment, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Kept>()
}

/// Who agent `name`'s environment runs for here: the agent alone.
fn owner(name: &str) -> Owner {
    Owner::Agent(name.into())
}

fn path(name: &str) -> anyhow::Result<std::path::PathBuf> {
    link_machine::machine::check_name(name)?;
    Ok(link_files::layout::Hidden::AgentEnvironments
        .try_path()?
        .join(format!("{name}.json")))
}

fn save(name: &str, kept: &Kept) -> anyhow::Result<()> {
    let path = path(name)?;
    if let Some(dir) = path.parent() {
        link_files::create_private_dir(dir)?;
    }
    Ok(link_files::write_private(
        &path,
        &link_files::saved::print_json(kept)?,
    )?)
}

fn load(name: &str) -> anyhow::Result<Option<Kept>> {
    let path = path(name)?;
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(
            link_files::saved::parse_json(&bytes).within(format!("reading {}", path.display()))?,
        )),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).within(format!("reading {}", path.display())),
    }
}

/// Whether agent `name` keeps an environment here.
pub(crate) fn kept(name: &str) -> anyhow::Result<bool> {
    Ok(path(name)?.try_exists()?)
}

/// The environment `starting` names (its flag, or its spec's), captured
/// by Box: none when it names none. One with root work is refused, and
/// what each of its sandboxes opens is said and asked about, before the
/// agent is made.
pub(crate) fn capture(
    out: &mut Out,
    starting: &Starting,
) -> Result<Option<EnvironmentInput>, Report> {
    let refs = crate::machine::refs(starting)?;
    if refs.environment.is_none() {
        return Ok(None);
    }
    let HereResponse::Inputs(inputs) = crate::machine::call(
        None,
        HereOperation::Capture(InputReferences {
            vm: None,
            environment: refs.environment,
        }),
    )?
    else {
        return Err(anyhow::anyhow!("box bridge returned no captured inputs").into());
    };
    if let Some(environment) = &inputs.environment {
        let (_staged, read) = link_env_contract::environment::staged(environment)?;
        link_env_contract::remote::check_shared(&read)?;
        workdir_is_yours(out, &read, starting.yes)?;
        if !starting.no_sandbox {
            link_env_contract::opening::ask(out, &read, starting.yes)?;
        }
    }
    Ok(inputs.environment)
}

/// A workdir that meets what you run is yours to give: what the agent
/// writes there runs as you.
fn workdir_is_yours(
    out: &mut Out,
    read: &link_env_contract::file::Read,
    yes: bool,
) -> Result<(), Report> {
    let Some(workdir) = read.file.workdir() else {
        return Ok(());
    };
    let folder = link_files::try_home_dir()?.join(workdir);
    let Some(dir) = link_sandbox_contract::runs_from(&folder) else {
        return Ok(());
    };
    let refused = Report::error(sentence!(
        "Only you choose {} as a workdir: what's written there runs as you.",
        link_format::Path::new(&folder)
    ))
    .exit(link_format::Exit::Usage);
    if link_sandbox_contract::run_by_an_agents_tool() {
        return Err(refused);
    }
    let asked = link_format::Question::confirm(
        sentence!(
            "Let the agent work in {}? It meets {}, so what it writes there runs as you.",
            link_format::Path::new(&folder),
            link_format::Path::new(&dir)
        ),
        false,
    )
    .yes(yes);
    match out.ask(asked)? {
        true => Ok(()),
        false => Err(refused),
    }
}

/// Agent `name`'s environment, when it has one: `new`, a new agent's,
/// kept first.
pub(crate) fn of(name: &str, new: Option<EnvironmentInput>) -> Result<Option<Kept>, Report> {
    let Some(environment) = new else {
        return Ok(load(name)?);
    };
    let kept = Kept {
        environment,
        set_up: false,
    };
    save(name, &kept)?;
    Ok(Some(kept))
}

/// Agent `name`'s environment, `kept`, started with it: set up first if
/// it isn't yet, then its stages at every start and its services.
/// `direct`: in no sandbox, as the agent runs.
pub(crate) fn start(name: &str, kept: &mut Kept, direct: bool) -> Result<(), Report> {
    let (_staged, read) = link_env_contract::environment::staged(&kept.environment)?;
    if !kept.set_up {
        link_env_contract::remote::set_up_here(&read, &owner(name), direct)?;
        kept.set_up = true;
        // Its agent may have been deleted meanwhile, and this with it.
        if path(name)?.exists() {
            save(name, kept)?;
        }
    }
    link_env_contract::remote::start_here(&read, &owner(name), direct)?;
    Ok(())
}

/// A start of an agent that uses its environment: while another does, none
/// that ends stops it.
pub(crate) struct Using(std::fs::File);

/// Agent `name`'s environment used by a start of it from here on, until
/// this is dropped or [`end`]ed. One being stopped is waited for.
pub(crate) fn using(name: &str) -> anyhow::Result<Using> {
    let of = path(name)?.with_extension("using");
    Ok(Using(link_files::share_lock_of(&of)?))
}

/// [`using`], for an agent that has an environment.
pub(crate) fn using_if_any(name: &str) -> anyhow::Result<Option<Using>> {
    path(name)?.exists().then(|| using(name)).transpose()
}

/// What a start of agent `name` made of its environment, `kept`, ended
/// with nothing to run it for: stopped, or removed where the agent was
/// deleted meanwhile, whose delete found less of it. The agent running on,
/// or another start of it using the environment, leaves it as it is: the
/// last to end stops it.
pub(crate) fn end(name: &str, kept: &Kept, using: Using) -> Result<(), Report> {
    // Its share let go before it's asked for alone, so of two that end at
    // once, one takes it. Held then, a new start waits for the stop.
    let Using(lock) = using;
    lock.unlock().within("letting go of its environment")?;
    let alone = link_files::fs::try_lock(&lock).within("asking who uses its environment")?;
    if !alone || service::on_duty(name) {
        return Ok(());
    }
    match path(name)?.exists() {
        true => stop_kept(name, kept),
        false => remove_kept(name, kept),
    }
}

/// Agent `name`'s environment's services, stopped with it.
pub(crate) fn stop(name: &str) -> Result<(), Report> {
    match load(name)? {
        Some(kept) => stop_kept(name, &kept),
        None => Ok(()),
    }
}

fn stop_kept(name: &str, kept: &Kept) -> Result<(), Report> {
    let (_staged, read) = link_env_contract::environment::staged(&kept.environment)?;
    match without_module() {
        true => stop_services(name, &read)?,
        false => link_env_contract::remote::stop_here(&read, &owner(name))?,
    }
    Ok(())
}

/// Agent `name`'s environment stopped and forgotten, with the agent: its
/// files, its services' logs and what's captured of it.
pub(crate) fn remove(name: &str) -> Result<(), Report> {
    if let Some(kept) = load(name)? {
        remove_kept(name, &kept)?;
    }
    gone(&path(name)?, |path| std::fs::remove_file(path))?;
    Ok(())
}

fn remove_kept(name: &str, kept: &Kept) -> Result<(), Report> {
    let (_staged, read) = link_env_contract::environment::staged(&kept.environment)?;
    match without_module() {
        true => forget(name, &read)?,
        false => link_env_contract::remote::remove_here(&read, &owner(name))?,
    }
    Ok(())
}

/// Whether Link env is gone from this machine: removed, which stopped
/// every service it ran, so an agent's stop and delete never need it back.
fn without_module() -> bool {
    !link_core::module_present("env")
}

/// The services of agent `name`'s environment `read`, stopped without
/// Link env, for one its removal didn't stop (its program deleted by hand).
fn stop_services(name: &str, read: &Read) -> anyhow::Result<()> {
    let key = here::key(&read.file.name, &owner(name));
    for service in read.file.services() {
        let (label, unit) = here::service_names(&key, &service.name);
        link_service::stop(&label, &unit).within(format!("stopping service {}", service.name))?;
    }
    Ok(())
}

/// [`stop_services`], then their logs and the environment's files removed.
fn forget(name: &str, read: &Read) -> anyhow::Result<()> {
    stop_services(name, read)?;
    let key = here::key(&read.file.name, &owner(name));
    for service in read.file.services() {
        let log = here::log_path(&key, &service.name);
        gone(&log, |path| std::fs::remove_file(path))?;
        gone(&link_service::start_path(&log), |path| {
            std::fs::remove_file(path)
        })?;
    }
    gone(&here::files_dir(&key), |path| std::fs::remove_dir_all(path))
}

/// `path` removed by `remove`, unless it's gone already.
fn gone(path: &Path, remove: impl FnOnce(&Path) -> std::io::Result<()>) -> anyhow::Result<()> {
    match remove(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).within(format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}
