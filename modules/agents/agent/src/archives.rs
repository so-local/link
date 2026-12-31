//! This module's answers to the archive's questions
//! ([`link_archive_contract`]), for its two kinds, agents and
//! [`teams`], each from files alone. An agent's: its files read by their
//! own types, whether it runs, what it needs here, and a new agent
//! adopted from files that arrived. Only an agent on Link Harness is
//! carried, since another harness keeps its own state in its home.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, ensure};
use link_archive_contract::{
    Adopt, Adopted, Carried, Carry, Checked, Missing, Need, Replaced, Running, Setup, Thing,
};
use link_files::layout::{Hidden, Home, map::Entry};

use link_store_contract::store::compact::FRAMES;
use link_store_contract::store::folder::{Conversation, EVENTS};

use crate::settings::{self, DEFAULT_HARNESS, Settings};

pub(crate) mod stores;
pub use stores::{HeldThere, held_there, note_chats_in_its_bucket};
pub mod teams;

/// The kind an archive selects agents by, as `layout.toml` names it.
pub const KIND: &str = "agent";

/// Whether an agent on harness `harness` comes back from an archive: only
/// one on Link Harness, since another harness keeps its chats and memory
/// in its home, which no archive carries.
pub fn carried_on(harness: &str) -> bool {
    harness == DEFAULT_HARNESS
}

/// Why importing an archive of agent `agent`, as its files are now, would
/// refuse it ([`check`]): none when it wouldn't.
pub fn refused(agent: &Settings) -> Option<String> {
    let folders = [
        (Home::AgentSettings, settings::configuration_of(&agent.name)),
        (Home::Agents, agent.dir()),
    ];
    refused_in(
        &agent.name,
        folders.map(|(home, folder)| (Entry::Home(home), folder)),
    )
}

/// [`refused`], of agent `name` in `folders`, by the location each is of.
pub fn refused_in(
    name: &str,
    folders: impl IntoIterator<Item = (Entry, PathBuf)>,
) -> Option<String> {
    check(&Thing {
        kind: KIND.into(),
        name: name.into(),
        folders: folders
            .into_iter()
            .map(|(entry, folder)| (entry.name(), folder))
            .collect(),
    })
    .err()
    .map(|err| format!("{err:#}"))
}

/// Whether `thing` is a team, whose answers are [`teams`]'.
fn is_team(thing: &Thing) -> bool {
    thing.kind == teams::KIND
}

/// `thing`'s folder of location `home`.
fn folder(thing: &Thing, home: Home) -> anyhow::Result<&PathBuf> {
    ensure!(
        thing.kind == KIND,
        "{} isn't an agent: this module carries agents",
        thing.kind
    );
    thing
        .folders
        .get(&Entry::Home(home).name())
        .with_context(|| {
            format!(
                "no folder of {} for {}",
                Entry::Home(home).name(),
                thing.name
            )
        })
}

/// Its settings, read strictly from its folder: none of this machine's
/// records, nor a key it refuses.
fn settings_in(dir: &Path, name: &str) -> anyhow::Result<(Settings, String)> {
    let path = dir.join(settings::SETTINGS_FILE);
    let text =
        link_files::fs::read_control(&path, link_spec::MAX_BYTES, "an agent's settings'")?.text;
    let mut settings: Settings = link_files::saved::parse(&text)
        .with_context(|| format!("reading {}'s {}", name, settings::SETTINGS_FILE))?;
    settings::configuration::behavior_text(&text)
        .with_context(|| format!("reading {}'s spec", name))?;
    settings.name = name.to_string();
    Ok((settings, text))
}

/// The files an agent's folder in `~/Link/Safe/Agents` holds: anything
/// else there is refused, since it would be control Link never asked
/// for.
const CONTROL_FILES: [&str; 2] = [settings::SETTINGS_FILE, "sandbox.toml"];

