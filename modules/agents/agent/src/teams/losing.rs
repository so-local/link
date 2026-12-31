//! What an agent loses by a change to one of its teams.
use super::*;
use link_agent::losses::less;

/// Whether agent `agent`, whose ID is `id`, loses something as `before`
/// becomes `after` (none, the team's gone or it's off it): the team's
/// folders it's granted, its memory, or what the team's settings gave.
/// One whose grants or settings can't be read may lose anything.
pub(super) fn loses(agent: &str, id: &str, before: &Team, after: Option<&Team>) -> bool {
    match loses_or_err(agent, id, before, after.filter(|after| after.has(id))) {
        Ok(loses) => loses,
        Err(err) => {
            link_format::aside_failed(
                &format!("tell what {agent} loses, so it's taken to lose something"),
                &format!("{err:#}"),
            );
            true
        }
    }
}

fn loses_or_err(
    agent: &str,
    id: &str,
    before: &Team,
    after: Option<&Team>,
) -> anyhow::Result<bool> {
    let grants = sandbox_file::load(agent)?;
    if let Some(granted) = grants.spec.teams.get(&before.name) {
        let Some(after) = after else {
            return Ok(true);
        };
        let moved = before.shared.is_some() && before.shared != after.shared;
        let forgets = before.settings.memory.enabled && !after.settings.memory.enabled;
        if moved || (forgets && granted.whole()) {
            return Ok(true);
        }
    }
    let settings = Settings::load_without_keys(agent)?;
    let own = settings.own_spec()?;
    let others: Vec<Team> = settings::teams_except(&before.name)?
        .into_iter()
        .filter(|team| team.has(id))
        .collect();
    let with = |team: Option<&Team>| -> anyhow::Result<link_agent_spec::Spec> {
        let teams: Vec<Team> = others.iter().chain(team).cloned().collect();
        let known = link_agent_spec::Known {
            name: settings.name.clone(),
        };
        Ok(link_agent_spec::resolve_member(own.as_ref(), &teams, &known, id)?.spec)
    };
    if !before.has(id) {
        return Ok(false);
    }
    less::spec_gives_less(&with(Some(before))?, &with(after)?)
}

/// Says that agent `agent`, whose settings can't be read, may be on team
/// `team` and run on with what it lost: unless its grants say it has none
/// of the team's.
pub(super) fn unknown(out: &mut Out, agent: &str, team: &str) {
    if sandbox_file::load(agent).is_ok_and(|grants| !grants.spec.teams.contains_key(team)) {
        return;
    }
    let shown = Name::new("agent", agent);
    out.block(
        Report::warning(sentence!(
            "The settings of {} can't be read, so whether it was on team {} isn't known.",
            &shown,
            Name::new("team", team)
        ))
        .next(
            cmd!("lnk agent stop --agent {}", &shown),
            "stop it, so it doesn't run on with what it may have lost",
        ),
    );
}

/// Takes team `team`'s folders off agent `agent`'s grants, as it loses
/// them ([`losses::losing`]): what it was granted of them.
pub(super) fn drop_grant(out: &mut Out, agent: &str, team: &str) -> Option<TeamFolders> {
    let mut unreadable = None;
    let change = |read: anyhow::Result<sandbox_file::Sandbox>| {
        let mut sandbox = match read {
            Ok(sandbox) => sandbox,
            Err(err) => {
                unreadable = Some(err);
                return anyhow::Ok((None, None));
            }
        };
        let had = sandbox.spec.teams.remove(team);
        Ok((had.is_some().then_some(sandbox), had))
    };
    let changed = sandbox_file::change(agent, change, |_, _| Ok(()));
    let shown = Name::new("agent", agent);
    if let Some(err) = unreadable {
        out.block(
            Report::warning(sentence!(
                "The grants of {} can't be read, so they may still hold the team's folders.",
                &shown
            ))
            .why(Sentence::adopt(&format!("{err:#}")))
            .next(
                cmd!("lnk agent permission remove --agent {}", &shown)
                    .and(&format!("--teams.{team}.write .")),
                "write them anew, without what can't be read",
            ),
        );
    }
    changed.unwrap_or_else(|err| {
        out.block(
            Report::warning(sentence!(
                "The grants of {} still hold the team's folders.",
                &shown
            ))
            .why(Sentence::adopt(&format!("{err:#}"))),
        );
        None
    })
}
