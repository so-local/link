//! The agent's scheduler (Link scheduler, `lnk-scheduler-tool`): its
//! subagents and schedules, for a harness that reads who a message is
//! from (`Contract::from`).
//!
//! Two halves. The tool (`scheduler-<agent>`, defined at a start like
//! memory's, `lnk sandbox tool add`), which the harness reaches through
//! its namespaces (`task`, `cron` and `agent`), confined to writing its store
//! ([`state`]). And the runner, which fires each job as it falls due
//! through the bridge's way in: run by the agent's bridge, a background
//! service restarting with the machine ([`crate::bridge::run`]). Their
//! caps are the agent's spec's (`[tool.scheduler]`).

use link_format::WithinExt;
use link_scheduler_tool_contract::cli::Flags;
use link_scheduler_tool_contract::cli::Runner;
use std::path::PathBuf;

use anyhow::bail;
use link_agent::settings::{self, Settings};

/// Runtime context goes to this one sandbox child, never argv or a file.
const CONTEXT_FD: i32 = 4;

fn serving_argv(agent: &Settings, program: &std::path::Path) -> anyhow::Result<Vec<String>> {
    Ok(Flags {
        state: Some(state(agent)),
        r#as: Some(agent.key()),
        work: agent
            .sandbox
            .then_some(link_scheduler_tool_contract::cli::FlagsWork::Bridge),
        ..caps(agent)?
    }
    .with(teams(agent)?)
    .with(floor(agent)?)
    .with(connections(agent))
    .with(wait(agent))
    .serve(program))
}

fn confined_definition(wrapper: &std::path::Path, name: &str, argv: &[String]) -> Vec<String> {
    let mut command = vec![
        wrapper.display().to_string(),
        "scheduler-serve".into(),
        name.into(),
        "--".into(),
    ];
    command.extend_from_slice(argv);
    command
}

/// The trusted outer launcher alone holds a binding. The provider gets
/// state-only filesystem grants and one ephemeral route to its agent's
/// approvals, no mount of them and no internet access.
pub fn serve(name: &str, declared: &[String]) -> anyhow::Result<()> {
    let agent = Settings::load_without_secrets(name)?;
    anyhow::ensure!(
        agent.sandbox && agent.spec()?.tool("scheduler").enabled == Some(true),
        "the confined scheduler is not enabled for this agent"
    );
    let program = program()?;
    let expected = serving_argv(&agent, &program)?;
    validate_definition(declared, &expected)?;
    let keyring = link_sandbox_binding::Keyring::here();
    let key = link_secretive::Secret::new(link_files::random_token()?);
    let _held = keyring.hold(
        &agent.identity(),
        &key,
        link_secret_contract::keeper::RouteRevoker,
    )?;
    let caller = keyring
        .bound(&agent.key())
        .within("the scheduler's binding")?;
    let with = link_sandbox_client::RunWith {
        named: Some(link_sandbox_client::RunRoutes {
            caller,
            routes: vec![crate::action_routes::work(&agent)?],
        }),
        ..Default::default()
    };
    launch(
        link_core::lnk(),
        &program,
        &state(&agent),
        declared,
        &expected,
        &with,
    )
}

fn validate_definition(declared: &[String], expected: &[String]) -> anyhow::Result<()> {
    anyhow::ensure!(
        declared == expected,
        "the scheduler definition differs from its current settings; restart the agent to define it again"
    );
    Ok(())
}

fn launch(
    mut command: std::process::Command,
    program: &std::path::Path,
    state: &std::path::Path,
    declared: &[String],
    expected: &[String],
    with: &link_sandbox_client::RunWith,
) -> anyhow::Result<()> {
    // Refuse before any child starts, even if called outside the owner command.
    validate_definition(declared, expected)?;
    command
        .args(confined_argv(program, state, expected))
        .current_dir(state);
    link_secretive::process::watched_by_parent(&mut command, libc::SIGKILL)?;
    let handoff = with.hand_to(&mut command, CONTEXT_FD)?;
    let mut child = command.spawn().within("starting the confined scheduler")?;
    if let Err(error) = handoff.send() {
        link_format::Reported::reported(child.kill(), "stop the confined scheduler");
        link_format::Reported::reported(child.wait(), "wait for the confined scheduler");
        return Err(error);
    }
    anyhow::ensure!(
        child.wait()?.success(),
        "the confined scheduler stopped unsuccessfully"
    );
    Ok(())
}

