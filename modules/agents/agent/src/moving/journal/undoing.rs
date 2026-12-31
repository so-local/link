//! A move that didn't finish, taken back: its copy where it was going
//! removed, once the one it left is known to be whole.

use link_agent::moved;
use link_agent_place::Ended;
use link_format::{Foreign, Name, Note, Out, Report, Sentence, cmd, prose, sentence};

use super::{End, Ending, Journal, Step};
use crate::moving::away::take_back;
use crate::moving::machines::{boxes, reach};
use crate::moving::place;
use crate::moving::sending::Source;
use crate::moving::there::{There, Whole, hosted, there};

/// The copy a move left where it took the agent from.
enum Left {
    /// There, whole, or the agent went on from there and is whole
    /// elsewhere: that place's word.
    Whole(Whole),
    /// Gone or going, or with its box.
    Gone,
    /// That place doesn't say.
    Unknown,
}

/// What's left of the agent where `journal`'s move took it from, asked now.
fn left_whole(out: &mut Out, journal: &Journal, source: &Source) -> Left {
    let left = match source.there(out, &journal.name, &journal.id) {
        Some(There::Running(whole) | There::Stopped(whole)) => return Left::Whole(whole),
        Some(There::Absent | There::Partial) => Left::Gone,
        Some(There::Unreachable) if journal.from.machine().is_some_and(|m| !listed(&m)) => {
            Left::Gone
        }
        _ => Left::Unknown,
    };
    // It may have gone on since: where it is now wins over an old move.
    match went_on(journal) {
        Some(whole) => Left::Whole(whole),
        None => left,
    }
}

/// Where the agent of an old move is whole by now, if that's neither end
/// of it: here, or where this computer's note puts it, as that place
/// says.
fn went_on(journal: &Journal) -> Option<Whole> {
    let (name, id) = (&journal.name, &journal.id);
    let whole = |at: &Option<String>| there(at, name, id).has_all();
    if journal.to != End::Here
        && journal.from != End::Here
        && let Some(whole) = whole(&None)
    {
        return Some(whole);
    }
    // One that can't be read says nothing, so no copy goes for it.
    let to = moved::of_id(id).ok()??.to;
    if to.cloud {
        return hosted(&to.name, id);
    }
    let end = |end: &End| matches!(end, End::Box(name) if *name == to.name);
    match end(&journal.from) || end(&journal.to) {
        true => None,
        false => whole(&Some(to.name)),
    }
}

/// What became of a move that didn't finish, for where it was going.
pub(crate) enum Undone {
    /// Nothing of it is left there.
    Gone,
    /// A copy stopped there that couldn't be removed yet, or an account
    /// that didn't say the move is over: the journal keeps it, for the
    /// next move or start to finish.
    Kept,
    /// It may run there: started, and that machine doesn't answer or
    /// couldn't stop it. It stays stopped where it was, so it never
    /// answers in two places.
    Held,
    /// The account it left didn't say it answers there again: the copy
    /// that came is kept, stopped, as it may be the last.
    Unsaid,
    /// Nobody can say the agent is whole where it was, so its copy where it
    /// was going is kept, as it may be the last: whole on that place, the one
    /// it left gone, or none while a box doesn't say.
    Last(Option<Whole>),
    /// An account took the switch, its answer lost: the agent answers
    /// there, on this machine by its name, and the move is to be finished.
    Switched(Whole, String),
}

/// What's to be done where a move was going, once each end was asked:
/// nothing is removed before every copy a move of a team left is judged.
pub(in crate::moving) enum Judged {
    /// Nothing of it is there.
    Nothing,
    /// Its copy there goes, or is stopped at least: the agent is whole
    /// elsewhere, as that place says.
    Goes(There, Whole),
    /// [`Undone::Last`].
    Last(Option<Whole>),
}

/// What's to be done of the copy `journal`'s move left on `to`, a machine:
/// each end asked now, and nothing changed.
pub(in crate::moving) fn judge(
    out: &mut Out,
    journal: &Journal,
    source: &Source,
    to: &Option<String>,
) -> Judged {
    let there = landed(journal, to);
    match there {
        There::Absent => return Judged::Nothing,
        There::Unreachable if !listed(to) => return Judged::Nothing,
        _ => {}
    }
    match (left_whole(out, journal, source), there) {
        (Left::Whole(whole), there) => Judged::Goes(there, whole),
        (Left::Gone, There::Running(there) | There::Stopped(there)) => Judged::Last(Some(there)),
        _ => Judged::Last(None),
    }
}

