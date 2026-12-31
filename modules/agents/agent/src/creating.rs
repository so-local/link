//! Agents made and started: `lnk agent start`, `create` (here or on a
//! box) and `route`.

use link_agent::cli::Starting;
use link_agent::{
    adapter::Adapter,
    sandbox_file, service,
    settings::{self, Settings},
};
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Prose, Report, Section, Sentence, Table, Value,
    WithinExt, cmd, phrase, prose, sentence,
};

use crate::granting::restart_with;
use crate::launching::{Started, launch};
use crate::model::{first_run, reach, set_fallback};
use crate::{absolute, moving, tools};

mod asked;
pub(crate) use asked::{create, with_a_model};

mod guest;
mod on_path;
pub(crate) use guest::{new_in_guest, start_in_guest};

mod taking;
use taking::Taking;

/// `lnk agent start`, for `agent`.
pub(crate) async fn start(
    out: &mut Out,
    agent: &mut Settings,
    starting: &Starting,
) -> Result<Done, Report> {
    start_as(out, agent, starting, Starts::Alone).await
}

/// Whose a start is: an agent's own, which asks what it needs and says
/// all it does; or a member's, in its team's start, which asked the
/// team's questions once before any member started ([`ask_for_members`])
/// and keeps a member's lines to itself ([`start_member`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Starts {
    Alone,
    Member,
}

/// Team member `agent`, started as its team's start starts each: asking
/// nothing, since its team asked, and saying nothing, since its team
/// says once what its members start with. Its own start, `lnk agent
/// start --agent <member>`, says it all.
pub(crate) async fn start_member(agent: &mut Settings) -> Result<(), Report> {
    // The member's lines kept, never shown: an `Out` of its own, writing
    // to no terminal.
    let (mut kept, _lines) = Out::capture(false, &["agent", "start"]);
    start_as(&mut kept, agent, &Starting::default(), Starts::Member)
        .await
        .map(drop)
}

/// What each of a team's members would ask at its start, asked once
/// for them all before any starts: the model of each that has none yet
/// (its own spec's, its key asked once a provider; or one chosen for
/// them all), and each harness's needs. Each answer is this process's,
/// so every member takes it unasked.
pub(crate) async fn ask_for_members(out: &mut Out, members: &[Settings]) -> Result<(), Report> {
    // A return cut short here: what waited for each, put back first.
    for agent in members {
        crate::moving::receiving::rest_of_home(out, agent)?;
    }
    let mut asked = std::collections::BTreeSet::new();
    for agent in members.iter().filter(|agent| agent.model.is_none()) {
        let wanted = model_default(false, None, agent.own_spec()?.as_ref());
        let spec = agent.spec()?;
        let request = (
            wanted.clone(),
            serde_json::to_string(&spec.spec.model)
                .within("naming a team member's model request")?,
        );
        if !asked.insert(request) {
            continue;
        }
        // Asked for a stand-in, never saved: its folder given, so only
        // its model is asked.
        let mut standin = Settings::new(&agent.name);
        standin.files = Some(agent.files());
        let (harness, spec) = (agent.harness(), Some(&spec));
        first_run(out, &mut standin, harness, wanted, spec, None).await?;
    }
    let mut harnesses = std::collections::BTreeSet::new();
    for agent in members {
        let harness = agent.harness().to_string();
        if harnesses.insert(harness.clone()) {
            let adapter = Adapter::find_or_add(&harness)?;
            crate::permissions::answer_needs(out, agent, &harness, &adapter)?;
        }
    }
    Ok(())
}

/// [`start`], as `starts` says.
async fn start_as(
    out: &mut Out,
    agent: &mut Settings,
    starting: &Starting,
    starts: Starts,
) -> Result<Done, Report> {
    let own = agent.name.clone();
    let mut taking = Taking::of(&own);
    let began = begin_taking(out, agent, starting, starts, &mut taking).await;
    match began.map_err(|err| taking.stopped_for(&own, err))? {
        Began::Ended(done) => Ok(done),
        Began::Waits(started) => {
            let name = agent.harness().to_string();
            started
                .answer(out, agent, &name, starting.machine.as_deref())
                .map_err(|err| taking.stopped_for(&own, err))
        }
    }
}

/// How far [`begin`] got.
pub(crate) enum Began {
    /// Nothing is left to wait for.
    Ended(Done),
    /// Its service started, and its harness is still to answer.
    Waits(Started),
}

