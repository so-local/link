//! A team's members shown: `lnk agent team list` and `show`, as tables
//! or as `--json`, in the team's order.

use super::*;

/// `lnk agent team list [--json]`: this machine's teams, shown, or with
/// `--json` returned, for the one reply that lists every team.
pub(super) fn list(out: &mut Out, json: bool) -> Result<(Done, Vec<serde_json::Value>), Report> {
    let teams = settings::teams()?;
    // Every agent's ID read once, and every member's service asked at
    // once, however many teams and members.
    let ids = by_id()?;
    let members: Vec<String> = teams
        .iter()
        .flat_map(|team| names_of(team, &ids))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let running: BTreeSet<String> = members
        .iter()
        .zip(service::running_anywhere_each(&members))
        .filter(|(_, running)| *running)
        .map(|(name, _)| name.clone())
        .collect();
    if json {
        let listed = teams
            .iter()
            .map(|team| team_json(team, &ids, &running))
            .collect();
        return Ok((Done::shown(), listed));
    }
    if teams.is_empty() {
        out.block(Note(sentence!("There are no teams.")));
        return Ok((
            Done::shown().next(
                cmd!("lnk agent team create <team> --with <a> --with <b>"),
                "make one",
            ),
            Vec::new(),
        ));
    }
    for team in &teams {
        team_blocks(out, team, &ids, &running, None)?;
    }
    Ok((Done::shown(), Vec::new()))
}

/// `lnk agent team show <team>`: the team, or with `--member` one of its
/// members, as typed blocks (`--json`): the diagnosis of a `member`.
pub(super) fn show(out: &mut Out, team: &str, member: Option<&str>) -> Result<Done, Report> {
    let teams = settings::teams()?;
    let Some(found) = teams.iter().find(|t| t.name == team) else {
        return Err(Report::error(sentence!(
            "There is no team {} here.",
            Name::new("team", team)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent team list"), "see them"));
    };
    if let Some(member) = member
        && !found.members.contains_key(member)
    {
        return Err(Report::error(sentence!(
            "{} has no member {}.",
            Name::new("team", team),
            Name::new("member", member)
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent team list"), "see the members"));
    }
    let ids = by_id()?;
    let names = names_of(found, &ids);
    let running: BTreeSet<String> = names
        .iter()
        .zip(service::running_anywhere_each(&names))
        .filter(|(_, running)| *running)
        .map(|(name, _)| name.clone())
        .collect();
    team_blocks(out, found, &ids, &running, member)?;
    Ok(Done::shown().next(cmd!("lnk agent team list"), "see every team"))
}

/// `team`'s members as a table (only `only`, if named) under its
/// heading, in the team's order, its lead first.
pub(super) fn team_blocks(
    out: &mut Out,
    team: &Team,
    ids: &HashMap<String, String>,
    running: &BTreeSet<String>,
    only: Option<&str>,
) -> Result<(), Report> {
    let mut table = Table::new(
        ["Member", "Agent", "Purpose", "State", "Reach", "Lead"],
        sentence!("No one is on it yet."),
    );
    for (member, entry) in in_order(team)?
        .into_iter()
        .filter(|(m, _)| only.is_none_or(|o| o == m.as_str()))
    {
        let agent = ids.get(&entry.id).cloned();
        let running = agent.as_ref().is_some_and(|a| running.contains(a));
        let reach = agent
            .as_deref()
            .and_then(|a| sandbox_file::of(a).spec.teams.get(&team.name).cloned())
            .map(|grant| reach(&grant))
            .unwrap_or_else(|| "none of the folder".into());
        table.row([
            Name::new("member", member).into(),
            match &agent {
                Some(agent) if agent != member => Name::new("agent", agent).into(),
                Some(_) => Value::from(""),
                None => Value::from(format!("agent {}", entry.id)),
            },
            Value::from(entry.purpose.clone().unwrap_or_default()),
            match (&agent, running) {
                (None, _) => Member::Away.into(),
                (Some(_), true) => Member::Running.into(),
                (Some(_), false) => Member::Stopped.into(),
            },
            Value::from(reach),
            Value::from(if team.lead.as_ref() == Some(member) {
                "yes"
            } else {
                ""
            }),
        ]);
    }
    let name = Name::new("team", &team.name);
    let heading = match &team.shared {
        Some(shared) => phrase!("{}, sharing {}", &name, Where::new(shared)),
        None => phrase!("{}", &name),
    };
    out.block(Section::new(heading).with(table));
    Ok(())
}

/// `team`'s members, each by its name on it, in the team's order, its
/// lead first ([`link_agent::team_members`]).
pub(super) fn in_order(
    team: &Team,
) -> anyhow::Result<Vec<(&String, &link_agent_team::Member<link_agent_spec::Spec>)>> {
    let order =
        link_agent::team_members::here(&team.name, team.lead.as_deref(), team.members.keys())?;
    Ok(order
        .iter()
        .filter_map(|name| team.members.get_key_value(name))
        .collect())
}

/// A team as `list --json` prints it, its members found in `ids`
/// ([`by_id`]), those `running` running.
pub(super) fn team_json(
    team: &Team,
    ids: &HashMap<String, String>,
    running: &BTreeSet<String>,
) -> serde_json::Value {
    let members: Vec<serde_json::Value> = team
        .members
        .iter()
        .map(|(member, entry)| {
            let agent = ids.get(&entry.id).cloned();
            let grant = agent
                .as_deref()
                .and_then(|a| sandbox_file::of(a).spec.teams.get(&team.name).cloned());
            serde_json::json!({
                "name": member,
                "workload": link_agent::settings::ids::written(&entry.id),
                "agent": agent,
                "purpose": entry.purpose,
                "running": agent.as_ref().is_some_and(|a| running.contains(a)),
                "write": grant.as_ref().map(|g| g.write.clone()).unwrap_or_default(),
                "read": grant.map(|g| g.read).unwrap_or_default(),
            })
        })
        .collect();
    serde_json::json!({
        "name": team.name,
        "resource": link_agent_team::resource(&team.id),
        "lead": team.lead,
        "shared": team.shared,
        "members": members,
        "memory": crate::memory::team_tool(team),
    })
}

/// What `grant` reaches, in words.
pub(super) fn reach(grant: &TeamFolders) -> String {
    let names = |names: &[String]| {
        names
            .iter()
            .map(|n| match n.as_str() {
                WHOLE => "all of it".to_string(),
                n => format!("{n}/"),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (grant.write.is_empty(), grant.read.is_empty()) {
        (true, true) => "none of the folder".into(),
        (false, true) => format!("writes {}", names(&grant.write)),
        (true, false) => format!("reads {}", names(&grant.read)),
        (false, false) => format!(
            "writes {}, reads {}",
            names(&grant.write),
            names(&grant.read)
        ),
    }
}