fn confined_argv(
    program: &std::path::Path,
    state: &std::path::Path,
    expected: &[String],
) -> Vec<String> {
    let mut args = crate::memory::confined(program, state, &[], &[], expected);
    args.splice(2..2, ["--with-fd".into(), CONTEXT_FD.to_string()]);
    args
}

/// The scheduler's module.
pub const MODULE: &str = "scheduler-tool";

/// The tool the scheduler of the agent keyed `key`
/// ([`Settings::key`]) is served as.
pub use link_scheduler_tool_contract::tool_of;

/// Where its jobs are kept on `file`, and the rest of what it keeps, its
/// locks among them (`~/.lnk/data/agents/<name>/schedule`): the agent's
/// `schedule` collection, in its data, which no harness's sandbox reaches.
pub fn state(agent: &Settings) -> PathBuf {
    agent
        .folder()
        .of(link_store_contract::storage::Collection::Schedule)
}

/// Ends the schedules and subagents started in `chat` (`slack:C0TEAM`) by
/// anyone but the agent's owner (`lnk-scheduler-tool delete`): how many.
pub fn unshare(agent: &Settings, chat: &str) -> anyhow::Result<usize> {
    let state = state(agent);
    if !state.exists() {
        return Ok(0);
    }
    let delete = link_scheduler_tool_contract::cli::SchedulerToolDeleteArgs {
        r#as: agent.key(),
        chat: chat.into(),
        state,
    };
    let output = link_secretive::process::ours(program()?)
        .args(delete.argv())
        .stdin(std::process::Stdio::null())
        .output()
        .within("running lnk-scheduler-tool delete")?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        crate::answered::why_failed(&output)
    );
    Ok(String::from_utf8_lossy(&output.stdout).lines().count())
}

/// Its record, beside the agent's settings: there while it's defined.
fn record(agent: &Settings) -> PathBuf {
    settings::config_of(&agent.name).join("scheduler.json")
}

/// Its tool, when it's defined for the agent.
pub fn tool(agent: &Settings) -> Option<String> {
    record(agent).exists().then(|| tool_of(&agent.key()))
}

/// Its caps, from the agent's spec, as its program takes them
/// ([`link_scheduler_tool_contract::caps_of`]).
pub fn caps(agent: &Settings) -> anyhow::Result<Flags> {
    link_scheduler_tool_contract::caps(&agent.spec()?.tool("scheduler"))
}

/// Its teams, as its program takes them: the agent's ID, each team it's
/// on, and each other member (`--agent-id`, `--team-id`, `--teammate`),
/// whom `send` may reach; none for an agent on no team
/// ([`link_scheduler_tool_contract::teams_of`]).
pub fn teams(agent: &Settings) -> anyhow::Result<Flags> {
    let Some(id) = agent.agent_id() else {
        return Ok(Flags::default());
    };
    Ok(link_scheduler_tool_contract::teams(
        id,
        &settings::teams_of(id)?,
    ))
}

/// Its connections (`--connection`), where a schedule's answer may go
/// besides the chat it's made in: each connected (`lnk agent connect`).
pub fn connections(agent: &Settings) -> Flags {
    Flags {
        connection: agent.connections(),
        ..Flags::default()
    }
}

/// Its floor (`--floor`), the least standing anyone reaches the agent
/// with, from its spec and its teams
/// ([`link_scheduler_tool_contract::floor_of`]).
pub fn floor(agent: &Settings) -> anyhow::Result<Flags> {
    let teams = match agent.agent_id() {
        Some(id) => settings::teams_of(id)?,
        None => Vec::new(),
    };
    Ok(link_scheduler_tool_contract::floor_of(
        &agent.spec()?.spec,
        agent.agent_id(),
        &teams,
    ))
}

/// How long a message to a teammate waits for its answer (`--wait`): as
/// long as the harness waits on the scheduler's call, less its margin
/// ([`crate::run_file::command_ms`]), so the answer comes back in the
/// call before the harness stops waiting. None, the scheduler's own,
/// when the agent's spec sets the call no timeout.
fn wait(agent: &Settings) -> Flags {
    Flags {
        wait: crate::run_file::command_ms(agent, "scheduler")
            .ok()
            .map(|ms| {
                link_actions::value::Duration::from_std(std::time::Duration::from_millis(ms))
            }),
        ..Flags::default()
    }
}

