//! A hosted-agent adapter backed by folders, without running any agents.
//! Read one request, log it, apply failure controls, dispatch, then reply.
//! [`host`] owns agent records and backups, [`moves`] implements the sealed
//! move protocol, and [`call`] answers each typed call, a chat streamed as its events.
//!
//! The account's `LNK_AGENT_PLACE_FIXTURE` names the fixture folder. A test can write
//! `fail-<command>` or `fail-<command>-<phase>` there to fail that operation
//! with the file's contents on stderr. `log` records `<command> <phase>`,
//! a call's action in place of a phase.
//! This fixture is never shipped and keeps plaintext state for inspection.

use std::{io::Write, path::PathBuf};

use anyhow::{Context, bail, ensure};
use link_agent_place::{self as cloud, Reply};

mod call;
mod files;
mod host;
mod moves;
mod teams;

use host::Host;

/// Its command line, generated from its declarations (`declared/`): the
/// agent place contract's commands of an account that hosts agents.
#[expect(
    dead_code,
    reason = "the generated handler and its dispatch: the fixture answers each command by its words"
)]
#[expect(
    clippy::enum_variant_names,
    reason = "every command of the agent place contract starts agent-, as the protocol names it"
)]
mod cli {
    include!(concat!(env!("OUT_DIR"), "/declared.rs"));
}

fn main() -> std::process::ExitCode {
    link_settings::output::exit(run())
}

fn run() -> anyhow::Result<()> {
    // The command by its words, as the protocol calls it (`agent-runs`).
    let parsed: link_spec::Parsed<cli::Cli> = cli::PROGRAM.parse();
    let command = parsed.words.join(" ");
    let mut input = std::io::BufReader::new(std::io::stdin().lock());
    let request = cloud::read_request_line(&mut input)?;
    let dir = request
        .account
        .env
        .get("LNK_AGENT_PLACE_FIXTURE")
        .map(|dir| PathBuf::from(dir.expose()))
        .context("the account names no folder (LNK_AGENT_PLACE_FIXTURE)")?;
    // Holding no team, it's an adapter without team commands, which a move
    // asks each time: not logged.
    if command == "agent-team" && !dir.join("teams.json").exists() {
        bail!("lnk-agent-place-fixture has no command \"agent-team\"");
    }
    // A move's phase, or the action a call carries.
    let phase = match (&request.phase, &request.call) {
        (Some(phase), _) => phase.name(),
        (None, Some(call)) => call.action.as_str(),
        (None, None) => "",
    };
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("log"))?;
    writeln!(log, "{command} {phase}")?;
    for fail in [format!("fail-{command}"), format!("fail-{command}-{phase}")] {
        if let Ok(why) = std::fs::read_to_string(dir.join(&fail)) {
            // Written as it is, as an adapter may: lnk cleans it.
            let _ = std::io::stderr().write_all(why.as_bytes());
            bail!("the mini host was told to fail {command} {phase}");
        }
    }
    let host = Host { dir };
    let reply = match command.as_str() {
        "agent-runs" => Reply {
            runs_agents: Some(true),
            ..Reply::default()
        },
        "agent-create" => host.create(&request)?,
        "agent-in" => host.move_in(&request)?,
        "agent-out" => host.move_out(&request)?,
        "agent-receive" => host.take(&request, &mut input)?,
        "agent-send" => {
            held(&host.dir, "agent-asked", phase)?;
            host.give(&request)?;
            return held(&host.dir, &command, phase);
        }
        "agent-call" => return host.call(&request),
        "agent-left" => host.left(&request)?,
        "agent-abort" => {
            let ended = host.abort(&request)?;
            lost(&host.dir, &command, phase)?;
            return cloud::reply(&ended);
        }
        "agent-backup" => host.backup(&request, false)?,
        "agent-restore" => host.backup(&request, true)?,
        "agent-team" => host.team(&request)?,
        other => bail!("lnk-agent-place-fixture has no command {other:?}"),
    };
    lost(&host.dir, &command, phase)?;
    held(&host.dir, &command, phase)?;
    cloud::reply(&reply)
}

/// The answer to `command` never sent, with what it did done, where the
/// test put a `hold-<command>-<phase>` file: `held` says it's there, and
/// the test then ends the whole command's process group. A copy that's
/// sent holds before anything of it goes at `hold-agent-asked-<phase>`.
fn held(dir: &std::path::Path, command: &str, phase: &str) -> anyhow::Result<()> {
    if dir.join(format!("hold-{command}-{phase}")).exists() {
        std::fs::write(dir.join("held"), "")?;
        loop {
            std::thread::park();
        }
    }
    Ok(())
}

/// The answer to `command` lost on its way, with what it did done, where
/// the test put a `lose-<command>` (or `lose-<command>-<phase>`) file.
fn lost(dir: &std::path::Path, command: &str, phase: &str) -> anyhow::Result<()> {
    for lose in [format!("lose-{command}"), format!("lose-{command}-{phase}")] {
        ensure!(
            !dir.join(lose).exists(),
            "the mini host's answer to {command} {phase} was lost"
        );
    }
    Ok(())
}
