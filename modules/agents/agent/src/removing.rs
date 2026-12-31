//! `lnk agent delete`, `lnk agent harness delete` and `lnk-agent
//! uninstall`: an agent, a harness or every agent gone.

use std::path::PathBuf;

use link_files::layout::{Hidden, Home, Runtime};

use link_agent::{
    adapter::Adapter,
    deleted, grants, moved, service,
    settings::{self, Settings},
};
use link_format::{
    Done, Exit, Foreign, Name, Note, Out, Path, Product, Prose, Question, Report, Sentence, Table,
    Value, WithinExt, cmd, prose, sentence,
};

use crate::defined::forget_listed;
use crate::inspecting::{guessed, link_files, outside};
use crate::services::on_stop;
use crate::{and_list, teams, tilde};

mod keys;
mod staying;
use keys::{leftover_key, revoke_on_uninstall};

/// The locations of agents and teams in `~/Link` that uninstalling deletes:
/// an agent's settings and sandbox are in its folder beside the defaults.
const HOME: &[Home] = &[
    Home::Agents,
    Home::AgentSettings,
    Home::Teams,
    Home::TeamSpecs,
];

/// Link's hidden locations of agents that uninstalling deletes. A
/// harness's own data where it runs outside an agent goes with them.
const HIDDEN: &[Hidden] = &[
    Hidden::Agents,
    Hidden::AgentCredentials,
    Hidden::AgentData,
    Hidden::HarnessHistory,
    Hidden::AgentMove,
    Hidden::AgentPolicy,
    Hidden::HarnessGrants,
    Hidden::AgentPlaces,
    Hidden::SharedMemory,
    Hidden::SharedHarnesses,
    Hidden::SharedBridges,
    Hidden::TeamMemory,
    Hidden::Teams,
    Hidden::Sending,
    Hidden::Receiving,
    Hidden::Restoring,
    Hidden::TeamMoving,
    Hidden::Moving,
    Hidden::Held,
    Hidden::StoreScratch,
    Hidden::Moved,
    Hidden::HarnessConfigured,
    Hidden::Claude,
    Hidden::Codex,
    Hidden::OpenclawDoctorRelease,
];

/// Of [`HIDDEN`], those holding an agent's keys, logins or conversations,
/// which an image of this machine must never carry: its settings, its
/// credentials, its harnesses' homes (with the `.env` a harness keeps
/// its keys in), shared or kept, those of a harness run outside an agent,
/// which can hold a login, and where it went.
const HIDDEN_SECRETS: &[Hidden] = &[
    Hidden::Agents,
    Hidden::AgentCredentials,
    Hidden::AgentData,
    Hidden::SharedHarnesses,
    Hidden::HarnessHistory,
    Hidden::TeamMemory,
    Hidden::Moved,
    Hidden::HarnessConfigured,
    Hidden::Claude,
    Hidden::Codex,
    Hidden::OpenclawDoctorRelease,
];

/// The agents' runtime locations that uninstalling deletes. They're
/// ephemeral — the runtime folder is cleared on reboot, and the agents
/// stop before this, so their sockets there are already dead — but they
/// go with the agents, so a reinstall on the same login starts clean and
/// no location the module owns is left behind.
const RUNTIME: &[Runtime] = &[
    Runtime::AgentNetwork,
    Runtime::MemorySockets,
    Runtime::Displays,
    Runtime::AgentRunning,
];

fn hidden(locations: &[Hidden]) -> anyhow::Result<Vec<PathBuf>> {
    locations.iter().map(|at| at.try_path()).collect()
}

/// What to add to the agents' part about the folders Link set aside (a
/// clean, a move or a delete left them, so they aren't all install homes):
/// how many there are and where they wait, so an uninstall names them
/// before they go with the agents. Nothing where none was set aside. Kept
/// with the agents part, so `--keep agents` keeps them too.
fn aside_kept_note(folders: &[PathBuf]) -> Option<String> {
    let count = folders.len();
    if count == 0 {
        return None;
    }
    let folders = if count == 1 { "folder" } else { "folders" };
    Some(format!(
        ". Link keeps {count} {folders} it set aside, in {}, and they go with your agents",
        tilde(&moved::files_dir()),
    ))
}

