//! `lnk-agent --link-answer <question>`: what this module answers the modules
//! below it, each question theirs ([`link_core::answers`]): where a
//! secret's copies are, where an agent is and its own tokens (`lnk
//! secret`), the
//! folders this module keeps and an owner's ID by its name (`lnk
//! storage`), the agents running here (`lnk measure`), how far each
//! agent's memory has read with a model (`lnk model`), and an agent's
//! files checked and adopted from an archive (`lnk archive`).

use link_format::WithinExt;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{anyhow, bail};
use link_agent::{home, owners};
use link_archive_contract as archive;
use link_measure_contract::client::asked::{self as measure, Agent};
use link_model_contract::readers;
use link_secret_contract::{self as secrets, GranteeAt, Place, Reached};
use link_storage_contract as bucket;

use crate::listing;
use crate::moving::journal::{End, Journal, Step};
use link_sandbox_client::grants;

/// Answers `question`, asked on stdin, on stdout.
pub(crate) fn answer(question: &str) -> anyhow::Result<()> {
    match question {
        q if q == secrets::COPIES.name => {
            let asked = secrets::COPIES.input()?;
            secrets::COPIES.answer(&copies(&asked))
        }
        q if q == HELD.name => {
            let asked = HELD.input()?;
            HELD.answer(&held(&asked)?)
        }
        q if q == REMOVED.name => {
            let gone = REMOVED.input()?;
            REMOVED.answer(&released(&gone))
        }
        q if q == secrets::GRANTEE.name => {
            let named = secrets::GRANTEE.input()?;
            secrets::GRANTEE.answer(&grantee_at(&named)?)
        }
        q if q == grants::GRANTS.name => {
            let asked = grants::GRANTS.input()?;
            grants::GRANTS.answer(&reach_now(&asked)?)
        }
        q if q == grants::TOOL_REMOVED.name => {
            let tool = grants::TOOL_REMOVED.input()?;
            grants::TOOL_REMOVED.answer(&crate::ungranting::tool_removed(&tool)?)
        }
        q if q == bucket::FOLDERS.name => {
            bucket::FOLDERS.input()?;
            bucket::FOLDERS.answer(&folders()?)
        }
        q if q == bucket::HOME.name => {
            let asked = bucket::HOME.input()?;
            bucket::HOME.answer(&home::run(&asked)?)
        }
        q if q == bucket::OWNER.name => {
            let asked = bucket::OWNER.input()?;
            bucket::OWNER.answer(&owner(&asked)?)
        }
        q if q == measure::AGENTS.name || q == measure::INVENTORY.name => {
            measure::AGENTS.input()?;
            let listing::Gathered { agents, .. } = listing::gather(true, false)?;
            let agents = measured(&serde_json::json!({ "agents": agents }));
            if q == measure::AGENTS.name {
                return measure::AGENTS.answer(&agents);
            }
            let traffic = link_sandbox_client::traffic_dir()
                .ok()
                .map(|directory| link_measure_contract::client::traffic::Source {
                    provider: "sandbox".into(),
                    directory,
                })
                .into_iter()
                .collect();
            measure::INVENTORY.answer(&measure::Inventory { agents, traffic })
        }
        q if q == readers::QUESTION.name => {
            let asked = readers::QUESTION.input()?;
            readers::QUESTION.answer(&crate::memory::readers(&asked.model)?)
        }
        q if q == archive::CHECK.name => {
            let asked = archive::CHECK.input()?;
            archive::CHECK.answer(&link_agent::archives::check(&asked)?)
        }
        q if q == archive::RUNNING.name => {
            let asked = archive::RUNNING.input()?;
            archive::RUNNING.answer(&link_agent::archives::running(&asked)?)
        }
        q if q == archive::CARRY.name => {
            let asked = archive::CARRY.input()?;
            archive::CARRY.answer(&link_agent::archives::carry(&asked)?)
        }
        q if q == archive::MISSING.name => {
            let asked = archive::MISSING.input()?;
            archive::MISSING.answer(&link_agent::archives::missing(&asked)?)
        }
        q if q == archive::ADOPT.name => {
            let asked = archive::ADOPT.input()?;
            archive::ADOPT.answer(&link_agent::archives::adopt(&asked)?)
        }
        _ => bail!(
            "{:?} is no question this module answers",
            link_format::clean(question)
        ),
    }
}

