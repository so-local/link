//! Collection stores at a move's end. File is a driver like every other place.
use super::chats::Chats;
use crate::settings::Settings;
use link_agent_contract::moving::collections;
use link_agent_contract::moving::collections::Kept;
use link_agent_contract::moving::collections::Staged;
use link_format::WithinExt;
use link_store_contract::storage::Collection;
use link_store_contract::store::{Agent, Store};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct Stores {
    agent: Agent,
    stores: BTreeMap<Collection, Box<dyn Store>>,
}
impl Stores {
    /// The stores of what's kept of the agent here, its conversations
    /// each where it's kept.
    pub(crate) fn of(settings: &Settings) -> anyhow::Result<Self> {
        Ok(Self::with(settings, false)?.0)
    }

    /// [`Stores::of`], to read all of it as it leaves: refused where a
    /// chat is with a driver this machine doesn't keep chats with, since
    /// the move would leave it behind.
    pub(super) fn leaving(settings: &Settings) -> anyhow::Result<Self> {
        let (stores, unlisted) = Self::with(settings, true)?;
        match unlisted {
            Some(why) => Err(link_format::refused(anyhow::anyhow!(why))),
            None => Ok(stores),
        }
    }

    /// The stores, and why any chat is in none of them.
    fn with(settings: &Settings, leaving: bool) -> anyhow::Result<(Self, Option<String>)> {
        let preferred = settings.spec()?.spec.storage.unwrap_or_default();
        let places = crate::machine_settings::storage()?.resolve(&preferred);
        let folder = settings.folder();
        let agent = Agent {
            id: settings
                .agent_id()
                .map(str::to_string)
                .within("the agent has no ID")?,
            owner: settings.owner()?,
        };
        let dir = folder.state(Collection::Conversations);
        let driver = |place: &str, collection: Collection| -> anyhow::Result<Box<dyn Store>> {
            link_files::create_private_dir(&dir)?;
            let program = link_core::modules::ensure(
                link_store_contract::store::module_for(place),
                &format!(
                    "moving {}'s {} collection",
                    settings.name,
                    collection.name()
                ),
            )?;
            Ok(Box::new(link_store_contract::store::Driver::at(
                place, program, &dir,
            )))
        };
        let held = crate::archives::stores::chats_held(&settings.name, &dir)?;
        let mut stores: BTreeMap<Collection, Box<dyn Store>> = BTreeMap::new();
        for collection in collections::CARRIED {
            let place = places.of(collection);
            let elsewhere = place != link_store_contract::storage::FILE;
            let store: Box<dyn Store> = match collection {
                Collection::Conversations => {
                    let place = elsewhere.then(|| place.to_string());
                    // What lands there is found once the setting changes.
                    if let Some(place) = place.as_ref().filter(|_| !leaving) {
                        crate::settings::records::note_chats_at(&settings.name, place)?;
                    }
                    let mut drivers = BTreeMap::new();
                    for name in held.drivers.iter().chain(&place) {
                        if !drivers.contains_key(name) {
                            drivers.insert(name.clone(), driver(name, collection)?);
                        }
                    }
                    Box::new(Chats {
                        name: settings.name.clone(),
                        file: on_file(&folder, collection, &agent.id)?,
                        drivers,
                        place,
                        marked: held.marked.iter().cloned().collect(),
                        leaving,
                        listed: Default::default(),
                    })
                }
                _ if elsewhere => driver(place, collection)?,
                _ => Box::new(on_file(&folder, collection, &agent.id)?),
            };
            stores.insert(collection, store);
        }
        Ok((Self { agent, stores }, held.unlisted))
    }

    pub(super) fn turn_running(&self) -> anyhow::Result<bool> {
        Ok(self.stores[&Collection::Conversations]
            .leases(&self.agent, std::time::Duration::from_secs(60))?
            .iter()
            .any(|l| !l.lapsed))
    }
    pub(crate) fn agent(&self) -> &Agent {
        &self.agent
    }
    pub(crate) fn of_collection(&self, collection: Collection) -> &dyn Store {
        &*self.stores[&collection]
    }
    pub(super) fn kept(&self) -> Kept<'_> {
        Kept::new(self.agent.clone(), |c| &*self.stores[&c])
    }
}

/// The file driver's store of `collection` for agent `id`: the agent's
/// own folders, but for its schedule, the folder the scheduler keeps
/// whole (`folder.of(Schedule)`, its `--state`), whose own `schedule/`
/// holds the jobs and the day's count, as `lnk-scheduler-tool` keeps them
/// there. Read anywhere else, a move would carry no job and land none
/// the scheduler at the other end reads.
pub(crate) fn on_file(
    folder: &link_agent_contract::folder::Folder,
    collection: Collection,
    id: &str,
) -> anyhow::Result<link_store_contract::store::file::Folder> {
    match collection {
        Collection::Schedule => {
            let state = folder.of(Collection::Schedule);
            link_store_contract::store::file::Folder::at(&state, &state, id)
        }
        _ => link_store_contract::store::file::Folder::at(&folder.agent, &folder.data, id),
    }
}

/// A staged stream on disk, reached only by no-follow folder handles.
pub(crate) struct Folder<'a>(pub &'a Path);
impl Staged for Folder<'_> {
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<String>> {
        fn walk(
            dir: &link_files::nofollow::Dir,
            prefix: &str,
            out: &mut Vec<String>,
            depth: usize,
        ) -> anyhow::Result<()> {
            anyhow::ensure!(
                depth <= link_files::nofollow::DEEPEST,
                "a staged collection is nested too deeply"
            );
            for name in dir.names()? {
                let name = name.to_str().within("a collection path isn't text")?;
                let path = format!("{prefix}{name}");
                match dir.stat(std::ffi::OsStr::new(name))?.kind {
                    link_files::nofollow::Kind::File => out.push(path),
                    link_files::nofollow::Kind::Folder => walk(
                        &dir.folder(std::ffi::OsStr::new(name))?,
                        &format!("{path}/"),
                        out,
                        depth + 1,
                    )?,
                    _ => anyhow::bail!("a collection holds a link: {path}"),
                }
            }
            Ok(())
        }
        let path = self.0.join(prefix.trim_end_matches('/'));
        let mut paths = Vec::new();
        match link_files::nofollow::Dir::open_unlinked(&path) {
            Ok(dir) => walk(&dir, prefix, &mut paths, 0)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(paths)
    }
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        use std::io::Read;
        let mut bytes = Vec::new();
        link_agent_contract::moving::open_under(self.0, Path::new(path))?
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}
