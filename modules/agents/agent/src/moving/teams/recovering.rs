//! A whole team's move that ended without a word, finished or taken back
//! for every member together.

use anyhow::anyhow;
use link_agent::box_teams::{self, BoxTeam};
use link_agent::moved;
use link_format::{Foreign, Name, Note, Out, Report, cmd, prose, sentence};

use super::checks::lock_all;
use super::journal::TeamJournal;
use super::{Ended, finish, take_team_back, team_lock};
use crate::moving::journal::{
    Ending, Journal, Step, could_run_twice, gone, isnt_there, listed, lost_there, settling, stands,
    started_there, went_with,
};
use crate::moving::place;
use crate::moving::there::{There, there};

/// A whole team's move of `team_id` that ended without a word (`lnk`
/// killed, the computer off), finished where every member answers where
/// it went, else taken back for every member: whether there was one. Its
/// members' locks are the caller's to hold. One taken back whose copies
/// are still on a machine that doesn't answer keeps no member from a
/// start, and the team from another move, which would lose word of them.
pub(crate) fn recover_team(out: &mut Out, team_id: &str, ending: Ending) -> Result<bool, Report> {
    let Some(journal) = TeamJournal::load(team_id)? else {
        return Ok(false);
    };
    let shown = Name::new("team", &journal.team);
    let (from, to) = journal.ends();
    out.block(Note(sentence!(
        "An earlier move of {} from {} to {} ended before it finished: finishing it, or taking it back.",
        &shown,
        Foreign::new(&place(&from)),
        Foreign::new(&place(&to))
    )));
    // Its boxes stay until it's settled, as while a move first runs.
    let ends = (&journal.from, &journal.to);
    let agents = journal.members.iter().map(|m| (&*m.name, &*m.id));
    let Some(_held) = settling(ends, journal.step, agents, ending)? else {
        return Ok(false);
    };
    let mut journal = journal;
    let mut answering = Vec::new();
    // Every member answered there, or may have: whether each is whole there
    // still is asked now, before any copy they left goes.
    let went = matches!(journal.step, Step::Starting | Step::Answered);
    let mut stopped = Vec::new();
    let mut lost = false;
    let mut anyway = Vec::new();
    if went {
        for member in &journal.members {
            match there(&to, &member.name, &member.id) {
                There::Running(whole) => answering.push(whole),
                There::Stopped(whole) => {
                    stopped.push(member.id.clone());
                    answering.push(whole);
                }
                // Gone since: the copies the team left are the last.
                There::Unreachable if !listed(&to) => lost = true,
                asked => {
                    let silent = matches!(asked, There::Unknown | There::Unreachable);
                    // Asked to start all the same: its copy where it was is
                    // no more this move's.
                    if ending == Ending::StartAnyway && !silent {
                        anyway.push(member.id.clone());
                        continue;
                    }
                    let ends = (&member.from, &member.to);
                    return Err(isnt_there(&member.name, ends, journal.step, silent));
                }
            }
        }
    }
    for member in &journal.members {
        if anyway.contains(&member.id) {
            out.block(could_run_twice(
                &Name::new("agent", &*member.name),
                &member.to.place(),
            ));
        }
    }
    journal
        .members
        .retain(|member| !anyway.contains(&member.id));
    if lost {
        lost_there(out, &shown, journal.step, &place(&to));
        box_teams::forget(&journal.team_id)?;
        let (mut whole, mut gone) = (Vec::new(), Vec::new());
        for member in journal.members.drain(..) {
            match there(&from, &member.name, &member.id) {
                There::Running(_) | There::Stopped(_) => whole.push(member),
                There::Absent | There::Partial => gone.push(member),
                There::Unreachable if !listed(&from) => gone.push(member),
                _ => return Err(stands(Report::error, &shown, &member.from, &member.to)),
            }
        }
        journal.members = whole;
        if !gone.is_empty() {
            out.block(not_whole(&gone, &place(&to), &place(&from)));
        }
        if journal.members.is_empty() {
            journal.remove();
            return Ok(true);
        }
    }
    // The box it left is gone: whoever came whole stays where they came.
    let last = !went && gone(&from);
    let mut partly = false;
    if last {
        for member in &mut journal.members {
            member.at = match there(&to, &member.name, &member.id) {
                There::Running(whole) | There::Stopped(whole) => {
                    let at = whole.place().clone();
                    answering.push(whole);
                    Some(at)
                }
                There::Absent | There::Partial => None,
                There::Unreachable if !listed(&to) => None,
                // It may be whole there: nothing is settled until it says.
                _ => return Err(stands(Report::error, &shown, &member.from, &member.to)),
            };
        }
        let (came, lost): (Vec<_>, Vec<_>) =
            journal.members.drain(..).partition(|m| m.at.is_some());
        journal.members = came;
        if !lost.is_empty() {
            partly = true;
            out.block(not_whole(&lost, &place(&from), &place(&to)));
        }
        if journal.members.is_empty() {
            journal.remove();
            return Ok(true);
        }
        went_with(out, &shown, journal.step, &place(&from), &place(&to));
    }
    let every_answers = match journal.step {
        _ if lost => false,
        _ if last => true,
        Step::Starting | Step::Answered => true,
        Step::Switched => {
            let mut all = true;
            for member in &mut journal.members {
                let whole = match there(&to, &member.name, &member.id) {
                    There::Running(whole) => whole,
                    There::Stopped(whole) if journal.no_start => {
                        stopped.push(member.id.clone());
                        whole
                    }
                    _ => {
                        all = false;
                        continue;
                    }
                };
                member.at = Some(whole.place().clone());
                answering.push(whole);
            }
            all
        }
        _ => false,
    };
    if every_answers {
        let box_name = to.clone().or_else(|| from.clone()).unwrap_or_default();
        let going_to_box = to.is_some();
        // Noted before any copy they left goes: from here on the move is
        // only ever finished.
        if journal.step != Step::Answered {
            journal.reached(Step::Answered)?;
        }
        // Started there as the move would have, those a start here isn't of
        // too.
        let starts = match ending {
            Ending::Delete => Ending::Delete,
            _ => Ending::Move,
        };
        let mut answers = true;
        for member in journal.members.iter().filter(|m| stopped.contains(&m.id)) {
            answers &= started_there(out, member, starts);
        }
        finish(
            out,
            &journal,
            &answering,
            true,
            |journal| match going_to_box {
                true => box_teams::record(
                    &journal.team_id,
                    BoxTeam {
                        name: journal.team.clone(),
                        box_name: box_name.clone(),
                        machine: crate::moving::machines::box_machine(&box_name),
                        members: journal
                            .members
                            .iter()
                            .map(|m| (m.id.clone(), m.name.clone()))
                            .collect(),
                        file: journal.file.clone(),
                        at: moved::now(),
                    },
                ),
                false => box_teams::forget(&journal.team_id),
            },
        )?;
        if last {
            let report = Report::warning(sentence!("{} isn't started yet.", &shown));
            // The team starts only with every member it lists: until the
            // rest are back, or off it, each who came starts alone.
            out.block(match partly {
                false => report.next(
                    cmd!("lnk agent team start {}", &shown),
                    "start every member",
                ),
                true => journal.members.iter().fold(report, |report, member| {
                    report.next(
                        cmd!(
                            "lnk agent start --agent {}",
                            Name::new("agent", &*member.name)
                        ),
                        "start it",
                    )
                }),
            });
            return Ok(true);
        }
        let at = place(&to);
        out.block(Note(match answers {
            true => sentence!(
                "{} answers on {}; the move is finished.",
                &shown,
                Foreign::new(&at)
            ),
            false => sentence!(
                "{} is on {}, not all of it started; the move is finished.",
                &shown,
                Foreign::new(&at)
            ),
        }));
        return Ok(true);
    }
    let again = journal.step == Step::Back;
    match take_team_back(out, &journal, anyhow!("the move ended before it finished")) {
        Ended::Back(_) if again && TeamJournal::load(team_id)?.is_some() => match ending {
            Ending::Move => Err(Report::error(sentence!(
                "Copies of {} are still on {}, stopped, and it doesn't answer.",
                &shown,
                Foreign::new(&place(&to))
            ))
            .why(prose!(
                "Moving the team now would lose word of them. It moves once {} answers, or once \
                 it's deleted.",
                Foreign::new(&place(&to))
            ))
            .next(cmd!("lnk box list"), "see how it is")),
            _ => Ok(false),
        },
        Ended::Back(_) => Ok(true),
        Ended::Held(report) => Err(report),
    }
}