/// A start up to its harness's service started: everything that asks,
/// installs or sets up.
pub(crate) async fn begin(
    out: &mut Out,
    agent: &mut Settings,
    starting: &Starting,
    starts: Starts,
) -> Result<Began, Report> {
    let name = agent.name.clone();
    let mut taking = Taking::of(&name);
    begin_taking(out, agent, starting, starts, &mut taking)
        .await
        .map_err(|err| taking.stopped_for(&name, err))
}

/// [`begin`], `taking` what it gives an agent that runs less of.
async fn begin_taking(
    out: &mut Out,
    agent: &mut Settings,
    starting: &Starting,
    starts: Starts,
    taking: &mut Taking,
) -> Result<Began, Report> {
    // Never started here: no settings saved yet.
    let new = !agent.path().exists();
    // One not whole yet is asked nothing, and nothing of it is changed.
    crate::migrate::check_in(&agent.name)?;
    if new && let Some(guest) = crate::machine::create(&agent.name, None, starting)? {
        return new_in_guest(
            out,
            &guest,
            &agent.name,
            agent.harness.as_deref(),
            starting,
            false,
        )
        .map(Began::Ended);
    }
    if !new
        && (starting.fields.get(&["isolation", "vm"]).is_some()
            || starting.fields.get(&["env"]).is_some())
    {
        return Err(Report::error(sentence!(
            "Couldn't give {} a VM or an environment.",
            Name::new("agent", &agent.name)
        ))
        .why(prose!(
            "An existing agent keeps the inputs it was created with; create another agent with them."
        ))
        .next(
            cmd!("lnk agent create <name> --env <file>"),
            "create an agent with an environment",
        )
        .exit(Exit::Usage));
    }
    // What it's granted, read before anything of it is written, and a new
    // agent's from its first save on: one cut short is never left with
    // Link's own.
    let granted = starting
        .sandbox_file()
        .map(|path| sandbox_file::read_from(&agent.name, path))
        .transpose()?;
    if new {
        agent.first_grants = granted.clone();
    }
    // A new agent's environment, set up here: captured before anything
    // is asked, so a file it can't take refuses the agent too.
    let environment = match new {
        true => crate::environment::capture(out, starting)?,
        false => None,
    };
    // No sandbox from `--no-sandbox` until `--sandbox`: neither given, as
    // it was.
    if starting.no_sandbox {
        if link_sandbox_contract::run_by_an_agents_tool() {
            return Err(Report::error(sentence!(
                "Only you start an agent without its sandbox: type that in your own terminal."
            ))
            .exit(link_format::Exit::Usage));
        }
        link_agent::machine_settings::check_unsandboxed().within("starting without a sandbox")?;
    }
    // A supplied spec must be installed before choosing any start settings.
    let had_model = agent.model.is_some();
    let supplied = supplied(agent, starting)?;
    reach::check_typed(agent, supplied.as_ref().map(|(spec, _)| spec), starting)?;
    if !new {
        answered_for(agent, starting, supplied.as_ref().map(|(spec, _)| spec))?;
    }
    // Before anything is saved: a no, or an agent's tool, leaves no trace.
    let chosen = supplied
        .as_ref()
        .and_then(|(spec, _)| spec.run.as_ref()?.files.clone());
    on_path::asked(out, agent, chosen, starting.yes)?;
    match &supplied {
        Some((spec, origin)) => {
            let less = taking.spec_takes(agent, spec)?;
            taking.save(agent, less, |agent| keep(agent, spec, origin))?;
        }
        None if new && !Settings::path_of(&agent.name).exists() => keep_defaults(agent)?,
        None => {}
    }
    let spec = agent.spec()?;
    let run = spec.spec.run.clone().unwrap_or_default();
    agent.awake = !(starting.let_sleep || run.let_sleep.unwrap_or(false));
    if let Some(files) = run.files {
        agent.files = Some(absolute(link_agent::transfer::workspace_here(&files))?);
    }
    // Its programs found where yours are: the folders of your `PATH`.
    agent.programs = link_agent::programs::caller();
    if starting.no_sandbox {
        agent.sandbox = false;
    }
    let confined = starting.sandbox.is_some() && !agent.sandbox;
    if starting.sandbox.is_some() {
        agent.sandbox = true;
    }
    // A sandbox this machine can't make, said before anything is asked:
    // a model's questions and its key answered for nothing otherwise.
    if agent.sandbox {
        // One not kept yet is named by nothing here: what was typed makes
        // it.
        let typed = out.typed();
        crate::confine::sandbox_can_run(match new {
            true => typed.without(&[("--sandbox", false)]).and("--no-sandbox"),
            false => crate::confine::start_without(&agent.name),
        })?;
    }
    let running = service::running(&agent.name);
    let model_of = |agent: &Settings| {
        agent
            .model
            .as_ref()
            .map(|m| m.name.clone().unwrap_or_else(|| m.provider.clone()))
    };
    let before = model_of(agent);
    let first = agent.model.is_none();
    // The model it thinks with: the one `--model.default` names, or for
    // an agent that has none yet, the supplied spec's, else its own's (a
    // readymade team's member names one).
    let own = agent.own_spec()?;
    let selecting_fields = ["level", "service", "maker"]
        .iter()
        .any(|field| starting.given(&["model", field]).is_some());
    let wanted = starting.given(&["model", "default"]).or_else(|| {
        (!selecting_fields)
            .then(|| model_default(had_model, supplied.as_ref().map(|(s, _)| s), own.as_ref()))
            .flatten()
    });
    reach::first_run(out, agent, wanted, &spec, &starting.fields).await?;
    set_fallback(out, agent).await?;
    if let Some(note) = agent.check_files()? {
        out.block(Note(Sentence::adopt(&note)));
    }
    // Saved, so a later default doesn't switch it.
    agent
        .harness
        .get_or_insert_with(|| settings::DEFAULT_HARNESS.into());
    agent.settle_owner()?;
    taking.save(agent, confined, |agent| agent.save_held())?;
    crate::naming::nexts_name(out, &agent.name, None);
    if let Some(sandbox) = granted {
        taking.grants(agent, &sandbox)?;
        out.block(Note(sentence!(
            "Its grants: {}.",
            Foreign::new(&sandbox_file::summary(&sandbox))
        )));
    }
    // Which of Link's tools it gets, asked once rather than left to be
    // found in the docs.
    if new {
        sandbox_file::initialize(&agent.name)?;
    }
    // A member's are what its sandbox file names, and its team asked about
    // those this machine hasn't defined ([`tools::provide_team`]).
    if starts == Starts::Alone {
        tools::offer(out, agent, first)?;
        // What its sandbox file names that this machine hasn't defined,
        // such as web for an agent just imported.
        tools::provide(out, agent)?;
    }
    agent.save()?;
    // Its environment, set up natively the first time, and its services
    // started with it: in the agent's sandboxes, or directly as it runs.
    if !agent.sandbox && (environment.is_some() || crate::environment::kept(&agent.name)?) {
        // Which run with none now, so what the sandbox left goes first.
        link_agent::adapter::Adapter::find_or_add(agent.harness())?;
        let boxed = link_agent::adapter::Boxed::new(agent, agent.harness())?;
        drop(crate::launching::leave_sandbox(&boxed, true)?);
    }
    let environment = match crate::environment::of(&agent.name, environment)? {
        Some(mut environment) => {
            let using = crate::environment::using(&agent.name)?;
            let started = crate::environment::start(&agent.name, &mut environment, !agent.sandbox);
            let environment = Some((environment, using));
            if let Err(err) = started {
                return without_environment(&agent.name, environment, Err(err)).map(Began::Ended);
            }
            environment
        }
        None => None,
    };
    // Started again while it runs: say so, and what changed.
    let after = model_of(agent);
    if let (Some(was), Some(now)) = (&before, &after)
        && was != now
    {
        out.block(Note(sentence!(
            "Its model is {} now, and was {}.",
            Name::new("model", now),
            Name::new("model", was)
        )));
    }
    if running && !starting.foreground {
        out.block(Note(sentence!(
            "{} is running, so it restarts.",
            Name::new("agent", &agent.name)
        )));
    }
    let name = agent.harness().to_string();
    match launch(out, agent, &name, starting.foreground).await {
        // Its service is there: whatever stops or deletes it from here on
        // ends its environment too.
        Ok(Some(started)) => Ok(Began::Waits(started)),
        ended => {
            let ended = ended.map(|_| Done::shown());
            without_environment(&agent.name, environment, ended).map(Began::Ended)
        }
    }
}

