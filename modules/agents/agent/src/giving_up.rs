//! `lnk agent chat-place remove <place>`: an agent goes on without a place
//! its chats were kept at before its settings named another.

use link_agent::adapter::{Adapter, Boxed};
use link_agent::settings::{Settings, records};
use link_agent::{bridge, service};
use link_format::{Done, Exit, Name, Note, Out, Question, Report, Sentence, Value, cmd, sentence};
use link_store_contract::storage::Collection;

/// Gives up `place`, once its owner agrees: nothing there is deleted, and
/// it's asked for the agent's chats no more until its settings name it
/// again.
pub(crate) fn remove(
    out: &mut Out,
    settings: &Settings,
    place: &str,
    yes: bool,
) -> Result<Done, Report> {
    let agent = Name::new("agent", &settings.name);
    let shown = Name::new("module", place);
    let preferred = settings.spec()?.spec.storage.unwrap_or_default();
    let places = link_agent::machine_settings::storage()?.resolve(&preferred);
    if places.of(Collection::Conversations) == place {
        return Err(Report::error(sentence!(
            "{} keeps its new chats at {}, so it can't go on without it.",
            &agent,
            &shown
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent start --storage.conversations file"),
            "keep new chats in its folder first",
        ));
    }
    let known = records::chats_at(&settings.name)?;
    if !known.iter().any(|kept| kept == place) {
        return Err(Report::error(sentence!(
            "{} has kept no chats at {} from this machine.",
            &agent,
            &shown
        ))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent chat list"), "see the chats it has"));
    }
    let (count, answers) = match asked(settings, place) {
        Ok(count) => (Some(count), true),
        Err(err) => {
            out.block(
                Report::warning(sentence!("{} doesn't answer now.", &shown))
                    .why(Sentence::adopt(&format!("{err:#}"))),
            );
            (records::chats_known(&settings.name, place)?, false)
        }
    };
    out.block(Note(match (count, answers) {
        (Some(1), true) => sentence!("It holds 1 chat of {}.", &agent),
        (Some(1), false) => sentence!("It held 1 chat of {} when it last answered.", &agent),
        (Some(count), true) => sentence!("It holds {} chats of {}.", Value::from(count), &agent),
        (Some(count), false) => sentence!(
            "It held {} chats of {} when it last answered.",
            Value::from(count),
            &agent
        ),
        (None, _) => sentence!("How many chats of {} it holds isn't known here.", &agent),
    }));
    out.block(Note(sentence!(
        "Its chats will no longer be listed or opened, and nothing at {} is deleted.",
        &shown
    )));
    out.block(Note(sentence!(
        "A chat limited to some tools only there may use them all from now on."
    )));
    let sure = Question::confirm(
        sentence!("Go on without the chats of {} at {}?", &agent, &shown),
        false,
    )
    .yes(yes);
    if !out.ask(sure)? {
        out.block(Note(sentence!("Nothing changed.")));
        return Ok(Done::shown());
    }
    records::forget_chats_at(&settings.name, place)?;
    let done = Done::success(sentence!("{} goes on without {}.", &agent, &shown));
    Ok(match service::running_anywhere(&settings.name) {
        // It was told of the place as it started.
        true => done.next(cmd!("lnk agent restart"), "it goes on so once restarted"),
        false => done.next(cmd!("lnk agent chat list"), "see the chats it has"),
    })
}

/// How many of `settings`' chats `place` holds now, asked while it may be
/// stopped.
fn asked(settings: &Settings, place: &str) -> anyhow::Result<u64> {
    let harness = settings.harness();
    let mut boxed = Boxed::new(settings, harness)?;
    crate::conversations::keeping_folders(&mut boxed, &Adapter::find(harness)?, settings)?;
    match bridge::StoragePlan::of(settings, &boxed)? {
        Some(plan) => Ok(held(&plan, settings, place)?.chats),
        None => anyhow::bail!("{harness} is given no bridge to it"),
    }
}

/// What `place`, one of `plan`'s, holds of `settings`' chats.
pub(crate) fn held(
    plan: &bridge::StoragePlan,
    settings: &Settings,
    place: &str,
) -> anyhow::Result<link_agent::archives::HeldThere> {
    let me = settings.identity();
    let whose = link_store_contract::store::Agent {
        id: me.agent.clone(),
        owner: me.owner.clone(),
    };
    let folders = settings.folder().state(Collection::Conversations);
    link_agent::archives::held_there(&plan.driver_at(&me.agent, place)?, &whose, &folders)
}
