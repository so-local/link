//! `lnk agent team-memory start` and `stop`: the team's memory over its
//! shared folder turned on or off, as its spec's `[settings.memory]
//! enabled` keeps it. Off by default, like an agent's own memory.
use super::*;

/// `lnk agent team-memory start <team>` and `stop <team>`: its memory turned `on` or
/// off, its file changed, and the members it's handed to restarted, each
/// once, so each takes it at a start of its own.
pub(super) async fn run(out: &mut Out, team: &str, on: bool) -> Result<Done, Report> {
    let before = team_now(team)?;
    let shown = Name::new("team", team);
    let Some(shared) = before.shared.clone() else {
        return Err(Report::error(sentence!(
            "Team {} has no shared folder for a memory to keep.",
            &shown
        ))
        .exit(Exit::Usage));
    };
    if before.settings.memory.enabled == on {
        out.block(Note(match on {
            true => sentence!("Team {}'s memory is on already.", &shown),
            false => sentence!("Team {}'s memory is off already.", &shown),
        }));
        // A stop cut short before each it was handed to restarted.
        restart_behind(out, &before).await?;
        return Ok(Done::shown());
    }
    // Only a member granted all of the folder is handed its memory; and
    // one whose grants can't be read may have been.
    let mut without = before.clone();
    without.settings.memory.enabled = false;
    let ids = by_id()?;
    let takes = |agent: &str, id: &str| match on {
        true => sandbox_file::of(agent)
            .spec
            .teams
            .get(team)
            .is_some_and(TeamFolders::whole),
        false => losing::loses(agent, id, &before, Some(&without)),
    };
    let handed: Vec<String> = before
        .members
        .values()
        .filter_map(|member| ids.get_key_value(&member.id))
        .filter(|(id, agent)| takes(agent, id))
        .map(|(_, agent)| agent.clone())
        .collect();
    let was = std::fs::read_to_string(settings::team_path(team)).within("reading the team")?;
    let mut table = read_team(team)?;
    link_agent_spec::team_edits::set_memory(&mut table, on)?;
    let lost = match on {
        true => {
            write_team(team, &table)?;
            Lost::default()
        }
        false => {
            losses::losing(&handed, || write_team(team, &table))?;
            lose(&handed)
        }
    };
    let now = team_now(team)?;
    match on {
        // An engine that won't serve: the file put back, as it was.
        true => {
            if let Err(err) = crate::memory::define_team(out, &now) {
                link_files::write_private(&settings::team_path(team), was.as_bytes())
                    .within("putting the team back")?;
                return Err(err);
            }
        }
        false => crate::memory::forget_team(&now),
    }
    restart(out, lost, &handed).await?;
    let mut done = Done::success(match on {
        true => sentence!(
            "Team {}'s memory is on, over {}.",
            &shown,
            Where::new(&shared)
        ),
        false => sentence!("Team {}'s memory is off.", &shown),
    })
    .changed(
        "Kept in the team's file",
        Where::new(settings::team_path(team)),
    );
    if on && handed.is_empty() {
        done = done.next(
            hand_over(team),
            "hand it to a member, which takes all of the folder",
        );
    }
    Ok(done)
}

/// What hands team `team`'s memory to a member of it.
fn hand_over(team: &str) -> link_format::Command {
    cmd!(
        "lnk agent team add {} --member <member> --read .",
        Name::new("team", team)
    )
}

/// Restarts each member of `team` that lost something and hasn't started
/// since.
async fn restart_behind(out: &mut Out, team: &Team) -> Result<(), Report> {
    let members = names_of(team, &by_id()?);
    crate::restarting::end_left(&members);
    let behind: Vec<String> = members
        .into_iter()
        .filter(|agent| losses::behind(agent))
        .collect();
    restart(out, Lost::default(), &behind).await
}

#[cfg(test)]
mod tests {
    /// Turned on and handed to nobody, it says how to hand it over, which
    /// its action declares.
    #[test]
    fn handing_a_memory_over_is_declared() {
        let actions = crate::navigation::navigation();
        let declared: Vec<String> = actions["agent team-memory start"]["next"]
            .as_array()
            .unwrap()
            .iter()
            .map(|next| next.as_str().unwrap().to_string())
            .collect();
        let typed = link_format::cmd!("lnk agent team-memory start research");
        let given = super::hand_over("research");
        assert!(
            link_format::nexts::declares(&declared, &given, &typed),
            "{declared:?}"
        );
    }
}
