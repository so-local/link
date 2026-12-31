//! Telling a module it's going, as `lnk module remove` and an upgrade do:
//! what it keeps, what runs it, and what stopping it stopped.

use super::*;

/// What a module told it's going ([`stop_module`]) said: the names of
/// the parts it keeps that are there, and what stopping it stopped, for
/// the user, as the module says it, empty when it says nothing.
pub(crate) struct Stopped {
    pub kept: Vec<String>,
    pub stops: String,
    /// The same, with the command that starts each thing it ran again.
    pub stops_again: String,
}

/// What module `program` keeps (`uninstall --parts --json`), none when it
/// doesn't answer. What it can't list, it says itself.
fn parts(program: &std::path::Path) -> Option<link_core::uninstall::Kept> {
    let output = link_secretive::process::ours(program)
        .args(["uninstall", "--parts", "--json"])
        .stdin(std::process::Stdio::null())
        .output();
    let output =
        link_format::answered_aloud(&format!("ask {} what it keeps", program.display()), output)?;
    match serde_json::from_slice::<link_core::uninstall::Kept>(&output.stdout) {
        Ok(kept) => Some(kept),
        Err(why) => {
            link_format::aside_failed(&format!("read what {} keeps", program.display()), &why);
            None
        }
    }
}

/// What runs module `program` now (`uninstall --parts --json`'s
/// `running`), none when it can't say.
pub(crate) fn running(program: &std::path::Path) -> Option<Vec<link_core::uninstall::Running>> {
    parts(program).map(|kept| kept.running)
}

/// What stopping module `program` stops, as it says it, empty when
/// that's nothing: none when it doesn't answer.
pub(crate) fn stops(program: &std::path::Path) -> Option<String> {
    parts(program).map(|kept| stopping(&kept))
}

/// What `kept`'s module says stopping it stops, with the command that
/// starts each thing it runs now again.
fn stopping(kept: &link_core::uninstall::Kept) -> String {
    let mut said = link_format::clean(&kept.stops);
    let again: Vec<String> = kept
        .running
        .iter()
        .map(|running| format!("lnk {}", link_format::clean(&running.restart.join(" "))))
        .collect();
    if !said.is_empty() && !again.is_empty() {
        said = format!("{said} Start again with: {}.", again.join(", "));
    }
    said
}

/// Tells module `program` it's going (`uninstall`: it stops its
/// services): a module that answers `uninstall`, as one declaring its
/// removal does. One that can't list its parts can't stop, so it's an
/// error, as is one that answers but fails to stop, with what it said.
pub(crate) fn stop_module(program: &std::path::Path) -> anyhow::Result<Stopped> {
    let kept = parts(program).with_context(|| {
        format!(
            "{} didn't list what it keeps (uninstall --parts), so it can't be told to stop",
            program.display()
        )
    })?;
    stop(program, kept)
}

/// [`stop_module`] for a module from outside Link, which may not answer
/// `uninstall`: one that doesn't keeps nothing and runs nothing the core
/// knows of.
pub(crate) fn stop_outside(program: &std::path::Path) -> anyhow::Result<Stopped> {
    match parts(program) {
        Some(kept) => stop(program, kept),
        None => Ok(Stopped {
            kept: Vec::new(),
            stops: String::new(),
            stops_again: String::new(),
        }),
    }
}

fn stop(program: &std::path::Path, kept: link_core::uninstall::Kept) -> anyhow::Result<Stopped> {
    let output = link_core::answers::Said::shipped()
        .output(
            link_secretive::process::ours(program)
                .arg("uninstall")
                .stdin(std::process::Stdio::null()),
        )
        .within(format!("running {}", program.display()))?;
    if !output.status.success() {
        bail!(
            "{} uninstall failed: {}",
            program.display(),
            link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
        );
    }
    let stops_again = stopping(&kept);
    Ok(Stopped {
        kept: kept
            .parts
            .into_iter()
            .filter(|p| p.paths.iter().any(|p| p.symlink_metadata().is_ok()))
            .map(|p| link_format::clean(&p.name))
            .collect(),
        stops: link_format::clean(&kept.stops),
        stops_again,
    })
}
