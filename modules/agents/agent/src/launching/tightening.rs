//! What a start makes its owner's alone again before it runs.

use link_agent::settings::{self, Settings};
use link_format::{Path, Report, cmd, prose, sentence};

/// Folders of Link's an earlier umask left open to a group of the person's
/// alone are tightened before anything reads them by strict trust.
pub(super) fn tighten_own(settings: &Settings, name: &str) -> Result<(), Report> {
    #[cfg(unix)]
    {
        // The home of a shared harness is its owner's, not one agent's.
        let shared = settings::shared_harness_of(&settings.owner()?).join("home");
        let homes = [settings.box_of(name), shared];
        let hidden = link_files::try_installation_dir()?;
        link_files::tighten::own(&hidden, &homes).map_err(|err| {
            match err.downcast_ref::<link_files::tighten::Shared>() {
                Some(shared) => Report::error(sentence!(
                    "{} can be written by others than you.",
                    Path::new(&shared.path)
                ))
                .why(prose!(
                    "Link trusts only what you alone can write. Check what's in it, then take that away."
                ))
                .next(
                    cmd!("chmod -R go-w {}", Path::new(&hidden)),
                    "keep it to yourself",
                ),
                None => Report::from(err),
            }
        })?;
    }
    Ok(())
}