/// What the agent of `asked`'s ID may reach now from its sandbox, for
/// the sandbox's bridge at each call: not this module's when no agent
/// here has that ID.
fn reach_now(asked: &grants::Asked) -> anyhow::Result<grants::Granted> {
    link_machine::machine::check_id(&asked.agent)?;
    link_files::try_link_dir()?;
    // Found by its identity alone; only its own settings are read, and
    // with no secret: a failure to read them is said, never taken for an
    // agent this module doesn't keep.
    let mut unread = None;
    for name in link_agent::settings::names()? {
        match link_agent::settings::records::known_id(&name) {
            Ok(Some(id)) if id == asked.agent => {
                let now = crate::reach::settled(&name, &asked.agent, |settings| {
                    crate::reach::now(settings, &asked.sandbox)
                })?;
                return Ok(grants::Granted::Agent(now));
            }
            Ok(_) => {}
            Err(why) => unread = Some(why),
        }
    }
    // The one unread may be the agent asked about.
    if let Some(why) = unread {
        return Err(why);
    }
    Ok(grants::Granted::NotMine)
}

/// `lnk box delete`'s question ([`link_box_contract::REMOVED`]), in Box's
/// types.
const REMOVED: link_core::answers::Question<
    link_box_contract::BoxIdentity,
    link_box_contract::Released,
> = link_core::answers::Question::new(
    link_box_contract::REMOVED,
    link_box_contract::REMOVED_PROTOCOL,
);

/// `lnk box delete`'s question before it deletes ([`link_box_contract::HELD`]),
/// in Box's types.
const HELD: link_core::answers::Question<link_box_contract::BoxIdentity, link_box_contract::Held> =
    link_core::answers::Question::new(link_box_contract::HELD, link_box_contract::HELD_PROTOCOL);

/// Whether this computer's note puts its agent on box `on` ([`is_on`]).
fn noted_on(note: &link_agent::moved::Note, on: &link_box_contract::BoxIdentity) -> bool {
    is_on(&note.to, on)
}

/// Whether `place` is box `on`: by its installation ID where both know it,
/// whatever it's called now, else by its name.
fn is_on(place: &Place, on: &link_box_contract::BoxIdentity) -> bool {
    place.is_same(&place_of(on))
}

fn place_of(on: &link_box_contract::BoxIdentity) -> Place {
    let id = (!on.machine_id.is_empty()).then(|| on.machine_id.clone());
    Place::of_box(&on.name, id)
}

/// Of the boxes noted at `places` under the name of box `gone`, whose own
/// ID isn't known, the IDs of those that may not be the one that's gone,
/// each with why: one still listed here, whatever it's called now, and
/// each of several.
fn unsure<'a>(
    gone: &link_box_contract::BoxIdentity,
    places: impl Iterator<Item = &'a Place>,
) -> BTreeMap<String, String> {
    if !gone.machine_id.is_empty() {
        return BTreeMap::new();
    }
    let ids: BTreeSet<&String> = places
        .filter(|place| is_on(place, gone))
        .filter_map(|place| place.id.as_ref())
        .collect();
    if ids.is_empty() {
        return BTreeMap::new();
    }
    let (listed, unlisted) = match crate::moving::machines::boxes(true) {
        Ok(listed) => (listed, None),
        Err(err) => (Vec::new(), Some(format!("{err:#}"))),
    };
    let several = ids.len() > 1;
    ids.into_iter()
        .filter_map(|id| {
            let still = listed
                .iter()
                .find(|b| b.machine().as_ref() == Some(id) && !b.is_gone());
            let why = match still {
                Some(still) => format!(
                    "What Link gave the box {} had before is on {} now, so it stays noted: lnk box \
                     delete {} deletes that box.",
                    gone.name, still.name, still.name
                ),
                None if let Some(err) = &unlisted => format!(
                    "Your boxes couldn't be listed ({err}), so what Link gave the box {} stays \
                     noted: lnk box delete {}@{id} says it's gone.",
                    gone.name, gone.name
                ),
                None if several => format!(
                    "Several boxes were called {}, so what Link gave one of them stays noted: lnk \
                     box delete {}@{id} says it's gone.",
                    gone.name, gone.name
                ),
                None => return None,
            };
            Some((id.clone(), why))
        })
        .collect()
}

