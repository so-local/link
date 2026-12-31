//! The agents' services this machine holds, told by what's kept of each
//! rather than by its agent: an agent whose identity here is gone or can't
//! be read has no other way to say which are its own.

use std::path::Path;

use link_format::WithinExt;

/// What each agent's services' names start with here, before its key.
const STARTS: &[&str] = match cfg!(target_os = "macos") {
    true => &["link.agent.", "link.bridge."],
    false => &["lnk-agent-", "lnk-bridge-", "lnk-boot-"],
};

/// One of the agents' services kept here.
struct Held {
    service: String,
    /// What its agent's services are keyed by.
    key: String,
    /// Where it logs, if what's kept of it says.
    log: Option<std::path::PathBuf>,
}

fn held() -> anyhow::Result<Vec<Held>> {
    let mut held = Vec::new();
    for start in STARTS {
        for (service, log) in link_service::kept(start)? {
            let key = service.trim_start_matches(start);
            let key = key.trim_end_matches(".service").to_string();
            if crate::settings::is_key(&key) {
                held.push(Held { service, key, log });
            }
        }
    }
    Ok(held)
}

/// The ID agent `name`'s services here are named by, told by where they
/// log; none where it has none here.
pub fn id_of(name: &str) -> anyhow::Result<Option<String>> {
    let logs = link_files::layout::AgentData::Logs.at(&link_files::try_installation_dir()?, name);
    let own = |held: &Held| held.log.as_ref().is_some_and(|log| log.starts_with(&logs));
    let ids = held()?.into_iter().filter(own).map(|held| held.key);
    Ok(ids.into_iter().find(|key| key != name))
}

/// An error where agent `name`'s services here can't be told: its identity
/// says no ID, and neither does what's kept of them. Its name is never
/// taken for its ID, or all of it would be said to be stopped while it runs.
pub(super) fn known(name: &str) -> anyhow::Result<()> {
    let unsaid = match crate::settings::records::id_here(name) {
        Ok(Some(_)) => return Ok(()),
        Ok(None) => anyhow::anyhow!("its identity here is gone"),
        Err(why) => why,
    };
    let unsure = || format!("finding what runs of {name}: {unsaid:#}");
    let held = held().within(unsure())?;
    if let Some(held) = held.iter().find(|held| held.log.is_none()) {
        anyhow::bail!("{}, and {} may be its own", unsure(), held.service);
    }
    Ok(())
}

/// Stops each of the agents' services this installation still has here,
/// whichever agent it was of: each error, once every one was tried.
pub fn stop_every() -> anyhow::Result<()> {
    let root = link_files::try_installation_dir()?;
    let ours = |log: &Path| log.starts_with(&root);
    let left = held()?
        .into_iter()
        .filter(|held| held.log.as_deref().is_none_or(ours));
    super::all(left.map(|held| {
        link_service::stop(&held.service, &held.service)
            .within(format!("stopping {}", held.service))
    }))
}
