//! This machine's records of an agent, in `~/.lnk/safe/agents/<name>/`,
//! where no sandbox reaches: its identity (`identity.toml`, its ID, the
//! service it acts as and its owner) and what this machine gave it
//! (`here.toml`, its ports and the services it keeps off). None of it
//! is the agent's own, so none of it is in `agent.toml`, which holds
//! only its setup and spec and travels in an archive.

use super::*;
use link_format::WithinExt;

/// An agent's identity here.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    /// Its ID, bare.
    pub id: String,
    /// The service it acts as, its bare ID.
    #[serde(default)]
    pub service: Option<String>,
    /// Whose it is ([`Settings::owner`]), by its kind.
    #[serde(default)]
    pub owner: Option<link_machine::owner::Owner>,
}

link_files::specification!(Identity, include_str!("identity.schema.toml"));

/// Each agent's identity, which an upgrade converts.
pub(crate) fn saved_identity() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Identity>()
}

/// What this machine gave an agent: each machine gives its own.
#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Here {
    /// [`Settings::port`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// [`Settings::block`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<u16>,
    /// [`Settings::webhook_port`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_port: Option<u16>,
    /// [`Settings::stopped_services`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped_services: Vec<String>,
    /// [`Settings::programs`]: this machine's folders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
    /// The folders its own are put aside in while it's deleted, or leaves
    /// with no note of where to, by their names in
    /// [`crate::moved::files_dir`]: a try cut short leaves them to the next.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put_aside: Vec<String>,
    /// The archives its deletes kept it in, one for each try.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archived: Vec<PathBuf>,
    /// The places its chats were kept at here ([`chats_at`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chats_at: Vec<String>,
    /// The folders of its own that installs it left Link for work in
    /// ([`crate::moved::lent`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lent: Vec<crate::moved::lent::Lent>,
    /// How many each of them held when it last answered ([`chats_known`]).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub chats_known: std::collections::BTreeMap<String, u64>,
}

link_files::specification!(Here, include_str!("here.schema.toml"));

/// Each agent's records of this machine, which an upgrade converts.
pub(crate) fn saved_here() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Here>()
}

/// `~/.lnk/safe/agents/<name>/identity.toml`.
pub fn identity_path(name: &str) -> PathBuf {
    config_of(name).join("identity.toml")
}

/// `~/.lnk/safe/agents/<name>/here.toml`.
pub fn here_path(name: &str) -> PathBuf {
    config_of(name).join("here.toml")
}

/// Whether agent `name` has an identity here.
pub fn has_identity(name: &str) -> bool {
    identity_path(name).is_file()
}

/// The ID agent `name`'s identity here says, none for no identity: an
/// error for one that can't be read, which may be anyone's.
pub fn known_id(name: &str) -> anyhow::Result<Option<String>> {
    Ok(identity(name)?.map(|identity| identity.id))
}

/// Agent `name`'s identity here, checked; none when it has none.
pub(super) fn identity(name: &str) -> anyhow::Result<Option<Identity>> {
    let path = super::paths::last_config_of(name)?.join("identity.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).within(format!("reading {}", path.display())),
    };
    let identity: Identity =
        link_files::saved::parse(&text).within(format!("reading {}", path.display()))?;
    link_machine::machine::check_id(&identity.id).within(format!("in {}", path.display()))?;
    if let Some(service) = &identity.service {
        link_machine::machine::check_id(service).within(format!("in {}", path.display()))?;
    }
    if let Some(owner) = &identity.owner {
        owner
            .clone()
            .checked()
            .within(format!("in {}", path.display()))?;
    }
    Ok(Some(identity))
}

/// The ID agent `name`'s identity here says: none where it has none, and
/// an error where it can't be read.
pub fn id_here(name: &str) -> anyhow::Result<Option<String>> {
    Ok(identity(name)?.map(|identity| identity.id))
}

/// What this machine gave agent `name`; nothing when it gave nothing.
pub fn here(name: &str) -> anyhow::Result<Here> {
    let path = try_config_of(name)?.join("here.toml");
    match std::fs::read_to_string(&path) {
        Ok(text) => link_files::saved::parse(&text).within(format!("reading {}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Here::default()),
        Err(err) => Err(err).within(format!("reading {}", path.display())),
    }
}

/// What this machine gave each agent it has records of, by its name: all
/// there is of one whose delete was cut short at its end.
pub(crate) fn every() -> anyhow::Result<Vec<Here>> {
    let root = super::agents_config();
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).within(format!("reading {}", root.display())),
    };
    let mut every = Vec::new();
    for entry in entries {
        let name = entry.within(format!("reading {}", root.display()))?;
        let name = name.file_name().to_string_lossy().into_owned();
        if link_machine::machine::check_shape(&name).is_ok() {
            every.push(here(&name)?);
        }
    }
    Ok(every)
}

