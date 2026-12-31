//! What an uninstall leaves of the agents' part, each in a part of its own.

use std::path::PathBuf;

use link_agent::{moved, settings};

use crate::tilde;

/// Takes the folders that installs agents left Link for work in out of
/// `kept`'s agents, to a part of their own, with what says so.
pub(super) fn keep_lent(kept: &mut link_core::uninstall::Kept) -> anyhow::Result<()> {
    let lent = moved::lent::everywhere()?;
    if lent.is_empty() {
        return Ok(());
    }
    let mut stays = Vec::new();
    let mut said = Vec::new();
    for (name, one) in &lent {
        let at = one.at(name);
        let harness = crate::migrate::name_of(&one.harness);
        said.push(format!("{} ({harness})", tilde(&at)));
        stays.extend([at, settings::records::here_path(name)]);
    }
    stays.sort();
    stays.dedup();
    let about = format!(
        "the files other frameworks' own installs work in since an agent left Link for them: {}. \
         Delete a folder yourself once nothing works in it",
        said.join(", ")
    );
    set_apart(kept, "files-in-use", about, stays)
}

/// Takes the services Link keeps off out of `kept`'s agents, while an agent is
/// elsewhere: one may be that agent's own install, alone or with an agent's
/// here, which would answer here beside it. Which.
pub(super) fn keep_off(kept: &mut link_core::uninstall::Kept) -> anyhow::Result<Vec<PathBuf>> {
    let away = moved::listed()?;
    if away.notes.is_empty() && away.unreadable.is_empty() {
        return Ok(Vec::new());
    }
    let off = link_agent::migrating::stopped_services()?;
    if off.is_empty() {
        return Ok(off);
    }
    let about = format!(
        "services of other frameworks' own installs, off since an agent that may run elsewhere now \
         came from them: {}. To run one again, move its file back to its place in your home folder and log in again",
        off.iter()
            .map(|at| tilde(at))
            .collect::<Vec<_>>()
            .join(", ")
    );
    set_apart(kept, "services-off", about, off.clone())?;
    Ok(off)
}

/// Takes `stays` out of `kept`'s parts, to one of their own that nothing
/// deletes, `name`, which says what it holds, `about`.
fn set_apart(
    kept: &mut link_core::uninstall::Kept,
    name: &str,
    about: String,
    stays: Vec<PathBuf>,
) -> anyhow::Result<()> {
    for part in &mut kept.parts {
        part.paths = moved::lent::but(std::mem::take(&mut part.paths), &stays)?;
        if let Some(secrets) = &mut part.secrets {
            *secrets = moved::lent::but(std::mem::take(secrets), &stays)?;
        }
    }
    kept.parts.push(link_core::uninstall::Part {
        name: name.into(),
        about,
        paths: stays,
        in_use: true,
        ..Default::default()
    });
    Ok(())
}