/// Box `asked`, about to be deleted: each agent this computer's note puts
/// on it lives only there, said with the move that brings it home first;
/// one the box answers it no longer has (deleted there) doesn't. A box
/// that doesn't answer is asked nothing more, its agents taken as there;
/// one its cloud no longer has names the restore from its bucket instead,
/// and what it gives back: this computer can't tell whether that bucket
/// holds a backup of the agent or only its files, pushed from the box.
/// One whose move to or from the box hasn't ended ([`moving_on`]) may live
/// only there whatever a note says, and is said with the start that ends
/// that move. A note or a move this computer can't read is an error, never
/// taken as no agent.
fn held(asked: &link_box_contract::BoxIdentity) -> anyhow::Result<link_box_contract::Held> {
    let moving = moving_on(&asked.name)?;
    let notes: Vec<_> = link_agent::moved::notes()?
        .into_iter()
        .filter(|note| noted_on(note, asked))
        .filter(|note| !note.id.as_ref().is_some_and(|id| moving.contains_key(id)))
        .collect();
    // The box asked once, only for a box a note puts an agent on.
    let agents = match notes.is_empty() {
        true => None,
        false => crate::forgotten::agents_on(&asked.name),
    };
    // A box its cloud no longer has, as `lnk box` keeps it: what lived
    // there comes back from its bucket, never by a move.
    let lost = agents.is_none()
        && !notes.is_empty()
        && crate::moving::machines::boxes(true)
            .is_ok_and(|boxes| boxes.iter().any(|b| b.name == asked.name && b.is_gone()));
    let lives = notes
        .into_iter()
        .filter(|note| {
            !agents
                .as_deref()
                .is_some_and(|agents| crate::forgotten::gone(note, agents))
        })
        .map(|note| match lost {
            true => format!(
                "Your agent {} was on {}, which its cloud no longer has: lnk agent restore \
                 --agent {} brings it back here when lnk agent backup saved it there; when only \
                 lnk storage push did, only its files come back.",
                note.name, asked.name, note.name
            ),
            false => format!(
                "Your agent {} lives on {}: lnk agent move here --agent {} brings it home first.",
                note.name, asked.name, note.name
            ),
        })
        .chain(
            moving
                .values()
                .map(|journal| said_moving(journal, &asked.name)),
        )
        .collect();
    Ok(link_box_contract::Held { lives })
}

/// `journal`, a move that may have its agent on box `on` alone, said with
/// what ends it. An agent made here since under its name is the one that
/// name means, so it goes by its ID.
fn said_moving(journal: &Journal, on: &str) -> String {
    let name = &journal.name;
    let agent = match link_agent::settings::id_of(name) {
        Some(other) if other != journal.id => link_agent::settings::ids::written(&journal.id),
        _ => name.clone(),
    };
    match (journal.step, &journal.to) {
        (Step::Back, End::Box(to)) if to == on && runs_there(journal, on) => format!(
            "Your agent {name} runs on {on}, though its move there was taken back, so what it \
             does there is only there: lnk box run {on} -- agent stop --agent {name} stops it, \
             before {on} goes with that work."
        ),
        (Step::Back, End::Box(to)) if to == on => format!(
            "A stopped copy of your agent {name} is on {on}, and where the agent runs doesn't \
             answer that it has it, so that copy may be the last. Once it answers or is gone, \
             lnk agent start --agent {agent} settles which copy stays; if neither ever happens, \
             lnk box run {on} -- \
             agent start --agent {name} runs the copy there."
        ),
        // A copy of it here too: its start says which stays.
        (Step::Back, _) if link_agent::settings::id_of(name).as_ref() == Some(&journal.id) => {
            format!(
                "A move of your agent {name} from {on} was taken back, so it may live only there: \
                 lnk agent start --agent {agent} settles which copy stays."
            )
        }
        (Step::Back, _) => format!(
            "Your agent {name} lives on {on}: lnk agent move here --agent {agent} brings it \
             home first."
        ),
        _ => format!(
            "A move of your agent {name} to or from {on} hasn't ended, so it may live only \
             there: lnk agent start --agent {agent} finishes the move, or takes it back."
        ),
    }
}

/// Each move to or from box `name` that hasn't ended and may have its agent
/// there alone, the agent's own or its team's, by the agent's ID. A move
/// still copying doesn't: the agent answers where its note says, and one
/// that runs holds the box itself ([`link_box_contract::going`]). One taken
/// back leaves the agent where it came from, and a stopped copy where it
/// was going, which counts until wherever the agent is answers with it, and
/// for as long as it runs there, started by hand.
fn moving_on(name: &str) -> anyhow::Result<std::collections::BTreeMap<String, Journal>> {
    let on = |end: &End| matches!(end, End::Box(on) if on == name);
    let mut moves = crate::moving::journal::every()?;
    moves.extend(crate::moving::teams::members_moving()?);
    let mut held = std::collections::BTreeMap::new();
    for journal in moves {
        let holds = match journal.step {
            Step::Copy => false,
            Step::Back if on(&journal.to) => runs_there(&journal, name) || !answered_for(&journal)?,
            // Its note, where it has one, says where it is.
            Step::Back => {
                on(&journal.from)
                    && !runs_here(&journal.id)?
                    && link_agent::moved::of_id(&journal.id)?.is_none()
                    && crate::moving::there::lists(&Some(name.to_string()), &journal.id)
                        != Some(false)
            }
            Step::Paused | Step::Switched | Step::Starting | Step::Answered => {
                on(&journal.from) || on(&journal.to)
            }
        };
        if holds {
            held.insert(journal.id.clone(), journal);
        }
    }
    Ok(held)
}