/// Each teammate's way in on this machine, by its agent's ID
/// (`--way-in-of <id>=<socket>`): a teammate not here is reached by none.
fn ways_in(agent: &Settings) -> anyhow::Result<Flags> {
    let Some(id) = agent.agent_id() else {
        return Ok(Flags::default());
    };
    let mates: Vec<String> = settings::teams_of(id)?
        .iter()
        .flat_map(|team| team.members.values().map(|m| m.id.clone()))
        .filter(|mate| mate != id)
        .collect();
    let mut flags = Flags::default();
    for name in settings::names()? {
        let key = settings::key_of(&name);
        if mates.contains(&key) && !flags.way_in_of.iter().any(|a| a.starts_with(&key)) {
            flags.way_in_of.push(format!(
                "{key}={}",
                link_connection_contract::way_in(&name).display()
            ));
        }
    }
    Ok(flags)
}

/// The scheduler's program, its module installed first if it's missing
/// ([`crate::run_file::program`]).
pub fn program() -> anyhow::Result<PathBuf> {
    crate::run_file::program(MODULE)
}

/// Defines the agent's scheduler as its tool, for a harness that reads
/// who a message is from (`from`) unless its spec turns it off
/// (`[tool.scheduler] enabled = false`); forgets it, its tool too,
/// otherwise. The tool's name, or none. A spec whose driver is
/// `address` is refused, and its scheduler forgotten: this module gives
/// the scheduler no address, so it would never run its jobs.
pub fn define(agent: &Settings, from: bool) -> anyhow::Result<Option<String>> {
    link_agent::schedules::recover(agent)?;
    link_agent::schedules::publish(agent)?;
    let record = record(agent);
    let tool = tool_of(&agent.key());
    let scheduler = agent.spec()?.tool("scheduler");
    // Off unless its spec turns it on: Link's does.
    let enabled = scheduler.enabled == Some(true);
    let address = scheduler.driver == Some(link_agent_spec::SchedulerDriver::Address);
    if !from || !enabled || address {
        if std::fs::remove_file(&record).is_ok() {
            crate::answered::run_noted(
                link_core::lnk().args(["sandbox", "tool", "remove", &tool]),
                "forget the scheduler tool",
            );
            crate::defined::forget_listed();
        }
        anyhow::ensure!(
            !(from && enabled && address),
            "its spec's [tool.scheduler] driver is \"address\", for a machine that gives the \
             scheduler an address to say when its jobs are due, which this one doesn't: \
             \"service\" or \"cron\" here"
        );
        return Ok(None);
    }
    zone_known(agent)?;
    let program = program()?;
    let state = state(agent);
    // Whether starting a subagent, setting a schedule and cancelling one
    // ask you first: the agent's spec's (`[tool.scheduler] ask`).
    let scheduler = agent.spec()?.tool("scheduler");
    let ask = scheduler.ask.unwrap_or(false);
    let argv = serving_argv(agent, &program)?;
    let command = match agent.sandbox {
        true => confined_definition(&link_secretive::process::program()?, &agent.name, &argv),
        false => argv,
    };
    // A recurring schedule asks you first unless its call says once:
    // each argument the tool declares that asks, but none of the
    // recurring argument where the agent's spec lets those through
    // (`[tool.scheduler] recurring = "allow"`).
    let ask_if = link_scheduler_tool_contract::ask_if(&scheduler)?;
    let defined = crate::defined::Tool {
        sandbox: Some(agent.sandbox),
        ask: Some(ask),
        ask_if,
        ..crate::defined::Tool::new(command.clone(), &program)
    };
    if state.is_dir()
        && crate::defined::kept(&record).as_ref() == Some(&defined)
        && crate::defined::is_current(&tool)
    {
        return Ok(Some(tool));
    }
    link_format::aside_unless_missing(&record, std::fs::remove_file(&record));
    link_files::create_private_dir(&state).within(format!("creating {}", state.display()))?;
    let mut add = crate::defined::adding(&tool);
    // `list` only reads; the rest ask you first unless allowed, and a
    // recurring schedule unless let through, as the agent's spec says.
    add.extend(link_scheduler_tool_contract::sandbox_flags(
        &scheduler,
        &agent.name,
    )?);
    add.push("--".into());
    add.extend(command);
    let output = link_core::lnk()
        .args(&add)
        .current_dir(&state)
        .output()
        .within("running lnk sandbox tool add")?;
    crate::defined::forget_listed();
    if !output.status.success() {
        // Not a refusal: the program Link runs to add its tool failed.
        bail!(
            "lnk sandbox tool add {tool} failed: {}",
            link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
        );
    }
    crate::defined::keep(&record, &defined)?;
    Ok(Some(tool))
}