/// What of the agent is on `to`, where `journal`'s move took it: that place
/// told the move is over first, so nothing of it lands there later. One
/// that isn't told is as one that doesn't answer, but where it runs there.
fn landed(journal: &Journal, to: &Option<String>) -> There {
    let (name, id) = (&journal.name, &journal.id);
    // Put in place there, as that place said: nothing is still to land.
    let came = matches!(
        journal.step,
        Step::Switched | Step::Starting | Step::Answered
    );
    let told = came || over(to, id, &journal.move_id);
    match there(to, name, id) {
        there @ (There::Running(_) | There::Unreachable) => there,
        there if told => there,
        _ => There::Unreachable,
    }
}

/// `to` told that move `move_id` of agent `id` is over (`lnk agent receive
/// --over`): whether it was.
fn over(to: &Option<String>, id: &str, move_id: &str) -> bool {
    let mut told = link_core::lnk();
    if let Some(name) = to {
        told.args(["box", "run", name, "--"]);
    }
    told.args(["agent", "receive", "--over", move_id, "--agent-id", id]);
    let output = told.stdin(std::process::Stdio::null()).output();
    let is = output.as_ref().is_ok_and(|output| output.status.success());
    if !is {
        link_format::answered("say there that the move is over", output);
    }
    is
}

/// Where agent `journal` was going, after a move that didn't finish
/// there: its copy there stopped and removed, or the account there told
/// the move is over (`agent-abort`). On a box that doesn't answer, or an
/// account that doesn't say so, kept for later, unless it may have
/// started there.
pub(crate) fn undo_there(out: &mut Out, journal: &Journal, source: &Source) -> Undone {
    let to = match &journal.to {
        End::Hosted(account) => {
            let ended = journal.abort_at(out, account);
            return hosted_undone(journal, ended);
        }
        End::Here => None,
        End::Box(name) => Some(name.clone()),
    };
    if matches!(journal.from, End::Hosted(_)) {
        return undo_from_hosted(out, journal, source, &to);
    }
    let judged = judge(out, journal, source, &to);
    undo(out, journal, source, &to, judged)
}

/// Whether the agent of `journal`'s move may have started where it was
/// going.
fn may_run(journal: &Journal) -> bool {
    matches!(journal.step, Step::Switched | Step::Starting) && !journal.no_start
}

/// Whether the agent of `journal`'s move, whose start on `to` was asked for
/// and failed, is stopped there for certain: only then is a move taken back.
/// It's paused there for this move, not only stopped: a start still at work
/// there ends first, or finds it held and doesn't run it.
pub(in crate::moving) fn stopped_there(journal: &Journal, to: &Option<String>) -> bool {
    let (name, id) = (&journal.name, &journal.id);
    let held = crate::moving::sending::pause_by_id(to, id, &journal.move_id);
    match there(to, name, id) {
        There::Running(_) | There::Unknown => false,
        There::Unreachable => !listed(to),
        There::Stopped(_) => held,
        There::Partial | There::Absent => true,
    }
}

/// [`undo_there`] of a copy on `to`, as it's `judged`.
pub(in crate::moving) fn undo(
    out: &mut Out,
    journal: &Journal,
    source: &Source,
    to: &Option<String>,
    judged: Judged,
) -> Undone {
    let (there, whole) = match judged {
        Judged::Nothing => return Undone::Gone,
        Judged::Last(last) => return Undone::Last(last),
        Judged::Goes(there, whole) => (there, whole),
    };
    // It may have worked there since: this move's own start of it, or yours.
    let worked = journal.step == Step::Back || matches!(there, There::Running(_));
    let gone = !matches!(there, There::Unreachable) && take_back(out, journal, to, source, &whole);
    if gone && worked {
        out.block(Note(sentence!(
            "The copy of {} on {} is gone. What it had there is set aside there, in {}.",
            Name::new("agent", &*journal.name),
            Foreign::new(&place(to)),
            link_format::Path::new(moved::files_dir())
        )));
    }
    match there {
        _ if gone => Undone::Gone,
        // Not removed, so maybe not stopped: it stays stopped where it was.
        There::Running(_) => Undone::Held,
        // What of it is there can't be read, or nothing answers: held
        // stopped where it was while it may run there.
        There::Unknown | There::Unreachable if may_run(journal) => Undone::Held,
        _ => Undone::Kept,
    }
}

