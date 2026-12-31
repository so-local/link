//! `lnk agent ...`, each command sent to what runs it.

use link_agent::adapter::set_aside;
use link_agent::cli::{self, Chat, Command, Starting};
use link_agent::{
    adapter::Adapter,
    bridge, connections, grants, migrating, moved,
    settings::{self, Settings, Several},
};
use link_agent_contract::moving::Phase;
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Path, Report, Table, Text, Value, WithinExt, cmd, prose,
    sentence,
};

use crate::confine::run_inside;
use crate::connecting::{connect, disconnect, list_shares, share, speaks, unshare, webhook};
use crate::conversations::{conversation, conversations_move, skill_add};
use crate::creating::{route, route_default, start};
use crate::granting::{
    Given, allow_need, allow_or_deny, deny_need, finish, reset, restart_agent_now, restart_with,
    taking,
};
use crate::inspecting::{check_sandbox, show};
use crate::launching::up;
use crate::listing::list_agents;
use crate::logs::logs;
use crate::permissions::{
    Asks, YES, agents_running, grant_needs, harness_permissions, keyed, pending_needs,
};
use crate::removing::{delete, remove, uninstall};
use crate::restarting::Change;
use crate::services::unsandboxed;
use crate::status::list;
use crate::{live, memory, moving, scheduler, shared, stopping, teams, tools, using};

pub(crate) async fn try_main(
    out: &mut Out,
    parsed: link_spec::Parsed<cli::Cli>,
) -> Result<Done, Report> {
    // A start in the background that fails keeps why, for whoever asks
    // after an agent its bridge had started.
    let starts = match &parsed.command.command {
        Command::AgentStart(args) if !args.all && !args.foreground => parsed
            .command
            .command
            .agent()
            .map(|agent| agent.as_str().to_string()),
        _ => None,
    };
    let done = dispatched(out, parsed).await;
    if let (Some(agent), Err(report)) = (starts, &done) {
        match Settings::name_of(&agent) {
            Ok(name) => link_agent::unstarted::failed(&name, &crate::said_plainly(report)),
            Err(err) => link_format::aside_failed("keep why the agent's start failed", &err),
        }
    }
    done
}