/// `lnk-agent uninstall` (`link_core::uninstall`): every agent here
/// stops, since its programs are going; deleting `agents`, each harness
/// goes with what Link keeps of it, then Link's folders and settings of
/// every agent, and their Keychain items. What a person installed outside
/// them stays, its service turned back on where Link had turned it off.
pub(crate) fn uninstall(out: &mut Out, args: &link_core::uninstall::Flags) -> anyhow::Result<()> {
    use link_core::uninstall as u;
    // A list it can't read is no list of none: they'd run on, and nothing
    // of theirs would be named, so nothing is done. A moved agent's note
    // that can't be read hides none of them, and goes with the rest.
    let (names, unreadable) =
        settings::names_and_unreadable().within("listing your agents, so nothing was done")?;
    let mut kept = u::Kept {
        parts: vec![u::Part {
            name: "agents".into(),
            about: "your agents: their harnesses, memory, conversations and settings".into(),
            paths: HOME
                .iter()
                .map(|at| u::files(*at))
                .chain(RUNTIME.iter().map(|at| at.try_path()))
                .collect::<anyhow::Result<Vec<_>>>()?
                .into_iter()
                .chain(hidden(HIDDEN)?)
                .collect(),
            keys: vec!["agent/".into()],
            first: String::new(),
            // The agents' files, settings, homes and notes, and the teams';
            // not this machine's defaults for agents, which are beside
            // their settings, or its harnesses' grants.
            secrets: Some(
                [
                    u::files(Home::Agents)?,
                    u::files(Home::Teams)?,
                    u::files(Home::TeamSpecs)?,
                    link_files::layout::Runtime::AgentNetwork.try_path()?,
                ]
                .into_iter()
                .chain(names.iter().map(|name| settings::configuration_of(name)))
                .chain(hidden(HIDDEN_SECRETS)?)
                .collect(),
            ),
            coordination: vec![link_sandbox_binding::Keyring::here().coordination_path()],
            needs: Vec::new(),
            credentials: names
                .iter()
                .filter_map(|name| Settings::load_without_keys(name).ok())
                .flat_map(|agent| agent.held())
                .collect(),
            outside: false,
            in_use: false,
        }],
        ..u::Kept::default()
    };
    staying::keep_lent(&mut kept)?;
    let off = staying::keep_off(&mut kept)?;
    if args.stays {
        kept.stays = crate::inspecting::installed_outside();
    }
    if !unreadable.is_empty() {
        let why: Vec<String> = unreadable.iter().map(|err| format!("{err:#}")).collect();
        if !kept.stays.is_empty() {
            kept.stays.push(' ');
        }
        kept.stays += &format!(
            "An agent that moved away stays where it went. Link can't say where, as its note here can't be read: {}.",
            why.join("; ")
        );
    }
    if !names.is_empty() {
        kept.parts[0].about += &format!(" ({})", names.join(", "));
        let up = crate::service::running_anywhere_each(&names);
        // One stopped already isn't said to stop: who's told starts again
        // those that were.
        let stops: Vec<&str> = std::iter::zip(&names, &up)
            .filter(|(name, up)| **up || crate::service::installed(name))
            .map(|(name, _)| name.as_str())
            .collect();
        if !stops.is_empty() {
            kept.stops = format!("Your agents stop: {}.", stops.join(", "));
        }
        kept.running = running(&names, &up, |name| {
            crate::waiting::asks(&crate::waiting::named(name)?)
        });
    }
    if let Some(note) = aside_kept_note(&moved::homes_set_aside()?) {
        kept.parts[0].about += &note;
    }
    // Each as `lnk agent stop` stops it: its service, a start in a
    // terminal, and everything started for it (its key on the bridges,
    // its background commands, its environment's services), until the
    // helpers every agent shared have ended with the last. One that
    // can't stop keeps none of the others from it.
    let stop = || {
        let mut failures = Vec::new();
        let harnesses = settings::harnesses();
        for name in &names {
            let agent = Settings::load_to_stop(name);
            // Whichever harness it runs, which torn settings don't say.
            for (harness, _) in &harnesses {
                link_sandbox_client::forget_secrets(&agent.profile(harness));
            }
            if let Err(report) = crate::stopping::stop(&agent) {
                failures.push(format!("{name} didn't stop: {}", report.headline));
            }
        }
        // One of an agent that nothing else here names any more, too.
        if let Err(err) = crate::service::held::stop_every() {
            failures.push(format!("{err:#}"));
        }
        anyhow::ensure!(failures.is_empty(), "{}", failures.join("; "));
        Ok(())
    };
    // A box's key to an agent's buckets that an earlier move home couldn't
    // revoke, that each delete below revokes while the agent's records
    // still name its owner; collected here when it can't be, so the ones
    // that stay are named after, not dropped in silence.
    let stays = std::cell::RefCell::new(Vec::new());
    let delete = |_: &[String]| {
        let mut failures = Vec::new();
        for name in &names {
            // One whose settings can't be read goes too, by its name and
            // what this machine's records say of it, every harness's.
            let agent = Settings::load_to_stop(name);
            if let Some(id) = agent.agent_id() {
                revoke_on_uninstall(id, name, &stays);
            }
            let harnesses = settings::harnesses()
                .into_iter()
                .map(|(harness, _)| harness)
                .chain([agent.harness().to_string()])
                .filter(|h| Adapter::find(h).is_ok());
            for harness in harnesses.collect::<std::collections::BTreeSet<_>>() {
                let gone = plan(&agent, &harness).and_then(|plan| erase(&plan));
                match gone {
                    Ok(failed) => failures.extend(failed),
                    Err(err) => failures.push(format!("removing {harness} of {name}: {err:#}")),
                }
            }
            if let Err(err) = agent.forget_keys() {
                failures.push(format!("{name}'s keys stay in your secrets: {err:#}"));
            }
        }
        match link_agent::migrating::turn_every_back_on(&off) {
            Ok(failed) => failures.extend(failed),
            Err(err) => failures.push(format!("turning services back on: {err:#}")),
        }
        // Carried on past each, so all that could go has.
        anyhow::ensure!(failures.is_empty(), "{}", failures.join("; "));
        Ok(())
    };
    let ran = u::run(args, &kept, stop, delete);
    // Each box key that couldn't be revoked goes to stdout, where `lnk
    // uninstall` reads what a module leaves and shows it under What Stays.
    // Not to stderr (out.block): that carries progress, and the key would
    // be lost behind "lnk is uninstalled" with no word of it.
    for stays in stays.into_inner() {
        out.data(format!("{stays}\n").as_bytes());
    }
    ran
}

