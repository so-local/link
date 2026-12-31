//! The stores an agent's collections are kept at: their drivers here, and
//! the programs its harness reads what's kept with.

use super::*;
use link_store_contract::storage::{Collection, FILE, SQLITE};

/// The storage bridge's plan for a start of `settings`' on harness
/// `boxed`: each place's driver installed, and each place its chats are
/// or were kept at asked for them, and noted while it holds any. One that holds none is let go of, and
/// one that doesn't answer is said.
pub(super) fn plan(
    settings: &Settings,
    boxed: &Boxed,
) -> Result<Option<bridge::StoragePlan>, Report> {
    let Some(mut plan) = bridge::StoragePlan::of(settings, boxed)? else {
        return Ok(None);
    };
    install(settings, &plan)?;
    let name = &settings.name;
    // One that runs until this start's last step may begin a chat where
    // it keeps them still.
    let keeping = match service::running_anywhere_each(std::slice::from_ref(name))[..] {
        [false] => None,
        _ => Some(bridge::Plan::load(name)),
    };
    let begins = |place: &str| match &keeping {
        None => false,
        Some(Ok(running)) => running
            .storage
            .as_ref()
            .is_some_and(|plan| plan.places.of(Collection::Conversations) == place),
        Some(Err(_)) => true,
    };
    let now = plan.places.of(Collection::Conversations).to_string();
    let afar = (![FILE, SQLITE].contains(&now.as_str())).then(|| now.clone());
    for place in plan.chats.clone().into_iter().chain(afar) {
        // Here since a restore or a new machine, its driver may not be.
        let held = link_core::modules::ensure(
            link_store_contract::store::module_for(&place),
            &format!("reading {name}'s chats kept at {place}"),
        )
        .and_then(|_| crate::giving_up::held(&plan, settings, &place));
        match held {
            Ok(held) if held.none && place != now && !begins(&place) => {
                settings::records::forget_chats_at(name, &place)?;
                plan.chats.retain(|kept| *kept != place);
            }
            Ok(held) => {
                if !held.none {
                    settings::records::note_chats_at(name, &place)?;
                }
                settings::records::note_chats_known(name, &place, held.chats)?;
            }
            Err(err) if place == now => {
                link_format::aside_failed(&format!("ask {place} for {name}'s chats"), &err);
            }
            Err(err) => link_format::aside(
                Report::warning(sentence!(
                    "{} doesn't answer, so the chats of {} there are left out.",
                    Name::new("module", &place),
                    Name::new("agent", name)
                ))
                .why(Sentence::adopt(&format!("{err:#}")))
                .next(
                    cmd!(
                        "lnk agent chat-place remove {} --agent {}",
                        &place,
                        Name::new("agent", name)
                    ),
                    "go on without it, if it's gone for good",
                ),
            ),
        }
    }
    Ok(Some(plan))
}

/// Installs each place's driver, as a module a feature needs is when it's
/// missing (`lnk-file-store` comes with Link).
fn install(settings: &Settings, storage: &bridge::StoragePlan) -> Result<(), Report> {
    let mut places: Vec<&str> = storage
        .places
        .0
        .values()
        .map(|p| p.place.as_str())
        .collect();
    places.sort_unstable();
    places.dedup();
    // Local file collections stay in the harness's declared layout.
    places.retain(|place| *place != link_store_contract::storage::FILE);
    for place in places {
        link_core::modules::ensure(
            link_store_contract::store::module_for(place),
            &format!("keeping {}'s collections at {place}", settings.name),
        )?;
    }
    Ok(())
}

/// The programs of the stores that keep `settings`' conversations, which
/// its harness runs. One that isn't here keeps what it keeps, which is
/// said, and the start goes on.
pub(super) fn programs(
    out: &mut Out,
    settings: &Settings,
) -> anyhow::Result<Vec<std::path::PathBuf>> {
    let mut programs = Vec::new();
    for store in memory::store_drivers(settings)? {
        match crate::conversations::store_program(&store) {
            Ok(program) => programs.push(program),
            Err(err) => out.block(
                Report::warning(sentence!("Some of its conversations can't be read now."))
                    .why(Sentence::adopt(&format!("{err:#}"))),
            ),
        }
    }
    Ok(programs)
}
