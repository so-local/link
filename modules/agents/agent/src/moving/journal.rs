//! A move's journal, on the computer running it: `~/.lnk/safe/agents/transfers/moving/<id>.toml`,
//! beside its lock, one for each of the agent's moves not over yet. It
//! says where the agent goes from and to, and how far the move got. A move whose `lnk` ended without a word (killed, the
//! computer off or out of battery) leaves it behind, and the next `lnk
//! agent move` or `lnk agent start` of that agent here finishes the move
//! or takes it back, so the agent answers in one place, never two and
//! never none.

mod finishing;
mod restoring;
mod undoing;

pub(crate) use finishing::{could_run_twice, now_at, start_anyway, started_there};

pub(crate) use restoring::{
    Restore, arriving, check_whole, gone_with, half_arrived, half_restored, not_arrived,
    note_arrival, note_restore, restoring,
};
pub(super) use undoing::{
    Judged, copy_cut, gone, isnt_there, judge, listed, lost_there, lost_whole, stands,
    stopped_there, undo, went_with,
};
pub(crate) use undoing::{Undone, hosted_undone, switched_unheard, undo_there};

use anyhow::anyhow;
use link_format::WithinExt;
use std::path::PathBuf;

use link_agent::moved;
use link_format::{Foreign, Name, Note, Out, Report, cmd, sentence};
use serde::{Deserialize, Serialize};

use super::lock::try_moving_lock;
use super::sending::{Source, abort, said};
use super::there::{There, Whole, there};
use super::{hosted_place, place};
use link_agent_place::Ended;

/// One end of a move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "name")]
pub(crate) enum End {
    /// This computer.
    Here,
    /// A box, by its name.
    Box(String),
    /// A cloud account that hosts agents, by its name.
    Hosted(String),
}

/// The boxes of a cut move from `from` to `to`, at `step`, kept from being
/// deleted until it's settled. One whose deletion was cut off is as one that
/// doesn't answer ([`there`]), so nothing is settled by it: refused, as
/// [`stays`](super::machines::stays) says, where one of the `agents` it
/// moves (names and IDs) runs there or answered there. None before a start
/// (`ending`) of an agent that's whole here, with only that box's copy left
/// to remove: the move waits.
pub(crate) fn settling<'a>(
    (from, to): (&End, &End),
    step: Step,
    agents: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    ending: Ending,
) -> anyhow::Result<Option<Vec<link_box_contract::going::Hold>>> {
    use super::machines::{cut_off, stays, waits};
    let starts = matches!(ending, Ending::Start | Ending::StartAnyway);
    let mut held = Vec::new();
    for end in [from, to] {
        let End::Box(name) = end else { continue };
        let hold = waits(name)?;
        if cut_off(name, &hold)? {
            let answered = end == to && matches!(step, Step::Starting | Step::Answered);
            if answered
                || agents
                    .clone()
                    .any(|(agent, id)| super::there::runs_on(name, agent, id))
            {
                stays(name)?;
            }
            if starts && matches!(step, Step::Starting | Step::Answered) && *to == End::Here {
                return Ok(None);
            }
        }
        held.push(hold);
    }
    Ok(Some(held))
}

impl End {
    /// As the move names a machine: a box's name, or none for this
    /// computer; none at all for an account.
    pub(super) fn machine(&self) -> Option<Option<String>> {
        match self {
            End::Here => Some(None),
            End::Box(name) => Some(Some(name.clone())),
            End::Hosted(_) => None,
        }
    }

    pub(crate) fn place(&self) -> String {
        match self {
            End::Here => place(&None),
            End::Box(name) => place(&Some(name.clone())),
            End::Hosted(account) => hosted_place(account),
        }
    }
}

/// How far a move got.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Step {
    /// The copy, the agent answering where it was.
    Copy,
    /// Paused where it was for the switch: nothing of it started where
    /// it goes (`receive --no-start`), but an account that hosts agents
    /// starts it as it takes its switch.
    Paused,
    /// Put in place where it goes, or taken there: this move asked for no
    /// start of it there.
    Switched,
    /// Its start where it goes was asked for, or is about to be: the copy
    /// there may have worked since, so it's the newest, running or stopped,
    /// and the move is only ever finished.
    Starting,
    /// Answering where it went: where it was is to delete its copy.
    Answered,
    /// Answering where it was again: a copy stopped where it was going
    /// is to be removed.
    Back,
}