/// What a deletion couldn't remove, by its path and why, for the user to
/// remove by hand: the agent is gone all the same.
pub(crate) fn left_behind(out: &mut Out, agent: &Name, left: &[String]) {
    for left in left {
        out.block(
            Report::warning(sentence!(
                "Some of {}'s files couldn't be removed: remove them yourself.",
                agent
            ))
            .why(prose!(
                "{}. A folder it can't write may need {} first.",
                Foreign::new(left),
                cmd!("chmod -R u+w")
            )),
        );
    }
}

/// `lnk agent delete <name>`: everything of agent `name` here goes, after
/// asking: its service, settings, harness homes, log, keys, sandbox
/// rules and tools (`moved::delete`); its own files folder after asking
/// again, else kept. Its buckets stay in your clouds. Its settings go
/// last: whatever stops it, the agent is still here to delete again.
///
/// `migrating` is its migration into Link, when that stopped partway:
/// what it made is this agent, deleted as any is, and what it changed
/// beside the agent is undone with it.
pub(crate) async fn delete(
    out: &mut Out,
    name: &str,
    yes: bool,
    files: bool,
    leave_cloud_key: bool,
    migrating: Option<link_agent::journal::Journal>,
) -> Result<Done, Report> {
    // Never relative to wherever this runs.
    link_files::try_home_dir()?;
    link_files::try_installation_dir()?;
    let agent = Settings::resolve_for_removal(name)?;
    if service::foreground_running(name) {
        return Err(foreground_refusal(name));
    }
    let shown = Name::new("agent", name);
    let (home, own) = (agent.home(), agent.folder().agent);
    // Its files: its Home, whichever folder it works in, and its own folder.
    let files_text = match home.exists() {
        true => format!("{} and {}", tilde(&home), tilde(&own)),
        false => tilde(&own),
    };
    let has_files = home.exists() || own.exists();
    let mut goes = Table::new(["Goes"], sentence!("Nothing of it is here."));
    let lent = match files {
        true => Vec::new(),
        false => moved::lent::of(name)?,
    };
    let own = moved::lent::around(&agent, &lent)?;
    for path in own.into_iter().chain([settings::config_of(name)]) {
        if path.exists() {
            goes.row([Path::new(path)]);
        }
    }
    out.now(goes);
    if let Some(journal) = &migrating {
        out.block(Note(sentence!(
            "Its migration into Link stopped partway: the {} install it came from stays, and \
             runs again as it did.",
            Name::new("harness", &journal.harness)
        )));
    }
    // A migration's own delete said it, and its record is there still.
    if !crate::launching::held::is_part(name)
        && let Some(record) = crate::migrate::moved_out(name)?
    {
        crate::migrate::stayed(out, name, &record.to);
    }
    let why = match link_core::find_module("storage").is_some() {
        true => prose!(
            "That deletes its settings, its harnesses with their memory and conversations, \
             its log and its keys. It stops first. Its buckets stay in your clouds."
        ),
        false => prose!(
            "That deletes its settings, its harnesses with their memory and conversations, \
             its log and its keys. It stops first."
        ),
    };
    let sure = Question::confirm(sentence!("Remove {} for good?", &shown), false)
        .why(why)
        .yes(yes);
    if !out.ask(sure)? {
        out.block(Note(sentence!("Nothing removed.")));
        return Ok(Done::shown());
    }
    let files = files
        || has_files
            && !yes
            && out.ask(
                Question::confirm(sentence!("Delete its files too, {}?", files_text), false)
                    .why(kept_as(&agent, &lent)),
            )?;
    let kept = match files {
        true => moved::Kept::Nothing,
        false => moved::Kept::Files,
    };
    // Held to its end, as a move is: never deleted from under one, nor from
    // under a start, nor while a move of it may answer elsewhere.
    let moving = match agent.agent_id() {
        Some(id) => crate::launching::holding::to_delete(out, (name, id), None).map(Some)?,
        None => None,
    };
    let only_here = moving.as_ref().is_some_and(|moving| moving.only_here);
    // The move that passes through it, once it's out, has its own here.
    if !crate::launching::held::is_part(name)
        && link_agent::journal::Journal::load(name)?
            .is_some_and(|began| began.leaving() || migrating.is_none())
    {
        return Err(
            Report::error(sentence!("A migration of {} began meanwhile.", &shown)).next(
                cmd!("lnk agent delete {}", &shown),
                "clear what it wrote, keeping the agent",
            ),
        );
    }
    // A box's key to its buckets that an earlier move home couldn't revoke
    // is revoked before anything of the agent goes, while the move that
    // remembers it is still here: once it's forgotten nothing would try
    // again, and the box would keep a working key to the buckets this
    // delete leaves in your clouds. One that still can't be revoked refuses
    // the delete with the agent whole, unless --leave-cloud-key leaves it.
    if let Some(id) = agent.agent_id().filter(|_| !only_here) {
        leftover_key(out, &agent, id, leave_cloud_key)?;
    }
    // The calendar stops waking its scheduler before anything of it goes:
    // left, it would start a runner for an agent that's gone.
    service::take_calendar(name).map_err(|err| {
        Report::error(sentence!("Couldn't delete {}.", Name::new("agent", name)))
            .why(Sentence::adopt(&format!(
                "The calendar still wakes its scheduler, and would start it once it's gone: {err:#}"
            )))
            .next(
                cmd!("lnk agent delete {}", Name::new("agent", name)),
                "try again",
            )
    })?;
    // A return cut short: what waited for it is its own again, to keep.
    crate::moving::receiving::rest_of_home(out, &agent)?;
    // Stopped, and what it keeps kept, before anything of it goes: a start
    // of it under way starts nothing from here on.
    crate::stopping::end_starts(&agent)?;
    let kept = deleted::preserve(&agent, kept)?;
    let stopped = |why: String| {
        let shown = Name::new("agent", name);
        let mut said = vec![why];
        said.extend(
            kept.archive()
                .map(|at| format!("What it keeps is in {}.", tilde(at))),
        );
        let again = match files {
            true => cmd!("lnk agent delete {} --delete-files", &shown),
            false => cmd!("lnk agent delete {}", &shown),
        };
        Report::error(sentence!("Deleting {} stopped partway.", &shown))
            .why(Sentence::adopt(&said.join(" ")))
            .next(again, "finish it")
    };
    // From here on nothing brings it back whole: a move it passes through
    // Link in only ends.
    if crate::launching::held::is_part(name)
        && let Some(mut journal) = link_agent::journal::Journal::load(name)?
    {
        journal.going = true;
        journal.save()?;
    }
    // Its environment's services stop, and what it kept of it goes.
    crate::environment::remove(name).map_err(|err| stopped(err.headline.to_string()))?;
    let cleared = moved::delete(&agent, &kept).map_err(|err| stopped(format!("{err:#}")))?;
    let mut finishing = finish(out, &agent, only_here, migrating)?;
    // Off every team it was on, unless it's elsewhere.
    let goes = agent.agent_id().filter(|_| !only_here);
    let left = goes.map(|id| teams::leave_all(out, id)).unwrap_or_default();
    if let Some(id) = goes {
        match settings::teams_read(id) {
            Ok((on, unread)) => {
                if !on.is_empty() {
                    finishing.push(format!(
                        "team {} still lists it",
                        and_list(&on.into_iter().map(|team| team.name).collect::<Vec<_>>())
                    ));
                }
                // Broken before this, and maybe no team of its: it keeps
                // no agent from going.
                for unread in unread {
                    out.block(unread_team(&shown, &unread));
                }
            }
            Err(err) => finishing.push(format!("reading the teams it's on: {err:#}")),
        }
    }
    // Its buckets stay, but this machine lets go of their encryption, as
    // when it moves away: its password is asked again to restore it.
    leave_buckets(out, &agent)?;
    if !left.is_empty() {
        out.block(Note(sentence!(
            "{} is off team {} now.",
            &shown,
            Value::List(left.iter().map(|t| Name::new("team", t).into()).collect())
        )));
    }
    for note in &cleared.notes {
        out.block(Note(Sentence::adopt(note)));
    }
    let mut behind = cleared.left;
    // Last, once nothing else needs what they say of it.
    if finishing.is_empty() {
        // Nor does one that began since, which waits for this and finds
        // it gone.
        let _still = link_agent::losses::still(name);
        match agent.agent_id() {
            // What this computer knows of where it is stays.
            Some(id) if only_here => {
                crate::moving::journal::note_restore(id, None)?;
                crate::moving::journal::note_arrival(id, None)?;
            }
            Some(id) => crate::moving::journal::forget(id),
            None => {}
        }
        let ended = service::stop(name).and_then(|()| service::stop_foreground(name));
        match ended.and_then(|_| moved::remove_settings(&agent)) {
            Ok(settings) => behind.extend(settings),
            Err(err) => finishing.push(format!("{err:#}")),
        }
    }
    left_behind(out, &shown, &behind);
    // Its teammates running take its leaving at a start of their own.
    teams::restart_after_leaving(out, &left).await?;
    if !finishing.is_empty() {
        return Err(stopped(format!("{}.", finishing.join("; "))));
    }
    if only_here {
        return Ok(Done::success(sentence!(
            "Removed what a restore had put here of {}, which stays where it is.",
            &shown
        ))
        .next(cmd!("lnk agent list"), "see where"));
    }
    Ok(Done::success(sentence!("Removed {}.", &shown))
        .next(cmd!("lnk agent create <name>"), "make another"))
}

