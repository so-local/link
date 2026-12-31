//! A cut move finished where it went: the agent found stopped there is
//! started, as the move would have.

use link_agent::moved;
use link_format::{Foreign, Name, Out, Report, cmd, sentence};

use super::{End, Ending, Journal, of_agent};
use crate::moving::receiving::start_there;

/// The agent of `journal`'s move, whole and stopped where it went, started
/// there, unless the move asked for no start, a start of it here comes
/// next, or it's to be deleted: whether it answers there now. One that
/// doesn't start is said, with what starts it.
pub(crate) fn started_there(out: &mut Out, journal: &Journal, ending: Ending) -> bool {
    let starts = match (&journal.to, ending) {
        (_, Ending::Delete) | (End::Here, Ending::Start | Ending::StartAnyway) => false,
        _ => !journal.no_start,
    };
    let (true, Some(machine)) = (starts, journal.to.machine()) else {
        return false;
    };
    let from = journal.from.place();
    match start_there(&journal.name, &from, &machine, Some(&journal.move_id)) {
        Ok(_) => true,
        Err(err) => {
            let agent = Name::new("agent", &journal.name);
            out.block(
                Report::warning(sentence!(
                    "{} is on {}, and didn't start there.",
                    &agent,
                    Foreign::new(&journal.to.place())
                ))
                .why(link_format::Sentence::adopt(&format!("{err:#}")))
                .next(
                    cmd!("lnk agent start --agent {}", &agent),
                    "try again there",
                ),
            );
            false
        }
    }
}

/// Where the agent of `journal`, a move taken back, is now: here, by its
/// settings, unless a move here that didn't finish left them, else where
/// this computer's note puts it, else where it was.
pub(crate) fn now_at(journal: &Journal) -> anyhow::Result<End> {
    let here = link_agent::settings::id_of(&journal.name).as_ref() == Some(&journal.id);
    if here
        && !of_agent(&journal.id)?
            .iter()
            .any(|j| j.to == End::Here && j.unfinished().is_some())
    {
        return Ok(End::Here);
    }
    Ok(match moved::of_id(&journal.id)? {
        Some(note) if note.to.cloud => End::Hosted(note.to.name),
        Some(note) => End::Box(note.to.name),
        None => journal.from.clone(),
    })
}

/// What a start says of `who`, an agent or a team, that `account` may
/// still have.
pub(crate) fn could_run_twice(who: &Name, account: &str) -> Report {
    Report::warning(sentence!(
        "{} starts though {} didn't say how its move ended, so it could run in both places.",
        who,
        Foreign::new(account)
    ))
    .why(link_format::prose!(
        "If it's still there, delete it there: both would answer the same people."
    ))
}

/// `lnk agent start --anyway` of agent `name`.
pub(crate) fn start_anyway(name: &str) -> link_format::Command {
    cmd!(
        "lnk agent start --anyway --agent {}",
        Name::new("agent", name)
    )
}
