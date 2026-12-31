//! What a harness's program keeps in its own home (its launcher, its own
//! runtime and packages), which no copy of the agent carries: where a move
//! back writes over the original's place, it comes across from the original,
//! renamed beside, so the program there runs.

use super::*;

/// Brings into `to`, written by this move, each folder and link the harness's
/// state leaves out that the original renamed from there holds: what's there
/// already stays. Nothing for a move that renamed none.
pub(super) fn brought(
    journal: &Journal,
    adapter: &crate::adapter::Adapter,
    to: &Relative,
    home: &Path,
) -> anyhow::Result<()> {
    let renamed = journal.entries.iter().find_map(|e| match &e.step {
        Step::Beside { from, to: beside } if from == to => Some(beside.under(home)),
        _ => None,
    });
    let Some(original) = renamed else {
        return Ok(());
    };
    let own = format!("~/{}/", to.as_str());
    // What the harness keeps to the machine it ran on, as its logs, stays.
    let stays = adapter.contract()?.native.unwrap_or_default().leave;
    for left in adapter.state()?.exclude {
        if let Some(rest) = left.strip_prefix(&own)
            && !stays
                .iter()
                .any(|one| Some(one.as_str()) == left.strip_prefix("~/"))
        {
            let from = original.join(rest);
            let meta = present(from.symlink_metadata())?;
            // A link that leads nowhere brings nothing.
            if meta.as_ref().is_some_and(|m| m.is_symlink()) && present(from.metadata())?.is_none()
            {
                link_format::aside(link_format::Note(link_format::sentence!(
                    "{} is a link that leads nowhere, so it isn't copied.",
                    link_format::Path::new(&from)
                )));
                continue;
            }
            if meta.is_some_and(|m| m.is_dir() || m.is_symlink()) {
                missing(&from, &to.under(home).join(rest))?;
            }
        }
    }
    Ok(())
}

/// `from` copied to `to`, each entry `to` doesn't have yet.
fn missing(from: &Path, to: &Path) -> anyhow::Result<()> {
    let copying = || format!("copying {}", from.display());
    match present(to.symlink_metadata()).within(copying())? {
        None => {
            copying::copy_checked(from, to, &[]).within(copying())?;
        }
        Some(there) if there.is_dir() && from.symlink_metadata()?.is_dir() => {
            for entry in std::fs::read_dir(from).within(copying())? {
                let name = entry.within(copying())?.file_name();
                missing(&from.join(&name), &to.join(&name))?;
            }
        }
        Some(_) => {}
    }
    Ok(())
}