/// A team's file that couldn't be read as agent `agent` was deleted: which,
/// why, and what writes it again.
fn unread_team(agent: &Name, unread: &settings::Unread) -> Report {
    let team = Name::new("team", &unread.team);
    Report::warning(sentence!(
        "Team {} has a file that can't be read, {}, so it may still list {}.",
        &team,
        Path::new(&unread.path),
        agent
    ))
    .why(Sentence::adopt(&format!(
        "{:#}. Making the team again keeps that file beside the new one, under another name",
        unread.why
    )))
    .next(
        cmd!("lnk agent team create {} --spec <file>", &team),
        "make the team again",
    )
    .next(
        cmd!("lnk agent team remove {} --member <member>", &team),
        "take it off by its name there, if the team's file reads again",
    )
}

/// What keeping agent `agent`'s files does, said before it's asked: where
/// they go, and what brings them back.
fn kept_as(agent: &Settings, lent: &[moved::lent::Lent]) -> Prose {
    if !lent.is_empty() {
        let mut names: Vec<_> = lent
            .iter()
            .map(|one| crate::migrate::name_of(&one.harness))
            .collect();
        names.dedup();
        return prose!(
            "{} works in them now, on its own. No leaves them where they are. Yes deletes them \
             from under it.",
            and_list(&names)
        );
    }
    if let Ok(Some(begun)) = moved::begun(agent) {
        return prose!(
            "No keeps them in a folder beside what a move or a delete that stopped had put in \
             {}. Yes deletes that too.",
            Path::new(begun)
        );
    }
    let archive = Path::new(link_files::layout::Home::Archive.path());
    match deleted::Import::of(agent) {
        deleted::Import::Takes => prose!(
            "No keeps them, with its settings, chats and memory, in one archive in {}, for lnk \
             archive import to bring back as a new agent. Files no archive carries, such as a \
             link, are kept as a folder instead.",
            archive
        ),
        deleted::Import::Harness(harness) => prose!(
            "No keeps them, with its settings, in one archive in {}. It runs on {}, which keeps \
             its chats and memory in its home, so those go, and lnk archive import doesn't take \
             the archive: tar takes its files out.",
            archive,
            Name::new("harness", &harness)
        ),
        deleted::Import::Refuses(why) => prose!(
            "No keeps them, with its settings, chats and memory, in one archive in {}. As they \
             are, lnk archive import doesn't take it ({}): tar takes its files out.",
            archive,
            Foreign::new(&why)
        ),
    }
}