/// What a start of agent `name` came to, `up`, its `environment` ended
/// where nothing of the agent runs with it: a run in a terminal over, or
/// a start that failed, unless the agent runs on as it did or another
/// start of it is under way.
fn without_environment(
    name: &str,
    environment: Option<(crate::environment::Kept, crate::environment::Using)>,
    up: Result<Done, Report>,
) -> Result<Done, Report> {
    if let Some((environment, using)) = environment
        && let Err(err) = crate::environment::end(name, &environment, using)
    {
        // The start's own error is the one answered.
        if up.is_ok() {
            return Err(err);
        }
        link_format::aside(err);
    }
    up
}

/// The spec a start supplies, and where it's from: its `--spec` file
/// with its field flags over it, or the flags over the agent's own spec
/// (Link's personal profile for a new agent), read strictly once. None
/// when it's given neither.
pub(crate) fn supplied(
    agent: &Settings,
    starting: &Starting,
) -> anyhow::Result<Option<(link_agent_spec::Spec, String)>> {
    if let Some(path) = &starting.spec {
        let made = link_spec::read_with::<link_agent_spec::Spec>(Some(path), &starting.fields)?;
        let origin = match starting.fields.is_empty() {
            true => path.display().to_string(),
            false => format!("{} with its field flags", path.display()),
        };
        return Ok(Some((made.spec, origin)));
    }
    if starting.fields.is_empty() {
        return Ok(None);
    }
    let own = agent.own_spec()?.unwrap_or_default();
    let spec = link_spec::over(&own, &starting.fields)?;
    Ok(Some((spec, "its field flags".into())))
}

