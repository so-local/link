//! An agent made or started in a guest: the command runs there, with its
//! inputs copied into a folder made new.

use link_agent::cli::Starting;
use link_agent::settings::Settings;
use link_format::{Done, Name, Out, Report, WithinExt};

use super::supplied;
use crate::moving;

/// The complete agent command, including hooks and harness installation, runs in the guest.
pub(crate) fn new_in_guest(
    out: &mut Out,
    on: &str,
    name: &str,
    harness: Option<&str>,
    starting: &Starting,
    yes: bool,
) -> Result<Done, Report> {
    let args = guest_args(out, on, name, harness, starting, yes)?;
    Ok(Done::passed(crate::machine::forward(out, on, args)?))
}

/// What `lnk agent create` is run with in the guest `on`, its inputs copied there.
fn guest_args(
    out: &mut Out,
    on: &str,
    name: &str,
    harness: Option<&str>,
    starting: &Starting,
    yes: bool,
) -> anyhow::Result<Vec<std::ffi::OsString>> {
    moving::machines::ready_box(out, on, false, harness, &Name::new("agent", name))?;
    let mut args: Vec<std::ffi::OsString> = ["agent", "create", name]
        .into_iter()
        .map(Into::into)
        .collect();
    if let Some(harness) = harness {
        args.extend(["--harness".into(), harness.into()]);
    }
    guest_inputs(on, name, starting, yes, args)
}

/// What `lnk agent start` of agent `name`, which lives in the guest `on`,
/// is run with there: its spec as here, a file with its flags over it,
/// copied as `new_in_guest` copies a new agent's, since the guest has
/// neither the file nor the folder its path fields were given from.
/// Flags alone are forwarded: they're over the agent's own spec, which
/// is the guest's.
pub(crate) fn start_in_guest(
    out: &mut Out,
    on: &str,
    name: &str,
    starting: &Starting,
    yes: bool,
    arguments: &[std::ffi::OsString],
) -> Result<Done, Report> {
    let args: Vec<std::ffi::OsString> = match starting.spec {
        Some(_) => {
            let start = ["agent", "start", "--agent", name].map(Into::into).to_vec();
            guest_inputs(on, name, starting, yes, start)?
        }
        // This program's arguments never hold its namespace: `lnk agent`
        // runs it again there.
        None => std::iter::once("agent".into())
            .chain(arguments.iter().cloned())
            .collect(),
    };
    Ok(Done::passed(crate::machine::forward(out, on, args)?))
}

/// `args` with a start's own flags, and its spec and sandbox file copied
/// into the guest `on` and named there.
fn guest_inputs(
    on: &str,
    name: &str,
    starting: &Starting,
    yes: bool,
    mut args: Vec<std::ffi::OsString>,
) -> anyhow::Result<Vec<std::ffi::OsString>> {
    if starting.no_sandbox {
        args.push("--no-sandbox".into());
    }
    if let Some(answer) = link_agent::adapter::set_aside::answered() {
        args.extend(answer.flag().split(' ').map(Into::into));
    }
    if starting.foreground {
        args.push("--foreground".into());
    }
    if starting.let_sleep {
        args.push("--let-sleep".into());
    }
    if yes {
        args.push("--yes".into());
    }
    // The spec it starts with, as here: its file with its flags over it,
    // or the flags over Link's defaults. A copied agent spec
    // cannot recursively select another VM: inputs were sealed here.
    let spec = supplied(&Settings::new(name), starting)?
        .map(|(mut spec, _)| {
            spec.isolation = Default::default();
            spec.env = None;
            link_spec::print_spec(&spec)
        })
        .transpose()?;
    let sandbox = starting
        .sandbox_file()
        .map(std::fs::read_to_string)
        .transpose()?;
    // A folder of its own there, made new (`mktemp -d`), never one named
    // after the agent, which anyone on the guest could make first.
    let mut staged = None;
    for (flag, text, basename) in [
        ("--spec", spec, "agent.toml"),
        ("--sandbox", sandbox, "sandbox.toml"),
    ] {
        if let Some(text) = text {
            let dir = match &staged {
                Some(dir) => dir,
                None => staged.insert(staging_dir(on)?),
            };
            let dest = format!("{dir}/{basename}");
            let mut copy = link_core::lnk();
            copy.args(["box", "ssh", on, "--"])
                .arg(format!("umask 077; cat > '{dest}'"))
                .stdin(std::process::Stdio::piped());
            let mut child = copy.spawn()?;
            std::io::Write::write_all(
                &mut child.stdin.take().within("the guest spec input")?,
                text.as_bytes(),
            )?;
            anyhow::ensure!(
                child.wait()?.success(),
                "could not copy the agent's inputs into the guest {on}"
            );
            args.extend([flag.into(), dest.into()]);
        }
    }
    Ok(args)
}

/// A new folder for an agent's inputs in the guest `on`, only its user's:
/// `mktemp -d` there, its path read back and checked.
fn staging_dir(on: &str) -> anyhow::Result<String> {
    let made = link_core::lnk()
        .args(["box", "ssh", on, "--"])
        .arg(STAGING)
        .stdin(std::process::Stdio::null())
        .output()?;
    anyhow::ensure!(
        made.status.success(),
        "could not make a folder for the agent's inputs in the guest {on}"
    );
    staged_path(&String::from_utf8_lossy(&made.stdout))
}

/// What makes [`staging_dir`]'s folder in the guest, under [`STAGED`].
const STAGING: &str = "umask 077; mktemp -d /tmp/lnk-agent.XXXXXXXXXX";

/// What every folder [`STAGING`] makes starts with.
const STAGED: &str = "/tmp/lnk-agent.";

/// The folder `said`, what [`STAGING`] printed, if it's one `mktemp`
/// makes: `/tmp/lnk-agent.` and letters and digits, nothing a shell's
/// quotes would end at.
fn staged_path(said: &str) -> anyhow::Result<String> {
    let path = said.trim();
    let plain = path
        .strip_prefix(STAGED)
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric()));
    anyhow::ensure!(plain, "the guest made no folder for the agent's inputs");
    Ok(path.to_string())
}

#[cfg(test)]
mod tests;