/// A move of an agent from this computer, as far as it got.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Journal {
    pub(crate) name: String,
    pub(crate) id: String,
    /// The service it acts as, which its secrets are given to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) service: Option<String>,
    pub(crate) move_id: String,
    pub(crate) from: End,
    pub(crate) to: End,
    #[serde(default)]
    pub(crate) no_start: bool,
    /// Credentials kept at the source when a host supplies its models.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) without: Vec<link_secret_contract::Use>,
    pub(crate) step: Step,
    /// The machine it answers on, once it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) at: Option<moved::Place>,
}

/// Agent `id`'s journals, its moves not over yet: a move ended `back`
/// (its stopped copy kept where it went, to remove) beside the move after
/// it, never saved over.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Journals {
    #[serde(default, rename = "move")]
    moves: Vec<Journal>,
    /// The boxes whose key to the agent's buckets couldn't be revoked, to
    /// try again ([`super::buckets::revoke`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) unrevoked: Vec<String>,
    /// A restore of it that hasn't finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    restoring: Option<Restore>,
    /// The move, by its ID, that's putting it in place here: not all of it
    /// is here until that's done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arriving: Option<String>,
}

link_files::specification!(Journals, include_str!("journal/journals.schema.toml"));

/// Each agent's moves under way, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Journals>()
}

/// Every agent's moves not over yet, each its own: a whole team's are
/// [`super::teams::members_moving`]. One that can't be read is an error,
/// never taken for none.
pub(crate) fn every() -> anyhow::Result<Vec<Journal>> {
    let dir = link_files::layout::Hidden::Moving.path();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).within(format!("reading {}", dir.display())),
    };
    let mut every = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".toml"))
        {
            every.extend(Journals::load(id)?.moves);
        }
    }
    Ok(every)
}

impl Journals {
    fn path(id: &str) -> PathBuf {
        link_files::layout::Hidden::Moving
            .path()
            .join(format!("{id}.toml"))
    }

    /// Agent `id`'s, those a move left. A journal this `lnk` can't read,
    /// as one a newer release wrote, is refused, naming the upgrade: never
    /// taken for none, which would forget a move under way.
    pub(crate) fn load(id: &str) -> anyhow::Result<Journals> {
        Self::load_from(&Self::path(id), id)
    }

    /// [`Journals::load`] from the file at `path`.
    fn load_from(path: &std::path::Path, id: &str) -> anyhow::Result<Journals> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Journals::default()),
            Err(e) => return Err(e).within(format!("reading {}", path.display())),
        };
        let mut journals = link_files::saved::parse::<Journals>(&text)
            .within(format!("reading {}", path.display()))?;
        journals.moves.retain(|j| j.id == id);
        Ok(journals)
    }

    /// Saved, agent `id`'s file gone once nothing is left.
    pub(crate) fn save(&self, id: &str) -> anyhow::Result<()> {
        if self.moves.is_empty()
            && self.unrevoked.is_empty()
            && self.restoring.is_none()
            && self.arriving.is_none()
        {
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&Self::path(id)),
                std::fs::remove_file(Self::path(id)),
            );
            return Ok(());
        }
        link_files::write_private(&Self::path(id), link_files::saved::print(self)?.as_bytes())?;
        Ok(())
    }
}

/// Whether a move of agent `id` on this computer has it paused or
/// switching: not answering where it was, maybe not yet where it goes.
/// A team's move under way here counts for each of its members.
pub(crate) fn switching(id: &str) -> anyhow::Result<bool> {
    Ok(crate::teams::moving::switching(id)?
        || super::teams::switching(id)?
        || Journals::load(id)?
            .moves
            .iter()
            .any(|j| matches!(j.step, Step::Paused | Step::Switched | Step::Starting)))
}

/// A move that keeps an agent from running here: it may answer at its other
/// end, or that end hasn't let it go.
pub(crate) struct Unfinished {
    pub(crate) move_id: String,
    /// That other end, as a person reads it.
    pub(crate) there: String,
}

