//! A harness set up and started for an agent, until it answers.

use link_agent::{
    adapter::{Adapter, Boxed},
    bridge, bridges, losses, moved, sandbox_file,
    service::{self, Job},
    settings::{self, Settings},
};
use link_format::{
    Done, Exit, Name, Note, Out, Path, Report, Sentence, Steps, WithinExt, cmd, phrase, prose,
    sentence,
};
use link_secretive::Secret;

use crate::confine::{
    connection_programs, connection_rules, hand_grants, isolated, link_on, on_loopback, ports_free,
    runs_here, sandbox_can_run, sealed_need_proxy, sleep_of, start_without, unwalled,
};
use crate::connecting::connection_module;
use crate::model::model_ready;
use crate::permissions::{YES, answer_needs, beyond_lines, no_sandbox_warning};
use crate::services::{bridge_job, on_stop, unsandboxed_argv, watch_measures};
use crate::{memory, run_file, scheduler, screens, shared, stops};

/// Installs, configures and starts harness `name` in its home, then waits
/// until it answers.
pub(crate) async fn up(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    foreground: bool,
) -> Result<Done, Report> {
    up_on(out, settings, name, foreground, None).await
}

/// [`up`], its summary naming the machine it runs on as `machine`, as the
/// computer that made it there says it; none, this computer.
pub(crate) async fn up_on(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    foreground: bool,
    machine: Option<&str>,
) -> Result<Done, Report> {
    match launch(out, settings, name, foreground).await? {
        Some(started) => started.answer(out, settings, name, machine),
        None => Ok(Done::shown()),
    }
}

/// [`up`] in the background, for an agent `stopped` stopped: that stop
/// is `up`'s to finish from when it starts the service again, and
/// `stopped`'s if it fails before (its reload and calendar, then, not
/// left for a service that isn't running).
pub(crate) async fn up_after(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    stopped: &mut StoppedUnlessStarted,
) -> Result<Done, Report> {
    match launch_after(out, settings, name, false, Some(stopped)).await? {
        Some(started) => started.answer(out, settings, name, None),
        None => Ok(Done::shown()),
    }
}

/// Sets agent `settings` up on harness `name` and starts it: in the
/// foreground, until it stops (none); else its service, started (what's
/// left: [`Started`]).
pub(crate) async fn launch(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    foreground: bool,
) -> Result<Option<Started>, Report> {
    launch_after(out, settings, name, foreground, None).await
}

/// [`launch`], disarming `stopped` as it starts the service: from there
/// systemd is reloaded by the start, and the calendar is the running
/// agent's, kept even if it then doesn't answer.
pub(crate) async fn launch_after(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    foreground: bool,
    mut stopped: Option<&mut StoppedUnlessStarted>,
) -> Result<Option<Started>, Report> {
    tighten_own(settings, name)?;
    let moved_out = crate::migrate::moved_out(&settings.name)?;
    // Its environment, which a start that fails meanwhile leaves to this.
    let _using = crate::environment::using_if_any(&settings.name)?;
    // One start sets it up at a time, however long its harness installs.
    let (alone, waited) = losses::start_alone(&settings.name)?;
    let mut alone = Some(alone);
    let mut again = waited;
    loop {
        // A stop or a delete meanwhile ends this start.
        binding::wanted(settings)?;
        // What it lost since its settings were read is never handed over:
        // read again, however far its setup got.
        let fresh;
        let settings = match std::mem::take(&mut again) || settings.lost_since() {
            false => settings,
            true => {
                fresh = settings.again()?;
                &fresh
            }
        };
        let its = stopped.as_deref_mut();
        let set_up = set_up(out, settings, name, foreground, its, &mut alone).await;
        // What fails once it moved out, or was stopped or deleted, fails
        // for that; a move out stops it too, so it's asked first.
        let set_up = match set_up {
            Ok(set_up) => set_up,
            Err(err) => {
                let now = crate::migrate::moved_out(&settings.name)?;
                if now.is_some() && now != moved_out {
                    return Err(held::moved_out(&settings.name));
                }
                return Err(match binding::wanted(settings) {
                    Ok(()) => err,
                    Err(unwanted) => unwanted.why(Sentence::adopt(&err.headline.to_string())),
                });
            }
        };
        match set_up {
            SetUp::Started(started) => return Ok(started.map(|started| *started)),
            SetUp::Lost => out.block(Note(sentence!(
                "{} lost something while it was set up, so it's set up again without it.",
                Name::new("agent", &settings.name)
            ))),
        }
    }
}