/// Refuses what `starting`, with `spec` its own, would run of agent `agent`
/// with no sandbox while its person is still to answer for a folder. Before
/// any of it is saved, so a start with no one to ask, a boot's most of all,
/// still runs it as it was.
fn answered_for(
    agent: &Settings,
    starting: &Starting,
    spec: Option<&link_agent_spec::Spec>,
) -> Result<(), Report> {
    let mut then = Settings::load_without_keys(&agent.name)?;
    then.harness = agent.harness.clone();
    then.sandbox = agent.sandbox;
    if starting.no_sandbox {
        then.sandbox = false;
    }
    if starting.sandbox.is_some() {
        then.sandbox = true;
    }
    if then.sandbox {
        return Ok(());
    }
    if let Some(harness) = spec.and_then(|spec| spec.harness.as_ref()) {
        then.harness = Some(harness.name.clone());
    }
    let run = match spec {
        Some(spec) => agent.resolve_spec(Some(spec))?.spec.run,
        None => agent.spec()?.spec.run,
    };
    if let Some(files) = run.and_then(|run| run.files) {
        then.files = Some(absolute(link_agent::transfer::workspace_here(&files))?);
    }
    match link_agent::adapter::Boxed::new(&then, then.harness())?.unanswered()? {
        Some(asks) => Err(asks.refusal()),
        None => Ok(()),
    }
}

/// The model a start chooses for an agent unasked, when it has none yet
/// (`had_model` false): the supplied spec's `[model] default`, else its
/// own spec's, as an imported archive's member names one.
fn model_default(
    had_model: bool,
    supplied: Option<&link_agent_spec::Spec>,
    own: Option<&link_agent_spec::Spec>,
) -> Option<String> {
    if had_model {
        return None;
    }
    let default = |spec: &link_agent_spec::Spec| spec.model.as_ref()?.default.clone();
    supplied.and_then(default).or_else(|| own.and_then(default))
}

/// A new agent's own spec: Link's defaults, which its owner edits from
/// there (`lnk agent spec show`).
fn keep_defaults(agent: &mut Settings) -> anyhow::Result<()> {
    keep(agent, &link_agent_spec::Spec::default(), "Link's defaults")
}

/// Keeps `spec`, read as `text` from `origin`, as `agent`'s own: checked
/// first, and the one it ran before kept when the whole fails. Its caller
/// holds the agent.
fn keep(agent: &mut Settings, spec: &link_agent_spec::Spec, origin: &str) -> anyhow::Result<()> {
    link_agent_spec::check(spec).within(format!("in {origin}"))?;
    let mut behavior = agent
        .resolve_spec(Some(spec))
        .within(format!("in {origin}"))?
        .spec;
    behavior.extends = None;
    behavior.name = None;
    behavior.harness = None;
    let existing = agent.path().exists();
    if existing {
        agent.save_held()?;
        settings::configuration::write_behavior(agent, &link_spec::print_spec(&behavior)?)?;
    } else {
        // A new agent stays in memory until model selection has succeeded.
        // Saving its defaults here would leave an agent after a refused start.
        agent.behavior = Some(behavior);
    }
    if let Some(harness) = &spec.harness {
        Adapter::find_or_add(&harness.name)?;
        agent.harness = Some(harness.name.clone());
        if existing {
            agent.save_held()?;
        }
    }
    Ok(())
}