/// The move of agent `id`, its own or its team's, that keeps it from
/// running here, if one does.
pub(crate) fn unfinished(id: &str) -> anyhow::Result<Option<Unfinished>> {
    if let Some(unfinished) = crate::teams::moving::unfinished(id)? {
        return Ok(Some(unfinished));
    }
    if let Some(unfinished) = super::teams::unfinished(id)? {
        return Ok(Some(unfinished));
    }
    Ok(Journals::load(id)?
        .moves
        .iter()
        .find_map(Journal::unfinished))
}

/// Whether agent `name` (`id`) is held only by a move of its own from here
/// that was cut before it paused it: nothing of it can run elsewhere.
pub(crate) fn cut_unpaused(id: &str, name: &str) -> anyhow::Result<bool> {
    let team =
        crate::teams::moving::unfinished(id)?.is_some() || super::teams::unfinished(id)?.is_some();
    Ok(!team
        && !link_agent::bridge::paused(name)
        && Journals::load(id)?
            .moves
            .iter()
            .filter(|j| j.unfinished().is_some())
            .all(|j| j.from == End::Here && j.step == Step::Paused))
}

/// Forgets agent `id`'s moves, once it's deleted here: whatever they had
/// left to do was asked for first.
pub(crate) fn forget(id: &str) {
    for left in [Journals::path(id), super::claim::path(id)] {
        link_format::aside_unless_missing(&left, std::fs::remove_file(&left));
    }
}

/// Every move of agent `id` that isn't over, its own and its team's to or
/// from a box.
fn of_agent(id: &str) -> anyhow::Result<Vec<Journal>> {
    let mut moves = Journals::load(id)?.moves;
    let teams = super::teams::members_moving()?;
    moves.extend(teams.into_iter().filter(|member| member.id == id));
    Ok(moves)
}

/// The box a copy of agent `id`, stopped, is still on, if a move taken
/// back, its own or its team's, left one.
pub(crate) fn copy_left(id: &str) -> anyhow::Result<Option<String>> {
    Ok(of_agent(id)?.iter().find_map(|j| match &j.to {
        End::Box(name) if j.step == Step::Back => Some(name.clone()),
        _ => None,
    }))
}

/// Whether a move of agent `id` is under way on this computer: its journal
/// is here, until the move is over or taken back, or its team's is. One
/// that can't be read may hold a move.
pub(crate) fn under_way(id: &str) -> bool {
    Journals::load(id).map_or(true, |journals| !journals.moves.is_empty())
        || super::teams::under_way(id).unwrap_or(true)
        || crate::teams::moving::unfinished(id).map_or(true, |team| team.is_some())
}

impl Journal {
    /// What keeps the agent from running here, of this move: gone from
    /// here, or come here and not switched. One come here and switched
    /// answers here.
    pub(super) fn unfinished(&self) -> Option<Unfinished> {
        let there = match (&self.from, &self.to, self.step) {
            (End::Here, to, Step::Paused | Step::Switched | Step::Starting | Step::Answered) => to,
            (from, End::Here, Step::Paused | Step::Back) => from,
            _ => return None,
        };
        Some(Unfinished {
            move_id: self.move_id.clone(),
            there: there.place(),
        })
    }

    /// A move to a box taken back: the key made for that box revoked, and
    /// one made again where the agent stays, on a box
    /// ([`super::buckets::key_back`]).
    pub(crate) fn key_back(&self, out: &mut Out) {
        if let End::Box(to) = &self.to {
            let stays_on = match &self.from {
                End::Box(name) => Some(name.as_str()),
                _ => None,
            };
            if !matches!(self.from, End::Hosted(_)) {
                super::buckets::key_back(out, (&self.id, &self.name), to, stays_on);
            }
        }
    }

    pub(crate) fn save(&self) -> anyhow::Result<()> {
        let mut journals = Journals::load(&self.id)?;
        journals.moves.retain(|j| j.move_id != self.move_id);
        journals.moves.push(self.clone());
        journals
            .save(&self.id)
            .within("noting how far the move got")
    }

