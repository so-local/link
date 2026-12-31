//! A command that stops what it runs in: an agent's tool that restarts its
//! own agent, or upgrades Link, would be ended halfway by the stop it
//! asked for, and leave the agent stopped. Link's program runs the command
//! again apart, where that stop never reaches it, and this one says what
//! that one did, if it's still there to.

use std::{
    io::{Read, Seek, Write},
    path::Path,
    time::{Duration, Instant},
};

use anyhow::Context;
use link_format::streams::{Stream, passed};

use super::{Apart, in_a_service};

/// Link's program around whatever an agent runs outside a sandbox: its
/// proxy, the bridge its tools are called on and a shared tool's hub.
const AROUND: &str = "lnk-sandbox";

/// The variable that says the owner's network, as `LNK_OWNER_NETWORK` does
/// to Link's own programs, to one an agent runs outside a sandbox: its own
/// proxy variables name its run's proxy, which a command run [`again`]
/// outlives.
pub const NETWORK_AROUND: &str = "LNK_NETWORK_AROUND";

/// The owner's network, said to Link's own programs.
const OWNER_NETWORK: &str = "LNK_OWNER_NETWORK";

/// How long one started apart waits to be written down as that.
const KEPT: Duration = Duration::from_secs(5);

/// Runs this same command again apart from the run it's in, given this
/// one's input, and waits for it: its exit code, once all it said is said
/// here. None where this is that one, or no run of Link's is around it,
/// and the caller goes on.
///
/// What it says is kept in `<program>-apart.out` and `.err` of Link's logs
/// too, for when the stop has ended this process.
pub fn again() -> anyhow::Result<Option<i32>> {
    match inside()? {
        true => again_without(None).map(Some),
        false => Ok(None),
    }
}

/// [`again`] for a caller [`inside`] a run, whose command there has no
/// `flag`, one with no value.
#[expect(
    clippy::disallowed_methods,
    reason = "the very words this was started with, given again"
)]
pub fn again_without(flag: Option<&str>) -> anyhow::Result<i32> {
    let program = link_secretive::process::program().context("finding this program")?;
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    let logs = link_files::layout::Hidden::Logs.try_path()?;
    let mut said = kept(&logs, &format!("{name}-apart.out"))?;
    let mut failed = kept(&logs, &format!("{name}-apart.err"))?;
    let mut command = link_secretive::process::ours(&program);
    outside(&mut command)?;
    command
        .args(but(std::env::args_os().skip(1), flag))
        .stdout(said.try_clone()?)
        .stderr(failed.try_clone()?);
    let ended = super::spawn(&mut command)?
        .wait()
        .context("waiting for the command, started apart")?;
    say(&mut said, Stream::Out)?;
    say(&mut failed, Stream::Err)?;
    Ok(ended.code().unwrap_or(1))
}

/// `words` but for `flag`, which after `--` is no flag.
fn but(
    words: impl Iterator<Item = std::ffi::OsString>,
    flag: Option<&str>,
) -> impl Iterator<Item = std::ffi::OsString> {
    let mut flags = true;
    words.filter(move |word| {
        flags &= word != "--";
        !flags || flag.is_none_or(|flag| word != flag)
    })
}

/// Whether this process is in a run of Link's, whose stop would end it:
/// one an agent's own tool started, and not apart from it.
pub fn inside() -> anyhow::Result<bool> {
    Ok(around()? && !is_apart()?)
}

