//! The agents one harness serves together, as the file of them says.

use link_format::WithinExt;
use link_harness::agent::{Agent, Agents, Folder};
use link_harness::tools;
use link_harness_contract::harness;

/// Each agent's approvals, by its ID, where it has any.
pub(super) type ItsApprovals = Vec<(String, link_interactions::reached::Approvals)>;

/// `agent`'s approvals, from the variables `get` finds.
pub(super) fn approvals(
    agent: &Agent,
    get: impl Fn(&str) -> Option<String>,
) -> anyhow::Result<ItsApprovals> {
    let found = link_interactions::reached::Approvals::of(get, agent.id())?;
    Ok(found
        .map(|found| (agent.id().to_string(), found))
        .into_iter()
        .collect())
}

/// The agents a harness serves, each with its port, and their approvals.
pub(super) type Served = (Agents, Vec<(Agent, u16)>, ItsApprovals);

/// The agents of `file` ([`harness::SharedAgents`]), each with its
/// folders, its tools and its approvals from the environment
/// it would have had on its own, and the port it's answered on.
pub(super) fn shared(file: &std::path::Path) -> anyhow::Result<Served> {
    let read = link_files::saved::parse_json::<harness::SharedAgents>(
        &std::fs::read(file).within(format!("reading {}", file.display()))?,
    )
    .within(format!("reading {}", file.display()))?
    .agents;
    anyhow::ensure!(!read.is_empty(), "{} names no agent", file.display());
    let mut agents = Agents::default();
    let mut served = Vec::new();
    let mut held = Vec::new();
    for one in read {
        let agent = Agent::with_identity(&one.name, &one.id, &one.owner)?;
        anyhow::ensure!(
            served
                .iter()
                .all(|(a, p): &(Agent, u16)| *a != agent && *p != one.port),
            "{} names agent {} or port {} twice",
            file.display(),
            one.name,
            one.port
        );
        let own = one.agent.unwrap_or_else(|| one.files.clone());
        agents.add(
            agent.clone(),
            one.home,
            Folder {
                home: one.files,
                data: one.data.unwrap_or_else(|| own.clone()),
                agent: own,
            },
        );
        held.extend(approvals(&agent, |name| one.env.get(name).cloned())?);
        let servers = tools::from_env(one.env);
        for server in &servers {
            // By name: its address holds the path that is its secret.
            link_harness::note!(
                link_harness::said::Ids::agent(agent.id()) =>
                "{}'s tool {}", one.name, server.name
            );
        }
        agents.allow_tools(&agent, servers);
        served.push((agent, one.port));
    }
    Ok((agents, served, held))
}