/// What follows agent `agent`'s files going, each tried whatever the
/// others do: its IDs retired, its own install turned back on, and what
/// this machine kept of it elsewhere forgotten. What failed is returned,
/// for the delete to be run again: each is as good done twice.
fn finish(
    out: &mut Out,
    agent: &Settings,
    only_here: bool,
    migrating: Option<link_agent::journal::Journal>,
) -> anyhow::Result<Vec<String>> {
    let home = link_files::try_home_dir()?;
    let mut failed = Vec::new();
    let mut tried = |what: &str, done: anyhow::Result<()>| {
        if let Err(err) = done {
            failed.push(format!("{what}: {err:#}"));
        }
    };
    // Its ID is never given again: no grant, log or measure naming it
    // comes to mean another agent. One that's elsewhere keeps both.
    if let Some(id) = agent.agent_id().filter(|_| !only_here) {
        tried("retiring its ID", settings::ids::retire(id));
    }
    // Nor its service: a grant to it never reaches another's.
    if let Some(service) = agent.service.as_ref().filter(|_| !only_here) {
        tried(
            "retiring its service",
            settings::ids::SERVICES.retire(service),
        );
    }
    // The install it was brought in from runs again, as it did before, but
    // where the agent runs elsewhere, which it would answer beside.
    for at in agent.stopped_services.iter().filter(|_| !only_here) {
        let turned = link_files::relative::Relative::new(at).and_then(|at| {
            if let Some(other) = link_agent::migrating::hand_on_from(&agent.name, &at)? {
                out.block(Note(sentence!(
                    "Its install's own service stays off, {}: {} came from that install too.",
                    Path::new(at.under(&home)),
                    Name::new("agent", &other)
                )));
                return Ok((false, at));
            }
            // One that was cleaned is off for good, and one that its person
            // set up again is on.
            if link_agent::migrating::stopped_service(&at)?.exists()
                && !at.under(&home).exists()
                && let Some(harness) =
                    link_agent::migrated::Record::answers_beside(&agent.name, &at, &home)?
            {
                let product = Product::new(crate::migrate::name_of(&harness));
                let shown = Name::new("agent", &agent.name);
                out.block(
                    Report::warning(sentence!(
                        "The service of an install {} came from stays off, {}.",
                        &shown,
                        Path::new(at.under(&home))
                    ))
                    .why(sentence!(
                        "Its last install outside Link is in {}, and both would answer.",
                        product
                    ))
                    .next(
                        cmd!("lnk agent migrate --clean --agent {}", &shown),
                        "set the earlier install aside, and turn its service on for any agent left in it",
                    ),
                );
                return Ok((false, at));
            }
            Ok((link_agent::migrating::turn_back_on(&home, &at)?, at))
        });
        match turned {
            Ok((true, at)) => out.block(Note(sentence!(
                "Turned its install's own service back on, {}.",
                Path::new(at.under(&home))
            ))),
            Ok((false, _)) => {}
            // The person's own to turn on: it keeps no agent from going.
            Err(err) => out.block(
                Report::warning(sentence!(
                    "The service of the install it came from is still off: ~/{}.",
                    Foreign::new(at)
                ))
                .why(Sentence::adopt(&format!("{err:#}"))),
            ),
        }
    }
    if let Some(journal) = migrating {
        tried(
            "undoing the rest of its migration",
            link_agent::migrating::clear_beside(journal, &home),
        );
    }
    on_stop(&agent.name, false);
    link_sandbox_binding::Keyring::here()
        .unbind(&agent.key(), &link_secret_contract::keeper::RouteRevoker);
    tried(
        "forgetting which turns it was answering",
        link_interactions::turns::Turns::machine().and_then(|turns| turns.forget(&agent.key())),
    );
    // What its model calls were spent on goes with it.
    tried(
        "forgetting what its model calls were spent on",
        link_model_contract::context::forget(&link_files::installation_dir(), &agent.key()),
    );
    // The messages a cloud held for it, staged here to forward where it
    // went, go with it: this file is named by the agent, so left behind it
    // would be handed to a new agent of the same name by the `lnk agent
    // deliver` its forwarding warning names.
    if !only_here {
        let held = crate::moving::delivering::held_here(&agent.name);
        tried(
            "forgetting the messages held here to forward to it",
            match std::fs::remove_file(&held) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    Err(err).within(format!("removing {}", held.display()))
                }
                _ => Ok(()),
            },
        );
    }
    forget_listed();
    Ok(failed)
}

