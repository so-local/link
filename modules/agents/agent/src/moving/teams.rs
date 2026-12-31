//! `lnk agent team move` to one of your boxes and back: the whole team,
//! every member with its shared folder, moves in lockstep to one box,
//! which keeps it as any machine keeps a team. Each member goes as one
//! agent's move takes it to a box ([`Source`], [`Target`]); the team's
//! file, its shared folder and its memory go beside them in a stream of
//! their own (`lnk agent team state-send` piped into `lnk agent team
//! receive`). Every member is paused before any switch, the team's file
//! and folder land before any member, and the team is where it went only
//! once every member answers there. One journal holds the whole move
//! (`~/.lnk/safe/agents/transfers/moving/teams/<team id>.toml`), so a move
//! cut off is finished or taken back for every member together, never
//! for one alone. While the team is on its box, this machine keeps word
//! of it ([`link_agent::box_teams`]).

mod checks;
mod journal;
mod recovering;
mod stream;

pub(crate) use checks::{box_stopped, lock_all, refuse_alone};
use journal::try_team_lock;
pub(crate) use journal::{holds, members_moving, saved, switching, under_way, unfinished};
use recovering::recover_locked;
pub(crate) use recovering::{recover_member, recover_named, recover_team};
pub(crate) use stream::{left, receive, state_send};

use anyhow::{anyhow, ensure};
use link_agent::adapter::Adapter;
use link_agent::box_teams::{self, BoxTeam};
use link_agent::grants::Grants;
use link_agent::moved;
use link_agent::sandbox_file;
use link_agent::settings::{self, Settings};
use link_agent::transfer::{Have, Phase};
use link_agent_contract::moving;
use link_format::WithinExt;
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Report, Sentence, cmd, phrase, prose, sentence,
};

use super::away::{Unstoppable, arrived};
use super::buckets::has_buckets;
use super::journal::{
    End, Ending, Journal, Judged, Step, Undone, gone, judge, listed, stands, stopped_there, undo,
    went,
};
use super::machines::{
    Dest, MadeBox, bucket_credentials, destination, reach, ready_quietly, start_box, stays,
};
use super::receiving::{Target, settle, start_there};
use super::said::Now;
use super::sending::Source;
use super::there::{Whole, WholeTeam, refuse_same};
use super::{Header, place};
use checks::{box_agents, members_here, names_free};
use journal::TeamJournal;
use stream::{Kept, TEAM_FILE, carry, staging, team_left};

// The move.

/// A member of the team, as the move takes it.
struct Member {
    name: String,
    id: String,
    source: Source,
    header: Header,
}

