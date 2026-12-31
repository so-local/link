//! What each agent of an install is named under Link.

use link_agent::journal::Journal;
use link_agent::migrated::Record;
use link_agent::migrating::cleaning::{begun_by, brought_by};
use link_agent::migrating::{Agent, Found};
use link_agent::settings::{Settings, check_new_name};
use link_format::{Command, Exit, Name, Product, Report, cmd, sentence};

use super::{leaving, name_of};

/// One agent of an install, as it's named under Link.
pub(super) struct Named {
    pub name: String,
    /// Whether it's under Link already, whatever harness runs it since.
    pub there: bool,
    /// The name it has in the install, where an agent here has that one, so
    /// it's about to come in under another.
    pub taken: Option<String>,
}

/// The agents of `found` as each is named under Link, and the one `named`
/// means alone: one of its others, by its name there or here, or else the
/// install's own, called that. One begun or in already keeps its name.
pub(super) fn of(
    found: &Found,
    named: Option<&str>,
    to: Option<&str>,
) -> Result<(Vec<Named>, Option<usize>), Report> {
    let harness = found.harness.as_str();
    let records = Record::all()?;
    let journals = Journal::of_harness(harness)?;
    let mut known = Vec::new();
    for agent in &found.agents {
        known.push(known_by(agent, harness, &records, &journals)?);
    }
    let is = |at: usize, name: &str| {
        found.agents[at].called(name) || known[at].as_ref().is_some_and(|(here, _)| here == name)
    };
    let other = named.and_then(|name| (1..found.agents.len()).find(|at| is(*at, name)));
    // Asked for by name, one agent comes: another of them, or its own.
    let member = other.or(named.map(|_| 0));
    let members: Vec<&str> = (found.agents.iter())
        .filter_map(|agent| agent.name.as_deref())
        .collect();
    let own = match (named.filter(|_| other.is_none()), &known[0]) {
        (Some(name), Some((own, false)))
            if name != own
                && let Some(begun) = journals.iter().find(|journal| journal.agent == *own) =>
        {
            return Err(leaving::not_in(begun));
        }
        (_, Some((own, _))) => own.as_str(),
        (Some(name), None) => name,
        // The harness's own name, unless another of its agents has it.
        (None, None) if other.is_none() && members.contains(&harness) => {
            return Err(Report::error(sentence!(
                "{} holds an agent named {} too, so its own needs another name.",
                Product::new(name_of(harness)),
                Name::new("agent", harness)
            ))
            .exit(Exit::Usage)
            .next(name_it(harness, to), "name it"));
        }
        (None, None) => harness,
    };
    let mut names: Vec<Named> = Vec::new();
    for (agent, known) in found.agents.iter().zip(&known) {
        let there = known.as_ref().is_some_and(|(_, there)| *there);
        let name = match (known, agent.name.as_deref()) {
            (Some((name, _)), _) => name.clone(),
            (None, None) => own.to_string(),
            (None, Some(native)) => {
                let used = |name: &str| {
                    name == own
                        || (name != native && members.contains(&name))
                        || names.iter().any(|before| before.name == name)
                };
                free(harness, native, used)?
            }
        };
        let native = agent.name.clone().filter(|n| known.is_none() && *n != name);
        names.push(Named {
            name,
            there,
            taken: native,
        });
    }
    Ok((names, member))
}

/// The name agent `agent` of an install has under Link, by its migration,
/// and whether it's there: begun and not finished, or on its way out again,
/// it isn't.
fn known_by(
    agent: &Agent,
    harness: &str,
    records: &[Record],
    journals: &[Journal],
) -> anyhow::Result<Option<(String, bool)>> {
    if let Some(journal) = journals.iter().find(|journal| begun_by(journal, agent)) {
        return Ok(Some((journal.agent.clone(), false)));
    }
    for record in (records.iter()).filter(|r| !r.deleted && brought_by(r, agent)) {
        let there = Settings::path_of(&record.agent).exists();
        let passing = Journal::load(&record.agent)?
            .is_some_and(|journal| journal.through.as_deref() == Some(harness));
        if there || passing {
            return Ok(Some((record.agent.clone(), there)));
        }
    }
    Ok(None)
}

/// A name for the agent `native` of an install of `harness` that no agent
/// here has and isn't `used`: its own, else one that says where it's from.
/// None free, it's its own, which is refused as it's made.
fn free(harness: &str, native: &str, used: impl Fn(&str) -> bool) -> anyhow::Result<String> {
    let from = format!("{harness}-{native}");
    let numbered = (2..100).map(|n| format!("{from}-{n}"));
    for name in [native.to_string(), from.clone()]
        .into_iter()
        .chain(numbered)
    {
        if !used(&name)
            && !Settings::path_of(&name).exists()
            && check_new_name("agents", &name).is_ok()
            && Journal::load(&name)?.is_none()
        {
            return Ok(name);
        }
    }
    Ok(native.to_string())
}

/// The refusal of `agent` as the name of an install's own agent of
/// `harness`, on its way to `to`: an agent here has it.
pub(super) fn another(harness: &str, to: Option<&str>, agent: &str) -> Report {
    Report::error(sentence!(
        "There is an agent named {} here already.",
        Name::new("agent", agent)
    ))
    .exit(Exit::Usage)
    .next(name_it(harness, to), "name another")
}

/// The command that names an install's own agent as it comes in.
pub(super) fn name_it(harness: &str, to: Option<&str>) -> Command {
    let from = harness.to_string();
    match to {
        Some(to) => cmd!(
            "lnk agent migrate --from {} --to {} --agent <name>",
            from,
            to.to_string()
        ),
        None => cmd!("lnk agent migrate --from {} --agent <name>", from),
    }
}