    /// Step `step` reached, noted before what comes after it.
    pub(crate) fn reached(&mut self, step: Step) -> anyhow::Result<()> {
        self.step = step;
        self.save()
    }

    /// Its start where it goes failed, and it's stopped there: noted that
    /// the move is taken back. Whether it could be.
    pub(crate) fn taking_back(&mut self) -> bool {
        let noted = self.reached(Step::Switched);
        let is = noted.is_ok();
        link_format::Reported::reported(noted, "note that the move is taken back");
        is
    }

    /// Whether a copy an account can't speak for may be started all the
    /// same: the one it left on a machine for an account, or the one that
    /// came here from one.
    fn may_start_anyway(&self) -> bool {
        match (&self.from, &self.to) {
            (End::Hosted(_), End::Here) => {
                link_agent::settings::Settings::path_of(&self.name).exists()
            }
            (End::Here | End::Box(_), End::Hosted(_)) => true,
            _ => false,
        }
    }

    /// `refused`, with the way to start the agent all the same, where one
    /// is left.
    fn or_anyway(&self, refused: anyhow::Error) -> Report {
        let report = Report::from(refused);
        match self.may_start_anyway() {
            true => report.next(
                start_anyway(&self.name),
                "start it all the same, if the cloud no longer has it: it could then run twice",
            ),
            false => report,
        }
    }

    /// The move forgotten, the place it went to or came from never having
    /// said how it ended: the copy left starts, maybe beside another.
    fn forget(&self, out: &mut Out) {
        self.remove();
        let account = match &self.from {
            End::Hosted(_) => self.from.place(),
            _ => self.to.place(),
        };
        out.block(could_run_twice(&Name::new("agent", &self.name), &account));
    }

    /// The move is over: nothing of it is left to finish or take back.
    pub(crate) fn remove(&self) {
        // Unreadable, the file is left as it is, for the next move or
        // start to refuse by name.
        let Ok(mut journals) = Journals::load(&self.id) else {
            return;
        };
        journals.moves.retain(|j| j.move_id != self.move_id);
        link_format::Reported::reported(journals.save(&self.id), "save the moves' journal");
    }

    /// Where the move takes it from, as the move does.
    fn source(&self) -> anyhow::Result<Source> {
        Ok(match &self.from {
            End::Here => Source::Machine(None, self.move_id.clone()),
            End::Box(name) => Source::Machine(Some(name.clone()), self.move_id.clone()),
            End::Hosted(account) => Source::Hosted {
                account: Box::new(link_agent_place::account(account).within(format!(
                    "{} isn't a cloud account here",
                    hosted_place(account)
                ))?),
                move_id: self.move_id.clone(),
            },
        })
    }

    /// Account `name`, hosting an end of the move, told it's over: how it
    /// ended, none when that can't be told.
    fn abort_at(&self, out: &mut Out, name: &str) -> Option<Ended> {
        let account = link_agent_place::account(name)?;
        said(out, abort(&account, &self.move_id))
    }

    /// The account the move went to saying it `ended` with the agent there:
    /// its word that it has all of it.
    pub(crate) fn came(&self, ended: &Ended) -> Option<Whole> {
        let End::Hosted(name) = &self.to else {
            return None;
        };
        Whole::came(&link_agent_place::account(name)?, &self.id, ended)
    }

    /// Whether the end `end` says the move is taken back ([`Self::abort_at`]),
    /// as one no account hosts does.
    fn undone_at(&self, out: &mut Out, end: &End) -> bool {
        let End::Hosted(name) = end else {
            return true;
        };
        matches!(self.abort_at(out, name), Some(Ended::Undone(_)))
    }
}

/// What an earlier move that hasn't ended is ended for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ending {
    /// The agent's next move.
    Move,
    /// `lnk agent start`, which starts it here next.
    Start,
    /// `lnk agent start --anyway`: here too where a cloud account can't
    /// say how the move ended, though it may then run in both places.
    StartAnyway,
    /// `lnk agent delete`: a team that's all here has its account let go of
    /// it too, or a copy of the member would stay there.
    Delete,
}