/// Whether the agent of `journal` runs on box `on`, as that box answers.
fn runs_there(journal: &Journal, on: &str) -> bool {
    crate::moving::there::runs_on(on, &journal.name, &journal.id)
}

/// Whether agent `id` runs on this computer. Its files here say nothing: a
/// move taken back may have left them, the agent answering elsewhere.
fn runs_here(id: &str) -> anyhow::Result<bool> {
    Ok(link_agent::settings::names()?.iter().any(|name| {
        link_agent::settings::id_of(name).as_deref() == Some(id)
            && crate::service::running_anywhere(name)
    }))
}

/// Whether the agent of `journal`, a move taken back, runs on this computer,
/// or the place it's at now says it has all of it, running or not.
fn answered_for(journal: &Journal) -> anyhow::Result<bool> {
    use crate::moving::there::{hosted, there};
    let (name, id) = (&journal.name, &journal.id);
    if runs_here(id)? {
        return Ok(true);
    }
    let whole = match crate::moving::journal::now_at(journal)? {
        End::Here => there(&None, name, id).has_all(),
        End::Box(on) => there(&Some(on), name, id).has_all(),
        End::Hosted(account) => hosted(&account, id),
    };
    Ok(whole.is_some())
}

/// Box `gone` deleted: each agent this computer's note puts there
/// ([`is_on`]) went with it, so the key made for that box to reach its
/// buckets is revoked (`lnk storage revoke`) and its note ends. A key that
/// won't go keeps its note, and is said with what revokes it; so is
/// anything of a box that may be another ([`unsure`]). So does one whose
/// move from there hasn't ended, which may answer where it was going.
fn released(gone: &link_box_contract::BoxIdentity) -> link_box_contract::Released {
    let mut stays = Vec::new();
    // A note this computer can't read (a newer release's, or damaged) is
    // said, never taken as no note: its key may still reach the box.
    let notes = match link_agent::moved::notes() {
        Ok(notes) => notes,
        Err(err) => {
            stays.push(format!(
                "This computer's notes of where its agents went couldn't be read, so a key \
                 {} had to reach its buckets may still work: {err:#}",
                gone.name
            ));
            Vec::new()
        }
    };
    let unforgotten = |err: anyhow::Error| {
        format!(
            "The copies of your secrets on {} went with it, and couldn't be forgotten here: {err:#}",
            gone.name
        )
    };
    let listed = secrets::list().unwrap_or_else(|err| {
        stays.push(unforgotten(err));
        Vec::new()
    });
    let noted = notes.iter().map(|note| &note.to);
    let unsure = unsure(gone, noted.chain(listed.iter().flat_map(|l| &l.copies)));
    // One noted with no ID may be on any of them, so it waits for them all.
    let went = |place: &Place| {
        is_on(place, gone)
            && match &place.id {
                Some(id) => !unsure.contains_key(id),
                None => unsure.is_empty(),
            }
    };
    for note in &notes {
        if went(&note.to)
            && let Err(stays_on) = crate::forgotten::forget(note)
        {
            stays.push(stays_on);
        }
    }
    // Copies an agent that lives there no more left on it.
    if let Err(err) = forget_copies(&listed, gone, went) {
        stays.push(unforgotten(err));
    }
    stays.extend(unsure.into_values());
    link_box_contract::Released { stays }
}

/// Each copy `listed` of your secrets that `went` with its box no longer
/// noted. Only an own secret is ever copied.
fn forget_copies(
    listed: &[secrets::Listed],
    gone: &link_box_contract::BoxIdentity,
    went: impl Fn(&Place) -> bool,
) -> anyhow::Result<()> {
    for listed in listed {
        let Some(owner) = &listed.owner else {
            continue;
        };
        for place in listed.copies.iter().filter(|place| went(place)) {
            // Noted with no ID, it's named with the box's own, where that's
            // known, so another box's of the name stays.
            let from = match &place.id {
                Some(_) => place,
                None => &place_of(gone),
            };
            secrets::gone_from(owner.principal.id(), from)?;
        }
    }
    Ok(())
}