/// `archive.check`: its settings, sandbox file and skills read with
/// their own types, nothing else in its settings' folder, and refused on
/// another harness.
pub fn check(thing: &Thing) -> anyhow::Result<Checked> {
    if is_team(thing) {
        return teams::check(thing);
    }
    let control = folder(thing, Home::AgentSettings)?;
    for entry in
        std::fs::read_dir(control).with_context(|| format!("reading {}", control.display()))?
    {
        let name = entry?.file_name();
        // A system's own, such as a Mac's `.DS_Store`, which Link never
        // reads.
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        ensure!(
            CONTROL_FILES.iter().any(|known| name == *known),
            "{}'s settings folder holds {}, which no agent's does: only {}",
            thing.name,
            name.to_string_lossy(),
            CONTROL_FILES.join(" and ")
        );
    }
    let (settings, _) = settings_in(control, &thing.name)?;
    if !carried_on(settings.harness()) {
        return Err(link_format::refused(anyhow!(
            "{} runs on the {} harness, which keeps its own state in its home: an archive carries \
             only an agent on Link Harness, so lnk agent harness set link --agent {} brings its \
             chats and memory to Link Harness first",
            thing.name,
            settings.harness(),
            thing.name
        )));
    }
    let sandbox = folder(thing, Home::AgentSettings)?.join("sandbox.toml");
    if let Some(read) =
        link_files::fs::read_control_optional(&sandbox, link_spec::MAX_BYTES, "an agent's grants'")?
    {
        crate::sandbox_file::Sandbox::parse(&read.text)
            .with_context(|| format!("reading {}'s sandbox.toml", thing.name))?;
    }
    let own = folder(thing, Home::Agents)?.join(link_agent_contract::folder::AGENT);
    crate::skills::list(&own).with_context(|| format!("reading {}'s skills", thing.name))?;
    Ok(Checked::default())
}

/// `archive.running`: whether it runs here, as its service or in a
/// terminal.
pub fn running(thing: &Thing) -> anyhow::Result<Running> {
    if is_team(thing) {
        return teams::running(thing);
    }
    folder(thing, Home::AgentSettings)?;
    Ok(Running {
        stop: crate::service::running_anywhere(&thing.name)
            .then(|| format!("lnk agent stop --agent {}", thing.name)),
    })
}

/// `thing`'s data, the folder of its machine state, where it has one: an
/// agent that never ran has none.
fn data_of(thing: &Thing) -> Option<&PathBuf> {
    thing.folders.get(&Entry::Hidden(Hidden::AgentData).name())
}

/// What of an agent's data `data` isn't its state, which an archive holds
/// alone, on its way out and on its way in: anything there but the folders
/// its memory and its conversations are kept in, a link in one's place
/// among it, and of each conversation anything but what was said in it.
/// So nothing in what's left acts by itself: a message scheduled for it, a
/// turn to finish and an answer to send all stay where they were.
fn not_state(data: &Path) -> anyhow::Result<Vec<PathBuf>> {
    use link_store_contract::storage::Collection;
    let state = [Collection::Memory, Collection::Conversations];
    let reading = || format!("reading {}", data.display());
    let entries = match std::fs::read_dir(data) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).with_context(reading),
    };
    let mut left = Vec::new();
    for entry in entries {
        let entry = entry.with_context(reading)?;
        let name = entry.file_name();
        if !entry.file_type().with_context(reading)?.is_dir()
            || !state.iter().any(|kept| name == kept.directory())
        {
            left.push(entry.path());
        } else if name == Collection::Conversations.directory() {
            for (_, conversation) in conversations_of(&entry.path())? {
                for held in std::fs::read_dir(&conversation)
                    .with_context(|| format!("reading {}", conversation.display()))?
                {
                    let held =
                        held.with_context(|| format!("reading {}", conversation.display()))?;
                    let said = link_store_contract::store::folder::HISTORY;
                    if !said.iter().any(|kept| held.file_name() == *kept) {
                        left.push(held.path());
                    }
                }
            }
        }
    }
    left.sort();
    Ok(left)
}

/// Each conversation's folder in `chats`, by its name: none where it isn't
/// there.
fn conversations_of(chats: &Path) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let reading = || format!("reading {}", chats.display());
    let entries = match std::fs::read_dir(chats) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).with_context(reading),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.with_context(reading)?;
        if let Ok(name) = entry.file_name().into_string()
            && entry.file_type().with_context(reading)?.is_dir()
        {
            found.push((name, entry.path()));
        }
    }
    found.sort();
    Ok(found)
}