/// Agent `name` (`id`) is arriving: its identity here, where it has none,
/// before anything else of it is, so what's here is known for whose it is.
pub fn arriving(
    name: &str,
    id: &str,
    service: Option<&str>,
    owner: Option<&str>,
) -> anyhow::Result<()> {
    if has_identity(name) {
        return Ok(());
    }
    let identity = Identity {
        id: id.to_string(),
        service: service.map(str::to_string),
        owner: owner.map(link_machine::owner::Owner::of).transpose()?,
    };
    link_files::saved::write(&identity_path(name), &identity)
}

/// Changes what this machine keeps of agent `name`, no other command
/// changing it meanwhile: what it had is read once it's this one's turn.
fn changing<T>(name: &str, change: impl FnOnce(&mut Here) -> T) -> anyhow::Result<T> {
    let path = here_path(name);
    let held = link_files::saved::lock(&path)?;
    let before = here(name)?;
    let mut after = before.clone();
    let changed = change(&mut after);
    if after != before {
        held.write(&after)?;
    }
    Ok(changed)
}

/// Notes that agent `name`'s folders are put aside in `kept`.
pub(crate) fn put_aside(name: &str, kept: &[String]) -> anyhow::Result<()> {
    changing(name, |here| here.put_aside = kept.to_vec())
}

/// Notes that a delete of agent `name` kept it in the archive at `path`.
pub(crate) fn archived(name: &str, path: &Path) -> anyhow::Result<()> {
    changing(name, |here| {
        if !here.archived.iter().any(|known| known == path) {
            here.archived.push(path.to_path_buf());
        }
    })
}

/// Forgets what a delete or a leave of agent `name` noted it kept.
pub(crate) fn forget_kept(name: &str) -> anyhow::Result<()> {
    changing(name, |here| {
        here.put_aside.clear();
        here.archived.clear();
    })
}

/// Changes which installs work in folders of agent `name`'s own.
pub(crate) fn lend(
    name: &str,
    change: impl FnOnce(&mut Vec<crate::moved::lent::Lent>),
) -> anyhow::Result<()> {
    changing(name, |here| change(&mut here.lent))
}

/// Whether an install agent `name` left Link for stands, all else this
/// machine noted of the agent let go of then: the agent goes.
pub(crate) fn only_lent(name: &str) -> anyhow::Result<bool> {
    let home = link_files::try_home_dir()?;
    let mut lent = here(name)?.lent;
    lent.retain(|one| one.stands(&home));
    if lent.is_empty() {
        return Ok(false);
    }
    changing(name, |here| {
        *here = Here {
            lent,
            ..Here::default()
        }
    })?;
    Ok(true)
}

/// The places this machine kept agent `name`'s chats at, now or before,
/// where its own folders don't say so: a chat stays where it was begun
/// when the setting changes, and one in a bucket leaves nothing here. Its
/// folder and SQLite's file say so themselves. No sandbox writes it, so
/// it may pick what runs.
pub fn chats_at(name: &str) -> anyhow::Result<Vec<String>> {
    Ok(here(name)?.chats_at)
}

/// Notes that `place` keeps a chat of agent `name`'s, or is about to.
pub fn note_chats_at(name: &str, place: &str) -> anyhow::Result<()> {
    use link_store_contract::storage::{FILE, SQLITE};
    if [FILE, SQLITE].contains(&place) || chats_at(name)?.iter().any(|kept| kept == place) {
        return Ok(());
    }
    changing(name, |here| {
        if !here.chats_at.iter().any(|kept| kept == place) {
            here.chats_at.push(place.to_string());
        }
    })
}

/// Lets go of `place`, asked for agent `name`'s chats no more until its
/// settings name it again.
pub fn forget_chats_at(name: &str, place: &str) -> anyhow::Result<()> {
    changing(name, |here| {
        here.chats_at.retain(|kept| kept != place);
        here.chats_known.remove(place);
    })
}

/// How many of agent `name`'s chats `place` held when it last answered:
/// none where it never did.
pub fn chats_known(name: &str, place: &str) -> anyhow::Result<Option<u64>> {
    Ok(here(name)?.chats_known.get(place).copied())
}