/// Each copy of [`secrets::Copies`] reached ([`reach`]), in order: your
/// boxes asked once, when a copy on a box is first reached.
fn copies(asked: &secrets::Copies) -> Vec<Reached> {
    let boxes = std::cell::OnceCell::new();
    asked
        .copies
        .iter()
        .map(|copy| {
            reach(&boxes, &copy.place, &copy.owner)
                .unwrap_or_else(|err| Reached::Unreached(format!("{err:#}")))
        })
        .collect()
}

/// Your boxes, asked once when a copy on a box is first reached; none
/// when `lnk box list` can't say.
type Boxes = std::cell::OnceCell<Option<Vec<link_box_contract::Listed>>>;

/// The agent's own secret `owner` names, by the agent's service and its use,
/// reached where a move gave a copy of it: on a box, removed there (`lnk
/// box run <box> -- secret delete --here --service service:<id> --own
/// <use>`); on a cloud
/// account, gone once the account, listing the agents of the owner the
/// agent went there as, lists it no longer (it removes an agent's keys
/// with it), else held there with it. A box is found by its installation ID,
/// whatever it's called now, and by its name only where an ID isn't known.
/// One its cloud no longer has, as `lnk box list` says, took the copy with
/// it. Another box under its name says nothing of it, and isn't touched.
/// One the list lacks isn't known to be gone: the list goes with an
/// uninstall that keeps your secrets, and a box deleted from here has its copies forgotten then
/// ([`released`]). An error says why a box couldn't be reached.
fn reach(boxes: &Boxes, place: &Place, owner: &secrets::Owner) -> anyhow::Result<Reached> {
    if place.cloud {
        return Ok(match hosted_without(place, Some(owner.principal.id())) {
            true => Reached::Removed,
            false => Reached::WithService,
        });
    }
    let listed = boxes.get_or_init(|| crate::moving::machines::boxes(false).ok());
    let mut called = place.name.clone();
    if let Some(listed) = listed {
        // By its ID first, whatever it's called now: another box may have
        // its name since.
        let same = |b: &&link_box_contract::Listed| place.id.is_some() && b.machine() == place.id;
        let named = |b: &&link_box_contract::Listed| b.name == place.name;
        let Some(found) = listed.iter().find(same).or(listed.iter().find(named)) else {
            return Ok(Reached::Unreached(format!(
                "this computer has no record of it, so it wasn't asked. lnk box list finds it once \
                 the account it's in is connected, and lnk box delete {} says it's gone",
                selector(place)
            )));
        };
        if place.id.is_some() && found.machine().is_some() && found.machine() != place.id {
            return Ok(Reached::Unreached(format!(
                "another box has its name now, so it wasn't asked. lnk box list finds it once the \
                 account it's in is connected, and lnk box delete {} says it's gone",
                selector(place)
            )));
        }
        if found.is_gone() {
            return Ok(Reached::Removed);
        }
        called.clone_from(&found.name);
    }
    let mut remove = link_core::lnk();
    remove.args([
        "box",
        "run",
        &called,
        "--",
        "secret",
        "delete",
        "--here",
        "--service",
        owner.principal.as_str(),
        "--own",
        &owner.r#as.flag(),
    ]);
    let out = remove
        .stdin(std::process::Stdio::null())
        .output()
        .within("running lnk box run")?;
    if out.status.success() {
        return Ok(Reached::Removed);
    }
    if link_core::modules::not_installed(&out.status) {
        return Err(link_format::refused(anyhow!(
            "it has no secret module: lnk box run {} -- module add secret",
            called
        )));
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let why = said
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("lnk box run failed")
        .trim();
    bail!("{}", link_format::clean(why))
}

/// The box at `place` as `lnk box delete` takes one with no record here:
/// with its ID where it's known, so no other of its name is meant.
fn selector(place: &Place) -> String {
    match &place.id {
        Some(id) => link_box_contract::BoxIdentity {
            name: place.name.clone(),
            machine_id: id.clone(),
        }
        .selector(),
        None => place.name.clone(),
    }
}

/// Whether cloud account `place`, signed in as the owner the agent `of`
/// went there as, answers with that owner's agents, and without it, as
/// the harness module lists them (`lnk agent list --json`). Any other
/// answer, or none, says nothing of it.
fn hosted_without(place: &Place, of: Option<&str>) -> bool {
    let (Some(of), Some(owner)) = (of, &place.owner) else {
        return false;
    };
    if link_core::owner::account_owner().as_ref() != Some(owner) {
        return false;
    }
    let listed = crate::answered::json_of::<serde_json::Value>(
        link_core::lnk()
            .args(["agent", "list", "--json"])
            .stdin(std::process::Stdio::null()),
        "lnk agent list --json",
    );
    let Some(listed) = listed else {
        return false;
    };
    hosted_listing_without(&listed, &place.name, of)
}

/// Whether `lnk agent list --json`'s `listed` heard from cloud account
/// `account` (it answered with its agents, each naming the service it
/// acts as, and isn't unreached) and lists no agent acting as `of`, a
/// service's ID, there. An account it never asked, or one listing an
/// agent without its service, says nothing.
fn hosted_listing_without(listed: &serde_json::Value, account: &str, of: &str) -> bool {
    let on_account = |entry: &serde_json::Value| {
        entry["cloud"] == true && entry["name"] == account
            || entry["machine"]["cloud"] == true && entry["machine"]["name"] == account
    };
    let entries = |key: &str| listed[key].as_array().cloned().unwrap_or_default();
    let answered = entries("answered").iter().any(on_account);
    let unreached = entries("unreached").iter().any(on_account);
    let theirs: Vec<_> = entries("agents").into_iter().filter(on_account).collect();
    let named = theirs
        .iter()
        .all(|agent| listing::service_of(agent).is_some());
    let there = theirs
        .iter()
        .any(|agent| listing::service_of(agent).as_deref() == Some(of));
    listed["agents"].is_array() && answered && !unreached && named && !there
}

/// Where agent `name` is, as its entry in `lnk agent list --json` says.
fn grantee_at(named: &str) -> anyhow::Result<GranteeAt> {
    let Some(name) = named
        .strip_prefix(link_agent::settings::ids::KIND)
        .and_then(|rest| rest.strip_prefix(':'))
    else {
        return Ok(GranteeAt::Unkept);
    };
    link_machine::machine::check_name(name)?;
    let out = link_core::lnk()
        .args(["agent", "list", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .within("running lnk agent list")?;
    if !out.status.success() {
        link_format::aside_failed("list the agents", &crate::answered::why_failed(&out));
        return Ok(GranteeAt::None);
    }
    let listed: serde_json::Value =
        // Not a refusal: lnk agent list printed what its own contract can't read.
        serde_json::from_slice(&out.stdout).within("reading lnk agent list --json")?;
    let Some(status) = listed["agents"]
        .as_array()
        .and_then(|agents| agents.iter().find(|agent| agent["name"] == name))
    else {
        return Ok(GranteeAt::None);
    };
    if let Some(on) = status["location"].as_str() {
        return Ok(GranteeAt::On {
            place: on.to_string(),
        });
    }
    // One on a box that answers is listed as the box says, with no
    // location, by its machine: on the box all the same, by the name you
    // know the box by.
    let here = link_machine::installation::installation()
        .ok()
        .map(|machine| machine.id);
    if let Some(machine) = listing::machine_of(status)
        && here.as_deref() != Some(machine.as_str())
        && let Some(on) = status["machine"]["name"].as_str()
    {
        return Ok(GranteeAt::On {
            place: on.to_string(),
        });
    }
    Ok(
        match (listing::workload_of(status), listing::service_of(status)) {
            (Some(agent), Some(service)) => GranteeAt::Here {
                workload: link_id::Workload::of(link_agent::settings::ids::KIND, &agent)?,
                principal: secrets::service_principal(&service)?,
                // Its secrets were given as it started: a restart gives it
                // a new grant now.
                again: (status["running"] == true)
                    .then(|| format!("lnk agent restart --agent {name}")),
            },
            _ => GranteeAt::Unstarted {
                how: "start it once (lnk agent start)".into(),
            },
        },
    )
}

/// The folders this module keeps, each by its owner's ID
/// ([`owners`]): this machine's agents' files folders, each agent's Home
/// on a cloud account that hosts it, and each hosted team's folder, by
/// its group's ID.
fn folders() -> anyhow::Result<bucket::Folders> {
    let listing::Gathered { agents, .. } = listing::gather(true, false)?;
    let mut owned: Vec<bucket::Owned> = agents
        .iter()
        .filter_map(|a| {
            Some(bucket::Owned {
                owner: owners::agent(&listing::workload_of(a)?).ok()?,
                name: a["name"].as_str()?.to_string(),
                root: a["files"].as_str().map(PathBuf::from)?,
                running: a["running"].as_bool(),
                account: None,
            })
        })
        .collect();
    // An agent a cloud account hosts: its folder here laid out as an
    // agent's on a machine, whose `home/`, `agent/instructions/` and
    // `agent/skills/` are its folders there (`hosted_files`). Those the
    // accounts list, then those that moved from here by their notes.
    let hosted = |id: &str, name: &str, account: &str| -> Option<bucket::Owned> {
        Some(bucket::Owned {
            owner: owners::agent(id).ok()?,
            name: name.to_string(),
            root: link_agent::settings::agent_dir(name),
            running: None,
            account: Some(account.to_string()),
        })
    };
    let mut seen = std::collections::BTreeSet::new();
    for (account, listed) in link_agent::hosted::listed() {
        for agent in listed.into_iter().flatten() {
            if seen.insert(agent.id.clone()) {
                owned.extend(hosted(&agent.id, &agent.name, &account.name));
            }
        }
    }
    for a in listing::hosted_here()? {
        let (Some(id), Some(name), Some(account)) = (
            listing::workload_of(&a),
            a["name"].as_str(),
            a["account"].as_str(),
        ) else {
            continue;
        };
        if seen.insert(id.clone()) {
            owned.extend(hosted(&id, name, account));
        }
    }
    owned.extend(crate::teams::hosted_teams());
    Ok(bucket::Folders { owned })
}

/// `lnk storage`'s [`bucket::OWNER`]: the ID of the agent, or of the
/// hosted team's group, named `asked.name` or whose ID's id it is.
fn owner(asked: &bucket::OwnerName) -> anyhow::Result<bucket::Found> {
    let named = |id: &str, name: &str| asked.name == id || asked.name == name;
    match asked.kind.as_str() {
        owners::AGENT => {
            for name in link_agent::settings::names()? {
                let Ok(settings) = link_agent::settings::Settings::load_without_keys(&name) else {
                    continue;
                };
                let id = settings.agent_id().map(str::to_string).unwrap_or_default();
                if !named(&id, &name) {
                    continue;
                }
                return Ok(match settings.agent_id() {
                    Some(id) => bucket::Found::Here {
                        owner: owners::agent(id)?,
                        name,
                    },
                    None => bucket::Found::Unstarted,
                });
            }
            for hosted in listing::hosted_here()? {
                let (Some(id), Some(name)) =
                    (listing::workload_of(&hosted), hosted["name"].as_str())
                else {
                    continue;
                };
                if named(&id, name) {
                    return Ok(bucket::Found::Here {
                        owner: owners::agent(&id)?,
                        name: name.to_string(),
                    });
                }
            }
            Ok(bucket::Found::None)
        }
        owners::GROUP => Ok(crate::teams::hosted_teams()
            .into_iter()
            .find(|t| named(t.owner.id(), &t.name))
            .map_or(bucket::Found::None, |t| bucket::Found::Here {
                owner: t.owner,
                name: t.name,
            })),
        _ => Ok(bucket::Found::Unkept),
    }
}

/// The agents of `lnk agent list --json`'s `json` that run here, as
/// measure takes them.
fn measured(json: &serde_json::Value) -> Vec<Agent> {
    let mut agents = Vec::new();
    for agent in json["agents"].as_array().into_iter().flatten() {
        let Some(name) = agent["name"].as_str() else {
            continue;
        };
        let Some(id) = listing::workload_of(agent) else {
            continue;
        };
        let key = id.clone();
        if !agent["location"].is_null() || !link_measure_contract::plain(&id) {
            continue;
        }
        let own = agent["folder"].as_str().map(PathBuf::from);
        let mut folders: Vec<PathBuf> = own.iter().cloned().collect();
        if let Some(files) = agent["files"].as_str().map(PathBuf::from)
            && own.as_ref().is_none_or(|own| !files.starts_with(own))
        {
            folders.push(files);
        }
        let processes = &agent["processes"];
        // Each of its services' groups.
        let groups: Vec<PathBuf> = processes["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| g.as_str().map(PathBuf::from))
            .collect();
        agents.push(Agent {
            id,
            key,
            name: name.to_string(),
            owner: serde_json::from_value::<link_machine::owner::Owner>(agent["owner"].clone())
                .ok()
                .and_then(|o| o.checked().ok())
                .map(|o| o.text())
                .filter(|o| link_measure_contract::plain(o)),
            teams: agent["teams"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| {
                    t["resource"]
                        .as_str()
                        .and_then(|t| link_id::candidate_of(link_agent_team::KIND, t))
                        .filter(|t| link_measure_contract::plain(t))
                        .map(str::to_string)
                })
                .collect(),
            running: agent["running"] == true,
            pids: processes["pids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.as_u64())
                .filter_map(|p| u32::try_from(p).ok())
                .collect(),
            groups,
            measures: agent["measures"].as_str().map(PathBuf::from),
            times: agent["times"].as_str().map(PathBuf::from),
            folders,
        });
    }
    agents
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hosted copy is gone only where the account answered with its
    /// agents, without the agent there.
    #[test]
    fn a_hosted_copy_is_gone_only_where_the_account_answered_without_it() {
        let agent = |id: &str, on: &str| serde_json::json!({"workload": "agent:a1b2c3d4e5f6", "principal": format!("service:{id}"), "machine": {"name": on, "cloud": true}});
        let answered = serde_json::json!([{"name": "cloud", "cloud": true}]);
        let listed = |agents: Vec<serde_json::Value>, unreached: Vec<serde_json::Value>| serde_json::json!({"agents": agents, "unreached": unreached, "answered": answered});
        let id = "abcdefabcdef";
        assert!(hosted_listing_without(&listed(vec![], vec![]), "cloud", id));
        assert!(!hosted_listing_without(
            &listed(vec![agent(id, "cloud")], vec![]),
            "cloud",
            id
        ));
        assert!(hosted_listing_without(
            &listed(vec![agent(id, "other")], vec![]),
            "cloud",
            id
        ));
        let silent = serde_json::json!({"name": "cloud", "cloud": true, "error": "down"});
        assert!(!hosted_listing_without(
            &listed(vec![], vec![silent]),
            "cloud",
            id
        ));
        // An account the list never asked (one it doesn't know hosts
        // agents): nothing said of it.
        // An account listing an agent without its service says nothing.
        let unnamed = serde_json::json!({"workload": "agent:a1b2c3d4e5f6", "machine": {"name": "cloud", "cloud": true}});
        assert!(!hosted_listing_without(
            &listed(vec![unnamed], vec![]),
            "cloud",
            id
        ));
        let unasked = serde_json::json!({"agents": [], "unreached": [], "answered": []});
        assert!(!hosted_listing_without(&unasked, "cloud", id));
        assert!(!hosted_listing_without(&serde_json::json!({}), "cloud", id));
    }

    #[test]
    fn agents_are_read_from_the_list() {
        let json = serde_json::json!({"agents": [
            {"workload": "agent:a1a1a1a1a1a1", "name": "main",
             "owner": {"kind": "machine-user", "user": "me", "machine": "laptop"}, "running": true,
             "teams": [{"resource": "group:t1t1t1t1t1t1"}, {"resource": "not plain"}, 3,
                       {"resource": "group:t2t2t2t2t2t2"}],
             "folder": "/m", "files": "/elsewhere/Main",
             "processes": {"pids": [12, 13], "group": "/sys/fs/cgroup/x",
                           "groups": ["/sys/fs/cgroup/x", "/sys/fs/cgroup/y"]},
             "measures": "/home/me/m.jsonl", "location": null},
            {"workload": "agent:a2a2a2a2a2a2", "name": "away", "running": null, "location": "aws-1"},
            {"workload": "agent:no ids with spaces", "name": "x", "location": null},
            {"workload": "a4a4a4a4a4a4", "name": "bare", "location": null},
            {"workload": "agent:a3a3a3a3a3a3", "name": "plain",
             "owner": {"kind": "machine-user", "user": "me@x", "machine": "laptop"},
             "machine": {"resource": "installation:m1m1m1m1m1m1"},
             "processes": {"pids": [], "groups": []}, "location": null},
        ], "unreached": []});
        let agents = measured(&json);
        assert_eq!(agents.len(), 2);
        assert_eq!(agents[1].id, "a3a3a3a3a3a3");
        // Its route's count is by the keyring's name for it: its ID.
        assert_eq!(
            (agents[0].key.as_str(), agents[1].key.as_str()),
            ("a1a1a1a1a1a1", "a3a3a3a3a3a3")
        );
        assert_eq!(agents[0].pids, [12, 13]);
        assert_eq!(agents[0].owner.as_deref(), Some("me@laptop"));
        assert_eq!(agents[1].owner, None);
        assert_eq!(agents[0].teams, ["t1t1t1t1t1t1", "t2t2t2t2t2t2"]);
        assert!(agents[1].teams.is_empty());
        assert_eq!(agents[0].groups.len(), 2);
        assert!(agents[1].groups.is_empty());
        assert_eq!((agents[0].folders.len(), agents[1].folders.len()), (2, 0));
    }
}