async fn dispatched(out: &mut Out, parsed: link_spec::Parsed<cli::Cli>) -> Result<Done, Report> {
    let mut command = parsed.command.command;
    let fields = parsed.fields;
    let arguments = parsed.arguments;
    if let Command::Uninstall(given) = &command {
        return shown(uninstall(out, given));
    }
    crate::naming::take_typed(out, &mut command);
    let named = command.agent().map(|id| id.as_str().to_string());
    if let Some(done) = crate::spec_file::route(out, named.as_deref(), &command, &fields)? {
        return Ok(done);
    }
    // `show <name>` names its agent itself.
    if let (Some(_), Command::AgentShow(cli::AgentShowArgs { name: Some(_), .. })) =
        (&named, &command)
    {
        return Err(Report::error(sentence!(
            "Name the agent once: as the argument, or with {}, not both.",
            cmd!("--agent <name>")
        ))
        .exit(Exit::Usage));
    }
    let named = match &command {
        Command::AgentShow(cli::AgentShowArgs {
            name: Some(name), ..
        }) => {
            // Looked up live as `--agent`'s name is, so one a cloud
            // account hosts is shown from there; one found nowhere is
            // shown as a diagnosis reads it, the lookup's failure said
            // beside it.
            crate::naming::lookup_aside(name, &format!("find agent {}", link_format::clean(name)));
            Some(name.clone())
        }
        Command::AgentDelete(delete) => Some(crate::calling::deleting(delete)),
        _ => named,
    };
    // A move cut off of an agent an ID names, ended before its name, which
    // another agent here may have since.
    if let (Command::AgentStart(args), Some(id)) = (&command, named.as_deref())
        && args.during_move.is_none()
        && settings::ids::parse(id).is_ok()
        && let Some(done) = away::end_move_of(out, id, args.anyway)?
    {
        return Ok(done);
    }
    // The agent an ID names, by its name from here on: the name this
    // machine's commands keep its files under.
    let named = named.map(|named| by_id(&named)).transpose()?;
    // `name@machine`, as the move's help gives it: the agent where it is.
    // A move reads where it goes itself.
    let named = match &command {
        Command::AgentMove(_) => named,
        _ => named.map(at_machine).transpose()?,
    };
    if let Command::AgentDelete(delete) = &mut command {
        delete.name = by_id(&delete.name)?;
    }
    // A move of it cut off between two other places, ended before anything
    // is asked where a note or a listing puts it.
    if let (Command::AgentStart(args), Some(name)) = (&command, named.as_deref())
        && args.during_move.is_none()
        && let Some(done) = away::end_move_of(out, name, args.anyway)?
    {
        return Ok(done);
    }
    if let Some(name) = &named {
        crate::naming::nexts_name(out, name, None);
    }
    // An agent a cloud account hosts: every action on it goes there, as a
    // typed call, before anything here is looked at.
    if let Some(name) = named.as_deref()
        && crate::calling::routes(&command)
        && !(matches!(command, Command::AgentDelete(_)) && Settings::half_deleted(name)?)
        && let Some((account, id)) = crate::naming::hosted(name)?
    {
        return crate::calling::run(out, &account, &id, name, &command, &fields).await;
    }
    // Route before native harness lookup, setup, hooks or tool dispatch.
    if let Some(done) =
        crate::machine::routed(out, &command, &fields, named.as_deref(), &arguments)?
    {
        return Ok(done);
    }
    if let Some(code) = stops::apart(out, &command).await? {
        return Ok(Done::passed(code));
    }
    if let Command::ChatSet(set) = &command {
        set.check().map_err(|err| {
            Report::error(link_format::Sentence::adopt(&err.to_string())).exit(Exit::Usage)
        })?;
    }
    let chat = Chat::of(&command);
    match &command {
        Command::AgentActionBridge(given) => {
            let started = link_sandbox_route::bridge::Started {
                socket: given.socket.clone().into(),
                keys: given.keys.clone().into(),
                settings: given.settings.clone().into(),
                runtime: given.runtime.clone().into(),
            };
            return shown(crate::action_routes::serve(&started).await);
        }
        Command::AgentContextMcp(given) => {
            link_format::daemon::keeps_running();
            return shown(crate::context_mcp::serve(named.as_deref(), &given.agent_id));
        }
        // An agent that moved to a box: set where it runs, its key handed
        // over from here.
        Command::ModelSet(args)
            if chat.is_none()
                && let Some(name) = named.as_deref()
                && !Settings::path_of(name).exists()
                && let Some(note) = moved::of_name(name)?.filter(|note| !note.to.cloud) =>
        {
            return crate::model::set_there(
                out,
                name,
                &note.to.name,
                args,
                &without_agent(&arguments),
            )
            .await;
        }
        Command::ModelSet(args) if chat.is_none() => {
            return crate::model::set(out, named.as_deref(), args).await;
        }
        _ => {}
    }
    if let Some((name, note)) = crate::namespace_cli::on_a_box(&command, named.as_deref())? {
        return moved_away(out, &command, chat.as_ref(), name, &note, &arguments);
    }
    if let Command::QuestionList(args) = &command {
        return crate::questions_cli::run(out, named.as_deref(), args);
    }
    if let Some((path, request)) = crate::namespace_cli::command(&command) {
        let agent = Several::chosen(out, Settings::resolve_without_keys(named.as_deref()))?;
        let input = crate::namespace_cli::asked(&command, &path, request)?;
        let answer = if path.starts_with("model ") {
            crate::action_routes::of_model(&agent, &path, input).await?
        } else {
            if let Some(unserved) = crate::namespaces::unserved(&agent, &path) {
                return Err(unserved);
            }
            let meta = owners_view(&command, &input);
            crate::action_routes::execute_with(
                &agent,
                &path,
                input,
                meta,
                link_agent_contract::action_registry::Caller::Owner,
                None,
            )
            .await?
        };
        // `model status` is the endpoint `model show` answers with.
        let answer = match &command {
            Command::ModelStatus(_) => answer["endpoint"].clone(),
            _ => answer,
        };
        if !out.is_json()
            && let Some((none, add)) = showing::none_of(&path, &answer)
        {
            out.block(Text(none.into()));
            return Ok(Done::shown().next(add, "add one"));
        }
        if path == "model list"
            && !out.is_json()
            && let Some(table) = showing::models(&answer, agent.model.as_ref())
        {
            out.block(table);
            return Ok(Done::shown().next(cmd!("lnk agent model set <model>"), "use another"));
        }
        out.answer(&readable(&path, out.is_json(), answer));
        return Ok(Done::shown());
    }
    match &command {
        // A send as the agent: its own tool's, on the command line.
        Command::ChatSend(message) if message.to.is_some() => {
            let agent = Several::chosen(out, Settings::resolve_without_keys(named.as_deref()))?;
            let mut input = serde_json::json!({
                "to": cli::send_to(message)?,
                "message": message.message,
                "thread": cli::send_thread(message)?,
            });
            if let Some(connection) = &message.connection {
                input["connection"] = serde_json::json!(connection);
            }
            // The owner's own command line: said to the namespace as
            // theirs (`--by owner`), as no sandbox calls it to say whose.
            let answer = crate::action_routes::execute_with(
                &agent,
                "agent send",
                input,
                serde_json::json!({}),
                link_agent_contract::action_registry::Caller::Owner,
                None,
            )
            .await?;
            out.answer(&answer);
            return Ok(Done::shown());
        }
        // The service carrying the agent's connections: nothing else to do.
        Command::AgentBridge(_) => {
            link_format::daemon::logs();
            let agent = Several::chosen(out, Settings::resolve(named.as_deref()))?;
            let plan = bridge::Plan::load(&agent.name)?;
            let runner = scheduler::bridge_runner(&agent);
            let may_wake = crate::launching::holding::to_wake;
            return shown(bridge::run(&agent, &plan, runner, may_wake));
        }
        // The one bridge of this machine's agents, where they share one.
        Command::AgentBridges(args) => {
            link_format::daemon::logs();
            return shown(link_agent::bridges::serve(
                &args.dir,
                crate::launching::holding::to_wake,
            ));
        }
        // The one harness of an owner's agents here, where they share one.
        Command::AgentShared(args) => {
            link_format::daemon::logs();
            return shown(shared::serve(&args.dir));
        }
        // A service running its harness with no sandbox: the machine's
        // switch read first, at every restart and boot.
        Command::AgentUnsandboxed(guard) => {
            link_format::daemon::logs();
            return shown(unsandboxed(guard));
        }
        // An agent's memory tool, starting: its model, then its engine.
        Command::MemoryServe(serve) => return shown(memory::serve(&serve.model, &serve.command)),
        // A session of an agent's memory, with its owner's memory service;
        // and that service, started by the first session needing it.
        Command::MemoryConnect(connect) => {
            return shown(memory::connect(&connect.dir, &connect.agent_id));
        }
        Command::MemoryService(service) => {
            return shown(memory::service(&service.dir, &service.generation));
        }
        _ => {}
    }
    // `--yes`: what a harness asks for beyond Link's defaults is allowed.
    let yes = match &command {
        Command::AgentStart(a) => a.yes,
        Command::AgentCreate(a) => a.yes,
        Command::AgentRestore(a) => a.yes,
        Command::HarnessSet(a) => a.yes,
        Command::AgentMove(a) => a.yes,
        Command::ToolAdd(a) => a.yes,
        _ => false,
    };
    YES.store(yes, std::sync::atomic::Ordering::Relaxed);
    // What a folder of theirs holds as an agent leaves its sandbox: theirs
    // to answer for, which `--yes` doesn't.
    if let Some(answer) = cli::found(&command) {
        let again = out.typed();
        set_aside::told(set_aside::Given { answer, again });
    }
    // What agents that left were kept of, deleted after 30 days.
    moved::prune();
    // A harness's own commands: the harness's, not one agent's.
    if harnesses::harness_own(&command) {
        return harness_command(out, named.as_deref(), command, &fields).await;
    }
    // A team's: its agents are named in the command.
    if teams::owns(&command) {
        return teams::run(out, command, &fields).await;
    }
    // The agent named, when a cloud that hosts agents runs it: its note
    // here, when it moved from here, says where its backup is kept.
    let noted = match named.as_deref() {
        Some(name) if !Settings::path_of(name).exists() => {
            moved::of_name(name)?.filter(|note| note.to.cloud)
        }
        _ => None,
    };
    // The agent named, when a cloud that hosts agents runs it, as this
    // run's lookup found it: a chat goes there.
    let hosted = match named.as_deref() {
        Some(name) => crate::naming::hosted(name)?,
        None => None,
    };
    // `create` makes an agent and `list` shows them all; every other command
    // acts on one: the one -a names, else the only one here.
    let mut agent = match &command {
        Command::AgentCreate(args) => return crate::creating::create(out, args, &fields).await,
        Command::AgentList(args) => return list_agents(out, args.json, args.here, args.refresh),
        Command::AgentDelete(args) => {
            // An agent on a box, with no settings here: deleted there, and
            // its note here with it.
            if !Settings::path_of(&args.name).exists()
                && !Settings::half_deleted(&args.name)?
                && let Some(note) = moved::of_name(&args.name)?.filter(|note| !note.to.cloud)
            {
                // What a migration of it left here, which the delete it
                // names clears, never the agent where it runs.
                if migrating::clear_partial(&args.name)? {
                    out.block(Note(sentence!(
                        "Cleared the migration of {}, stopped partway: it stays on {}.",
                        Name::new("agent", &args.name),
                        note.place()
                    )));
                    return Ok(Done::shown());
                }
                return crate::forgotten::delete_on_box(
                    out,
                    &args.name,
                    &note,
                    args.yes,
                    args.delete_files,
                );
            }
            let (yes, files, leave_key) = (args.yes, args.delete_files, args.leave_cloud_key);
            // The migration that ends holds it, and has recorded where it
            // went: its journal and its records are its own to end.
            let ends_migration = args.during_migration
                && link_agent::migrated::Record::of(&args.name)?
                    .iter()
                    .any(|record| record.written.is_some());
            if ends_migration {
                crate::launching::held::part_of_move(&args.name);
                let deleted = delete(out, &args.name, yes, files, leave_key, None).await?;
                // With the agent, so none of its name finds it later.
                if !Settings::path_of(&args.name).exists()
                    && let Some(over) = link_agent::journal::Journal::load(&args.name)?
                {
                    over.forget()?;
                }
                return Ok(deleted);
            }
            // A partial move out undone leaves the agent under Link as it
            // was: nothing more is deleted.
            if let Some(cleared) = crate::migrate::clear(out, &args.name)? {
                return Ok(cleared);
            }
            // A partial migration that made the agent is deleted with it,
            // as any agent is: asked first. One that hadn't yet has nothing
            // but its plan to clear.
            let partial = migrating::stopped_partway(&args.name)?;
            if partial.is_none() && migrating::clear_partial(&args.name)? {
                out.block(Note(sentence!(
                    "Cleared the migration of {}, stopped partway.",
                    Name::new("agent", &args.name)
                )));
                return Ok(Done::shown());
            }
            let deleted = delete(out, &args.name, yes, files, leave_key, partial).await?;
            // Its migration undone, or what it kept gone with it.
            if !Settings::path_of(&args.name).exists() {
                link_agent::migrated::Record::forget_all(&args.name)?;
            }
            return Ok(deleted);
        }
        Command::AgentMigrate(args) if args.clean => {
            return crate::migrate::clean(out, named.as_deref(), args.yes);
        }
        Command::AgentMigrate(args) => {
            let place = |place: &cli::AgentMigrateArgsFrom| match place {
                cli::AgentMigrateArgsFrom::Link => "link",
                cli::AgentMigrateArgsFrom::Hermes => "hermes",
                cli::AgentMigrateArgsFrom::Openclaw => "openclaw",
                cli::AgentMigrateArgsFrom::Deepseek => "deepseek",
            };
            let to = args.to.as_ref().map(|to| match to {
                cli::AgentMigrateArgsTo::Link => "link",
                cli::AgentMigrateArgsTo::Hermes => "hermes",
                cli::AgentMigrateArgsTo::Openclaw => "openclaw",
                cli::AgentMigrateArgsTo::Deepseek => "deepseek",
            });
            return crate::migrate::run(
                out,
                named.as_deref(),
                args.from.as_ref().map(place),
                to,
                args.yes,
            );
        }
        // The machine's, not one agent's: made before any agent is.
        Command::AgentRoute(given) if given.default => {
            return shown(route_default(out, &cli::upstream(given)?).await);
        }
        // Wherever the agent is.
        Command::AgentMove(args) => {
            let slots = cli::slots(&args.on, &args.cloud, &args.zone, args.here, &args.place);
            crate::slots::place_beside_another(&slots, named.as_deref())?;
            let Some(to) = crate::slots::target(&slots)? else {
                return Err(Report::error(sentence!(
                    "Where to? Give one of {}, {} or {}.",
                    cmd!("--on <box>"),
                    cmd!("--cloud <cloud>"),
                    cmd!("--here")
                ))
                .exit(Exit::Usage));
            };
            let done = moving::away::move_to(
                out,
                named.as_deref(),
                &to,
                args.image.as_deref(),
                args.no_start,
                args.yes,
            )?;
            crate::machine::left_guests()?;
            return Ok(done);
        }
        Command::AgentRestore(args) => {
            return crate::restoring::restore(out, named.as_deref(), args, &fields).await;
        }
        // The agent it is, made here if it isn't.
        Command::AgentReceive(args) => {
            if args.have {
                let id = args
                    .agent_id
                    .as_deref()
                    .within("--have needs --agent-id <agent id>")?;
                link_machine::machine::check_id(id)?;
                return shown(moving::sending::print_have(out, id));
            }
            if let Some(over) = args.over.as_deref() {
                let id = args
                    .agent_id
                    .as_deref()
                    .within("--over needs --agent-id <agent id>")?;
                moving::receiving::over(id, over)?;
                return Ok(Done::shown());
            }
            let phase = Phase::of(args.phase.as_deref().unwrap_or("switch"))?;
            if let Some(id) = args.agent_id.as_deref() {
                link_machine::machine::check_id(id)?;
            }
            let Some((agent, harness)) =
                moving::receiving::receive(out, named.as_deref(), phase, args.agent_id.as_deref())?
            else {
                return Ok(Done::shown());
            };
            if !args.no_start {
                up(out, &agent, &harness, false).await?;
            }
            return Ok(Done::shown());
        }
        // A hosted agent's backup is its host's, where it runs, and
        // billed by that cloud: made once you say yes.
        Command::AgentBackup(args)
            if let Some(name) = named.as_deref()
                && let Some(note) = &noted =>
        {
            link_env_contract::remote::billed(
                out,
                &note.to.name,
                sentence!(
                    "Make a backup of {} in {}, billed by that cloud?",
                    Name::new("agent", name),
                    Name::new("cloud", &note.to.name)
                ),
                prose!("The cloud keeps the backup, and bills its storage at its rates."),
                args.yes,
            )?;
            return Ok(link_agent::hosted::backup(note, false)?);
        }
        // A chat with an agent a cloud hosts goes through that cloud's
        // adapter, where it runs; one message follows it as it moves.
        _ if let Some(chat) = chat.as_ref()
            && let Some(name) = named.as_deref()
            && hosted.is_some() =>
        {
            return crate::following::send(out, name, chat).await;
        }
        // `--all`: every agent here, each started as its own start would.
        Command::AgentStart(args) if args.all => {
            if named.is_some() {
                return Err(Report::error(sentence!(
                    "--all starts every agent, so it names none."
                ))
                .exit(Exit::Usage));
            }
            let during_move = args.during_move.as_deref();
            return crate::starting_all::start_all(
                out,
                &Starting::start(args, &fields),
                during_move,
            )
            .await;
        }
        // Several agents and none named: which one, or all of them.
        Command::AgentStart(_) if named.is_none() && settings::names()?.len() > 1 => {
            let names = settings::names()?;
            return Err(Report::error(sentence!(
                "This machine has {} agents: {}.",
                names.len(),
                names.join(", ")
            ))
            .exit(Exit::Usage)
            .next(cmd!("lnk agent start --agent <name>"), "start one of them")
            .next(cmd!("lnk agent start --all"), "start every one"));
        }
        // The first start on a machine with no agent creates Link Up
        // from the archive carried in, then starts it.
        Command::AgentStart(_)
            if named.is_none() && settings::names()?.is_empty() && settings::away()?.is_empty() =>
        {
            let first = link_agent::first_agent::create()?;
            out.block(Note(sentence!(
                "{} is your first agent: ask it what Local Link can do.",
                Name::new("agent", &first.name)
            )));
            // Its archive chose its tools: none are offered on top.
            let mut agent = Settings::resolve(Some(&first.name))?;
            agent.tools_offered = true;
            agent
        }
        // An agent named that moved to a box: its note says where, and
        // it has no settings here.
        _ if let Some(name) = named.as_deref()
            && !Settings::path_of(name).exists()
            && let Some(note) = moved::of_name(name)?.filter(|note| !note.to.cloud) =>
        {
            return moved_away(out, &command, chat.as_ref(), name, &note, &arguments);
        }
        // Show and the log read no key: no Keychain read on a Mac. They
        // never save, so the keys they lack are never written back.
        Command::AgentShow(_) | Command::LogShow(_) | Command::StateExport(_) => {
            Several::chosen(out, Settings::resolve_without_keys(named.as_deref()))?
        }
        Command::AgentStop(_) => Several::chosen(out, Settings::resolve_to_stop(named.as_deref()))?,
        _ => Several::chosen(out, Settings::resolve(named.as_deref()))?,
    };
    // An agent that moved away: its note says where.
    if !agent.path().exists()
        && let Some(note) = moved::of_name(&agent.name)?
    {
        return moved_away(out, &command, chat.as_ref(), &agent.name, &note, &arguments);
    }
    // An agent that isn't there yet: said, rather than a new one acted
    // on or shown.
    let needs_one = chat.is_some()
        || matches!(
            command,
            Command::AgentStop(_)
                | Command::AgentRestart(_)
                | Command::LogShow(_)
                | Command::StateExport(_)
                | Command::ChatShow(_)
                | Command::ChatExport(cli::ChatExportArgs {
                    format: Some(_),
                    ..
                })
                | Command::ChatList(_)
                | Command::ChatCreate(_)
                | Command::ChatFork(_)
                | Command::AgentConnect(_)
                | Command::AgentDisconnect(_)
                | Command::ShareAdd(_)
                | Command::ShareList(_)
                | Command::ShareRemove(_)
                | Command::WebhookCreate(_)
                | Command::WebhookList(_)
                | Command::WebhookRotate(_)
                | Command::WebhookDelete(_)
                | Command::AgentShow(_)
                | Command::AgentAcp(_)
                | Command::PermissionAdd(_)
                | Command::PermissionRemove(_)
                | Command::AgentBackup(_)
                | Command::AgentSecret(_)
                | Command::ToolAdd(_)
                | Command::ToolList(_)
                | Command::ToolRemove(_)
                | Command::MemoryStart(_)
                | Command::MemoryStop(_)
                | Command::MemoryShow(_)
                | Command::NotepadShow(_)
                | Command::SkillAdd(_)
                | Command::SkillList(_)
                | Command::SkillRemove(_)
                | Command::ChatPlaceRemove(_)
        );
    if needs_one && !agent.path().exists() {
        return Err(Report::error(sentence!("There is no agent yet."))
            .next(cmd!("lnk agent start"), "set one up"));
    }
    if let Some(chat) = &chat {
        return crate::following::send(out, &agent.name, chat).await;
    }
    match command {
        // An agent on a box was handed there above, as typed, its input
        // and output passed through: this one is here.
        Command::AgentAcp(_) => return crate::acp::serve(&agent).await,
        Command::AgentStart(args) => {
            let during_move = args.during_move.as_deref();
            let ending = match args.anyway {
                true => moving::journal::Ending::StartAnyway,
                false => moving::journal::Ending::Start,
            };
            if let Some(there) = crate::starting_all::before(out, &agent, during_move, ending)? {
                return Ok(there);
            }
            return start(out, &mut agent, &Starting::start(&args, &fields)).await;
        }
        Command::HarnessSet(args) => {
            crate::launching::held::check_switch(&agent, &args.harness, args.during_migration)?;
            return using::switch(out, &mut agent, args.harness, args.model, args.foreground).await;
        }
        Command::AgentStop(args) => {
            moving::sending::check_agent_id(&agent, args.agent_id.as_deref())?;
            return stopping::stop(&agent);
        }
        Command::StateExport(_) => return crate::state_export::run(out, &agent).await,
        Command::AgentRestart(_) => {
            // Before it stops: a move that holds it may be running it, and
            // one cut short may have it answering elsewhere.
            let ending = moving::journal::Ending::Start;
            if let Some(there) = crate::starting_all::before(out, &agent, None, ending)? {
                return Ok(there);
            }
            let held = crate::launching::holding::to_restart(&agent)?;
            return stopping::restart(out, &mut agent, &fields, held).await;
        }
        Command::LogShow(args) if args.live => return live::run(out, &agent),
        Command::LogShow(args) => return logs(out, &agent, args.follow),
        Command::ChatShow(args) => return conversation(out, &agent, &args.chat, args.json),
        Command::ChatExport(cli::ChatExportArgs {
            format: Some(format),
            ..
        }) => return conversations_move(out, &agent, &format),
        Command::ChatList(_) => return crate::chats::list(out, &agent),
        Command::ChatCreate(args) => {
            return crate::chats::create(out, &agent, args.title.as_deref());
        }
        Command::ChatFork(args) => {
            return crate::chats::fork(out, &agent, &args.chat, &args.before);
        }
        Command::AgentConnect(args) => {
            connections::check_name(&args.connection)?;
            // A secret by its ID is passed on an agent a cloud hosts;
            // here the connection reads its token as it says.
            if args.secret.is_some() {
                return Err(Report::error(sentence!(
                    "Here {} reads its token as its help says; a secret by its ID is for an agent a cloud hosts.",
                    &args.connection
                ))
                .next(cmd!("lnk agent connect --help"), "see how it reads its token")
                .exit(Exit::Usage));
            }
            speaks(&agent, &args.connection)?;
            return connect(out, &mut agent, &args.connection).await;
        }
        Command::AgentDisconnect(args) => {
            return disconnect(out, &mut agent, &args.connection).await;
        }
        Command::ShareAdd(args) => {
            connections::check_name(&args.connection)?;
            return share(out, &mut agent, &args.connection, args.json).await;
        }
        Command::ShareList(args) => return list_shares(out, &agent, args.json),
        Command::ShareRemove(args) => {
            connections::check_name(&args.connection)?;
            return unshare(out, &mut agent, &args.connection, &args.chat, args.json).await;
        }
        command @ (Command::WebhookCreate(_)
        | Command::WebhookList(_)
        | Command::WebhookRotate(_)
        | Command::WebhookDelete(_)) => return webhook(out, &mut agent, command).await,
        Command::AgentShow(args) => return show_agent(out, &agent, args),
        Command::NotepadShow(_) => return crate::notepad::show(out, &agent),
        command @ (Command::MemoryStart(_) | Command::MemoryStop(_) | Command::MemoryShow(_)) => {
            return memory::command(out, &mut agent, command).await;
        }
        command @ (Command::ToolList(_) | Command::ToolAdd(_) | Command::ToolRemove(_)) => {
            let change = match command {
                Command::ToolRemove(_) => Change::Took,
                _ => Change::Gave,
            };
            let taking = match &command {
                Command::ToolRemove(args) => taking(out, &agent, &args.tool)?,
                _ => None,
            };
            let (changed, done) = match command {
                // Each of Link's tools, for a person; the granted
                // namespaces, typed, with `--json`.
                Command::ToolList(args) if !args.json => (false, tools::list(out, &agent)?),
                Command::ToolList(args) => {
                    let input = crate::namespace_cli::read(&args.request)?;
                    let answer = crate::action_routes::execute_with(
                        &agent,
                        "tool list",
                        input,
                        serde_json::json!({}),
                        link_agent_contract::action_registry::Caller::Owner,
                        None,
                    )
                    .await?;
                    out.reply(&answer);
                    (false, Done::shown())
                }
                Command::ToolAdd(args) => tools::add(out, &mut agent, &args.tool, args.yes)?,
                Command::ToolRemove(args) => tools::remove(out, &mut agent, &args.tool)?,
                _ => unreachable!("a tool command"),
            };
            finish(out, &mut agent, change, changed, taking).await?;
            return Ok(done);
        }
        Command::SkillAdd(args) => {
            let source = args.path.or(args.url).unwrap_or_default();
            return skill_add(out, &agent, &source, args.replace);
        }
        Command::SkillList(_) => {
            let found = link_agent::skills::list(&agent.folder().agent)?;
            let mut skills = Table::new(["SKILL", "WHAT"], sentence!("There are no skills yet."));
            for skill in &found {
                skills.row([
                    Value::from(Foreign::new(&skill.name)),
                    Value::from(Foreign::new(&skill.description)),
                ]);
            }
            out.block(skills);
            return Ok(match found.is_empty() {
                true => Done::shown().next(cmd!("lnk agent skill add <source>"), "add one"),
                false => Done::shown(),
            });
        }
        Command::ChatPlaceRemove(args) => {
            return crate::giving_up::remove(out, &agent, &args.place, args.yes);
        }
        Command::SkillRemove(args) => {
            let at = link_agent::bridge::own_files::by_owner(
                &agent,
                || link_agent::skills::remove(&agent.folder().agent, &args.name),
                |at| link_agent::bridge::own_files::removed(at),
            )?;
            return Ok(Done::success(sentence!(
                "Removed skill {} from {}.",
                Foreign::new(&args.name),
                Path::new(&at)
            )));
        }
        Command::AgentBackup(args) => return moving::backups::backup(out, &agent, args.yes),
        Command::AgentStateSend(args) => {
            let phase = Phase::of(args.phase.as_deref().unwrap_or("switch"))?;
            if let Some(move_id) = &args.r#move {
                link_agent_contract::moving::check_move_id(move_id)?;
            }
            moving::sending::check_agent_id(&agent, args.agent_id.as_deref())?;
            if let Some(id) = agent.agent_id() {
                moving::claim::check(id, &agent.name, args.r#move.as_deref())?;
            }
            let seal_to = args
                .seal_to
                .as_deref()
                .map(str::parse::<link_secretive::SealTo>)
                .transpose()
                .within("reading --seal-to")?;
            let have = moving::sending::read_have(args.held.as_deref())?;
            if args.without_model_credentials {
                moved::models::keep(&agent)?;
                agent.model = None;
                agent.fallback = None;
            } else if phase == Phase::Switch
                && let Some(id) = agent.agent_id()
            {
                // Released to go with the switch only once nothing refuses
                // it: a refused one keeps it here.
                moving::sending::check_send(&agent, phase, seal_to.as_ref())?;
                moved::models::release(id)?;
            }
            moving::sending::send(
                &agent,
                phase,
                args.r#move.clone(),
                have,
                seal_to.as_ref(),
                args.harness_state,
            )?
        }
        Command::AgentPause(args) => {
            moving::sending::check_agent_id(&agent, args.agent_id.as_deref())?;
            // Under its lock, so a start or a wake under way sees it.
            let _held = agent
                .agent_id()
                .map(|id| moving::claim::hold(id, &agent.name, args.r#move.as_deref()))
                .transpose()?;
            moving::sending::pause(out, &agent)?
        }
        Command::AgentResume(args) => {
            moving::sending::check_agent_id(&agent, args.agent_id.as_deref())?;
            if let Some(id) = agent.agent_id() {
                moving::claim::release(id, &agent.name, args.r#move.as_deref())?;
            }
            moving::sending::resume_during(out, &agent, args.r#move.as_deref())
        }
        Command::AgentDeliver(_) => moving::delivering::deliver(out, &agent).await?,
        Command::AgentNeeds(args) => {
            let allow = &args.add;
            let harness = agent.harness().to_string();
            let adapter = Adapter::find(&harness)?;
            // What it runs without (a risk with `without`) is left to its
            // start there, which says how to allow it.
            let (needs, _, learned) = pending_needs(&agent, &harness, &adapter)?;
            // What the machine running the move asked about and was
            // allowed, granted; only what the harness asks for now.
            let allowed: Asks = needs
                .iter()
                .filter(|need| allow.contains(&need.key))
                .cloned()
                .collect();
            if let Some(other) = allow
                .iter()
                .find(|a| !needs.iter().any(|need| need.key == **a))
            {
                return Err(Report::error(sentence!(
                    "{} doesn't ask for {} here, so nothing was granted.",
                    Name::new("harness", &harness),
                    other.to_string()
                ))
                .exit(Exit::Usage));
            }
            // What it has already is remembered, as a start would.
            grant_needs(&harness, learned, &allowed)?;
            let needs: Asks = needs
                .into_iter()
                .filter(|need| !allow.contains(&need.key))
                .collect();
            let needs = keyed(&needs);
            // The machine running the move reads this line.
            out.data(
                format!(
                    "{}\n",
                    serde_json::json!({
                        "harness": harness,
                        "needs": needs,
                        "running": agents_running(&harness),
                    })
                )
                .as_bytes(),
            );
        }
        Command::AgentLeft(args) => {
            if let Some(id) = &args.machine_id {
                link_machine::machine::check_id(id)?;
            }
            moving::sending::check_agent_id(&agent, args.agent_id.as_deref())?;
            let leave = moving::there::Leave::told(
                &agent,
                (args.r#move.as_deref(), args.agent_id.as_deref()),
                args.machine_id.as_deref(),
            )?;
            let id = agent.agent_id().map(str::to_string);
            // Under its lock, as whatever else changes it here.
            let _held = id
                .as_deref()
                .map(|id| moving::claim::lock(id, &agent.name, args.r#move.as_deref()))
                .transpose()?;
            if let Some(id) = &id {
                moving::claim::check(id, &agent.name, args.r#move.as_deref())?;
            }
            let slots = cli::slots(&args.on, &args.cloud, &args.zone, args.here, &args.place);
            crate::slots::no_zone(&slots)?;
            let to = match slots.target().map_err(crate::slots::refused)? {
                Some(link_workplace::Target::On(machine)) => Some((machine, false)),
                Some(link_workplace::Target::Cloud { cloud, .. }) => Some((cloud, true)),
                Some(link_workplace::Target::Here) => None, // back with the computer it answers to
                _ => Err(Report::error(sentence!(
                    "Where it went is --on <machine>, --cloud <cloud> or --here."
                ))
                .exit(Exit::Usage))?,
            };
            let done = moving::sending::left(
                out,
                &agent,
                to.map(|(name, cloud)| moved::Place {
                    id: args.machine_id,
                    name,
                    cloud,
                    ..Default::default()
                }),
                &leave,
            )?;
            // Gone from here: no move holds it here any more.
            if let Some(id) = &id {
                moving::claim::end(id);
                moving::journal::note_arrival(id, None)?;
            }
            return Ok(done);
        }
        Command::AgentRoute(given) => {
            let upstream = cli::upstream(&given)?;
            agent.upstream = route(&upstream)?;
            agent.losing(|agent| agent.save_held())?;
            restart_agent_now(out, &mut agent, Change::Took).await?;
        }
        Command::AgentSecret(args) => {
            let wired = match args.at.as_str() {
                "wire" => true,
                "agent" => false,
                other => {
                    return Err(Report::error(sentence!(
                        "{} isn't a place for keys: wire or agent.",
                        other.to_string()
                    ))
                    .exit(Exit::Usage));
                }
            };
            agent.wire_keys = Some(wired);
            if wired && agent.wired_model()?.is_none() && agent.address_keys()?.is_empty() {
                out.block(Note(sentence!(
                    "Kept for when it applies: the proxy adds the key for a hosted model \
                     (Anthropic, OpenAI, OpenRouter, or one at an HTTPS address of its own), \
                     with the agent behind its proxy (not on the network as it is)."
                )));
            }
            // Kept on the wire, the key is one the agent no longer holds.
            match wired {
                true => {
                    agent.losing(|agent| agent.save_held())?;
                    restart_agent_now(out, &mut agent, Change::Took).await?;
                }
                false => restart_with(out, &mut agent).await?,
            }
        }
        Command::PermissionAdd(args) => {
            return allow_or_deny(out, &mut agent, fields, true, args.yes).await;
        }
        Command::PermissionRemove(_) => {
            return allow_or_deny(out, &mut agent, fields, false, false).await;
        }
        _ => unreachable!("handled above"),
    }
    Ok(Done::shown())
}

/// `lnk agent harness ...`: what a harness may do here, and its home.
pub(crate) use harnesses::harness_command;
mod harnesses;
mod showing;
mod stops;
use showing::{readable, show_agent, shown};

mod away;
use away::{at_machine, by_id, moved_away, owners_view, without_agent};