/// The agent is whole where `journal`'s move took it, as that place says:
/// where it was deletes its copy, and what this computer notes follows
/// it. The journal goes once that copy has gone; while it stays (`lnk
/// agent left` refused there, its keys kept), the journal is kept at
/// [`Step::Answered`], so the next move or start of it here removes it
/// before anything starts. Whether it went, or an error, before any of
/// it, when this computer's note of the agent can't be read.
/// `new_box_keyless`: moving from a box to another, no key reaching its
/// buckets could be made for the new one. `gone`: its copy where it was
/// went already, a move cut just after it did, so `lnk agent left` isn't
/// asked there again. `say`: what of it stays where it was is said, as
/// one agent's move does; a team's says it once for every member.
pub(crate) fn went(
    out: &mut Out,
    journal: &Journal,
    source: &Source,
    whole: &Whole,
    (new_box_keyless, gone): (bool, bool),
    say: bool,
) -> anyhow::Result<bool> {
    let to = journal.to.machine().flatten();
    let hosted_target = journal.to.machine().is_none();
    let id = &journal.id;
    let machine = journal.at.as_ref().unwrap_or(whole.place());
    let note = moved::of_id(id)?;
    if !gone && !source.left(out, (&journal.name, id), &to, whole, say) {
        return Ok(false);
    }
    if let Some(from) = source.keys_at()
        && let Some(service) = &journal.service
    {
        // Its keys went with its copy there.
        link_format::Reported::reported(
            link_secret_contract::gone_from_without(service, &from, journal.without.clone()),
            "forget the secrets left on the machine it moved from",
        );
    }
    let from_box = match &journal.from {
        End::Box(name) => Some(name),
        _ => None,
    };
    // Between two other places: this computer's note follows it, or
    // starts, for one made there.
    if journal.from != End::Here && (to.is_some() || hosted_target) {
        let mut note = note
            .unwrap_or_else(|| moved::Note::new(Some(id.clone()), &journal.name, machine.clone()));
        note.to = machine.clone();
        link_format::Reported::reported(note.save(), "save the move's note");
    }
    // Here, it backs up with your accounts; on an account that hosts it,
    // with that account's: the box's keys go. To another box, the key
    // made for that box replaced them, unless none could be made
    // (`new_box_keyless`): then the old box's go too, and the new box has
    // no backups.
    if let Some(from_box) = from_box
        && (to.is_none() || new_box_keyless)
        && link_core::find_module("storage").is_some()
    {
        super::buckets::revoke(out, (id, &journal.name), std::slice::from_ref(from_box));
        if let (Some(to), true) = (&to, new_box_keyless) {
            out.block(Report::warning(sentence!(
                "{} has no backups on {}: no key reaching its buckets could be made for it.",
                Name::new("agent", &journal.name),
                Foreign::new(to)
            )));
        }
    }
    journal.remove();
    Ok(true)
}

/// Whether this computer's journals hold move `move_id` of agent `id`, its
/// own or its team's.
pub(crate) fn moves(id: &str, move_id: &str) -> anyhow::Result<bool> {
    let own = Journals::load(id)?.moves;
    Ok(own.iter().any(|j| j.move_id == move_id)
        || super::teams::holds(id, move_id)?
        || crate::teams::moving::holds(id, move_id)?)
}

/// `lnk agent start` of agent `name` (`id`), refused while a move or a
/// migration of it on this computer holds its lock: it would take the
/// agent out of its pause midway through that move's switch. A start
/// that's a part of a move, `during_move` (`lnk agent start
/// --during-move`), is let through for a move this computer's journal
/// holds: its own start where it lands, or its take-back's.
pub(crate) fn check_start(id: &str, name: &str, during_move: Option<&str>) -> anyhow::Result<()> {
    if let Some(move_id) = during_move {
        link_agent_contract::moving::check_move_id(move_id)?;
    }
    let lock = link_files::layout::Hidden::Moving
        .path()
        .join(format!("{id}.lock"));
    if !lock.exists() || super::lock::try_starting_lock(id)?.is_some() {
        return Ok(());
    }
    if let Some(move_id) = during_move
        && moves(id, move_id)?
    {
        crate::launching::held::part_of_move(name);
        return Ok(());
    }
    Err(link_format::refused(anyhow!(
        "{name} is being moved by another lnk: start it once that's over"
    )))
}