/// How many messages agent's data `data` holds, scheduled for it.
fn scheduled_in(data: &Path) -> anyhow::Result<usize> {
    use link_store_contract::storage::Collection;
    let schedule = Collection::Schedule.directory();
    // The scheduler's own folder, its store's in it.
    let jobs = data.join(schedule).join(schedule);
    let mut count = 0;
    for place in ["jobs", "firing"] {
        let place = jobs.join(place);
        match std::fs::read_dir(&place) {
            Ok(entries) => count += entries.count(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err).with_context(|| format!("reading {}", place.display())),
        }
    }
    Ok(count)
}

/// Removes each file in `chats` that's no conversation's folder, a store's
/// own (`events.sqlite`), and returns what to say of them. A store keeps
/// what it holds by its agent's ID, so the new agent could read nothing in
/// it, and a database may act on its own as it's written to. An export
/// writes what a store holds as files, so none comes from one.
fn drop_stores(chats: &Path) -> anyhow::Result<Option<String>> {
    let reading = || format!("reading {}", chats.display());
    let entries = match std::fs::read_dir(chats) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(reading),
    };
    let mut came = false;
    for entry in entries {
        let entry = entry.with_context(reading)?;
        if entry.file_type().with_context(reading)?.is_dir() {
            continue;
        }
        let path = entry.path();
        std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        came = true;
    }
    Ok(came.then(|| {
        "Its chats in a database didn't come, and the archive still has them: export it again \
         where it came from, and each comes as a log"
            .to_string()
    }))
}

/// Ends every goal a chat in `chats` still pursues, in whichever of its
/// conversations, as a command ends one, and returns what to say of each.
fn end_goals(chats: &Path) -> anyhow::Result<Vec<String>> {
    use link_store_contract::store::conversations;
    let mut ended = Vec::new();
    for (name, conversation) in conversations_of(chats)? {
        let mut files = BTreeMap::new();
        for file in [EVENTS, FRAMES] {
            let at = conversation.join(file);
            match std::fs::read(&at) {
                Ok(bytes) => drop(files.insert(file.to_string(), bytes)),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err).with_context(|| format!("reading {}", at.display())),
            }
        }
        let Some(read) = Conversation::from_files(&name, &files)
            .with_context(|| format!("reading {}", conversation.display()))?
        else {
            continue;
        };
        let goals = conversations::goals(&read.events)
            .with_context(|| format!("reading {}", conversation.display()))?;
        if goals.is_empty() {
            continue;
        }
        let last: serde_json::Value =
            serde_json::from_str(read.events.last().context("a goal is an event")?)?;
        let seq =
            link_store_contract::store::seq_of(&last).context("an event without its number")?;
        let end = serde_json::json!({
            "seq": seq + 1,
            "role": "command",
            "text": conversations::EVERY_GOAL_ENDED,
            "at": last["at"].as_str().unwrap_or_default(),
        });
        let log = conversation.join(EVENTS);
        let mut lines = files.remove(EVENTS).unwrap_or_default();
        if lines.last().is_some_and(|end| *end != b'\n') {
            lines.push(b'\n');
        }
        lines.extend(format!("{end}\n").into_bytes());
        link_files::write_private(&log, &lines)
            .with_context(|| format!("writing {}", log.display()))?;
        ended.extend(goals.iter().map(|goal| {
            format!(
                "It was working toward a goal in its conversation {}, on its own: \"{}\". It's \
                 ended here until you set it one with /goal in a chat",
                settings::arriving::shown(&name),
                settings::arriving::brief(goal)
            )
        }));
    }
    Ok(settings::arriving::few(ended, |more| {
        format!("And {more} more goals in its conversations, ended here the same way")
    }))
}

/// `archive.carry`: its data without what isn't its state ([`not_state`]:
/// its harnesses' homes, its browser's sign-ins, its caches and logs), but
/// the messages scheduled for it, which an import drops and counts; what
/// it keeps with a store driver as the files its own folder would hold
/// ([`stores::as_files`]), and beside them what it has and doesn't read
/// ([`stores::Unread`]).
pub fn carry(asked: &Carry) -> anyhow::Result<Carried> {
    carry_from(asked, stores::From::Every)
}