/// What a start says where [`define`] served no scheduler and `agent`'s
/// spec has schedules: a schedule that can't run is never silent. `from`:
/// whether its harness takes one's message.
pub(crate) fn unrun(
    agent: &Settings,
    from: bool,
    served: &anyhow::Result<Option<String>>,
) -> Option<link_format::Report> {
    use link_format::{Name, Report, cmd, prose, sentence};
    if !matches!(served, Ok(None)) || waiting(agent).is_empty() {
        return None;
    }
    let who = Name::new("agent", &agent.name);
    let said = Report::warning(sentence!("Your agent's schedules don't run."));
    Some(match from {
        true => said.why(prose!("Its scheduler tool is off.")).next(
            cmd!("lnk agent tool add scheduler --agent {}", &who),
            "turn it on",
        ),
        false => said
            .why(prose!("Its harness can't take a schedule's message."))
            .next(
                cmd!("lnk agent harness set link --agent {}", &who),
                "run it on Link Harness",
            ),
    })
}

/// The names of `agent`'s own spec's schedules that are on, each of which
/// runs only with its scheduler served.
pub(crate) fn waiting(agent: &Settings) -> Vec<String> {
    match agent.spec() {
        Ok(spec) => spec
            .spec
            .schedules
            .iter()
            .flatten()
            .filter(|schedule| schedule.enabled)
            .map(|schedule| schedule.name.clone())
            .collect(),
        // Its start has already said what's wrong with its spec.
        Err(err) => {
            link_format::daemon::warn!("not reading {}'s schedules: {err:#}", agent.name);
            Vec::new()
        }
    }
}

/// Refuses a `[tool.scheduler] zone` this machine's zone database (on
/// Linux or a Mac) lacks, as the scheduler would at each call: an agent
/// moved from a machine that has it.
fn zone_known(agent: &Settings) -> anyhow::Result<()> {
    let zone = agent.spec()?.tool("scheduler").zone.unwrap_or_default();
    let databases = ["/usr/share/zoneinfo", "/var/db/timezone/zoneinfo"].map(std::path::Path::new);
    if zone == "local" || databases.iter().any(|dir| dir.join(&zone).is_file()) {
        return Ok(());
    }
    bail!(
        "its spec's [tool.scheduler] zone {:?} isn't a time zone this machine knows",
        link_format::clean(&zone)
    )
}

/// Whether the machine's calendar wakes the agent's runner, once a
/// minute, rather than its bridge running it for good
/// (`[tool.scheduler] driver = "cron"`).
pub fn by_calendar(agent: &Settings) -> anyhow::Result<bool> {
    let driver = agent.spec()?.tool("scheduler").driver;
    Ok(driver == Some(link_agent_spec::SchedulerDriver::Cron))
}

/// The runner the agent's bridge runs: none when the calendar wakes it
/// ([`by_calendar`], [`calendar`]).
pub fn bridge_runner(agent: &Settings) -> Option<Runner> {
    match by_calendar(agent) {
        Ok(true) => None,
        Ok(false) => runner(agent),
        Err(err) => {
            link_format::daemon::warn!("not running the scheduler: {err:#}");
            None
        }
    }
}

/// Has the machine's calendar wake the agent's runner once a minute
/// (`lnk-scheduler-tool cron install`, labelled by the agent's ID) when
/// its spec says `cron` and it has a scheduler, and keeps how to take it
/// away for `lnk agent stop` (`service::remove_calendar`); else takes
/// away one a start before made.
pub fn calendar(agent: &Settings) -> anyhow::Result<()> {
    let runner = match by_calendar(agent)? {
        true => runner(agent),
        false => None,
    };
    let Some(runner) = runner else {
        crate::service::remove_calendar(&agent.name);
        return Ok(());
    };
    let (install, remove) = calendar_argvs(&runner, &agent.key());
    let output = link_secretive::process::command(&install[0])
        .args(&install[1..])
        .output()
        .within("running lnk-scheduler-tool cron install")?;
    if !output.status.success() {
        bail!(
            "{}",
            link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
        );
    }
    crate::service::keep_calendar(&agent.name, remove)
}

