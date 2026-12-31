//! A team this computer moved whole to one of your boxes, reached from
//! here: `lnk agent team list` lists it with its box, `show`, `start`,
//! `stop` and the team's chat go to the box through `lnk box run`, and
//! what would change it here is refused, naming the same command run on
//! the box. Its record is [`link_agent::box_teams`].
use super::*;
use crate::box_chats::{self, There};
use link_agent::box_teams::{self, BoxTeam};

/// The team on a box `command` names, unless a team of that name is kept
/// here or a cloud is named.
fn named(command: &cli::Command) -> anyhow::Result<Option<(String, BoxTeam)>> {
    use cli::Command as C;
    let team = match command {
        C::TeamStart(a) if a.cloud.is_none() => a.team.as_str(),
        C::TeamStop(a) if a.cloud.is_none() => a.team.as_str(),
        C::TeamShow(a) if a.cloud.is_none() => a.team.as_str(),
        C::TeamRemove(a) if a.cloud.is_none() => a.team.as_str(),
        C::TeamDelete(a) if a.cloud.is_none() => a.team.as_str(),
        C::TeamCreate(a) if a.cloud.is_none() => match a.team.as_deref() {
            Some(team) => team,
            None => return Ok(None),
        },
        C::TeamAdd(a) => a.team.as_str(),
        C::TeamMemoryStart(a) => a.team.as_str(),
        C::TeamMemoryStop(a) => a.team.as_str(),
        C::ChatSend(a) if a.cloud.is_none() => match a.team.as_deref() {
            Some(team) => team,
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    if team.contains('@') || settings::team_path(team).exists() {
        return Ok(None);
    }
    box_teams::named(team)
}

/// `command`, about a team on one of your boxes: done there, or refused
/// here. None for any other command.
pub(super) fn run(out: &mut Out, command: &cli::Command) -> Result<Option<Done>, Report> {
    use cli::Command as C;
    // A move of it that ended without a word says first where it is.
    if let C::TeamStart(a) = command {
        crate::moving::teams::recover_named(out, &a.team, crate::moving::journal::Ending::Start)?;
    }
    let Some((_, away)) = named(command)? else {
        return Ok(None);
    };
    let team = away.name.as_str();
    let (mut message, mut to) = (None, None);
    let args: Vec<String> = match command {
        C::TeamShow(a) => {
            let mut args = vec!["team".into(), "show".into(), team.into()];
            if let Some(member) = &a.member {
                args.extend(["--member".into(), member.clone()]);
            }
            if a.json {
                args.push("--json".into());
            }
            args
        }
        C::TeamStart(_) => vec!["team".into(), "start".into(), team.into()],
        C::TeamStop(_) => vec!["team".into(), "stop".into(), team.into()],
        C::ChatSend(a) => {
            let chat = cli::Chat::team(a);
            let mut args = chat.args();
            args.extend(["--team".into(), team.into()]);
            if let Some(member) = &a.member {
                args.extend(["--member".into(), member.clone()]);
            }
            message = box_chats::message(&chat)?;
            to = Some(member_of(&away, a.member.as_deref())?);
            args
        }
        C::TeamCreate(_) => {
            return Err(Report::error(sentence!(
                "{} is on {}, so no other team takes its name here.",
                Name::new("team", team),
                Name::new("box", &away.box_name)
            ))
            .exit(Exit::Usage)
            .next(
                cmd!("lnk agent team move {} --here", Name::new("team", team)),
                "bring it back",
            ));
        }
        _ => return Err(changed_there(command, team, &away.box_name)),
    };
    moving_reach(&away.box_name)?;
    out.hand_over();
    let mut there = box_chats::command(&away.box_name, &args);
    let status = match &to {
        Some(agent) => {
            let to = There {
                box_name: &away.box_name,
                agent,
                named: format!("{agent}@{}", away.box_name),
            };
            box_chats::run(there, &to, message.as_deref())?
        }
        None => there.status().within("running lnk box run")?,
    };
    Ok(Some(Done::passed(status.code().unwrap_or(1))))
}

/// The agent a message to `team` goes to: its member `named`, else its
/// lead. One the file here doesn't have goes by the name given, which its
/// box refuses or knows.
fn member_of(team: &BoxTeam, named: Option<&str>) -> anyhow::Result<String> {
    let file = link_agent_spec::parse_team(&team.file)?;
    let named = named.map(str::to_string).or(file.lead);
    let named = named.unwrap_or_else(|| team.name.clone());
    let agent = file
        .members
        .get(&named)
        .and_then(|m| team.members.get(&m.id));
    Ok(agent.cloned().unwrap_or(named))
}

/// Box `box_name` answers, or what to say: stopped, it names `lnk box
/// start`, and nothing is sent.
fn moving_reach(box_name: &str) -> Result<(), Report> {
    crate::moving::machines::reach(box_name)
        .map_err(|err| crate::moving::teams::box_stopped(box_name, err))
}

/// `command`, changing team `team`, which is on box `box_name`: refused
/// here, naming the same command run there.
fn changed_there(command: &cli::Command, team: &str, box_name: &str) -> Report {
    use cli::Command as C;
    let typed: Vec<String> = match command {
        C::TeamRemove(a) => vec![
            "team".into(),
            "remove".into(),
            team.into(),
            "--member".into(),
            a.member.clone(),
        ],
        C::TeamAdd(a) => vec![
            "team".into(),
            "add".into(),
            team.into(),
            "--member".into(),
            a.member.clone(),
        ],
        C::TeamDelete(_) => vec!["team".into(), "delete".into(), team.into()],
        C::TeamMemoryStart(_) => vec!["team-memory".into(), "start".into(), team.into()],
        C::TeamMemoryStop(_) => vec!["team-memory".into(), "stop".into(), team.into()],
        _ => vec!["team".into(), "show".into(), team.into()],
    };
    let there = link_format::Command::typed(
        ["lnk", "box", "run", box_name, "--", "agent"]
            .into_iter()
            .map(String::from)
            .chain(typed),
    );
    Report::error(sentence!(
        "{} is on {}, which keeps it while it's there.",
        Name::new("team", team),
        Name::new("box", box_name)
    ))
    .why(prose!(
        "Change it there, or bring the whole team back first."
    ))
    .exit(Exit::Usage)
    .next(there, "change it on its box")
    .next(
        cmd!("lnk agent team move {} --here", Name::new("team", team)),
        "bring it back",
    )
}

/// Each team on one of your boxes, for `lnk agent team list`: its members
/// as the box lists them, or as they left when it doesn't answer; shown,
/// or with `--json` returned.
pub(super) fn listed(out: &mut Out, json: bool) -> Result<Vec<serde_json::Value>, Report> {
    let away = box_teams::Away::load()?;
    let mut listed = Vec::new();
    if away.teams.is_empty() {
        return Ok(listed);
    }
    let mut table = Table::new(
        ["Team", "Box", "Members", "Box answers"],
        sentence!("No teams on your boxes."),
    );
    for (id, team) in &away.teams {
        let there = members_there(&team.box_name, &team.name);
        let answering = there.is_some();
        let members = there.unwrap_or_else(|| {
            link_agent_spec::parse_team(&team.file)
                .map(|t| t.members.keys().cloned().collect())
                .unwrap_or_default()
        });
        if json {
            listed.push(serde_json::json!({
                "name": team.name,
                "resource": link_agent_team::resource(id),
                "box": team.box_name,
                "members": members,
                "answering": answering,
            }));
        }
        table.row([
            Name::new("team", &team.name).into(),
            Name::new("box", &team.box_name).into(),
            Value::from(members.len() as u64),
            Value::from(if answering { "yes" } else { "no" }),
        ]);
    }
    if !json {
        out.block(table);
    }
    Ok(listed)
}

/// Team `team`'s members, by their names in it, as box `box_name` lists
/// them now; none when it doesn't answer.
fn members_there(box_name: &str, team: &str) -> Option<Vec<String>> {
    let listed: serde_json::Value = crate::answered::json_of(
        link_core::lnk()
            .args([
                "box", "run", box_name, "--", "agent", "team", "list", "--json",
            ])
            .stdin(std::process::Stdio::null()),
        "lnk box run agent team list",
    )?;
    listed["teams"]
        .as_array()?
        .iter()
        .find(|entry| entry["name"].as_str() == Some(team))
        .map(|entry| {
            entry["members"]
                .as_array()
                .map(|members| {
                    members
                        .iter()
                        .filter_map(|m| m["name"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        })
}
