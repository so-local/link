//! This module's answers to the archive's questions
//! ([`link_archive_contract`]), for its two kinds, agents and
//! [`teams`], each from files alone. An agent's: its files read by their
//! own types, whether it runs, what it needs here, and a new agent
//! adopted from files that arrived. Only an agent on Link Harness is
//! carried, since another harness keeps its own state in its home.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, ensure};
use link_archive_contract::{
    Adopt, Adopted, Carried, Carry, Checked, Missing, Need, Replaced, Running, Setup, Thing,
};
use link_files::layout::{Hidden, Home, map::Entry};
use link_files::nofollow::{Dir, Kind};
use link_store_contract::store::compact::FRAMES;
use link_store_contract::store::folder::{Conversation, EVENTS};

use crate::settings::{self, DEFAULT_HARNESS, Settings};

pub mod teams;

/// The kind an archive selects agents by, as `layout.toml` names it.
pub const KIND: &str = "agent";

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
    if settings.harness() != DEFAULT_HARNESS {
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

/// `archive.carry`: its data without what isn't its state (its harnesses'
/// homes, its browser's sign-ins, its caches and logs,
/// [`link_files::layout::agent_runtime_folders`]); and its conversations
/// without this machine's identity of the work each model request and
/// proposed call was part of (an evidence record's `work`, naming the
/// agent's ID, its session and its attempt here), which nothing reading a
/// conversation needs. Each conversation holding one goes as a log of
/// its events, each record's `work` none, and a compact one's frames stay
/// behind, its events in that log. The rest of its files go as they are.
pub fn carry(asked: &Carry) -> anyhow::Result<Carried> {
    if is_team(&asked.thing) {
        return teams::carry(asked);
    }
    folder(&asked.thing, Home::Agents)?;
    let Some(data) = data_of(&asked.thing) else {
        return Ok(Carried::default());
    };
    let mut replaced: Vec<Replaced> = link_files::layout::agent_runtime_folders()
        .into_iter()
        .map(|name| data.join(name))
        .filter(|path| path.symlink_metadata().is_ok())
        .map(|file| Replaced { file, with: None })
        .collect();
    let chats = data.join(link_harness_base::layout::CONVERSATIONS);
    let dir = match Dir::open_unlinked(&chats) {
        Ok(dir) => dir,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Carried {
                replaced,
                ..Carried::default()
            });
        }
        Err(err) => return Err(err).with_context(|| format!("reading {}", chats.display())),
    };
    for name in dir
        .names()
        .with_context(|| format!("reading {}", chats.display()))?
    {
        let shown = chats.join(&name);
        let Some(text) = name.to_str().filter(|n| !n.starts_with('.')) else {
            continue;
        };
        if dir.kind(&name)? != Kind::Folder {
            continue;
        }
        let conv = dir
            .folder(&name)
            .with_context(|| format!("reading {}", shown.display()))?;
        let mut files = BTreeMap::new();
        for file in [EVENTS, FRAMES] {
            match conv.open_entry(OsStr::new(file)) {
                Ok(open) => {
                    let bytes =
                        link_files::nofollow::read_open(open, link_archive::limits().max_bytes)
                            .with_context(|| format!("reading {}", shown.join(file).display()))?;
                    files.insert(file.to_string(), bytes);
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("reading {}", shown.join(file).display()));
                }
            }
        }
        let Some(conversation) = Conversation::from_files(text, &files)? else {
            continue;
        };
        let mut changed = false;
        let mut log = String::new();
        for line in &conversation.events {
            let carried = machine_neutral(line)
                .with_context(|| format!("reading an event of {}", shown.display()))?;
            changed |= carried.is_some();
            log.push_str(carried.as_deref().unwrap_or(line));
            log.push('\n');
        }
        if !changed {
            continue;
        }
        let with = asked.staging.join(text).join(EVENTS);
        std::fs::create_dir_all(with.parent().context("a staged log has a folder")?)?;
        std::fs::write(&with, log).with_context(|| format!("writing {}", with.display()))?;
        replaced.push(Replaced {
            file: shown.join(EVENTS),
            with: Some(with),
        });
        if files.contains_key(FRAMES) {
            replaced.push(Replaced {
                file: shown.join(FRAMES),
                with: None,
            });
        }
    }
    Ok(Carried {
        replaced,
        ..Carried::default()
    })
}

/// Event line `line` with its evidence record's `work` none, seq first
/// as the log writes it: none when it holds no such record, or its
/// record names no work.
fn machine_neutral(line: &str) -> anyhow::Result<Option<String>> {
    use link_harness_wire::evidence::{Evidence, Record};
    let mut event: serde_json::Map<String, serde_json::Value> = serde_json::from_str(line)?;
    let Some(raw) = event.get_mut("evidence") else {
        return Ok(None);
    };
    let mut evidence: Evidence = serde_json::from_value(raw.clone())?;
    let work = match &mut evidence.record {
        Record::ModelRequested { request } => &mut request.work,
        Record::Proposed(proposal) => &mut proposal.work,
        Record::Dispatched { .. } | Record::Finished { .. } | Record::SkillLoaded { .. } => {
            return Ok(None);
        }
    };
    if work.take().is_none() {
        return Ok(None);
    }
    *raw = serde_json::to_value(&evidence)?;
    let seq = event.remove("seq").context("an event without its number")?;
    let rest = serde_json::to_string(&event)?;
    Ok(Some(match rest.as_str() {
        "{}" => format!("{{\"seq\":{seq}}}"),
        _ => format!("{{\"seq\":{seq},{}", &rest[1..]),
    }))
}

/// `archive.missing`: its model's credential, which its start asks for
/// (its team's, for a member a team brought along, which asks each once
/// for every member), and each connection, whose secrets stayed behind.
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
    for connection in settings.connections() {
        needs.push(Need {
            what: format!("Its {connection} connection"),
            setup: Setup::Command {
                command: format!("lnk agent connect {connection} --agent {}", thing.name),
            },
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
            Err(_) => return Some("A model".into()),
        },
        (None, None) => return Some("A model".into()),
    };
    (settings::key_var(&provider).is_some() && !held(&provider))
        .then(|| format!("Its model provider's credential ({provider})"))
}

/// `archive.adopt`: a new agent, with an ID of its own, from the files
/// that arrived in its folders.
pub fn adopt(asked: &Adopt) -> anyhow::Result<Adopted> {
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
    let take_back = (!opens.is_empty())
        .then(|| format!("lnk agent permission remove --agent {}", asked.thing.name));
    let (_, notes) = Settings::adopt(&asked.thing.name, &asked.was)?;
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
