//! What a team's move to a box checks before anything is made or paused.

use std::process::Stdio;

use anyhow::{anyhow, ensure};
use link_agent::settings::{self, Settings};
use link_format::{Exit, Name, Report, WithinExt, cmd, prose, refused, sentence};

use super::super::lock::{MovingLock, moving_lock};
use super::stream::team_at;

// What the move checks first.

/// Team `team`'s members, every one your own and here, each on this team
/// alone, set up, and with a model a box can reach.
pub(super) fn members_here(team: &link_agent_spec::Team) -> anyhow::Result<Vec<Settings>> {
    if !team.members.values().all(|m| m.owner.is_none()) {
        return Err(refused(anyhow!(
            "team {} has outside members: remove them first with lnk agent team remove",
            team.name
        )));
    }
    let names = settings::names()?;
    let mut members = Vec::new();
    for (in_team, member) in &team.members {
        let name = names
            .iter()
            .find(|n| settings::key_of(n) == member.id)
            .within(format!(
                "{in_team} on team {} isn't on this computer: every member moves with the team from here",
                team.name
            ))?;
        let settings = Settings::load(name)?;
        for other in settings::teams_of(&member.id)? {
            ensure!(
                other.id == team.id,
                "{} is also on team {}: a member moves with one team at a time",
                settings.name,
                other.name
            );
        }
        if settings.model.is_none() {
            return Err(refused(anyhow!(
                "{} isn't set up yet: lnk agent start --agent {} sets it up",
                settings.name,
                settings.name
            )));
        }
        if settings.model.as_ref().is_some_and(|m| m.is_local()) {
            return Err(refused(anyhow!(
                "{} uses a model on this computer, which a box can't reach: lnk agent model set --agent {} gives it another",
                settings.name,
                settings.name
            )));
        }
        members.push(settings);
    }
    ensure!(!members.is_empty(), "team {} has no members", team.name);
    Ok(members)
}

/// The moving lock of every member, each by its ID and name, held while the
/// move runs.
pub(crate) fn lock_all<'a>(
    members: impl Iterator<Item = (&'a str, &'a str)>,
) -> anyhow::Result<Vec<MovingLock>> {
    members.map(|(id, name)| moving_lock(id, name)).collect()
}

/// An error unless box `box_name` has no team named as `team` and no agent
/// named as any of `members`.
pub(super) fn names_free(
    box_name: &str,
    team: &link_agent_spec::Team,
    members: &[Settings],
) -> anyhow::Result<()> {
    let on_box = box_agents(box_name)?;
    for member in members {
        ensure!(
            !on_box.iter().any(|(_, name)| *name == member.name),
            "{box_name} has an agent named {} already: rename one of them first",
            member.name
        );
    }
    let listed = team_at(&Some(box_name.to_string()), &["list", "--json"])
        .stdin(Stdio::null())
        .output()
        .within("running lnk box run")?;
    ensure!(
        listed.status.success(),
        "{box_name} didn't list its teams ({})",
        crate::answered::why_failed(&listed)
    );
    for line in String::from_utf8_lossy(&listed.stdout).lines() {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        ensure!(
            entry["name"].as_str() != Some(team.name.as_str()),
            "{box_name} has a team named {} already",
            team.name
        );
    }
    Ok(())
}

/// The agents on box `box_name`, by ID, with their names.
pub(super) fn box_agents(box_name: &str) -> anyhow::Result<Vec<(String, String)>> {
    let listed = link_core::lnk()
        .args([
            "box", "run", box_name, "--", "agent", "list", "--here", "--json",
        ])
        .stdin(Stdio::null())
        .output()
        .within("running lnk box run")?;
    ensure!(
        listed.status.success(),
        "{box_name} didn't list its agents ({})",
        crate::answered::why_failed(&listed)
    );
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout)?;
    Ok(listed["agents"]
        .as_array()
        .map(|agents| {
            agents
                .iter()
                .filter_map(|agent| {
                    Some((
                        crate::listing::workload_of(agent)?,
                        agent["name"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default())
}

/// What to say when box `box_name` doesn't answer: stopped, it names
/// `lnk box start`; else why it didn't, as the move's reach found
/// (`unreached`: the network, SSH, or a box that's gone).
pub(crate) fn box_stopped(box_name: &str, unreached: anyhow::Error) -> Report {
    let stopped = super::super::machines::boxes(true)
        .ok()
        .and_then(|boxes| boxes.into_iter().find(|b| b.name == box_name))
        .is_some_and(|b| b.state == "stopped");
    match stopped {
        true => Report::error(sentence!("{} is stopped.", Name::new("box", box_name)))
            .why(prose!("Nothing was sent, and nothing moved."))
            .exit(Exit::Usage)
            .next(
                cmd!("lnk box start {}", Name::new("box", box_name)),
                "start it, which bills while it runs",
            ),
        false => Report::error(link_format::Sentence::adopt(&format!("{unreached:#}")))
            .why(prose!("Nothing was sent, and nothing moved."))
            .exit(Exit::Usage),
    }
}

/// An error unless agent `name` (`id`) may move alone: never while it's a
/// member of a team on one of your boxes, which moves only whole.
pub(crate) fn refuse_alone(name: &str, id: &str) -> Result<(), Report> {
    let Some((_, team)) = link_agent::box_teams::of_member(id)? else {
        return Ok(());
    };
    Err(Report::error(sentence!(
        "{} is on team {}, which is on {}.",
        Name::new("agent", name),
        Name::new("team", &team.name),
        Name::new("box", &team.box_name)
    ))
    .why(prose!(
        "A member of a team on a box moves only with its whole team."
    ))
    .exit(Exit::Usage)
    .next(
        cmd!(
            "lnk agent team move {} --here",
            Name::new("team", &team.name)
        ),
        "bring the whole team back",
    ))
}