/// `lnk agent create`: another agent here, made and started.
pub(crate) async fn new(
    out: &mut Out,
    name: &str,
    harness: Option<String>,
    starting: &Starting,
) -> Result<Done, Report> {
    link_agent::settings::check_new_name("agents", name)?;
    let shown = Name::new("agent", name);
    if Settings::path_of(name).exists() {
        return Err(Report::error(sentence!(
            "There is an agent named {} here already.",
            &shown
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent start --agent {}", &shown), "start it"));
    }
    let mut agent = Settings::new(name);
    if let Some(harness) = harness {
        Adapter::find_or_add(&harness)?;
        agent.harness = Some(harness);
    }
    // Its ID, reserved before anything of it is written, and retired
    // when nothing of it was.
    let id = link_agent::settings::ids::reserve()?;
    agent.id = Some(link_agent::settings::ids::workload(&id)?);
    out.block(Note(sentence!(
        "A new agent, {}, with its own settings, files and harness.",
        &shown
    )));
    let started = start(out, &mut agent, starting).await;
    // A refused create's own error is the one it reports.
    let retired = unsaved(&agent, &id);
    let done = started.map_err(|report| made(report, out, name))?;
    retired?;
    Ok(done)
}

/// `report`, a create's refused start, naming what starts agent `name`
/// when it was made all the same: it's listed and stopped, and the same
/// create again is refused.
fn made(report: Report, out: &Out, name: &str) -> Report {
    match Settings::path_of(name).exists() {
        true => report.never_again(&out.typed()).next(
            cmd!("lnk agent start --agent {}", Name::new("agent", name)),
            "start it, once it can",
        ),
        false => report,
    }
}

/// `lnk agent create <name> --from <agent>`: another agent here, made from
/// one of the agents Local Link makes, its archive read from their
/// release, checked against the release's signature and imported under
/// `name`, then started as an imported agent is.
pub(crate) async fn new_from(
    out: &mut Out,
    name: &str,
    from: &str,
    harness: Option<String>,
    starting: &Starting,
) -> Result<Done, Report> {
    use link_agent::released::{self, Agents, Holds};
    link_agent::settings::check_new_name("agents", name)?;
    let shown = Name::new("agent", name);
    if Settings::path_of(name).exists() {
        return Err(Report::error(sentence!(
            "There is an agent named {} here already.",
            &shown
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent start --agent {}", &shown), "start it"));
    }
    let agents = Agents::latest().await?;
    if !agents.has(from) {
        return Err(Report::error(sentence!(
            "Local Link makes no agent named {}.",
            Name::new("agent", from)
        ))
        .why(prose!(
            "The latest release holds {}.",
            agents.names().join(", ")
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent create {} --from <agent>", &shown),
            "start from one of them",
        ));
    }
    let roots = link_archive::Roots::here()?;
    let staging = roots.staging();
    link_files::create_private_dir(&staging).within(format!("creating {}", staging.display()))?;
    let dir = staging.join(link_files::layout::temporary_name());
    link_files::create_private_dir(&dir).within(format!("creating {}", dir.display()))?;
    let imported = async {
        let archive = agents.save(from, &dir).await?;
        match released::holds(&archive, from)? {
            Holds::Agent => released::import(&archive, from, name).map(Some),
            Holds::Team | Holds::Neither => Ok(None),
        }
    }
    .await;
    link_format::aside_unless_missing(&dir, std::fs::remove_dir_all(&dir));
    let Some(imported) = imported? else {
        return Err(Report::error(sentence!(
            "{} is a team of agents, imported whole.",
            Name::new("team", from)
        ))
        .exit(Exit::Usage)
        .next(
            cmd!(
                "lnk archive import {}",
                released::Released::get().asset(from)
            ),
            "import the team from its archive",
        ));
    };
    out.block(Note(sentence!(
        "A new agent, {}, made from {}.",
        &shown,
        Name::new("agent", from)
    )));
    let mut agent = Settings::resolve(Some(&imported.name))?;
    // Its archive chose its tools: none are offered on top.
    agent.tools_offered = true;
    if let Some(harness) = harness {
        Adapter::find_or_add(&harness)?;
        agent.harness = Some(harness);
        agent.save()?;
    }
    start(out, &mut agent, starting)
        .await
        .map_err(|report| made(report, out, name))
}

/// Retires the IDs a create reserved for `agent` when its settings were
/// never saved here: a create refused before then, or one made in a
/// guest, which mints its own. A saved agent keeps them.
fn unsaved(agent: &Settings, id: &str) -> anyhow::Result<()> {
    if Settings::path_of(&agent.name).exists() {
        return Ok(());
    }
    link_agent::settings::ids::retire(id)?;
    if let Some(service) = &agent.service {
        link_agent::settings::ids::SERVICES.retire(service)?;
    }
    Ok(())
}

/// A route as `lnk agent route` takes it: `none` (its own network), else
/// its proxy's upstream (`direct` or a SOCKS address).
pub(crate) fn route(upstream: &str) -> anyhow::Result<Option<String>> {
    Ok(match upstream {
        "none" => None,
        other => {
            link_sandbox_contract::net::Upstream::parse(other)?;
            Some(other.to_string())
        }
    })
}

/// `lnk agent route <upstream> --default`: this machine's default route,
/// for every agent made here from now on, and for each agent here with
/// none yet (restarted if it runs). No agent is made for it.
pub(crate) async fn route_default(out: &mut Out, upstream: &str) -> anyhow::Result<()> {
    let upstream = route(upstream)?;
    settings::Defaults {
        upstream: upstream.clone(),
    }
    .save()?;
    let Some(upstream) = upstream else {
        return Ok(());
    };
    for name in settings::names()? {
        let mut agent = Settings::load(&name)?;
        if agent.upstream.is_some() {
            continue;
        }
        agent.upstream = Some(upstream.clone());
        crate::lossy(restart_with(out, &mut agent).await)?;
    }
    Ok(())
}

/// Whether the cloud account `cloud` hosts agents itself, so an agent is
/// made there by asking it rather than on a box of it.
pub(crate) fn hosts_agents(cloud: &str) -> bool {
    link_agent_place::account(cloud)
        .is_some_and(|account| link_agent::hosted::runs_agents(&account))
}

/// `lnk agent create <name> --from <agent> --on <box>` or `--cloud <cloud>`:
/// made here from the agent's archive, as [`new_from`] makes it, then moved
/// to `to`, as `lnk agent move` moves it, a new box for a cloud with none.
pub(crate) async fn new_from_then_moved(
    out: &mut Out,
    name: &str,
    from: &str,
    harness: Option<&str>,
    starting: &Starting,
    to: &link_workplace::Target,
    yes: bool,
) -> Result<Done, Report> {
    if starting.foreground {
        return Err(
            Report::error(sentence!("An agent on a box runs in the background."))
                .why(prose!("Leave out --foreground."))
                .exit(Exit::Usage),
        );
    }
    new_from(out, name, from, harness.map(str::to_string), starting).await?;
    let done = crate::moving::away::move_to(out, Some(name), to, None, false, yes)?;
    crate::machine::left_guests()?;
    Ok(done)
}

/// `lnk agent create --cloud <cloud>`: made by a cloud account that hosts
/// agents, with its defaults or from the agent `from` it lists, and billed by
/// that cloud: made once you say yes (`yes`, `--yes`).
pub(crate) fn new_hosted(
    out: &mut Out,
    cloud: &str,
    name: &str,
    from: Option<&str>,
    harness: Option<&str>,
    starting: &Starting,
    yes: bool,
) -> Result<Done, Report> {
    let account = hosting(cloud, name, harness, starting)?;
    crate::moving::hosted_billed(out, cloud, name, yes)?;
    let reply = link_agent::hosted::call(&account, "agent-create", |request| {
        request.create = Some(link_agent_place::Create {
            name: name.into(),
            from: from.map(str::to_string),
        });
    })?;
    link_agent::hosted::unless_refused(&account.name, &reply)?;
    let agent = reply
        .agent
        .within("the hosting account named no created agent")?;
    link_agent_place::check_hosted(std::slice::from_ref(&agent))?;
    created_hosted(&account.name, name, agent.id, agent.owner, &agent.name)
}

/// `lnk agent create <name> --cloud <cloud> --archive <file>`: the
/// archive sent whole to the cloud account, which makes the agent from
/// it, as one typed call through its adapter's `agent-call`
/// (`agent.agent.create` with `archive`, a file the adapter sends as a
/// transfer before the call).
pub(crate) async fn new_hosted_from_archive(
    out: &mut Out,
    cloud: &str,
    name: &str,
    archive: &std::path::Path,
    harness: Option<&str>,
    starting: &Starting,
    yes: bool,
) -> Result<Done, Report> {
    let account = hosting(cloud, name, harness, starting)?;
    let archive = absolute(archive.to_path_buf()).within("finding the archive")?;
    if !archive.is_file() {
        return Err(Report::error(sentence!(
            "There's no archive at {}.",
            Foreign::new(&archive.display().to_string())
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk archive export"), "write an agent's archive"));
    }
    crate::moving::hosted_billed(out, cloud, name, yes)?;
    let args = serde_json::json!({
        "name": name,
        "archive": archive.to_string_lossy(),
    });
    let call = link_agent::hosted::call_of(&account, "agent.agent.create", args, None)?;
    let sent = link_agent_place::send(&account, &call, |_| Ok(())).await?;
    let output = link_agent::hosted::output(&account.name, sent)?;
    let made: link_agent_spec::declared::LifeAgentEntry =
        serde_json::from_value(output).within("reading the agent the hosting account created")?;
    let id = made
        .workload
        .as_deref()
        .and_then(|workload| workload.strip_prefix("agent:"))
        .within("the hosting account named no created agent")?
        .to_string();
    link_machine::machine::check_id(&id)?;
    let done = created_hosted(&account.name, name, id, None, &made.name)?;
    if let Some(left) = &made.left {
        left_to_connect(out, left);
    }
    Ok(done)
}

/// What an agent made from an archive still lacks, as its cloud account
/// answered it: each connection and secret, by name, never a value.
fn left_to_connect(out: &mut Out, left: &link_agent_spec::declared::LifeAgentLeft) {
    let mut table = Table::new(["Name", "Kind"], sentence!("Nothing is left to connect."));
    for connection in &left.connections {
        table.row([
            Name::new("connection", connection).into(),
            Value::from("connection"),
        ]);
    }
    for secret in &left.secrets {
        table.row([Name::new("secret", secret).into(), Value::from("secret")]);
    }
    out.block(Section::new(phrase!("Left to Connect")).with(table));
}

/// The account `cloud`, where it hosts agents and creation from here
/// asks nothing it decides itself: no harness but Link's, no start's own
/// settings.
fn hosting(
    cloud: &str,
    name: &str,
    harness: Option<&str>,
    starting: &Starting,
) -> Result<link_agent_place::Account, Report> {
    link_machine::machine::check_name(name)?;
    let usage = |headline: Sentence, why: Prose| Report::error(headline).why(why).exit(Exit::Usage);
    let Some(account) = link_agent_place::account(cloud).filter(link_agent::hosted::runs_agents)
    else {
        return Err(usage(
            sentence!("{} doesn't host agents.", Name::new("cloud", cloud)),
            prose!("Make the agent on a box of it with --on, or here."),
        ));
    };
    if harness.is_some_and(|h| h != "link") {
        return Err(usage(
            sentence!("The hosting account creates its own harness."),
            prose!("Leave out --harness."),
        ));
    }
    if starting.supplied()
        || starting.sandbox.is_some()
        || starting.foreground
        || starting.no_sandbox
        || starting.let_sleep
    {
        return Err(usage(
            sentence!("A hosting account creates an agent with its defaults."),
            prose!("Leave out the local start settings."),
        ));
    }
    Ok(account)
}

/// Agent `name`, created on cloud account `account` as `id`, owned by
/// `owner` where it said, noted here so `--agent <name>` finds it; the
/// account answering `made`, another name, is refused, and so is an ID an
/// agent has or had here: noted, it would say that agent runs elsewhere.
fn created_hosted(
    account: &str,
    name: &str,
    id: String,
    owner: Option<String>,
    made: &str,
) -> Result<Done, Report> {
    if made != name {
        return Err(Report::error(sentence!(
            "The hosting account created another agent's name."
        )));
    }
    if link_agent::settings::ids::AGENTS.knows(&id)?
        || crate::moved::of_id(&id)?.is_some_and(|note| note.name != name)
    {
        return Err(Report::error(sentence!(
            "The hosting account answered with an ID an agent has or had here."
        ))
        .why(prose!(
            "An agent's ID is its own for good, so {} isn't kept here. The account may still \
             run it, and bill it: look there.",
            Name::new("agent", name)
        )));
    }
    crate::moved::Note::new(
        Some(id),
        name,
        crate::moved::Place::of_account(account, owner),
    )
    .save()?;
    Ok(Done::success(sentence!(
        "Created {} on {}.",
        Name::new("agent", name),
        Name::new("account", account)
    ))
    .next(cmd!("lnk agent list"), "see it"))
}

/// `lnk agent create --on <box>`: the same, run on the box (`lnk box run`),
/// its questions asked there. It runs `create` there, handed this
/// computer's model key on its input ([`crate::model::answered::to_hand`]),
/// and is then reached from here by its name, as an agent moved there is.
pub(crate) fn new_on(
    out: &mut Out,
    on: &str,
    name: &str,
    harness: Option<&str>,
    starting: &Starting,
    yes: bool,
) -> Result<Done, Report> {
    link_machine::machine::check_name(name)?;
    let usage = |headline: Sentence, why: Prose| Report::error(headline).why(why).exit(Exit::Usage);
    // Not deleted until the agent is there and noted here.
    let _held = moving::machines::stays(on)?;
    if let Some(selector) = crate::machine::borrow(name, on)? {
        return new_in_guest(out, &selector, name, harness, starting, yes);
    }
    if starting.foreground {
        return Err(usage(
            sentence!("An agent on a box runs in the background."),
            prose!("Leave out --foreground."),
        ));
    }
    if starting.spec.is_some() || starting.sandbox_file().is_some() {
        return Err(usage(
            sentence!("--spec and --sandbox read a file on this machine, not the box's."),
            prose!(
                "Make the agent here with them, then move it to {}, which carries both.",
                Name::new("box", on)
            ),
        )
        .next(
            cmd!(
                "lnk agent move --on {} --agent {}",
                Name::new("box", on),
                Name::new("agent", name)
            ),
            "move it once made",
        ));
    }
    // A box that uses this home would make it here, noted as there.
    let didnt = sentence!("Didn't make {}.", Name::new("agent", name));
    let apart = moving::there::refuse_same_early(&didnt, &None, on)?;
    let key = crate::model::answered::to_hand(
        starting.given(&["model", "default"]).as_deref(),
        starting.given(&["model", "service"]).as_deref(),
    )?;
    moving::machines::ready_box(out, on, false, harness, &Name::new("agent", name))?;
    if !apart {
        moving::there::refuse_same(&didnt, &None, on)?;
    }
    let mut args: Vec<std::ffi::OsString> = ["box", "run", on, "--", "agent", "create", name]
        .map(Into::into)
        .to_vec();
    // The spec's field flags, given there as here, `--harness` among
    // them (`--harness.name`): a spec file is this machine's, refused
    // above.
    args.extend(starting.fields.args());
    if starting.no_sandbox {
        args.push("--no-sandbox".into());
    }
    if starting.let_sleep {
        args.push("--let-sleep".into());
    }
    if yes {
        args.push("--yes".into());
    }
    if key.is_some() {
        args.push("--key-on-stdin".into());
    }
    // Its summary names the box as this computer does, never "this
    // computer", which the box is to itself.
    args.extend(["--machine".into(), on.into()]);
    let mut run = link_core::lnk();
    run.args(&args);
    // The key goes on the box's input alone, never in its environment.
    for var in settings::key_vars() {
        run.env_remove(var);
    }
    if key.is_some() {
        run.stdin(std::process::Stdio::piped());
    }
    out.hand_over();
    let mut child = run.spawn().within("running lnk box run")?;
    if let (Some(key), Some(mut stdin)) = (&key, child.stdin.take()) {
        use std::io::Write;
        stdin
            .write_all(key.expose().as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            // Not a refusal: writing to a program Link just started failed.
            .within("handing the key to lnk box run")?;
    }
    let status = child.wait().within("running lnk box run")?;
    // Failed there: this command's failure, with the box's words, so it
    // has a record here for `lnk issue create`.
    if !status.success() {
        return Err(link_format::child_failed(
            status,
            anyhow::anyhow!("making {name} on {on} failed (above)"),
        )
        .into());
    }
    // Where it is, as a move notes it: its ID is the box's to say, which
    // the list learns when it next asks.
    let to = crate::moved::Place {
        name: on.to_string(),
        ..Default::default()
    };
    crate::moved::Note::new(None, name, to).save()?;
    Ok(Done::shown())
}

#[cfg(test)]
mod tests;
