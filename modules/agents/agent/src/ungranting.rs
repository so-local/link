//! A tool taken away with `lnk sandbox tool remove`, and what granted it:
//! each agent's own grants and each harness's stop naming it, so another
//! tool added under that name later starts with none.

use link_agent::grants::{self, Grants};
use link_agent::sandbox_file;
use link_agent::settings::{self, Settings};
use link_format::{WithinExt, clean};
use link_sandbox_client::Spec;
use link_sandbox_client::grants::Ungranted;
use link_sandbox_contract::spec::Tools;

/// Takes tool `name` from every agent and harness here it was granted:
/// who had it, and each that couldn't be read or changed. Read before
/// anything is locked, so one that never named it, as none names a tool
/// Link keeps for one agent, is waited for by no one.
pub(crate) fn tool_removed(name: &str) -> anyhow::Result<Ungranted> {
    let tool = Spec {
        tools: Some(Tools {
            names: Some(vec![name.to_string()]),
            ..Tools::default()
        }),
        ..Spec::default()
    };
    let mut took = Ungranted::default();
    let mut note = |whose: String, taken: anyhow::Result<bool>| match taken {
        Ok(true) => took.from.push(whose),
        Ok(false) => {}
        Err(err) => took.stays.push(format!(
            "The grants of {whose} couldn't be changed: {}",
            clean(&format!("{err:#}"))
        )),
    };
    let (agents, unreadable) = settings::names_and_unreadable()?;
    for agent in agents {
        note(format!("agent {agent}"), from_agent(&agent, &tool));
    }
    for harness in harnesses()? {
        note(format!("harness {harness}"), from_harness(&harness, &tool));
    }
    for err in unreadable {
        took.stays.push(format!(
            "An agent's grants couldn't be read: {}",
            clean(&format!("{err:#}"))
        ));
    }
    Ok(took)
}

/// Takes `tool` from agent `agent`'s own grants; whether it had it.
fn from_agent(agent: &str, tool: &Spec) -> anyhow::Result<bool> {
    let kept = sandbox_file::load(agent)?.spec;
    if kept.without(tool) == kept {
        return Ok(false);
    }
    let mut settings = Settings::load_without_secrets(agent)?;
    let (had, _) = settings.regrant(true, |read| {
        let mut sandbox = read?;
        let less = sandbox.spec.without(tool);
        let had = less != sandbox.spec;
        sandbox.spec = less;
        anyhow::Ok((had.then_some(sandbox), had))
    })?;
    Ok(had)
}

/// Takes `tool` from what harness `harness` asked for and was allowed;
/// whether it had it. The need stays answered, so it isn't asked again.
fn from_harness(harness: &str, tool: &Spec) -> anyhow::Result<bool> {
    let kept = Grants::load(harness)?.spec;
    if kept.without(tool) == kept {
        return Ok(false);
    }
    Grants::change(harness, &crate::granting::running_on(harness)?, |read| {
        let mut grants = read?;
        let less = grants.spec.without(tool);
        let had = less != grants.spec;
        if had {
            grants.asked = grants.asked.join(tool);
            grants.spec = less;
        }
        anyhow::Ok((had.then_some(grants), had))
    })
}

/// Each harness with grants of its own here, by name.
fn harnesses() -> anyhow::Result<Vec<String>> {
    let dir = grants::dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).within(format!("reading {}", dir.display())),
    };
    let mut names = Vec::new();
    for entry in entries {
        let file = entry
            .within(format!("reading {}", dir.display()))?
            .file_name();
        if let Some(name) = file.to_str().and_then(|file| file.strip_suffix(".toml")) {
            names.push(name.to_string());
        }
    }
    names.sort();
    Ok(names)
}