/// An earlier move of agent `id` from this computer that ended without a
/// word, finished or taken back before `lnk agent start` starts it here:
/// nothing while another `lnk agent move` holds it.
pub(crate) fn recover_before_start(out: &mut Out, id: &str, ending: Ending) -> Result<(), Report> {
    // A whole team's move it's in, for every member together.
    super::teams::recover_member(out, id, ending)?;
    if Journals::load(id)?.moves.is_empty() {
        return Ok(());
    }
    let Some(_lock) = try_moving_lock(id)? else {
        return Ok(());
    };
    recover(out, id, ending).map(|_| ())
}

/// An earlier move of agent `id` from this computer that ended without a
/// word (its journal left, its lock held by this `lnk` now), finished
/// where it may have answered, else taken back: whether there was one.
/// Before a start, here it's only let go of its pause. An error, changing nothing, when it can't be told
/// where it answers.
pub(crate) fn recover(out: &mut Out, id: &str, ending: Ending) -> Result<bool, Report> {
    let mut journals = Journals::load(id)?.moves;
    if journals.is_empty() {
        return Ok(false);
    }
    // Those ended `back` first: the last move's may then go on.
    journals.sort_by_key(|j| j.step != Step::Back);
    for journal in journals {
        recover_one(out, journal, ending)?;
    }
    Ok(true)
}