/// From the agent's `runner`, what installs the calendar entry starting
/// it, labelled `label`, and what removes it.
fn calendar_argvs(runner: &Runner, label: &str) -> (Vec<String>, Vec<String>) {
    let program = runner.program.display().to_string();
    let install = link_scheduler_tool_contract::cli::CronInstallArgs {
        label: label.into(),
        flags: runner.flags.clone(),
    };
    let remove = link_scheduler_tool_contract::cli::CronUninstallArgs {
        label: label.into(),
    };
    (
        [vec![program.clone()], install.argv()].concat(),
        [vec![program], remove.argv()].concat(),
    )
}

/// `lnk-scheduler-tool run`: the runner, firing through the agent's
/// bridge's way in, given the caps and `[tool.scheduler] firing`; none
/// when the agent has no scheduler, and why in the bridge's log when it
/// should have one.
pub fn runner(agent: &Settings) -> Option<Runner> {
    tool(agent)?;
    let Some(program) = link_core::find_module(MODULE) else {
        link_format::daemon::warn!("not running the scheduler: lnk-{MODULE} isn't installed");
        return None;
    };
    let own = Flags {
        state: Some(state(agent)),
        definitions: Some(state(agent).join(link_agent::schedules::DEFINITIONS)),
        way_in: Some(link_connection_contract::way_in(&agent.name)),
        // It fires as this agent alone, proved with its key.
        r#as: Some(agent.key()),
        ..Flags::default()
    };
    let flags = || {
        // How long it waits on a firing: the runner's alone.
        let timeout = link_scheduler_tool_contract::timeout(&agent.spec()?.tool("scheduler"))?;
        let Some(timeout) = timeout else {
            return Ok(None);
        };
        let flags = own.with(timeout).with(caps(agent)?).with(teams(agent)?);
        anyhow::Ok(Some(flags.with(ways_in(agent)?)))
    };
    let flags = match flags() {
        Ok(flags) => flags,
        Err(err) => {
            link_format::daemon::warn!("not running the scheduler: {err:#}");
            return None;
        }
    };
    Some(Runner {
        program,
        flags: flags?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a spec or teams that can't be read hold is their error: never
    /// no calendar, which would take its entry away, nor no teammate.
    #[test]
    fn an_unread_spec_or_team_is_the_schedulers_error() {
        let mut agent = Settings::new("scheduler-unread");
        agent.id = Some(settings::ids::workload(&settings::ids::reserve().unwrap()).unwrap());
        agent.save().unwrap();
        assert!(!by_calendar(&agent).unwrap());
        ways_in(&agent).unwrap();
        link_files::write_private(&Settings::path_of(&agent.name), b"{{{").unwrap();
        by_calendar(&agent).unwrap_err();
        calendar(&agent).unwrap_err();
        std::fs::remove_dir_all(settings::configuration_of(&agent.name)).unwrap();
    }

    /// The actual declaration carries the provider snapshot, so cap,
    /// team and floor changes invalidate a retained provider definition.
    #[test]
    fn confined_definitions_keep_the_complete_secret_free_settings_snapshot() {
        use link_scheduler_tool_contract::cli::FlagsFloor;
        use std::path::Path;
        let program = Path::new("/p/lnk-scheduler-tool");
        let flags = Flags {
            state: Some("/state".into()),
            r#as: Some("aaaaaaaaaaa1".into()),
            work: Some(link_scheduler_tool_contract::cli::FlagsWork::Bridge),
            per_day: Some(10),
            floor: Some(FlagsFloor::Owner),
            ..Flags::default()
        };
        let original = flags.clone().serve(program);
        let command = confined_definition(Path::new("/p/lnk-agent"), "main", &original);
        assert_eq!(
            &command[..4],
            ["/p/lnk-agent", "scheduler-serve", "main", "--"]
        );
        assert_eq!(&command[4..], original);
        for changed in [
            Flags {
                per_day: Some(11),
                ..flags.clone()
            },
            Flags {
                team_id: vec!["crew=bbbbbbbbbbb2".into()],
                ..flags.clone()
            },
            Flags {
                floor: Some(FlagsFloor::Member),
                ..flags.clone()
            },
        ] {
            let changed = changed.serve(program);
            assert_ne!(
                confined_definition(Path::new("/p/lnk-agent"), "main", &changed),
                command
            );
            assert!(validate_definition(&original, &changed).is_err());
        }
        assert!(validate_definition(&original, &original).is_ok());
        let args = confined_argv(program, Path::new("/state"), &original);
        let end = args.iter().position(|arg| arg == "--").unwrap();
        let grants = &args[..end];
        let values = |flag| {
            grants
                .windows(2)
                .filter(|pair| pair[0] == flag)
                .map(|pair| pair[1].as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(values("--files.write"), ["/state"]);
        assert_eq!(values("--files.read"), ["/p/lnk-scheduler-tool"]);
        assert_eq!(
            values("--commands.allow"),
            ["/usr/bin/env", "/p/lnk-scheduler-tool"]
        );
        assert_eq!(values("--with-fd"), [CONTEXT_FD.to_string()]);
        assert!(
            !grants
                .iter()
                .any(|arg| arg.starts_with("--network") || arg == "--internet")
        );
        assert!(
            !command.iter().any(|arg| arg.contains("LNK_")
                || arg.contains("http://")
                || arg.contains("keyring"))
        );
    }

    /// Refusal is at the launch boundary, before a stand-in core can
    /// record any execution. No caller-selected program is ever run.
    #[test]
    fn a_changed_or_substituted_command_never_launches() {
        let root = link_test_kit::TempDir::new("scheduler-declaration-refusal");
        let core = root.join("core");
        link_test_kit::write_program(
            &core,
            "#!/bin/sh\nprintf launched >\"$HOME/launched\"\ncat /dev/fd/4 >/dev/null\n",
        )
        .unwrap();
        let expected = vec![
            "/p/lnk-scheduler-tool".into(),
            "serve".into(),
            "--per-day".into(),
            "10".into(),
        ];
        for declared in [
            vec!["/bin/sh".into(), "-c".into(), "touch arbitrary".into()],
            vec![
                "/p/lnk-scheduler-tool".into(),
                "serve".into(),
                "--per-day".into(),
                "11".into(),
            ],
        ] {
            let error = launch(
                link_test_kit::env::command(&core, &root),
                std::path::Path::new("/p/lnk-scheduler-tool"),
                &root,
                &declared,
                &expected,
                &link_sandbox_client::RunWith::default(),
            )
            .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("differs from its current settings"),
                "{error:#}"
            );
            assert!(!root.join("launched").exists());
        }
    }

    #[test]
    fn the_confined_wrapper_is_a_declared_plumbing_command() {
        use clap::Parser;
        let parsed = link_agent::cli::Cli::try_parse_from([
            "lnk-agent",
            "scheduler-serve",
            "main",
            "--",
            "/p/lnk-scheduler-tool",
            "serve",
            "--work",
            "bridge",
        ])
        .unwrap();
        let link_agent::cli::Command::AgentSchedulerServe(given) = parsed.command else {
            panic!("not the scheduler wrapper");
        };
        assert_eq!(given.name, "main");
        assert_eq!(
            given.command,
            ["/p/lnk-scheduler-tool", "serve", "--work", "bridge"]
        );
    }

    /// The calendar starts the runner with the bridge's flags, by the
    /// agent's label; removing it needs only the label.
    #[test]
    fn the_calendar_starts_the_runner_with_its_flags() {
        let runner = Runner {
            program: "/bin/lnk-scheduler-tool".into(),
            flags: Flags {
                state: Some("/s".into()),
                hops: Some(8),
                ..Flags::default()
            },
        };
        let (install, remove) = calendar_argvs(&runner, "a1b2c3");
        assert_eq!(
            install,
            [
                "/bin/lnk-scheduler-tool",
                "cron",
                "install",
                "--hops",
                "8",
                "--label",
                "a1b2c3",
                "--state",
                "/s"
            ]
        );
        assert_eq!(
            remove,
            [
                "/bin/lnk-scheduler-tool",
                "cron",
                "uninstall",
                "--label",
                "a1b2c3"
            ]
        );
    }
}