/// [`carry`], reading the store drivers of `from`.
pub(crate) fn carry_from(asked: &Carry, from: stores::From) -> anyhow::Result<Carried> {
    use link_store_contract::storage::Collection;
    if is_team(&asked.thing) {
        return teams::carry(asked);
    }
    let own = folder(&asked.thing, Home::Agents)?;
    let own = own.join(link_agent_contract::folder::AGENT);
    // Only an agent with settings here has said where it keeps anything.
    let settled = asked
        .thing
        .folders
        .contains_key(&Entry::Home(Home::AgentSettings).name());
    let stores = asked.staging.join("stores");
    let mut unread = stores::Unread::default();
    if settled {
        unread.add_folder(&asked.thing.name, &stores, &own)?;
    }
    let Some(data) = data_of(&asked.thing) else {
        return Ok(carried(Vec::new(), unread, &own));
    };
    let schedule = data.join(Collection::Schedule.directory());
    let mut replaced: Vec<Replaced> = not_state(data)?
        .into_iter()
        .filter(|left| *left != schedule || left.is_symlink())
        .map(|file| Replaced { file, with: None })
        .collect();
    let chats = data.join(Collection::Conversations.directory());
    let made = match settled {
        true => stores::as_files(&asked.thing.name, &own, data, &stores, from, &mut unread)?,
        false => Default::default(),
    };
    for made in &made {
        let left = made.instead_of.iter().cloned();
        replaced.extend(left.map(|file| Replaced { file, with: None }));
        for collection in &made.collections {
            let name = collection.directory();
            for (from, to) in [
                (&made.folder.agent, own.clone()),
                (&made.folder.data, data.clone()),
            ] {
                for path in stores::files_in(&from.join(name))? {
                    let with = from.join(name).join(&path);
                    let chat = path.components().next().context("a file has a name")?;
                    if *collection == Collection::Conversations
                        && stores::keeps_its_own(&chats.join(chat))?
                    {
                        continue;
                    }
                    replaced.push(Replaced {
                        file: to.join(name).join(&path),
                        with: Some(with),
                    });
                }
            }
        }
    }
    Ok(carried(replaced, unread, &own))
}

/// `replaced`, and what its agent, whose own folder is `own`, doesn't read.
fn carried(mut replaced: Vec<Replaced>, unread: stores::Unread, own: &Path) -> Carried {
    let left = unread.instead_of.into_iter();
    replaced.extend(left.map(|file| Replaced { file, with: None }));
    replaced.extend(unread.files.into_iter().map(|(path, with)| Replaced {
        file: own.join(path),
        with: Some(with),
    }));
    Carried {
        replaced,
        notes: unread.notes,
        missing: unread.missing,
        ..Carried::default()
    }
}

/// `archive.missing`: its model's credential, which its start asks for
/// (its team's, for a member a team brought along, which asks each once
/// for every member). A connection is no need: none is kept, as its
/// adoption says ([`Settings::adopt`]).
pub fn missing(thing: &Thing) -> anyhow::Result<Missing> {
    if is_team(thing) {
        return teams::missing(thing);
    }
    let (settings, text) = settings_in(folder(thing, Home::AgentSettings)?, &thing.name)?;
    let mut needs = Vec::new();
    let default =
        settings::configuration::behavior_spec(&text)?.and_then(|spec| spec.model?.default);
    let held =
        |provider: &str| settings::key_for_provider(provider, settings.model.as_ref()).is_some();
    if let Some(what) = model_need(settings.model.as_ref(), default.as_deref(), held) {
        needs.push(Need {
            what,
            setup: Setup::Start,
        });
    }
    Ok(Missing { needs })
}

/// What an imported agent lacks to think, as its start will ask it: a
/// model, when neither its settings (`saved`) nor its spec's `[model]
/// default` names one, else its hosted provider's credential, unless this
/// machine `held` one. None when its start asks nothing for its model.
fn model_need(
    saved: Option<&link_harness_contract::harness::Model>,
    default: Option<&str>,
    held: impl Fn(&str) -> bool,
) -> Option<String> {
    let provider = match (saved, default) {
        (Some(model), _) => model.provider.clone(),
        (None, Some(name)) => match link_model_contract::selection::Route::parse(name) {
            Ok(route) => route.provider.id().to_string(),
            Err(_) => return Some("A model service and model".into()),
        },
        (None, None) => return Some("A model service and model".into()),
    };
    (settings::key_var(&provider).is_some() && !held(&provider))
        .then(|| format!("Its model provider's credential ({provider})"))
}