/// Notes that `place`, one of [`chats_at`], holds `count` of agent
/// `name`'s chats.
pub fn note_chats_known(name: &str, place: &str, count: u64) -> anyhow::Result<()> {
    changing(name, |here| {
        if here.chats_at.iter().any(|kept| kept == place) {
            here.chats_known.insert(place.to_string(), count);
        }
    })
}

/// Fills `settings`' records from this machine's: its identity, when
/// it has one, and what this machine gave it.
pub(super) fn apply(settings: &mut Settings) -> anyhow::Result<()> {
    apply_identity(settings)?;
    apply_here(settings)
}

/// [`apply`], to stop or remove an agent: a record that can't be read is
/// said and passed over, and one with no identity left is known by its
/// services.
pub(super) fn apply_left(settings: &mut Settings) {
    let name = settings.name.clone();
    let failed = |err: anyhow::Error| {
        let what = format!("read this machine's records of {name}");
        link_format::aside_failed(&what, &format!("{err:#}"));
    };
    apply_identity(settings).unwrap_or_else(failed);
    apply_here(settings).unwrap_or_else(failed);
    if settings.id.is_none() {
        let id = crate::service::held::id_of(&name)
            .and_then(|id| id.map(|id| super::ids::workload(&id)).transpose());
        settings.id = id.unwrap_or_else(|err| {
            failed(err);
            None
        });
    }
}

fn apply_identity(settings: &mut Settings) -> anyhow::Result<()> {
    if let Some(identity) = identity(&settings.name)? {
        settings.id = Some(super::ids::workload(&identity.id)?);
        settings.service = identity.service;
        // Checked as it's read: its parts hold no `@` between them.
        settings.owner = identity
            .owner
            .map(|owner| owner.checked().map(|owner| owner.text()))
            .transpose()?;
    }
    Ok(())
}

fn apply_here(settings: &mut Settings) -> anyhow::Result<()> {
    let here = here(&settings.name)?;
    settings.port = here.port;
    settings.block = here.block;
    settings.webhook_port = here.webhook_port;
    settings.stopped_services = here.stopped_services;
    settings.programs = here.path;
    Ok(())
}

/// Keeps `settings`' records here: its identity, once it has an ID, and
/// what this machine gave it.
pub(super) fn keep(settings: &Settings) -> anyhow::Result<()> {
    let mut another = false;
    if let Some(id) = settings.agent_id() {
        // What another agent of its name left here is never its own: let
        // go of before the identity here is this one's.
        let before = identity(&settings.name)?;
        another = before.as_ref().is_some_and(|before| before.id != id);
        if before.is_none_or(|before| before.id != id) {
            crate::moved::let_go(&settings.name)?;
        }
        let identity = Identity {
            id: id.to_string(),
            service: settings.service.clone(),
            owner: settings
                .owner
                .as_deref()
                .map(link_machine::owner::Owner::of)
                .transpose()?,
        };
        link_files::saved::write(&identity_path(&settings.name), &identity)?;
    }
    // What a delete or a leave of it cut short noted stays noted.
    let path = here_path(&settings.name);
    let held = link_files::saved::lock(&path)?;
    let before = here(&settings.name)?;
    let (chats_at, chats_known) = match another {
        true => Default::default(),
        false => (before.chats_at, before.chats_known),
    };
    let here = Here {
        put_aside: before.put_aside,
        archived: before.archived,
        lent: before.lent,
        chats_at,
        chats_known,
        port: settings.port,
        block: settings.block,
        webhook_port: settings.webhook_port,
        stopped_services: settings.stopped_services.clone(),
        path: settings.programs.clone(),
    };
    if here == Here::default() {
        match std::fs::remove_file(&path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(err).within(format!("removing {}", path.display()));
            }
            _ => return Ok(()),
        }
    }
    held.write(&here)
}

#[cfg(test)]
mod tests {
    use super::Here;

    /// A record keeps its port and block, and no proxy port apart from
    /// them.
    #[test]
    fn a_record_keeps_its_port_and_block_only() {
        let here: Here = link_files::saved::parse("schema = 1\nport = 20400\nblock = 2\n").unwrap();
        assert_eq!((here.port, here.block), (Some(20400), Some(2)));
        assert!(link_files::saved::parse::<Here>("schema = 1\nproxy_port = 24001\n").is_err());
    }
}