/// Has the storage module forget the encryption of `agent`'s buckets, and
/// says when it stays, with the command that takes it: the person's own
/// to run, since the agent is gone either way.
fn leave_buckets(out: &mut Out, agent: &Settings) -> anyhow::Result<()> {
    let Some(id) = agent.agent_id() else {
        return Ok(());
    };
    if link_core::find_module("storage").is_none() {
        return Ok(());
    }
    let owner = link_agent::owners::agent_flag(id)?;
    let status = link_core::lnk()
        .args(["storage", "leave"])
        .args(&owner)
        .stdin(std::process::Stdio::null())
        .status();
    let why = match status {
        Ok(status) if status.success() => return Ok(()),
        Ok(status) => status.to_string(),
        Err(err) => err.to_string(),
    };
    out.block(
        Report::warning(sentence!("Its buckets' password is still kept here.")).why(prose!(
            "Forgetting it stopped ({}). {} forgets it.",
            Foreign::new(&why),
            cmd!("lnk storage leave --owner {}", owner[1].as_str())
        )),
    );
    Ok(())
}

/// What removing a harness removes, all of it Link's.
struct Plan {
    harness: String,
    doomed: Vec<PathBuf>,
    /// The other agents here that run it, which keep its grants.
    others: Vec<String>,
}