/// `archive.adopt`: a new agent, with an ID of its own, from the files
/// that arrived in its folders, made by whoever sent them. Of its data its
/// state alone is taken ([`not_state`]).
pub fn adopt(asked: &Adopt) -> anyhow::Result<Adopted> {
    adopt_from(asked, settings::arriving::Maker::Another)
}

/// [`adopt`], of files `maker` made.
pub(crate) fn adopt_from(
    asked: &Adopt,
    maker: settings::arriving::Maker,
) -> anyhow::Result<Adopted> {
    if is_team(&asked.thing) {
        return teams::adopt(asked);
    }
    let settings_dir = folder(&asked.thing, Home::AgentSettings)?;
    ensure!(
        settings_dir == &settings::configuration_of(&asked.thing.name),
        "{} isn't where agent {}'s settings are here",
        settings_dir.display(),
        asked.thing.name
    );
    // What it was granted where it came from, said before it starts: a
    // team's folder aside, which it reaches only while it's on that team,
    // as its team's import puts it. Everything it opens, Link's defaults
    // among them: the internet they open too is said, never left for the
    // person to know.
    let mut granted = crate::sandbox_file::load(&asked.thing.name)?;
    granted.spec.teams.clear();
    let opens = crate::sandbox_file::opens(&granted);
    let elsewhere = crate::sandbox_file::opens_elsewhere(&granted);
    let take_back = (!opens.is_empty())
        .then(|| format!("lnk agent permission remove --agent {}", asked.thing.name));
    let mut acted = Vec::new();
    if let Some(data) = data_of(&asked.thing) {
        match scheduled_in(data)? {
            0 => {}
            count => acted.push(format!(
                "It came with {count} message{} scheduled for it, left behind: its \
                 specification's schedules start with it, and lnk agent cron create --agent {} \
                 schedules another",
                if count == 1 { "" } else { "s" },
                asked.thing.name
            )),
        }
        for left in not_state(data)? {
            let gone = match left.symlink_metadata()?.is_dir() {
                true => std::fs::remove_dir_all(&left),
                false => std::fs::remove_file(&left),
            };
            gone.with_context(|| format!("removing {}", left.display()))?;
        }
        let chats = data.join(link_harness_base::layout::CONVERSATIONS);
        acted.extend(drop_stores(&chats)?);
        acted.extend(end_goals(&chats)?);
    }
    let (adopted, mut notes) = Settings::adopt(&asked.thing.name, &asked.was, maker)?;
    let over = crate::schedules::end_passed(&adopted, crate::moved::now())
        .context("turning off the schedules whose time has passed")?;
    if !over.is_empty() {
        acted.push(format!(
            "Off, as the one time each was set for has passed: {}",
            link_format::clean(&over.join(", "))
        ));
    }
    // It's an agent here by now: a check that fails is said, and the import
    // stands.
    notes.extend(stores::unread(&adopted).unwrap_or_else(|err| {
        vec![format!(
            "Whether it reads the files it came with couldn't be checked: {err:#}"
        )]
    }));
    notes.append(&mut acted);
    if let Some((os, opens)) = elsewhere {
        notes.push(format!(
            "On {os} its sandbox file opens these too: {}",
            opens.join(", ")
        ));
    }
    // An agent that works in a repository sees only the folder its start
    // names, and an empty one of its own until then.
    let (_, text) = settings_in(settings_dir, &asked.thing.name)?;
    let in_repository = settings::configuration::behavior_spec(&text)?
        .and_then(|spec| spec.instructions?.repository)
        .is_some_and(|source| source != "none");
    let mut next = format!("lnk agent start --agent {}", asked.thing.name);
    if in_repository {
        next.push_str(" --run.files <folder>");
    }
    Ok(Adopted {
        notes,
        opens,
        take_back,
        next,
        moves: Some(format!(
            "lnk agent move <cloud> --agent {}",
            asked.thing.name
        )),
        ..Adopted::default()
    })
}

#[cfg(test)]
mod tests;