/// Sets aside what the harness of `boxed` set up in its sandbox, before
/// anything of the agent's runs with none: stopped first, so nothing of it
/// puts it back, and not for a question nobody is here to answer. The stop,
/// if there was one, `armed` where it's the caller's to finish.
pub(crate) fn leave_sandbox(
    boxed: &Boxed,
    armed: bool,
) -> Result<Option<StoppedUnlessStarted>, Report> {
    if !boxed.waits() {
        return Ok(None);
    }
    if let Some(asks) = boxed.unanswered()? {
        return Err(asks.refusal());
    }
    let mut stopped = StoppedUnlessStarted {
        agent: boxed.agent.clone(),
        armed,
    };
    guards::stop(&mut stopped)?;
    boxed.set_aside()?;
    Ok(Some(stopped))
}

/// How one setup of an agent ended.
enum SetUp {
    /// Started, or ran in the foreground until it stopped (none).
    Started(Option<Box<Started>>),
    /// The agent lost something since its settings were loaded, and
    /// nothing was handed over ([`binding::turn`]).
    Lost,
}

/// Sets the agent up and starts it, once ([`launch_after`]).
#[expect(
    clippy::disallowed_methods,
    reason = "starts the agent with the environment its spec builds"
)]
async fn set_up(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    foreground: bool,
    stopped: Option<&mut StoppedUnlessStarted>,
    alone: &mut Option<link_files::saved::Held>,
) -> Result<SetUp, Report> {
    let agent = Name::new("agent", &settings.name);
    let harness = Name::new("harness", name);
    // A move of it from this computer that ended before it finished,
    // finished or taken back first: it may answer elsewhere now.
    if let Some(id) = settings.agent_id() {
        crate::moving::journal::recover_before_start(
            out,
            id,
            crate::moving::journal::Ending::Start,
        )?;
    }
    // Looked at again before it runs, below. A start takes messages
    // again: a pause for a move is over, and the move's hold on it here
    // with it.
    let looked = held::look(settings)?;
    // Its teams, which every part of a start asks for, read once.
    let _teams = settings::RememberTeams::begin();
    // One place runs the agent at a time: two would answer the same bot.
    if let Some(note) = settings.agent_id().map(moved::of_id).transpose()?.flatten() {
        return Err(
            Report::error(sentence!("{} runs on {}.", &agent, note.place()))
                .why(prose!("One place runs the agent at a time."))
                .exit(Exit::Usage)
                .next(
                    cmd!("lnk agent move here --agent {}", &agent),
                    "bring it back",
                )
                .next(
                    cmd!(
                        "lnk box run {} -- agent <command>",
                        Name::new("box", &note.to.name)
                    ),
                    "act on it there",
                ),
        );
    }
    // One running in a terminal holds its ports and runs with what it
    // was set up with: refused before anything of it is set up again.
    if service::foreground_running(&settings.name) {
        return Err(Report::error(sentence!("{} runs in a terminal.", &agent))
            .why(prose!("Ctrl-C there stops it first."))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent stop --agent {}", &agent), "stop it"));
    }
    // A harness with no model to think with starts, then only fails.
    if let Some(model) = &settings.model {
        model_ready(model)?;
    }
    // One that moved out of Link: its own install's service off first.
    crate::migrate::come_back(out, &settings.name)?;
    let key = key::Asked::begin(settings);
    // Its URLs' secret new for this start: its proxy and its harness's
    // configuration are both made from it below, and a tool's address a
    // program read in an earlier start is refused from here on.
    settings
        .new_url_secret()
        .within("making its URLs' secret")?;
    // Setting up and starting; an adapter that installs its harness first
    // says so itself.
    let mut steps = Steps::new(2);
    // Its harness's module and its tools' together, in one install,
    // before each is needed alone below: from this lnk's release, or for
    // a lnk built from source, built from its checkout.
    let mut needed = Vec::new();
    if settings::known_harness(name) {
        needed.push(settings::module_of(name));
    }
    needed.extend(crate::tools::spec_modules(settings));
    link_core::modules::add_all(&needed, "Starting your agent")?;
    let adapter = Adapter::find_or_add(name)?;
    let contract = adapter.contract()?;
    // Refuse customized instructions a harness cannot take. Link's,
    // written out, do not claim the harness supports them.
    if !contract.instructions
        && settings.own_spec()?.is_some_and(|spec| {
            spec.instructions.is_some() && !settings::configuration::shipped_instructions(&spec)
        })
    {
        return Err(Report::error(sentence!(
            "Its spec sets [instructions], which {} doesn't take.",
            &harness
        ))
        .why(prose!(
            "Remove them from {}, or run a harness that takes them.",
            Path::new(Settings::path_of(&settings.name))
        ))
        .next(cmd!("lnk agent spec show"), "see the spec"));
    }
    // The features its spec turns on that this harness doesn't honor.
    let resolved = settings.spec()?;
    let unhonored = contract.refused(&resolved);
    if let Some(said) = unhonored::warning(&agent, &harness, &resolved, &unhonored) {
        out.block(said);
    }
    let refit;
    // Its block of ports as long as this harness takes: Link Harness
    // takes one, not the two hundred an adapter that doesn't say gets.
    let size = settings::block_for(&contract);
    // A port of its block another program listens on, while it doesn't
    // run here (another user's agent on this machine, say): moved to a
    // block free here.
    let taken = settings
        .port
        .filter(|_| !runs_here(&settings.name))
        .and_then(|base| {
            (base..base.saturating_add(settings.block())).find(|&p| settings::listened_on(p))
        });
    let settings = match settings.port.is_none() || settings.block() != size || taken.is_some() {
        true => {
            let mut fresh = settings.again()?;
            // One with no block here yet takes one as long as its harness's.
            if fresh.port.is_none() {
                fresh.block = Some(size);
                fresh.take_ports_here()?;
            }
            fresh.fit_block(size)?;
            if let Some(port) = taken {
                let base = settings::free_block_here(&fresh.name, size)?;
                fresh.port = Some(base);
                fresh.block = Some(size);
                out.block(Note(sentence!(
                    "Port {} is another program's, so your agent moves to ports {} to {}.",
                    port.to_string(),
                    base.to_string(),
                    (base + size - 1).to_string()
                )));
            }
            fresh.save()?;
            refit = fresh;
            &refit
        }
        false => settings,
    };
    // Without a sandbox already (`--no-sandbox`, or allowed before), said
    // first: what it's asked next is asked knowing it.
    let warned = !settings.sandbox;
    if warned {
        no_sandbox_warning(out, name, &settings.box_of(name));
    }
    // What it needs beyond Link's defaults, answered before anything of it
    // changes; then, every start, what it runs with beyond them.
    let needs = answer_needs(out, settings, name, &adapter)?;
    for line in beyond_lines(settings, name)? {
        out.block(Note(Sentence::adopt(&line)));
    }
    // Its folders.
    let files = settings.files();
    link_agent::layout::lay_out(settings)?;
    let mut boxed = Boxed::new(settings, name)?;
    boxed.ports.extend(settings.model_port());
    // A harness that keeps to the layout writes only what the agent's
    // sandbox file lets it; any other writes the whole folder, so a
    // folder it only reads there isn't, and that's said.
    let folders = sandbox_file::of(&settings.name).folders();
    match contract.folders {
        true => boxed.folders = Some(folders),
        false if folders != link_agent::settings::default_files() => out.block(Note(sentence!(
            "{} writes the whole of your agent's files, so its sandbox file's [files] \
                 holds only for Link's tools there.",
            &harness
        ))),
        false => {}
    }
    if !boxed.sandbox && !warned {
        no_sandbox_warning(out, name, &boxed.dir);
    }
    if boxed.sandbox {
        sandbox_can_run(start_without(&settings.name))?;
    }
    let mut early = leave_sandbox(&boxed, stopped.is_none())?;
    adapter.install(
        &boxed,
        &needs,
        YES.load(std::sync::atomic::Ordering::Relaxed),
    )?;
    // Its memory, served again as its settings say (the engine may be new,
    // or the agent new to this machine); without it, the agent still runs.
    if let Err(err) = memory::define(out, settings) {
        out.block(
            Report::warning(sentence!("Your agent's memory isn't served."))
                .why(Sentence::adopt(&err.headline.to_string()))
                .next(cmd!("lnk agent memory start"), "try again"),
        );
    }
    // Its teams' memories, each over the team's shared folder, served
    // once for every member, where the team's turned on; without one, the
    // agent still runs.
    if let Some(id) = settings.agent_id() {
        for team in settings::teams_of(id).unwrap_or_default() {
            if let Err(err) = memory::define_team(out, &team) {
                out.block(memory::team_warning(&team.name, &err));
            }
        }
    }
    for left in &boxed.teams.left_out {
        out.block(
            Report::warning(sentence!(
                "Your agent starts without {}, a folder of team {} it's granted.",
                link_format::Path::new(&left.folder),
                Name::new("team", &left.team)
            ))
            .why(Sentence::adopt(left.why)),
        );
    }
    // A count past what Link is tested with: the spec's to say, but said.
    if let Ok(spec) = settings.spec() {
        for unusual in link_agent_spec::unusual(&spec.spec) {
            out.block(Note(Sentence::adopt(&format!("Its spec's {unusual}."))));
        }
    }
    // Its scheduler, for a harness that reads who a message is from;
    // without it, the agent still runs.
    let served = scheduler::define(settings, contract.from);
    if let Some(waiting) = scheduler::unrun(settings, contract.from, &served) {
        out.block(waiting);
    }
    if let Err(err) = served {
        out.block(
            Report::warning(sentence!("Your agent's scheduler isn't served."))
                .why(Sentence::adopt(&format!("{err:#}")))
                .next(cmd!("lnk agent start"), "try again"),
        );
    }
    // Its screens, defined again for a moved program; without them, the
    // agent still runs.
    if let Err(err) = screens::define_all(settings) {
        out.block(
            Report::warning(sentence!("Your agent's browser isn't served."))
                .why(Sentence::adopt(&format!("{err:#}")))
                .next(cmd!("lnk agent start"), "try again"),
        );
    }
    // Stopped first: a harness may refuse to change its state while its
    // own gateway runs (a harness's own checks may need its database to itself).
    // systemd reloads once, when it starts again; or, should the start
    // fail before that, when this does.
    let mut own = early.take().unwrap_or_else(|| StoppedUnlessStarted {
        agent: settings.name.clone(),
        armed: stopped.is_none(),
    });
    let mut binding_lifetime = BindingUntilStarted {
        agent: settings.key(),
        armed: true,
    };
    stop_first(&mut own, &mut binding_lifetime)?;
    adapter.remove_earlier_installs(&boxed);
    // Link's own lines are the same for every harness; what a harness
    // prints comes under them (installing), or only when it fails.
    out.step(&mut steps, phrase!("Setting up {}", &harness));
    // Placeholders of this start's own: what its harness was given at the
    // last is no use from now on.
    settings.new_placeholders()?;
    // Its `run`, `file` and `code`, for a harness that keeps to the
    // files folder's layout, in its sandbox; without them, the agent
    // still runs.
    if let Err(err) = run_file::define(settings, contract.folders, boxed.sandbox, contract.from) {
        out.block(
            Report::warning(sentence!("Your agent's run, file and code aren't served."))
                .why(Sentence::adopt(&format!("{err:#}")))
                .next(cmd!("lnk agent start"), "try again"),
        );
    }
    // Its Notepad, when its spec adds it; without it, the agent still
    // runs, keeping no notes.
    if let Err(err) = crate::notepad::define(settings, contract.from) {
        out.block(
            Report::warning(sentence!("Your agent's Notepad isn't served."))
                .why(Sentence::adopt(&format!("{err:#}")))
                .next(cmd!("lnk agent start"), "try again"),
        );
    }
    // Run turned on with no shell its sandbox file allows: said.
    if let Some(said) = crate::tools::run_without_shell(settings, contract.folders && boxed.sandbox)
    {
        out.block(said);
    }
    // Its namespaces, made from the tools just defined: `task run` is
    // offered only once `run` is.
    crate::mcp_tool::define(settings)?;
    crate::namespaces::define(settings)?;

    // A harness that speaks no connection: Link carries them to its endpoint,
    // and it's handed the endpoint's key rather than their tokens.
    let mut handed = settings.for_harness(&connection_rules(settings)?)?;
    handed.actions = crate::action_routes::endpoints(settings)?;
    hand_grants(
        &mut handed,
        settings,
        name,
        boxed.sandbox,
        &adapter.connections(),
    );
    let endpoint = adapter.endpoint(settings.port);
    let plan = match endpoint {
        Some(endpoint) => {
            let key = Secret::new(
                link_harness_contract::harness::random_token().within("making its key")?,
            );
            let connections = bridge::carried(settings, &adapter.connections());
            handed.endpoint_key = Some(key.duplicate());
            bridge::keep_out(&mut handed, &connections)?;
            Some(bridge::Plan {
                // Said once its launch is known.
                sleep: None,
                endpoint,
                key,
                // Its endpoint proves it's the harness before the bridges
                // hand it the key, when its adapter says it can.
                proof: contract.proof,
                // Messages from others, and its scheduler, when its
                // adapter reads who a message is from.
                from: contract.from,
                // The answers of turns it finished after a crash, sent to
                // the chat, when its adapter says it hands them over.
                recover: contract.recover,
                // A subagent's fewer tools, when its adapter says it keeps
                // a conversation's.
                tools: contract.tools,
                // A message's images and documents, downloaded by its
                // connection, when its adapter says it takes them.
                parts: contract.parts,
                // Its storage bridge, each collection's driver run outside
                // its sandbox, for a harness keeping Link's collections.
                storage: if contract.conversations {
                    storing::plan(settings, &boxed)?
                } else {
                    None
                },
                // Its files bridge, for its teams whose folders are kept
                // by an account hosting agents.
                files: bridge::TeamFilesPlan::of(settings, &settings.team_reach()),
                connections,
            })
        }
        None => None,
    };
    handed.storage = plan
        .as_ref()
        .and_then(|plan| plan.storage.as_ref())
        .map(bridge::StoragePlan::at);
    connection_programs(&adapter, &boxed, settings, &mut handed)?;
    // One of the owner's agents at a time configures and joins their
    // shared harness: held until it's joined, or the start fails.
    let configuring = match shared::sharing(&contract, &boxed, true) {
        true => Some(shared::configuring(&settings::shared_harness_of(
            &settings.owner()?,
        ))?),
        false => None,
    };
    // Its skills where a harness keeping who it is in its own files reads them.
    if let (true, Some(who)) = (contract.identity, &handed.identity) {
        link_agent::identity::copy_skills(&boxed.folder.agent, &boxed.dir, &who.skills)?;
    }
    adapter
        .configure(&boxed, &handed)
        .map_err(|err| configure_failed(&harness, &err))?;
    // What the harness links itself (Signal), linked on this terminal if
    // it isn't (after switching harness, say).
    let speaks = adapter.connections();
    let linked = |c: &String| settings.connections.get(c).is_some_and(|c| c.about.linked);
    for connection in settings
        .connections()
        .iter()
        .filter(|c| linked(c) && speaks.contains(c))
    {
        if !link_on(&adapter, &boxed, settings, connection, false)? {
            out.block(Note(sentence!(
                "{} isn't linked on {}, and {} in a terminal links it.",
                settings.title(connection),
                &harness,
                cmd!("lnk agent connect {}", connection.to_string())
            )));
        }
    }
    // What Link carries and links (Signal on Link Harness), the
    // same way.
    for connection in plan
        .iter()
        .flat_map(|p| &p.connections)
        .filter(|c| linked(c))
    {
        if !bridge::link(settings, connection, false)? {
            out.block(Note(sentence!(
                "{} isn't linked for {}, and {} in a terminal links it.",
                settings.title(connection),
                &harness,
                cmd!("lnk agent connect {}", connection.to_string())
            )));
        }
    }
    let launch = adapter.command(&boxed)?;
    if contract.conversations {
        boxed.stores = storing::programs(out, settings)?;
    }
    boxed.ports.extend(&launch.ports);
    settings::save_ports(&settings.name, name, &launch.ports)?;
    service::disable_foreign(&launch.services);
    let bound = match &plan {
        Some(plan) => {
            if !plan.endpoint.is_empty() {
                let port = link_harness_contract::harness::endpoint_port(&plan.endpoint)?;
                if !launch.ports.contains(&port) {
                    return Err(Report::error(sentence!(
                        "The endpoint of {} names port {}, which isn't one of its own.",
                        Name::new("module", format!("lnk-{name}")),
                        u64::from(port)
                    )));
                }
            }
            for connection in &plan.connections {
                connection_module(connection)?;
            }
            plan.save(&settings.name)?;
            // Its key for this start is what it proves its bridge calls
            // with: bound here, where every bridge checks them.
            if settings.id.is_none() {
                return Err(Report::error(sentence!("{} isn't started.", &agent))
                    .why(prose!("It has no ID yet, which its first save reserves.")));
            }
            link_sandbox_binding::Keyring::here().bind(&settings.identity(), &plan.key)?
        }
        None => {
            bridge::Plan::remove(&settings.name);
            binding::bind_routes(&link_sandbox_binding::Keyring::here(), settings)?
        }
    };
    // Its turns are kept under that key: those of an earlier start are over.
    link_interactions::turns::Turns::machine()?.forget(&settings.key())?;
    // A bridge for the connections Link carries, and for the scheduler's
    // runner and the way in, connections or not, and for its webhooks. One
    // that sleeps has one too, to wake it.
    let run = settings.spec()?.spec.run.unwrap_or_default();
    let sleeps = run.idle_after(contract.idle_after.as_deref());
    let mut plan = plan.filter(|plan| {
        !plan.connections.is_empty()
            || (plan.from && scheduler::tool(settings).is_some())
            || (plan.from && plan.tools && !settings.webhooks.is_empty())
            || plan.storage.is_some()
            || (sleeps.is_some() && !plan.endpoint.is_empty())
    });

    settings.data_rule_kept()?;
    // Said once a start, wherever it starts from: a wake says nothing.
    let own_login = logins::warning(&adapter, &harness, &boxed.dir);
    if let Some(warning) = &own_login {
        out.block(warning.clone());
    }
    let mut env = boxed.env();
    // The owner's way to the internet, decided here once: a service in
    // the background starts with nothing else, and every tool it starts
    // reads it. Link's own proxy, set below, is the harness's.
    link_agent::adapter::harness_network(&mut env, boxed.sandbox);
    env.extend(launch.env.clone());
    let upstream = link_sandbox_contract::net::owner_if_direct(&settings.proxy_upstream());
    // Behind its proxy, its only network; else its proxy beside it, with
    // no sandbox or on the network as it is.
    let behind = settings.behind_proxy(name);
    if boxed.sandbox && !behind && !settings.hosts_of(name).is_empty() {
        out.block(Note(sentence!(
            "The list of hosts of {} applies only behind its proxy, and on the network as it \
             is its proxy is beside it.",
            &harness
        )));
    }
    // A model that searches the web by nature reaches past a list of
    // hosts: the proxy refuses it when it adds the key, and can't see it
    // when the harness holds the key.
    let searching = settings.model.as_ref().filter(|model| {
        model
            .name
            .as_deref()
            .is_some_and(|m| link_model_contract::route::searches_by_nature(&model.provider, m))
    });
    if let Some(model) =
        searching.filter(|_| (!boxed.sandbox || behind) && !settings.hosts_of(name).is_empty())
    {
        let model = Name::new("model", model.name.as_deref().unwrap_or_default());
        out.block(Note(match settings.wired_model()? {
            Some(_) => sentence!(
                "{} searches the web by nature, past the list of hosts of {}, so its proxy \
                 refuses it: pick another model to keep the list.",
                model,
                &harness
            ),
            None => sentence!(
                "{} searches the web by nature, past the list of hosts of {}: pick another \
                 model to keep the list.",
                model,
                &harness
            ),
        }));
    }
    // Its ports on this machine's loopback must be free: a program
    // already there would be taken for its connection's daemon, or be handed
    // the bridge's messages.
    ports_free(
        name,
        &on_loopback(&launch, behind, cfg!(target_os = "macos")),
    )?;
    let mut sharing = None;
    let shares = behind && shared::sharing(&contract, &boxed, true);
    // Stopped when idle, where a bridge can wake it: the bridge serves its
    // endpoint's port, in its proxy's place.
    let sleep = sleep_of(
        settings,
        plan.as_ref().zip(sleeps),
        &adapter.connections(),
        behind,
        &boxed,
        foreground,
        shares,
    )?;
    // Its own bridge reads it in its plan, this machine's one in its
    // record there.
    if let (Some(plan), false) = (&mut plan, bridges::sharing()?) {
        plan.sleep = sleep.clone();
        plan.save(&settings.name)?;
    }
    let front = sleep
        .as_ref()
        .filter(|sleep| !sleep.handoff)
        .map(|sleep| sleep.port);
    // The kill switch stops it, in this terminal or in the background:
    // said beside its wrap, and before anything of it runs.
    let stops = settings.name.clone();
    let stops = std::thread::spawn(move || on_stop(&stops, true));
    let mut argv = match behind {
        // Its proxy beside it: with no sandbox, which it may ignore; on the
        // network as it is, in its sandbox, which reaches the proxy's port.
        false => {
            boxed.ports.insert(settings.proxy_port());
            unwalled(&boxed, settings, &launch, &upstream, &mut env)?
        }
        // Its owner's one harness here serves it: its service runs its
        // proxy alone.
        true if shares => {
            sealed_need_proxy(
                settings,
                "its harness is shared with your other agents here",
            )?;
            let (argv, confinement) =
                isolated(&boxed, settings, &launch, &upstream, &mut env, true, front)?;
            sharing = Some(confinement);
            argv
        }
        true => isolated(&boxed, settings, &launch, &upstream, &mut env, false, front)?.0,
    };
    if cfg!(target_os = "macos") && settings.awake {
        // No idle sleep while the harness runs, so it keeps answering like
        // a machine in the cloud would. Outside the sandbox: it only holds
        // the power assertion and waits for the harness.
        argv.splice(0..0, ["/usr/bin/caffeinate".to_string(), "-i".into()]);
    }

    if let Err(panicked) = stops.join() {
        std::panic::resume_unwind(panicked);
    }
    if foreground {
        let held = looked.hold(out)?;
        let Some(turn) = binding::turn(settings, &bound)? else {
            return Ok(SetUp::Lost);
        };
        service::stop(&settings.name)?;
        let running = service::foreground_lock(&settings.name)?;
        // What it runs, for a stop passed on, and for one after this start
        // was killed.
        let runs = running.try_clone().within("holding its lock")?;
        let children = move |child: Option<u32>| {
            service::foreground_child(&runs, child);
            #[cfg(unix)]
            stops::pass_to(child);
        };
        turn.started();
        drop(held);
        // Another start says it runs in this terminal, and waits for none.
        drop(alone.take());
        // A plain SIGTERM or SIGHUP stops it as Ctrl-C does: passed on,
        // and waited for, so nothing it started keeps the agent's ports.
        // Caught from the moment this terminal holds the agent, before
        // anything a stop must undo (its calendar entry, its bridge): one
        // sent meanwhile is passed on once the harness starts, and this
        // start then undoes it all as it ends, never killed halfway.
        #[cfg(unix)]
        let stopped = stops::catch();
        // Beside the harness, until it ends, then stopped, its scheduler's
        // runner ended with it; or this machine's one bridge carries it
        // meanwhile, and lets it go as it ends. None where the calendar
        // wakes the runner, as for a start in the background.
        let carrying = match plan {
            Some(plan) => {
                let agent = Settings::load(&settings.name)?;
                let runner = scheduler::bridge_runner(&agent);
                match bridges::sharing()? {
                    true => {
                        bridges::join(&agent, runner, true, sleep.clone())?;
                        bridges::watch();
                        None
                    }
                    false => Some(bridge::own(&agent, &plan, runner, holding::to_wake)?),
                }
            }
            None => None,
        };
        if let Some(confinement) = &sharing {
            shared::join(settings, &boxed, &launch, confinement, &env, true)?;
        }
        drop(configuring);
        wake_by_calendar(out, settings);
        out.step(
            &mut steps,
            phrase!("Running {} here. Ctrl-C stops it", &harness),
        );
        out.hand_over();
        link_format::daemon::keeps_running();
        // Timed as a service's start is, until its health check answers,
        // beside it: nothing here waits for that.
        let (ports, wait) = (launch.ports.clone(), start_wait(&launch));
        let timed = link_agent::times::Starting::begin(settings);
        let agent = settings.name.clone();
        std::thread::spawn(move || {
            let health = match adapter.health(&boxed) {
                Ok(health) => health,
                Err(err) => return link_format::aside_failed("check its health", &err),
            };
            if answers_within(|| health.succeeds(), &ports, wait)
                && let Ok(agent) = Settings::load(&agent)
            {
                timed.answered(&agent);
                key::aside(key);
            }
        });
        // Shown here, and in its log, as a service's is.
        let log = service::Log {
            file: service::open_log(&settings.log_path(name))?,
            agent: settings.agent_id().map(str::to_string),
        };
        link_agent::unstarted::forget(&settings.name);
        let status = match sleep.as_ref().map(|sleep| &sleep.job) {
            // Stopped and started again as the bridge says; a stop while
            // it's asleep ends it.
            Some(link_agent::idle::Job::Terminal(control)) => {
                link_format::daemon::logs();
                link_agent::idle::run_in_terminal(
                    &argv, &env, &files, &log, control, children, stopped,
                )
            }
            // Ended with this start, however it ends: killed outright, it
            // can pass nothing on, and what it started would keep the
            // agent's ports.
            _ => service::spawn_logged(
                link_secretive::process::ends_with_parent(
                    link_secretive::process::persons_umask(
                        std::process::Command::new(&argv[0])
                            .args(&argv[1..])
                            .env_clear()
                            .envs(&env)
                            .current_dir(&files),
                    ),
                    libc::SIGTERM,
                ),
                &log,
            )
            .and_then(|mut child| {
                children(Some(child.id()));
                child.wait()
            })
            .map_err(anyhow::Error::from),
        };
        // Its last lines shown and logged before this ends.
        service::copied(std::time::Duration::from_secs(1));
        if let Some((carrying, door)) = carrying {
            if let Some(door) = door {
                door.close();
            }
            carrying.stop();
        }
        // Stopped, as `lnk agent stop` stops one in the background: the
        // calendar no longer wakes its scheduler.
        service::remove_calendar(&settings.name);
        // What it was given goes with it, its background commands too.
        crate::stopping::take_back(settings);
        losses::stopped(&settings.name);
        let status = status.within(format!("running {}", argv[0]))?;
        bridges::leave(&settings.name);
        // Its owner's harness serves the rest without it.
        if sharing.is_some() {
            service::leave_shared(
                &settings::shared_harness_of(&settings.owner()?),
                &settings.key(),
                None,
            );
        }
        #[cfg(unix)]
        if stopped.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(SetUp::Started(None));
        }
        if !status.success() {
            return Err(Report::error(sentence!("{} stopped.", &harness))
                .why(prose!("It ended with {}.", status.to_string()))
                .next(cmd!("lnk agent log show"), "see why"));
        }
        return Ok(SetUp::Started(None));
    }

    if !boxed.sandbox {
        argv = unsandboxed_argv(&settings.name, argv)?;
    }
    watch_measures();
    // Its own bridge service, unless this machine's one bridge carries
    // it: it joins once its service runs.
    let shared_bridge = plan.is_some() && bridges::sharing()?;
    let bridge = match plan {
        Some(_) if !shared_bridge => Some(bridge_job(&settings.name)?),
        _ => None,
    };
    let held = looked.hold(out)?;
    let timed = link_agent::times::Starting::begin(settings);
    // Held until its service runs, so what's taken from it meanwhile
    // waits, and then finds it running.
    let Some(turn) = binding::turn(settings, &bound)? else {
        return Ok(SetUp::Lost);
    };
    own.armed = false;
    if let Some(stopped) = stopped {
        stopped.armed = false;
    }
    service::start(
        &settings.name,
        &Job {
            argv,
            env: env.clone(),
            workdir: files.clone(),
            log: settings.log_path(name),
        },
        bridge.as_ref(),
    )?;
    turn.started();
    drop(held);
    if let Some(warning) = &own_login {
        link_format::Reported::reported(
            logins::logged(settings, name, warning),
            "log what its harness sends past your data rule",
        );
    }
    if let Some(confinement) = &sharing {
        shared::join(settings, &boxed, &launch, confinement, &env, false)?;
    }
    drop(configuring);
    if shared_bridge {
        let agent = Settings::load(&settings.name)?;
        bridges::join(&agent, scheduler::bridge_runner(&agent), false, sleep)?;
    }
    wake_by_calendar(out, settings);
    // With services off (`LNK_SERVICES=off`) none was started: nothing to
    // wait for.
    if !link_service::managed() {
        out.block(Note(sentence!(
            "LNK_SERVICES=off: no service was started, so it isn't running, and {} runs it in \
             this terminal.",
            cmd!("lnk agent start --foreground")
        )));
        return Ok(SetUp::Started(None));
    }
    out.step(&mut steps, phrase!("Starting {}", &harness));
    // Its health check, wrapped once.
    let health = adapter.health(&boxed)?;
    let wait = start_wait(&launch);
    // A real background service now owns this start. A foreground exit,
    // failed start or services-off return leaves the guard armed.
    binding_lifetime.armed = false;
    Ok(SetUp::Started(Some(Box::new(Started {
        adapter,
        health,
        ports: launch.ports,
        wait,
        timed,
        key,
    }))))
}

mod answers;
mod binding;
mod calendar;
use calendar::wake_by_calendar;
mod guards;
pub(crate) mod held;
pub(crate) mod holding;
pub(crate) mod key;
mod tightening;
use tightening::tighten_own;
mod logins;
mod next;
mod started;
mod storing;
pub(crate) mod unhonored;
pub(crate) use answers::answers_within;
use answers::start_wait;
pub(crate) use guards::StoppedUnlessStarted;
use guards::{BindingUntilStarted, stop_first};
pub(crate) use started::Started;

/// What a harness that couldn't configure itself says: its own program
/// failing (OpenClaw exiting 2) is the harness's, refused as such, never a
/// fault of Link's to report.
fn configure_failed(harness: &Name, err: &anyhow::Error) -> Report {
    Report::error(sentence!("{} couldn't configure itself.", harness))
        .why(Sentence::adopt(&format!("{err:#}")))
}

#[cfg(test)]
mod tests;