/// [`undo_there`] of a move from an account that hosts agents to machine
/// `to`: the copy there stopped, and deleted only once the account says the
/// agent answers with it again.
fn undo_from_hosted(
    out: &mut Out,
    journal: &Journal,
    source: &Source,
    to: &Option<String>,
) -> Undone {
    let (name, id) = (&journal.name, &journal.id);
    let mut at = landed(journal, to);
    if matches!(at, There::Running(_) | There::Unknown) {
        crate::moving::sending::stop_by_id(to, name, id);
        at = there(to, name, id);
    }
    match at {
        There::Running(_) => return Undone::Held,
        There::Unreachable if !listed(to) => return Undone::Gone,
        There::Unreachable | There::Unknown if may_run(journal) => return Undone::Held,
        _ => {}
    }
    let Some(There::Running(whole)) = source.there(out, name, id) else {
        return Undone::Unsaid;
    };
    match at {
        There::Unreachable => Undone::Kept,
        There::Absent => Undone::Gone,
        _ if take_back(out, journal, to, source, &whole) => Undone::Gone,
        _ => Undone::Kept,
    }
}

/// What became of `journal`'s move to an account that hosts agents, which
/// says it `ended` so. Where that can't be told, one the switch may have
/// reached, which starts the agent as it takes it, holds it stopped where
/// it was; one still copying is kept. A switch is believed only once the
/// agent was paused for one: before that it answers where it was.
pub(crate) fn hosted_undone(journal: &Journal, ended: Option<Ended>) -> Undone {
    let may_have_switched = matches!(journal.step, Step::Paused | Step::Switched | Step::Answered);
    let whole = ended.as_ref().and_then(|ended| journal.came(ended));
    match ended {
        Some(Ended::Undone(_)) => Undone::Gone,
        Some(Ended::Switched(at)) if may_have_switched => match whole {
            Some(whole) => Undone::Switched(whole, at.machine),
            None => Undone::Held,
        },
        _ if may_have_switched => Undone::Held,
        _ => Undone::Kept,
    }
}

/// A move whose switch the account it went to took, its answer lost: it's
/// finished, the agent answering on `place`'s `machine`.
pub(crate) fn switched_unheard(out: &mut Out, agent: &Name, place: &str, machine: &str) {
    out.block(Note(sentence!(
        "The move had switched, and its answer was lost: {} answers on {} ({}).",
        agent,
        Foreign::new(place),
        Foreign::new(machine)
    )));
}

/// Whether `to` is a box that's gone, as it's asked now: one that doesn't
/// answer, and is none of yours any more ([`listed`]).
pub(in crate::moving) fn gone(to: &Option<String>) -> bool {
    let Some(name) = to else { return false };
    reach(name).is_err() && !listed(to)
}

/// `who`, an agent or a team, answered on `to`, or was starting there by
/// `step`, which is gone since: the copy it left is kept.
pub(in crate::moving) fn lost_there(out: &mut Out, who: &Name, step: Step, to: &str) {
    out.block(
        Report::warning(match step {
            Step::Starting => {
                sentence!(
                    "{} was starting on {}, which is gone.",
                    who,
                    Foreign::new(to)
                )
            }
            _ => sentence!("{} answered on {}, which is gone.", who, Foreign::new(to)),
        })
        .why(prose!(
            "What it did there since is lost. The copy it left is kept."
        )),
    );
}

/// The one of `agent` (`id`) that answered on `to` went with it, and its
/// copy on `from` was going, or gone, by then: no copy of it is whole. One
/// to delete it goes on to delete what's left.
pub(in crate::moving) fn lost_whole(
    agent: &Name,
    id: &str,
    (from, to): (&str, &str),
    ending: Ending,
) -> Result<(), Report> {
    if ending == Ending::Delete {
        // What's left here is only to delete now, wherever it went.
        if let Some(mut note) = moved::of_id(id)?
            && link_agent::settings::Settings::path_of(&note.name).exists()
        {
            note.returned = true;
            note.save()?;
        }
        return Ok(());
    }
    Err(Report::error(sentence!(
        "{} answered on {}, which is gone, and its copy on {} had left for it.",
        agent,
        Foreign::new(to),
        Foreign::new(from)
    ))
    .why(prose!("No whole copy of it is left."))
    .next(
        cmd!("lnk agent restore --agent {}", agent),
        "bring it back from its last backup, if it has one",
    ))
}

