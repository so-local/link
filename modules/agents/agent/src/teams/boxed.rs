//! A team this computer moved whole to one of your boxes, reached from
//! here: `lnk agent team list` lists it with its box, `show`, `start`,
//! `stop` and the team's chat go to the box through `lnk box run`, and
//! what would change it here is refused, naming the same command run on
//! the box. Its record is [`link_agent::box_teams`].
use super::*;
use link_agent::box_teams::{self, BoxTeam};
use std::io::Write;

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
    let Some((_, away)) = named(command)? else {
        return Ok(None);
    };
    let team = away.name.as_str();
    let mut message = None;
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
            if chat.piped() {
                message = chat.message();
            }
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
    let mut there = link_core::lnk();
    there
        .args(["box", "run", &away.box_name, "--", "agent"])
        .args(&args);
    if message.is_some() {
        there.stdin(std::process::Stdio::piped());
    }
    out.hand_over();
    let mut child = there.spawn().within("running lnk box run")?;
    if let (Some(message), Some(mut stdin)) = (message, child.stdin.take()) {
        stdin
            .write_all(message.as_bytes())
            // Not a refusal: writing to a program Link just started failed.
            .within("handing the message to lnk box run")?;
    }
    let status = child.wait().within("running lnk box run")?;
    Ok(Some(Done::passed(status.code().unwrap_or(1))))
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
/// as the box lists them, or as they left when it doesn't answer.
pub(super) fn listed(out: &mut Out, json: bool) -> Result<(), Report> {
    let away = box_teams::Away::load()?;
    if away.teams.is_empty() {
        return Ok(());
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
            link_actions::answer::line::<link_agent_spec::declared::TeamsBoxedListed>(
                out,
                &serde_json::json!({
                    "name": team.name,
                    "resource": link_agent_team::resource(id),
                    "box": team.box_name,
                    "members": members,
                    "answering": answering,
                }),
            )?;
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
    Ok(())
}

/// Team `team`'s members, by their names in it, as box `box_name` lists
/// them now; none when it doesn't answer.
fn members_there(box_name: &str, team: &str) -> Option<Vec<String>> {
    let output = link_core::lnk()
        .args([
            "box", "run", box_name, "--", "agent", "team", "list", "--json",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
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