/// What Link keeps of harness `name` for the agent of `settings`: its home,
/// Link's own files for it, and its grants. Nothing outside Link's folders,
/// where an install of the person's own may be.
fn plan(settings: &Settings, name: &str) -> anyhow::Result<Plan> {
    // Never relative to wherever this runs.
    link_files::try_home_dir()?;
    link_files::try_installation_dir()?;
    let dir = settings.box_of(name);
    let mut doomed: Vec<PathBuf> = dir
        .exists()
        .then(|| dir.clone())
        .into_iter()
        .chain(
            link_files(settings, name)
                .into_iter()
                .filter(|p| p.exists()),
        )
        .collect();
    // Its grants go with it, unless another agent here runs it.
    let others: Vec<String> = settings::names_and_unreadable()?
        .0
        .into_iter()
        .filter(|n| *n != settings.name)
        .filter(|n| Settings::load_without_keys(n).is_ok_and(|s| s.harness() == name))
        .collect();
    if others.is_empty() && grants::exists(name) {
        doomed.push(grants::path(name)?);
    }
    Ok(Plan {
        harness: name.to_string(),
        doomed,
        others,
    })
}

/// `plan` carried out, the agent stopped; what couldn't be removed, said.
fn erase(plan: &Plan) -> anyhow::Result<Vec<String>> {
    let mut failed = Vec::new();
    let grants = grants::path(&plan.harness)?;
    for path in &plan.doomed {
        // A background service of its own is stopped before its file goes.
        let service_file = path
            .parent()
            .is_some_and(|p| p.ends_with("Library/LaunchAgents") || p.ends_with("systemd/user"));
        if service_file && let Some(label) = path.file_name().and_then(|n| n.to_str()) {
            let label = label.trim_end_matches(".plist");
            service::unload_other(label);
        }
        let result = match path.symlink_metadata() {
            // A change to them under way ends first.
            _ if *path == grants => grants::Grants::remove(&plan.harness).map(|_| ()),
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path).map_err(Into::into),
            Ok(_) => std::fs::remove_file(path).map_err(Into::into),
            Err(_) => Ok(()),
        };
        if let Err(err) = result {
            failed.push(format!("{}: {err:#}", tilde(path)));
        }
    }
    Ok(failed)
}