/// Agent `name` answered on `to`, or was starting there by `step`, which
/// doesn't have it whole now, or doesn't say
/// (`silent`): the copy it left on `from` is kept, stopped, as it may be the
/// last.
pub(in crate::moving) fn isnt_there(
    name: &str,
    (from, to): (&End, &End),
    step: Step,
    silent: bool,
) -> Report {
    let (who, from, at) = (&Name::new("agent", name), from.place(), to.place());
    if !silent {
        return Report::error(match step {
            Step::Starting => sentence!(
                "{} was starting on {}, and isn't whole there now.",
                who,
                Foreign::new(&at)
            ),
            _ => sentence!(
                "{} answered on {}, and isn't whole there now.",
                who,
                Foreign::new(&at)
            ),
        })
        .why(prose!(
            "Its copy on {} is kept, stopped: it may have gone on somewhere else, and one place \
             runs an agent at a time.",
            Foreign::new(&from)
        ))
        .next(
            super::start_anyway(name),
            "start the copy that's kept, if it runs nowhere else",
        );
    }
    let report = Report::error(match step {
        Step::Starting => sentence!(
            "{} was starting on {}, which doesn't say what it has now.",
            who,
            Foreign::new(&at)
        ),
        _ => sentence!(
            "{} answered on {}, which doesn't say what it has now.",
            who,
            Foreign::new(&at)
        ),
    })
    .why(prose!(
        "Its copy on {} is kept, stopped, until it does: the next move or start here then \
         finishes the move.",
        Foreign::new(&from)
    ));
    match to {
        End::Box(name) => report.next(
            cmd!("lnk box start {}", Name::new("box", name)),
            "start the box if it's stopped",
        ),
        _ => report.next(cmd!("lnk agent list"), "see where the agent is"),
    }
}

/// Whether box `to` is one of yours still: lost (removed, or its cloud
/// gone), nothing of the agent can run there.
pub(in crate::moving) fn listed(to: &Option<String>) -> bool {
    let Some(name) = to else { return true };
    boxes(false).map_or(true, |boxes| {
        boxes.iter().any(|b| b.name == *name && !b.is_gone())
    })
}

/// A move of `who`, cut at `step`, finished where it went, on `to`, as what
/// it left went with `from`, its box.
pub(in crate::moving) fn went_with(out: &mut Out, who: &Name, step: Step, from: &str, to: &str) {
    let why = match step {
        Step::Back => prose!(
            "Its copy on {} is whole, so the move is finished there. What it did on the other \
             since is lost.",
            Foreign::new(to)
        ),
        _ => prose!(
            "Its copy on {} is whole, so the move is finished there.",
            Foreign::new(to)
        ),
    };
    out.block(
        Report::warning(sentence!(
            "{} was on {}, which is gone.",
            who,
            Foreign::new(from)
        ))
        .why(why),
    );
}

/// A move of `agent` (`id`) cut in its copy, from `from`, which is gone
/// since: what had come to `to` stays there.
pub(in crate::moving) fn copy_cut(out: &mut Out, agent: &Name, id: &str, from: &str, to: &str) {
    out.block(
        Report::warning(sentence!(
            "{} was on {}, which is gone, and its copy to {} was still under way.",
            agent,
            Foreign::new(from),
            Foreign::new(to)
        ))
        .why(prose!(
            "What had come isn't a whole agent. It stays on {} in {}, a folder you can delete. \
             {} brings the agent back from its last backup, if it has one.",
            Foreign::new(to),
            Foreign::new(&format!("~/.lnk/safe/agents/transfers/receiving/{id}")),
            cmd!("lnk agent restore --agent {}", agent)
        )),
    );
}

/// A move of `who` that isn't ended while a box it's between doesn't say
/// what it has: `report`, an error or a warning, with what ends it.
pub(in crate::moving) fn stands(
    report: fn(Sentence) -> Report,
    who: &Name,
    from: &End,
    to: &End,
) -> Report {
    let silent = match from.machine() {
        Some(machine) if gone(&machine) => to,
        _ => from,
    };
    let report = report(sentence!(
        "The only whole copy of {} may be on {}, stopped: {} doesn't say what it has.",
        who,
        Foreign::new(&to.place()),
        Foreign::new(&silent.place())
    ))
    .why(prose!(
        "No copy is removed or started until it does: the next move or start here then \
         finishes the move, or takes it back."
    ));
    match silent {
        End::Box(name) => report.next(
            cmd!("lnk box start {}", Name::new("box", name)),
            "start the box if it's stopped",
        ),
        _ => report,
    }
}