/// Gives `command` this process's variables as a person's terminal has
/// them: none of the run it's in but Link's own, and the owner's network in
/// place of its run's proxy, which ends with the run.
fn outside(command: &mut std::process::Command) -> anyhow::Result<()> {
    for (name, _) in link_secretive::process::environment() {
        let kept = name.to_str().is_some_and(|name| {
            crate::service::handed_on(name) || matches!(name, "USER" | "LOGNAME" | "SHELL")
        });
        if !kept {
            command.env_remove(name);
        }
    }
    let told = std::env::var(OWNER_NETWORK).or_else(|_| std::env::var(NETWORK_AROUND));
    let network = match told {
        Ok(told) => Some(told),
        // A run told of none still has its service's, kept with its job.
        Err(_) => crate::service::given_around(&parents()?, OWNER_NETWORK)
            .context("finding the network around this run")?,
    };
    let network = network.unwrap_or_else(|| {
        link_format::daemon::warn!("the network around this run isn't known: none is used");
        "{}".to_string()
    });
    let each: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&network).context("reading the network around this run")?;
    command
        .envs(each)
        .env(OWNER_NETWORK, network)
        .env_remove(NETWORK_AROUND);
    Ok(())
}

/// A new file `name` in `logs`, only this user's, in place of the last.
fn kept(logs: &Path, name: &str) -> anyhow::Result<std::fs::File> {
    let path = logs.join(name);
    link_files::write_private(&path, b"").with_context(|| format!("writing {}", path.display()))?;
    std::fs::OpenOptions::new()
        .read(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))
}

/// Says all that `file` holds on this process's `stream`.
fn say(file: &mut std::fs::File, stream: Stream) -> anyhow::Result<()> {
    let mut all = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut all)?;
    let mut to = passed(stream);
    to.write_all(&all)?;
    to.flush()?;
    Ok(())
}

/// Whether this process was started apart from a run of Link's, as one an
/// agent's own tool gave is, run again: asked after waiting a moment for
/// whoever started it to have written that down. An error where it's still
/// in the service of a run, whose stop would end it.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a record another process writes"
)]
pub fn is_apart() -> anyhow::Result<bool> {
    let me = std::process::id();
    if super::session(me) != Some(me) {
        return Ok(false);
    }
    let started = Instant::now();
    loop {
        let kept = Apart::here()?.is_this();
        if kept && !in_a_service(me)? {
            return Ok(true);
        }
        if started.elapsed() > KEPT {
            anyhow::ensure!(
                !kept,
                "this runs in a service its own command would stop, and systemd didn't move it out"
            );
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether [`AROUND`] is what started this process, or what started that.
fn around() -> anyhow::Result<bool> {
    for parent in parents()? {
        if name(parent)?.is_some_and(|name| name == AROUND) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What started this process, what started that, and so on, but for the
/// system's first.
fn parents() -> anyhow::Result<Vec<u32>> {
    let of: std::collections::BTreeMap<u32, u32> = crate::processes()?.into_iter().collect();
    let mut parents = Vec::new();
    let mut at = std::process::id();
    while let Some(&parent) = of.get(&at).filter(|&&parent| parent > 1) {
        parents.push(parent);
        at = parent;
    }
    Ok(parents)
}

/// The name of the program process `pid` runs; none once it's gone.
fn name(pid: u32) -> anyhow::Result<Option<String>> {
    if cfg!(target_os = "linux") {
        return match std::fs::read_to_string(format!("/proc/{pid}/comm")) {
            Ok(name) => Ok(Some(name.trim_end().to_string())),
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(why) if why.raw_os_error() == Some(libc::ESRCH) => Ok(None),
            Err(why) => Err(why).with_context(|| format!("reading process {pid}'s name")),
        };
    }
    let output = link_secretive::process::command("/bin/ps")
        .args(["-o", "comm=", "-p", &pid.to_string()])
        .output()
        .context("running ps")?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let name = Path::new(&path).file_name();
    Ok(name.map(|name| name.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_is_left_out_but_never_a_word_after_the_flags() {
        let words = |line: &str| line.split(' ').map(Into::into).collect::<Vec<_>>();
        let left =
            |flag| but(words("start -a b --go -- --go").into_iter(), flag).collect::<Vec<_>>();
        assert_eq!(left(Some("--go")), words("start -a b -- --go"));
        assert_eq!(left(None), words("start -a b --go -- --go"));
    }
}