/// `lnk agent harness delete --harness <harness>`: the home and every trace, after asking.
pub(crate) fn remove(
    out: &mut Out,
    settings: &Settings,
    name: &str,
    yes: bool,
) -> Result<Done, Report> {
    let harness = Name::new("harness", name);
    let mut plan = plan(settings, name)?;
    // Found of it outside Link's folders, which a person may have installed
    // themselves: named, and only ever taken by a yes of its own.
    let outside = outside(&Adapter::find(name)?, name);
    if plan.doomed.is_empty() && outside.is_empty() {
        return Ok(Done::success(sentence!(
            "Nothing of {} is on this machine.",
            &harness
        )));
    }
    let mut goes = Table::new(["Goes"], sentence!("Nothing is kept of it."));
    for path in &plan.doomed {
        goes.row([Path::new(path)]);
    }
    out.now(goes);
    out.block(Note(sentence!(
        "Your files ({}) and your agent's settings stay.",
        Path::new(settings.files())
    )));
    if !plan.others.is_empty() && grants::exists(name) {
        out.block(Note(sentence!(
            "Its grants stay: {} run{} it too.",
            Foreign::new(&and_list(&plan.others)),
            if plan.others.len() == 1 { "s" } else { "" }
        )));
    }
    if !outside.is_empty() {
        let mut found = Table::new(["Outside Link", "Note"], sentence!("Nothing."));
        for trace in &outside {
            found.row([
                Value::from(Path::new(&trace.path)),
                Value::from(guessed(trace)),
            ]);
        }
        out.now(found);
        out.block(Note(match yes {
            true => sentence!(
                "These are outside Link's folders and may be your own install, so --yes leaves \
                 them: check, and remove them by hand."
            ),
            false => sentence!("These are outside Link's folders, and may be your own install."),
        }));
    }
    if yes && plan.doomed.is_empty() {
        return Ok(Done::success(sentence!(
            "Nothing of {} is in Link's folders.",
            &harness
        )));
    }
    let sure = Question::confirm(
        sentence!(
            "Remove {} for good, with its memory and conversations?",
            &harness
        ),
        false,
    )
    .yes(yes);
    if !out.ask(sure)? {
        out.block(Note(sentence!("Nothing removed.")));
        return Ok(Done::shown());
    }
    if !yes && !outside.is_empty() {
        let too = sentence!("Remove what's outside Link's folders too?");
        if out.ask(Question::confirm(too, false))? {
            plan.doomed
                .extend(outside.into_iter().map(|trace| trace.path));
        }
    }
    // Its memory and conversations go: never while a move or a restore of it
    // hasn't ended.
    let _held = crate::launching::holding::to_restart(settings)?;
    if settings.harness() == name {
        crate::stopping::stop(settings)?;
    }
    for failed in erase(&plan)? {
        out.block(Report::warning(sentence!(
            "Couldn't remove {}.",
            Foreign::new(&failed)
        )));
    }
    Ok(Done::success(sentence!("Removed {}.", &harness)).next(
        cmd!("lnk agent harness set {}", &harness),
        "install it again, boxed, asking again for what it needs beyond Link's defaults",
    ))
}

fn foreground_refusal(name: &str) -> Report {
    let shown = Name::new("agent", name);
    Report::error(sentence!("{} runs in a terminal.", &shown))
        .why(prose!("Stop it there with Ctrl-C, then remove it."))
        .exit(Exit::Usage)
        .next(cmd!("lnk agent stop --agent {}", &shown), "stop it")
}

/// Of `names`, each `running` says runs (in the same order), with the
/// restart that starts it again on this program: an upgrade that put this
/// program in place names them, since each runs the one it replaced. One
/// whose harness `asks` what nobody has answered says so, and starts by the
/// command that asks it: its next boot wouldn't.
fn running(
    names: &[String],
    running: &[bool],
    asks: impl Fn(&str) -> Option<String>,
) -> Vec<link_core::uninstall::Running> {
    names
        .iter()
        .zip(running)
        .filter(|(_, running)| **running)
        .map(|(name, _)| {
            let (what, verb) = match asks(name) {
                Some(asks) => (
                    format!(
                        "Your agent {name}, whose harness waits for your answer as it asks {asks},"
                    ),
                    "start",
                ),
                None => (format!("Your agent {name}"), "restart"),
            };
            link_core::uninstall::Running {
                what,
                restart: ["agent", verb, "--agent", name.as_str()]
                    .map(Into::into)
                    .to_vec(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