/// [`recover`] of one move, `journal`.
fn recover_one(out: &mut Out, mut journal: Journal, ending: Ending) -> Result<(), Report> {
    // Its boxes stay until it's settled, as while a move first runs.
    let ends = (&journal.from, &journal.to);
    let agents = std::iter::once((&*journal.name, &*journal.id));
    let Some(_held) = settling(ends, journal.step, agents, ending)? else {
        return Ok(());
    };
    let anyway = ending == Ending::StartAnyway && journal.may_start_anyway();
    let id = journal.id.clone();
    let id = id.as_str();
    let (name, from, to) = (
        journal.name.clone(),
        journal.from.place(),
        journal.to.place(),
    );
    let agent = Name::new("agent", &name);
    out.block(Note(sentence!(
        "An earlier move of {} from {} to {} ended before it finished: finishing it, or taking \
         it back.",
        &agent,
        Foreign::new(&from),
        Foreign::new(&to)
    )));
    let source = match journal.source() {
        Ok(source) => source,
        // Its account isn't connected here any more, so it can't be asked.
        Err(_) if anyway => {
            journal.forget(out);
            return Ok(());
        }
        Err(err) => return Err(journal.or_anyway(link_format::refused(err))),
    };
    // Whether it's stopped where it went.
    let mut stopped = false;
    let answering = match (journal.step, journal.to.machine()) {
        (Step::Copy, _) => {
            // Each account told, whether or not the other says so.
            let ended = [
                journal.undone_at(out, &journal.from),
                journal.undone_at(out, &journal.to),
            ];
            if ended.contains(&false) {
                out.block(Report::warning(sentence!(
                    "It was still copying, but {}'s cloud account didn't say the move is over: \
                     the next {} or {} of it here tells it again.",
                    &agent,
                    cmd!("lnk agent move"),
                    cmd!("lnk agent start")
                )));
                return Ok(());
            }
            journal.remove();
            if let (Some(source), Some(machine)) = (journal.from.machine(), journal.to.machine())
                && gone(&source)
            {
                copy_cut(out, &agent, id, &from, &place(&machine));
                return Ok(());
            }
            journal.key_back(out);
            out.block(Note(sentence!(
                "It was still copying: {} answers on {}, as it did.",
                &agent,
                Foreign::new(&from)
            )));
            return Ok(());
        }
        // It answered there, or may have: whether all of it is there still
        // is asked now, before the copy it left goes.
        (Step::Starting | Step::Answered, Some(machine)) => match there(&machine, &name, id) {
            There::Running(whole) => Some(whole),
            There::Stopped(whole) => {
                stopped = true;
                Some(whole)
            }
            // Gone since: the copy it left is the last, where that's whole.
            There::Unreachable if !listed(&machine) => {
                match source.there(out, &name, id) {
                    Some(There::Running(_) | There::Stopped(_)) => {}
                    Some(There::Absent | There::Partial) => {
                        journal.remove();
                        return lost_whole(&agent, id, (&from, &to), ending);
                    }
                    _ => return Err(stands(Report::error, &agent, &journal.from, &journal.to)),
                }
                lost_there(out, &agent, journal.step, &to);
                None
            }
            asked => {
                let silent = matches!(asked, There::Unknown | There::Unreachable);
                if ending == Ending::StartAnyway && !silent {
                    journal.forget(out);
                    return Ok(());
                }
                return Err(isnt_there(
                    &name,
                    (&journal.from, &journal.to),
                    journal.step,
                    silent,
                ));
            }
        },
        // An account answers as it takes the switch, and says so again.
        (Step::Answered, None) => match undo_there(out, &journal, &source) {
            Undone::Switched(whole, _) => Some(whole),
            // It says it hasn't it: the copy it left is taken back.
            Undone::Gone => None,
            _ => {
                if anyway {
                    journal.forget(out);
                    return Ok(());
                }
                return Err(isnt_there(
                    &name,
                    (&journal.from, &journal.to),
                    journal.step,
                    true,
                ));
            }
        },
        (step, Some(machine)) if step != Step::Back => match there(&machine, &name, id) {
            There::Running(whole) => Some(whole),
            There::Stopped(whole) if journal.no_start && step == Step::Switched => {
                stopped = true;
                Some(whole)
            }
            _ => None,
        },
        _ => None,
    };
    let undone = match answering {
        Some(_) => Undone::Gone,
        None => undo_there(out, &journal, &source),
    };
    let (answering, undone) = match undone {
        Undone::Switched(whole, machine) => {
            switched_unheard(out, &agent, &to, &machine);
            (Some(whole), Undone::Gone)
        }
        Undone::Last(Some(whole)) => {
            went_with(out, &agent, journal.step, &from, &to);
            stopped = true;
            (Some(whole), Undone::Gone)
        }
        Undone::Last(None) => {
            return Err(stands(Report::error, &agent, &journal.from, &journal.to));
        }
        undone => (answering, undone),
    };
    if let Some(whole) = answering {
        // Noted before the copy it left goes: from here on the move is only
        // ever finished.
        if journal.step != Step::Answered {
            journal.at.get_or_insert_with(|| whole.place().clone());
            journal.reached(Step::Answered)?;
        }
        // Cut once its copy where it was had gone, before the move heard
        // it: nothing is left there to remove, so the rest goes on.
        let gone = source.gone_or_stopped(&name, id, &whole);
        let answers = !stopped || started_there(out, &journal, ending);
        if !went(out, &journal, &source, &whole, (false, gone), true)? {
            if anyway {
                journal.forget(out);
                return Ok(());
            }
            return Err(journal.or_anyway(link_format::refused(anyhow!(
                "{name} answers on {to}, but its copy on {from} couldn't be removed: don't \
                 start it there, where it would answer beside this one. The next lnk agent move \
                 or lnk agent start of it here tries again."
            ))));
        }
        out.block(Note(match answers {
            true => sentence!(
                "{} answers on {}; {} deleted its copy.",
                &agent,
                Foreign::new(&to),
                Foreign::new(&from)
            ),
            false => sentence!(
                "{} is on {}, stopped; {} deleted its copy.",
                &agent,
                Foreign::new(&to),
                Foreign::new(&from)
            ),
        }));
        return Ok(());
    }
    if let Undone::Held = undone {
        if anyway {
            journal.forget(out);
            return Ok(());
        }
        return Err(journal.or_anyway(link_format::refused(anyhow!(
            "{name} may run on {}, which doesn't answer or couldn't stop it: it stays stopped on \
             {}, so it never answers in both. lnk agent move again once {} answers finishes the move or \
             takes it back.",
            to,
            from,
            to
        ))));
    }
    // Its box gone, and no copy where it went: there's nothing to resume.
    let lost = journal.from.machine().is_some_and(|from| gone(&from));
    if journal.step != Step::Back && !lost {
        let resumed = match (&journal.from, &undone) {
            // `start` starts it next, or a deletion ends it.
            (End::Here, _) if ending != Ending::Move => {
                super::claim::taken_back(id, &name, &journal.move_id)?;
                true
            }
            (_, Undone::Unsaid) => false,
            _ => source.resume(out, &name, id),
        };
        journal.key_back(out);
        // An account that doesn't say it answers there again: kept, as
        // far as it got, to tell it again.
        if !resumed && matches!(journal.from, End::Hosted(_)) {
            if anyway {
                journal.forget(out);
                return Ok(());
            }
            return Err(journal.or_anyway(link_format::refused(anyhow!(
                "{} didn't say {name} answers there again: the next lnk agent move or lnk \
                 agent start of it here tells it again.",
                from
            ))));
        }
        if !resumed {
            out.block(
                Report::warning(sentence!(
                    "{} didn't start on {}.",
                    &agent,
                    Foreign::new(&from)
                ))
                .next(cmd!("lnk agent start"), "try again there"),
            );
        }
    }
    // Taken back before, it may have gone on since: said where it is now.
    let at = match journal.step {
        Step::Back => now_at(&journal)?,
        _ => journal.from.clone(),
    };
    let from = at.place();
    // Not started here yet, by a start, or ever, by a deletion.
    let is = match (&at, ending) {
        _ if lost => "was",
        (End::Here, Ending::Start | Ending::StartAnyway | Ending::Delete) => "stays",
        _ => "answers",
    };
    match undone {
        Undone::Kept => {
            journal.reached(Step::Back)?;
            out.block(Note(sentence!(
                "{} {} on {}; its copy on {}, stopped, is removed once {} answers.",
                &agent,
                is,
                Foreign::new(&from),
                Foreign::new(&to),
                Foreign::new(&to)
            )));
        }
        _ => {
            journal.remove();
            out.block(Note(sentence!(
                "{} {} on {}; nothing of it is left on {}.",
                &agent,
                is,
                Foreign::new(&from),
                Foreign::new(&to)
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A journal a newer release wrote is refused, naming the upgrade,
    /// never read as no move: a pending move isn't forgotten after a
    /// rollback. One this release wrote reads back, and none is no move.
    #[test]
    fn journals_refuse_a_newer_schema() {
        let fixture = link_test_kit::TempDir::new("journal-newer");
        let path = fixture.canonicalize().unwrap().join("a1.toml");
        assert!(Journals::load_from(&path, "a1").unwrap().moves.is_empty());
        let journals = Journals {
            moves: vec![Journal {
                name: "main".into(),
                id: "a1".into(),
                service: None,
                move_id: "m1".into(),
                from: End::Here,
                to: End::Box("gcp-1".into()),
                no_start: false,
                without: Vec::new(),
                step: Step::Paused,
                at: None,
            }],
            unrevoked: Vec::new(),
            restoring: None,
            arriving: None,
        };
        let text = link_files::saved::print(&journals).unwrap();
        std::fs::write(&path, &text).unwrap();
        let read = Journals::load_from(&path, "a1").unwrap();
        assert_eq!(read.moves.len(), 1);
        assert_eq!(read.moves[0].step, Step::Paused);
        let newer = text.replace("schema = 1", "schema = 2");
        assert_ne!(newer, text);
        std::fs::write(&path, newer).unwrap();
        let refused = format!("{:#}", Journals::load_from(&path, "a1").err().unwrap());
        assert!(refused.contains("lnk upgrade"), "{refused}");
        assert!(refused.contains("a1.toml"), "{refused}");
    }

    /// A journal that's there but won't parse stops the move, recovery
    /// and a start's switching check, never read as no move.
    #[test]
    fn an_unreadable_journal_stops_the_move() {
        let fixture = link_test_kit::TempDir::new("journal-unreadable");
        let path = fixture.canonicalize().unwrap().join("a1.toml");
        std::fs::write(&path, "schema = 1\n[[move]\nname = ").unwrap();
        let refused = format!("{:#}", Journals::load_from(&path, "a1").err().unwrap());
        assert!(refused.contains("a1.toml"), "{refused}");
    }
}