/// `lnk agent team move <team> --cloud <account>` or `--on <box>`, where
/// that account hosts no teams: the whole team to one of your boxes.
pub(crate) fn to_box(
    out: &mut Out,
    name: &str,
    to: &link_workplace::Target,
    no_start: bool,
    yes: bool,
) -> Result<Done, Report> {
    link_core::ensure("box", &format!("lnk agent team move {name} {to}"))?;
    link_core::ensure("cloud", &format!("lnk agent team move {name} {to}"))?;
    let shown = Name::new("team", name);
    if let Some((_, away)) = box_teams::named(name)? {
        return Err(Report::error(sentence!(
            "{} is on {} already.",
            &shown,
            Name::new("box", &away.box_name)
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent team move {} --here", &shown),
            "bring it back first",
        ));
    }
    let kept = Kept::of(name)?;
    let team = &kept.team;
    let refused =
        |err: anyhow::Error| Report::error(Sentence::adopt(&format!("{err:#}"))).exit(Exit::Usage);
    let _team_lock = team_lock(&team.id, name)?;
    // Its folder where every machine reads it alike: one you chose
    // elsewhere stays yours, never moved aside or put at another path.
    if let Some(shared) = &team.shared
        && !shared.starts_with(settings::team_dir(name))
    {
        return Err(refused(anyhow!(
            "team {name}'s shared folder is {}, outside ~/Link/Teams/{name}: a team moves to a box with its folder there",
            shared.display()
        )));
    }
    // Only your own members, every one here, on this team alone.
    let members = members_here(team).map_err(refused)?;
    // One move of each member at a time, and anything a move left of the
    // team finished or taken back first.
    let _locks = lock_all(
        members
            .iter()
            .map(|m| (m.agent_id().unwrap_or_default(), &*m.name)),
    )?;
    if recover_team(out, &team.id, Ending::Move)? {
        return Err(ended_now(&shown, Some(to)));
    }
    for member in &members {
        crate::migrate::before_move(out, &member.name)?;
    }
    let dest = destination(out, to, name)?;
    if matches!(dest, Dest::Here | Dest::Hosted(_)) {
        return Err(Report::error(sentence!(
            "A whole team moves to one of your boxes, or to a cloud that hosts teams."
        ))
        .exit(Exit::Usage));
    }
    if let Dest::Box(box_name) = &dest {
        reach(box_name).map_err(|err| box_stopped(box_name, err))?;
        refuse_same(&sentence!("Team {} didn't move.", &shown), &None, box_name)?;
        names_free(box_name, team, &members).map_err(refused)?;
    }
    // What each member's harness needs beyond Link's defaults, asked here
    // before anything moves; the answer goes with it.
    let mut grants = Vec::new();
    for settings in &members {
        let harness = settings.harness();
        if let Ok(adapter) = Adapter::find(harness) {
            crate::lossy(crate::permissions::answer_needs(
                out, settings, harness, &adapter,
            ))?;
        }
        grants.push(Grants::load(harness)?);
    }
    let guard = Unstoppable::new();
    // Ctrl-C while the box is made and readied stops the move, and a box
    // made for it is deleted.
    let readying = out.on_stop(
        Report::warning(sentence!(
            "Ctrl-C: stopping the move of {}, which stays here; a box made for it is deleted.",
            &shown
        )),
        Report::warning(sentence!("Quit before the move of {} was undone.", &shown)).why(prose!(
            "A box made for the move may still bill: {} lists it.",
            cmd!("lnk box list")
        )),
    );
    let mut made = MadeBox::default();
    // Held until the move ends, let go before a box made for it is deleted.
    let (box_name, _held) = (|| -> anyhow::Result<_> {
        let box_name = match &dest {
            Dest::Box(name) => name.clone(),
            Dest::New(account) => made.made(start_box(out, account, None, yes)?),
            Dest::Image { account, image } => made.made(start_box(out, account, Some(image), yes)?),
            Dest::Here | Dest::Hosted(_) => unreachable!("refused above"),
        };
        let held = stays(&box_name)?;
        reach(&box_name)?;
        if !matches!(dest, Dest::Box(_)) {
            names_free(&box_name, team, &members)?;
        }
        Ok((box_name, held))
    })()?;
    let to_machine = Some(box_name.clone());
    // One counted progress: the box made ready, the team copied, then
    // each member moved.
    let mut steps = link_format::Steps::new(members.len() + 2);
    let readying_box = out.wait_step(
        &mut steps,
        phrase!(
            "Getting box {} ready for team {}",
            Name::new("box", &box_name),
            &shown
        ),
    );
    // Each harness once, with storage when any member backs up.
    let buckets = members
        .iter()
        .any(|m| m.agent_id().is_some_and(has_buckets));
    let mut harnesses: Vec<&str> = members.iter().map(Settings::harness).collect();
    harnesses.sort_unstable();
    harnesses.dedup();
    for harness in harnesses {
        ready_quietly(&box_name, buckets, Some(harness))?;
    }
    drop(readying_box);
    guard.check()?;
    drop(readying);
    let move_id = moving::new_move_id()?;
    let mut moving_members = Vec::new();
    for (settings, grants) in members.iter().zip(grants) {
        moving_members.push(Member {
            name: settings.name.clone(),
            id: settings
                .agent_id()
                .within("a member has no ID")?
                .to_string(),
            source: Source::Machine(None, moving::new_move_id()?),
            header: Header {
                key: None,
                sealed: None,
                upstream: Some("direct".into()),
                bucket_credentials: None,
                sandbox: Some(sandbox_file::load(&settings.name)?),
                grants: Some(grants),
                yes,
                on: None,
            },
        });
    }
    let journal = TeamJournal {
        team: team.name.clone(),
        team_id: team.id.clone(),
        move_id,
        from: End::Here,
        to: End::Box(box_name.clone()),
        no_start,
        step: Step::Copy,
        file: kept.file.clone(),
        members: moving_members
            .iter()
            .zip(&members)
            .map(|(m, settings)| Journal {
                name: m.name.clone(),
                id: m.id.clone(),
                service: settings.service_id().ok().map(str::to_string),
                move_id: m.source.move_id().to_string(),
                from: End::Here,
                to: End::Box(box_name.clone()),
                no_start,
                without: Vec::new(),
                step: Step::Copy,
                at: None,
            })
            .collect(),
    };
    // Keys reaching only each member's buckets, made once the box is ready
    // and the move is noted: one that fails or is cut from here revokes
    // them ([`Journal::key_back`]).
    journal.save()?;
    for member in &mut moving_members {
        member.header.bucket_credentials = bucket_credentials(&member.id);
    }
    let done = lockstep(
        out,
        journal,
        &moving_members,
        (&guard, &mut steps),
        (&None, &to_machine),
        Have::new(),
        |journal| {
            let answers = journal
                .members
                .iter()
                .map(|m| (m.id.clone(), m.name.clone()));
            box_teams::record(
                &journal.team_id,
                BoxTeam {
                    name: journal.team.clone(),
                    box_name: box_name.clone(),
                    machine: super::machines::box_machine(&box_name),
                    members: answers.collect(),
                    file: journal.file.clone(),
                    at: moved::now(),
                },
            )
        },
    );
    drop(guard);
    match done {
        Ok(()) => {
            made.disarm();
            out.block(super::said::kept_here());
            let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
            let names = super::said::in_team_order(&kept.file, team, &names)?;
            let (fields, done) =
                super::said::team_moved(name, &Now::on_box(&box_name), &names, None);
            out.block(fields);
            Ok(done)
        }
        Err(Ended::Held(err)) => {
            made.disarm();
            Err(err)
        }
        Err(Ended::Back(err)) => Err(err),
    }
}

/// `lnk agent team move <team> --here`, for team `team_id` on its box
/// (`away`): the whole team back here.
pub(crate) fn back(
    out: &mut Out,
    team_id: &str,
    away: BoxTeam,
    no_start: bool,
) -> Result<Done, Report> {
    let shown = Name::new("team", &away.name);
    let box_name = away.box_name.clone();
    let from_machine = Some(box_name.clone());
    let _team_lock = team_lock(team_id, &away.name)?;
    if recover_locked(out, team_id, Ending::Move)? {
        return Err(ended_now(&shown, Some(&link_workplace::Target::Here)));
    }
    if settings::team_path(&away.name).exists() {
        return Err(Report::error(sentence!(
            "Team {} here is another team, so {} can't come back under its name.",
            &shown,
            &shown
        ))
        .exit(Exit::Usage));
    }
    let _held = stays(&box_name)?;
    reach(&box_name).map_err(|err| box_stopped(&box_name, err))?;
    let move_id = moving::new_move_id()?;
    // The team as the box holds it now: its copy first, which says which
    // members come.
    let copied = carry(
        &away.name,
        team_id,
        &from_machine,
        &None,
        Phase::Copy,
        &move_id,
        &Have::new(),
    )?;
    let file = std::fs::read_to_string(staging(&move_id).join(TEAM_FILE))
        .within(format!("{box_name} sent no file for team {}", away.name))?;
    let team = link_agent_spec::parse_team(&file)?;
    let came =
        |err: anyhow::Error| Report::error(Sentence::adopt(&format!("{err:#}"))).exit(Exit::Usage);
    (|| -> anyhow::Result<()> {
        ensure!(team.id == team_id, "{} holds another team named {}", box_name, away.name);
        for (member, entry) in &team.members {
            if entry.owner.is_some() {
                return Err(link_format::refused(anyhow::anyhow!(
                    "{member} on team {} isn't your own agent: remove it there first with lnk box run {box_name} -- agent team remove {} --member {member}",
                    away.name,
                    away.name
                )));
            }
        }
        Ok(())
    })()
    .map_err(came)?;
    let on_box = box_agents(&box_name)?;
    let mut members = Vec::new();
    for entry in team.members.values() {
        let name = on_box
            .iter()
            .find(|(id, _)| *id == entry.id)
            .map(|(_, name)| name.clone())
            .within(format!(
                "a member of team {} isn't on {box_name}",
                away.name
            ))
            .map_err(came)?;
        if Settings::path_of(&name).exists() {
            return Err(came(anyhow!(
                "an agent named {name} is on this computer already, so {name} on team {} can't come back",
                away.name
            )));
        }
        members.push(Member {
            name,
            id: entry.id.clone(),
            source: Source::Machine(from_machine.clone(), moving::new_move_id()?),
            header: Header::default(),
        });
    }
    // Its members as the result names them, in the team's order.
    let names: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
    let shown = super::said::in_team_order(&file, &team, &names)?;
    let _locks = lock_all(members.iter().map(|m| (&*m.id, &*m.name)))?;
    let journal = TeamJournal {
        team: away.name.clone(),
        team_id: team_id.to_string(),
        move_id,
        from: End::Box(box_name.clone()),
        to: End::Here,
        no_start,
        step: Step::Copy,
        file,
        members: members
            .iter()
            .map(|m| Journal {
                name: m.name.clone(),
                id: m.id.clone(),
                // The secrets it holds there, as this computer noted them
                // when it left: gone from the box once it's back.
                service: moved::of_id(&m.id)
                    .ok()
                    .flatten()
                    .and_then(|note| note.service),
                move_id: m.source.move_id().to_string(),
                from: End::Box(box_name.clone()),
                to: End::Here,
                no_start,
                without: Vec::new(),
                step: Step::Copy,
                at: None,
            })
            .collect(),
    };
    let guard = Unstoppable::new();
    // One counted progress: the team copied, then each member moved.
    let mut steps = link_format::Steps::new(members.len() + 1);
    let done = lockstep(
        out,
        journal,
        &members,
        (&guard, &mut steps),
        (&from_machine, &None),
        copied,
        |journal| box_teams::forget(&journal.team_id),
    );
    drop(guard);
    match done {
        Ok(()) => {
            let (fields, done) =
                super::said::team_moved(&away.name, &Now::Here, &shown, Some(&box_name));
            out.block(fields);
            Ok(done)
        }
        Err(Ended::Held(err) | Ended::Back(err)) => Err(err),
    }
}

/// How a move that didn't finish ended.
enum Ended {
    /// Every member answers where it was.
    Back(Report),
    /// A member may run where it was going, which doesn't answer: the
    /// team stays stopped where it was, its journal kept to finish.
    Held(Report),
}

/// The move of `journal`'s team and its `members` from `from` to `to`, in
/// lockstep: every member's copy and the team's while they answer, every
/// member paused, the team's file and folder in place there, each member
/// switched and started, and once every member answers there, each
/// member's copy where it was removed and the team's too. `arrived` notes
/// where the team is now, as the members answer there.
/// `have` is what `to`'s staging holds of the team already.
fn lockstep(
    out: &mut Out,
    mut journal: TeamJournal,
    members: &[Member],
    (guard, steps): (&Unstoppable, &mut link_format::Steps),
    (from, to): (&Option<String>, &Option<String>),
    have: Have,
    arrived_there: impl FnOnce(&TeamJournal) -> anyhow::Result<()>,
) -> Result<(), Ended> {
    let shown = Name::new("team", &journal.team);
    let from_place = place(from);
    let target = Target::Machine(to.clone());
    journal.save().map_err(|e| Ended::Back(e.into()))?;
    // Ctrl-C from now ends the move as a failure does: every member
    // answering where it was, said at once.
    let on_stop = out.on_stop(
        Report::warning(sentence!(
            "Ctrl-C: stopping the move of {}, which stays on {} whole.",
            &shown,
            Foreign::new(&from_place)
        )),
        Report::warning(sentence!("Quit before the move of {} was undone.", &shown)).why(prose!(
            "The next {} of it here finishes undoing the move.",
            cmd!("lnk agent team move")
        )),
    );
    // What each member's own steps say, kept: the team's progress counts
    // them, and a failure says why.
    let (mut kept, _said) = Out::capture(false, &["agent", "team", "move"]);
    let mut warned = Vec::new();
    let mut answering = Vec::new();
    let moved = (|| -> anyhow::Result<()> {
        let copying = out.wait_step(
            steps,
            phrase!("Copying team {} to {}", &shown, Foreign::new(&place(to))),
        );
        let have = carry(
            &journal.team,
            &journal.team_id,
            from,
            to,
            Phase::Copy,
            &journal.move_id,
            &have,
        )?;
        let mut haves = Vec::new();
        for member in members {
            let already = target.have(&member.id)?;
            haves.push(member.source.copy(
                &mut kept,
                &member.name,
                &member.id,
                &target,
                &already,
            )?);
        }
        journal.reached(Step::Paused)?;
        for member in members {
            member.source.pause(&mut kept, &member.name, &member.id)?;
            guard.check()?;
        }
        // What changed of the team while it was copied, and the team's
        // file and folder in place there before any member comes.
        if from.is_none() {
            ensure!(
                std::fs::read_to_string(settings::team_path(&journal.team))? == journal.file,
                "team {} changed during its move: move it again",
                journal.team
            );
        }
        carry(
            &journal.team,
            &journal.team_id,
            from,
            to,
            Phase::Switch,
            &journal.move_id,
            &have,
        )?;
        // Coming here, the team as the box held it at the switch: a member
        // added there since its copy would arrive in the file but not
        // come, so the move is refused and taken back.
        if from.is_some() {
            let here = settings::team(&journal.team)?;
            let came: std::collections::BTreeSet<&str> =
                here.members.values().map(|m| m.id.as_str()).collect();
            let moving: std::collections::BTreeSet<&str> =
                journal.members.iter().map(|m| m.id.as_str()).collect();
            ensure!(
                came == moving,
                "team {} changed on {} during its move: move it again",
                journal.team,
                place(from)
            );
        }
        guard.check()?;
        for (member, have) in members.iter().zip(&haves) {
            if let (Some(destination), Some(service)) = (
                target.keys_at(),
                journal
                    .members
                    .iter()
                    .find(|j| j.id == member.id)
                    .and_then(|j| j.service.clone()),
            ) {
                link_secret_contract::copied_without(&service, destination, Vec::new())?;
            }
            member.source.switch(
                &mut kept,
                &member.name,
                &member.id,
                &target,
                &member.header,
                have,
            )?;
            guard.check()?;
        }
        journal.reached(Step::Switched)?;
        drop(copying);
        // What each harness needs there, asked before any starts: a no ends
        // the move with nothing started.
        if !journal.no_start {
            for member in members {
                settle(out, &member.name, to)?;
            }
        }
        // Each member a step: started there and answering.
        for member in members {
            let _moving = out.wait_step(
                steps,
                phrase!("Moving {}", Name::new("agent", &member.name)),
            );
            if !journal.no_start {
                // Noted before the first is asked: from here every copy
                // there may be the newest.
                if journal.step != Step::Starting {
                    journal.reached(Step::Starting)?;
                }
                warned.extend(start_there(
                    &member.name,
                    &from_place,
                    to,
                    Some(member.source.move_id()),
                )?);
                guard.check()?;
            }
            let at = arrived(to, &member.name, &member.id, journal.no_start).ok_or_else(|| {
                link_format::refused(anyhow!(
                    "{} came to {} but didn't answer there as running",
                    member.name,
                    place(to)
                ))
            })?;
            if let Some(noted) = journal.members.iter_mut().find(|j| j.id == member.id) {
                noted.at = Some(at.place().clone());
            }
            answering.push(at);
        }
        journal.reached(Step::Answered)?;
        Ok(())
    })();
    if let Err(err) = moved {
        let ended = take_team_back(out, &journal, err);
        drop(on_stop);
        return Err(ended);
    }
    drop(on_stop);
    out.flow_over();
    super::said::warn_once(out, &warned);
    if let Err(err) = finish(out, &journal, &answering, false, arrived_there) {
        return Err(Ended::Held(err.into()));
    }
    Ok(())
}

/// Every member is whole where `journal`'s team went, as that place says of
/// each (`answering`): where it was removes
/// each member's copy and the team's, and this computer notes where the
/// team is now (`arrived_there`). The journal goes once all of that's
/// done; kept at [`Step::Answered`] while any is left, for the next move
/// or start to finish. `recovering` a cut move: a member's copy where it
/// was may have gone already, and isn't asked to leave again.
fn finish(
    out: &mut Out,
    journal: &TeamJournal,
    answering: &[Whole],
    recovering: bool,
    arrived_there: impl FnOnce(&TeamJournal) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    arrived_there(journal)?;
    let (from, to) = journal.ends();
    let mut all = true;
    for member in &journal.members {
        let whole = answering
            .iter()
            .find(|whole| whole.frees(&member.id, &from))
            .within("a member answered nowhere")?;
        let source = journal.source_of(member);
        let gone = recovering && source.gone_or_stopped(&member.name, &member.id, whole);
        all &= went(out, member, &source, whole, (false, gone), false)?;
    }
    let (team, id, move_id) = (&journal.team, &journal.team_id, &journal.move_id);
    // Its folder goes last, once every member has all of it elsewhere, and
    // the place they went has it.
    all =
        all && match WholeTeam::asked(&to, id) {
            Some(Some(whole)) => team_left(&from, (team, id), move_id, false, &whole),
            // Deleted there since: the one here is no more this move's.
            Some(None) if !gone(&from) => {
                only_folder(out, team, &from, &to);
                link_agent::box_teams::forget(id)?;
                true
            }
            _ => false,
        } || all && gone(&from);
    if !all {
        return Err(link_format::refused(anyhow::anyhow!(
            "team {} answers on {}, but what it left on {} couldn't all be removed: the next lnk agent team move of it here tries again",
            journal.team,
            place(&journal.ends().1),
            place(&from)
        )));
    }
    journal.remove();
    Ok(())
}

/// Says that team `team`'s folder on `at`, if it's there, stays: the one on
/// `gone` went since.
fn only_folder(out: &mut Out, team: &str, at: &Option<String>, gone: &Option<String>) {
    out.block(Note(sentence!(
        "What {} has of its folder on {} stays there, as {} has none any more.",
        Name::new("team", team),
        Foreign::new(&place(at)),
        Foreign::new(&place(gone))
    )));
}

/// A move of `journal`'s team that didn't finish, taken back: each
/// member's copy where it was going removed, what the team's stream put
/// there removed, and every member answering where it was.
fn take_team_back(out: &mut Out, journal: &TeamJournal, err: anyhow::Error) -> Ended {
    let mut journal = journal.clone();
    let shown = Name::new("team", &journal.team);
    let (from, to) = journal.ends();
    let (mut held, mut kept) = (false, false);
    // Taken back only once every member is stopped there, and noted so.
    if journal.step == Step::Starting {
        let stopped = journal.members.iter().filter(|m| stopped_there(m, &to));
        held = stopped.count() < journal.members.len();
        if !held && let Err(unsaved) = journal.reached(Step::Switched) {
            return Ended::Held(unsaved.into());
        }
    }
    if !held && journal.step != Step::Copy {
        // Each member's ends asked before any copy goes: one that can't be
        // taken back keeps them all.
        let mut judged = Vec::new();
        for member in &journal.members {
            match judge(out, member, &journal.source_of(member), &to) {
                Judged::Last(_) => {
                    return Ended::Held(stands(Report::error, &shown, &member.from, &member.to));
                }
                one => judged.push(one),
            }
        }
        for (member, judged) in journal.members.iter().zip(judged) {
            match undo(out, member, &journal.source_of(member), &to, judged) {
                Undone::Held => held = true,
                Undone::Kept => kept = true,
                _ => {}
            }
        }
    }
    if held {
        out.block(
            Report::warning(sentence!(
                "The move of {} didn't finish, and a member may run on {}, which doesn't answer or couldn't stop it.",
                &shown,
                Foreign::new(&place(&to))
            ))
            .why(prose!(
                "Every member stays stopped on {}, so none answers in both. Moving the team again once {} answers finishes the move or takes it back.",
                Foreign::new(&place(&from)),
                Foreign::new(&place(&to))
            )),
        );
        return Ended::Held(err.into());
    }
    let (team, id) = (&*journal.team, &*journal.team_id);
    let cleared = match WholeTeam::asked(&from, id) {
        Some(Some(whole)) => team_left(&to, (team, id), &journal.move_id, true, &whole),
        // Deleted where it was since: what came is the last.
        Some(None) => {
            if journal.step != Step::Copy {
                only_folder(out, team, &to, &from);
            }
            true
        }
        None => false,
    };
    // A copy only staged there is that machine's to prune.
    kept |= !cleared && journal.step != Step::Copy && listed(&to);
    let mut resumed = true;
    for member in &journal.members {
        // They answer already, since an earlier try.
        if journal.step == Step::Back {
            break;
        }
        if journal.step != Step::Copy {
            resumed &= journal
                .source_of(member)
                .resume(out, &member.name, &member.id);
        }
        member.key_back(out);
    }
    if kept {
        if let Err(unsaved) = journal.reached(Step::Back) {
            return Ended::Held(unsaved.into());
        }
        out.block(Note(sentence!(
            "The move didn't finish: {} answers on {}, and its copies on {}, stopped, are \
             removed once {} answers.",
            &shown,
            Foreign::new(&place(&from)),
            Foreign::new(&place(&to)),
            Foreign::new(&place(&to))
        )));
    } else {
        journal.remove();
        out.block(Note(sentence!(
            "The move didn't finish: {} answers on {} again, and nothing of it is left on {}.",
            &shown,
            Foreign::new(&place(&from)),
            Foreign::new(&place(&to))
        )));
    }
    if !resumed {
        out.block(
            Report::warning(sentence!("A member of {} didn't start again.", &shown))
                .next(cmd!("lnk agent team start {}", &shown), "start the team"),
        );
    }
    Ended::Back(err.into())
}

/// An earlier move of team `team` was ended in place of the one to `to`,
/// which is then asked again.
pub(crate) fn ended_now(team: &Name, to: Option<&link_workplace::Target>) -> Report {
    use link_workplace::Target;
    let again = match to {
        Some(Target::Here) => cmd!("lnk agent team move {} --here", team),
        Some(Target::On(machine)) => {
            cmd!(
                "lnk agent team move {} --on {}",
                team,
                Name::new("box", machine)
            )
        }
        Some(Target::Cloud { cloud, zone: None }) => cmd!(
            "lnk agent team move {} --cloud {}",
            team,
            Name::new("cloud", cloud)
        ),
        _ => cmd!("lnk agent team move {}", team),
    };
    Report::error(sentence!(
        "An earlier move of {} ended before it finished, and is finished or taken back now.",
        team
    ))
    .next(again, "move it again")
}

/// Team `team_id`'s (`name`'s) move lock, refused while another move of
/// it holds it.
pub(crate) fn team_lock(team_id: &str, name: &str) -> Result<super::lock::MovingLock, Report> {
    try_team_lock(team_id)?.ok_or_else(|| {
        Report::error(sentence!(
            "{} is being moved already, by another lnk agent team move: wait for it.",
            Name::new("team", name)
        ))
        .exit(Exit::Usage)
    })
}
