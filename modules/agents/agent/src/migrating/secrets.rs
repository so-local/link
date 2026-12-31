//! The secrets of an install brought in: read where they were, and where
//! its copy keeps them.

use super::*;
use link_harness_contract::harness::traces::Sent;

/// Secret `name` of the install's, read where it was.
pub(super) fn secret_of(
    journal: &Journal,
    home: &Path,
    name: &str,
) -> anyhow::Result<link_secretive::Secret> {
    let (env, stored) = secrets_of(journal, home)?;
    env.into_iter()
        .chain(stored)
        .find(|(n, _)| n == name)
        .map(|(_, v)| v)
        .within(format!("{name} isn't in the install's secrets anymore"))
}

/// The value of `name` that is the model key ([`super::variables::model_value`]).
pub(super) fn model_key_of(
    journal: &Journal,
    home: &Path,
    name: &str,
) -> anyhow::Result<link_secretive::Secret> {
    let Held { env, stored, sent } = held(journal, home)?;
    let value = super::variables::model_value(name, &env, &stored, &sent);
    let value = value.within(format!(
        "{name}'s model key isn't in the install's secrets anymore"
    ))?;
    Ok(value.expose_owned().into())
}

/// Each secrets file of the agent's copy, in its harness home
/// `harness_home`: where a copy of `journal`'s put the install's.
pub(super) fn secrets_files(
    journal: &Journal,
    home: &Path,
    adapter: &crate::adapter::Adapter,
    harness_home: &Path,
) -> Vec<PathBuf> {
    let uid = link_service::user_id().unwrap_or_default();
    adapter
        .traces()
        .iter()
        .filter(|trace| trace.kind == Kind::Secrets)
        .filter_map(|trace| {
            let own = trace.at(home, &uid);
            journal.entries.iter().find_map(|e| match &e.step {
                Step::Copy { to, .. } => {
                    let rest = own.strip_prefix(to.under(home)).ok()?;
                    Some(to.under(harness_home).join(rest))
                }
                _ => None,
            })
        })
        .filter(|copy| copy.exists())
        .collect()
}

/// Leaves `.env`-style file `path` its assignments alone, readable only by
/// this user.
pub(super) fn keep_assignments(path: &Path) -> anyhow::Result<()> {
    let text = link_secretive::Secret::new(std::fs::read_to_string(path)?);
    let kept = link_harness_contract::env_file::assignments_only(text.expose());
    link_files::write_private(path, kept.as_bytes())?;
    Ok(())
}

/// Named secrets of an install.
pub type Secrets = Vec<(String, link_secretive::Secret)>;

/// What the agent's install holds, read where it was: every secrets file's
/// variables, those its harness's own store keeps, and where it sends them.
pub(super) struct Held {
    env: Secrets,
    stored: Secrets,
    sent: Vec<Sent>,
}

/// [`held`]'s secrets: the secrets files', then the store's.
pub(super) fn secrets_of(journal: &Journal, home: &Path) -> anyhow::Result<(Secrets, Secrets)> {
    held(journal, home).map(|held| (held.env, held.stored))
}

fn held(journal: &Journal, home: &Path) -> anyhow::Result<Held> {
    let adapter = crate::adapter::Adapter::find(&journal.harness)?;
    let uid = link_service::user_id().unwrap_or_default();
    let mut all = Vec::new();
    for trace in adapter.traces().iter().filter(|t| t.kind == Kind::Secrets) {
        // Where this agent's are: in the folder its home was copied from
        // (a profile's), else where the install's own are.
        let own = trace.at(home, &uid);
        let path = journal
            .entries
            .iter()
            .filter_map(|e| match &e.step {
                Step::Copy { from, to, .. } => {
                    let rest = own.strip_prefix(to.under(home)).ok()?;
                    Some(from.under(home).join(rest))
                }
                _ => None,
            })
            .next()
            .unwrap_or(own);
        if path.exists() {
            all.extend(env_file(&path)?);
        }
    }
    // Then those its own store keeps, in the home its copy came from.
    let (mut stored, mut sent) = (Vec::new(), Vec::new());
    for trace in adapter.traces().iter().filter(|t| t.kind == Kind::Home) {
        let own = trace.at(home, &uid);
        let path = journal
            .entries
            .iter()
            .find_map(|e| match &e.step {
                Step::Copy { from, to, .. } if own == to.under(home) => Some(from.under(home)),
                _ => None,
            })
            .unwrap_or(own);
        if path.exists() {
            let (keys, to) = adapter.stored(&path)?;
            stored.extend(keys);
            sent.extend(to);
        }
    }
    Ok(Held {
        env: all,
        stored,
        sent,
    })
}