/// Says that `members` went with `gone`, which is gone, none of them whole
/// on `left`, and what brings each back.
fn not_whole(members: &[Journal], gone: &str, left: &str) -> Report {
    let names: Vec<_> = members.iter().map(|m| m.name.as_str()).collect();
    let report = Report::warning(sentence!(
        "{} went with {}, which is gone: no whole copy is on {}.",
        names.join(", "),
        Foreign::new(gone),
        Foreign::new(left)
    ));
    names.into_iter().fold(report, |report, name| {
        report.next(
            cmd!("lnk agent restore --agent {}", Name::new("agent", name)),
            "bring it back from its last backup, if it has one",
        )
    })
}

/// [`recover_team`] before what `ending` says, each member's lock held
/// for it alone: refused while one is held.
pub(super) fn recover_locked(out: &mut Out, team_id: &str, ending: Ending) -> Result<bool, Report> {
    let Some(journal) = TeamJournal::load(team_id)? else {
        return Ok(false);
    };
    let _members = lock_all(journal.members.iter().map(|m| (&*m.id, &*m.name)))?;
    recover_team(out, team_id, ending)
}

/// Before agent `id` is started or moved here: a whole team's move it's
/// a member of that ended without a word, to a box or a cloud account,
/// finished or taken back for the whole team: whether there was one. Refused
/// while that move still runs, or another member is held.
pub(crate) fn recover_member(out: &mut Out, id: &str, ending: Ending) -> Result<bool, Report> {
    let mut recovered = crate::teams::moving::recover_member(out, id, ending)?;
    for journal in TeamJournal::every()? {
        let Some(member) = journal.members.iter().find(|m| m.id == id) else {
            continue;
        };
        // The move's own start of it, which holds them all.
        if crate::launching::held::is_part(&member.name) {
            continue;
        }
        let _team = team_lock(&journal.team_id, &journal.team)?;
        let _members = lock_all(journal.members.iter().map(|m| (&*m.id, &*m.name)))?;
        recovered |= recover_team(out, &journal.team_id, ending)?;
    }
    Ok(recovered)
}

/// Before a move or a start of team `name`: a move of it that ended
/// without a word, finished or taken back, wherever it was going: whether
/// there was one. Refused while another move of the team runs, or a member
/// is held.
pub(crate) fn recover_named(out: &mut Out, name: &str, ending: Ending) -> Result<bool, Report> {
    let mut recovered = false;
    for journal in TeamJournal::every()? {
        if journal.team != name && journal.team_id != name {
            continue;
        }
        let _team = team_lock(&journal.team_id, &journal.team)?;
        recovered |= recover_locked(out, &journal.team_id, ending)?;
    }
    Ok(recovered)
}
