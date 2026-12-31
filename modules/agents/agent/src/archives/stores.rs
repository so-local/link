//! What an agent keeps through a store driver, in an archive: the files
//! its own folder would hold, read through the driver as a move reads
//! them, never the driver's own file, which only this agent could read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow};
use link_agent_contract::folder::Folder;
use link_agent_contract::moving::collections::{self, CARRIED, Kept};
use link_store_contract::storage::{BUCKET, Collection, DATABASE, FILE, SQLITE, link_places};
use link_store_contract::store::{Agent, Driver, Store, module_for};

use crate::settings::Settings;
use crate::transfer::stores::{Folder as Stream, on_file};

/// What marks a chat's folder whose words a driver keeps: `store.<name>`.
const MARK: &str = "store.";

/// The collections that are files wherever they're kept.
pub(crate) const AS_FILES: [Collection; 3] = [
    Collection::Instructions,
    Collection::Skills,
    Collection::Memory,
];

/// Which drivers an archive reads.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum From {
    /// Each one the agent keeps anything with.
    Every,
    /// The one of a file on this machine: a deletion leaves what's in a
    /// bucket there.
    Here,
}

/// The files made of what one driver's collections hold.
pub(super) struct Made {
    /// The driver's own files, left out of the archive for these.
    pub instead_of: Vec<PathBuf>,
    /// The agent's own folder and its data, as they'd be.
    pub folder: Folder,
    pub collections: Vec<Collection>,
}

fn agent_of(settings: &Settings) -> anyhow::Result<Agent> {
    Ok(Agent {
        id: settings
            .agent_id()
            .context("the agent has no ID")?
            .to_string(),
        owner: settings.owner()?,
    })
}

/// The driver of `place`, for what agent `name` keeps in `chats`.
fn driver(place: &str, chats: &Path, name: &str) -> anyhow::Result<Driver> {
    let program = link_core::modules::ensure(
        module_for(place),
        &format!("reading what {name} keeps with {place}"),
    )?;
    Ok(Driver::at(place, program, chats))
}

/// Where each of `settings`' collections is kept here.
pub(crate) fn places(settings: &Settings) -> anyhow::Result<link_store_contract::storage::Places> {
    let preferred = settings.spec()?.spec.storage.unwrap_or_default();
    Ok(crate::machine_settings::storage()?.resolve(&preferred))
}

/// The drivers that keep a chat of `chats`, as each one's folder says.
fn marked(chats: &Path) -> anyhow::Result<Vec<(String, String)>> {
    let mut marked = Vec::new();
    for (name, conversation) in super::conversations_of(chats)? {
        for held in std::fs::read_dir(&conversation)
            .with_context(|| format!("reading {}", conversation.display()))?
        {
            let held = held.with_context(|| format!("reading {}", conversation.display()))?;
            if let Some(driver) = held.file_name().to_str().and_then(|n| n.strip_prefix(MARK)) {
                marked.push((name.clone(), driver.to_string()));
            }
        }
    }
    Ok(marked)
}

/// The drivers that keep chats of an agent, whatever its settings say now:
/// a chat stays where it was first kept.
pub(crate) struct ChatsHeld {
    /// Each chat's folder that names a driver, and the driver.
    pub marked: Vec<(String, String)>,
    /// The places of Link's or this machine's that hold one, read there.
    pub drivers: BTreeSet<String>,
    /// The chats kept at any other place, said with what brings them back.
    pub unlisted: Option<String>,
}

/// The drivers that keep agent `name`'s chats, `chats`.
pub(crate) fn chats_held(name: &str, chats: &Path) -> anyhow::Result<ChatsHeld> {
    let database = has_database(chats)?;
    let before = crate::settings::records::chats_at(name)?;
    let known = [
        crate::machine_settings::storage()?.places(Collection::Conversations),
        link_places(Collection::Conversations),
        before.clone(),
    ]
    .concat();
    let marked = marked(chats)?;
    // A chat begun in a bucket has no folder here to say so.
    let mut drivers: BTreeSet<String> = before.into_iter().collect();
    drivers.extend(database.then(|| SQLITE.to_string()));
    let mut elsewhere = Vec::new();
    for (chat, place) in &marked {
        match place.as_str() {
            // None was kept in it yet without its file.
            SQLITE => {}
            _ if known.contains(place) => drop(drivers.insert(place.clone())),
            _ => elsewhere.push((chat, place)),
        }
    }
    let unlisted = elsewhere.first().map(|(_, place)| {
        let mut chats: Vec<&str> = elsewhere.iter().map(|(chat, _)| chat.as_str()).collect();
        chats.sort_unstable();
        format!(
            "{name}'s chats {} are kept with {}, which isn't a place this machine keeps chats: \
             lnk agent chat export --agent {name} --format log keeps every chat with messages in \
             its own folder",
            link_format::clean(&listed(&chats)),
            link_format::clean(place)
        )
    });
    Ok(ChatsHeld {
        marked,
        drivers,
        unlisted,
    })
}

/// Whether `sqlite` keeps anything in `chats`: its file is there.
fn has_database(chats: &Path) -> anyhow::Result<bool> {
    match chats.join(DATABASE).symlink_metadata() {
        Ok(meta) => Ok(meta.is_file()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("reading {}", chats.display())),
    }
}

/// Whether the chat in folder `conversation` keeps its words in it.
pub(super) fn keeps_its_own(conversation: &Path) -> anyhow::Result<bool> {
    let mut own = false;
    let entries = match std::fs::read_dir(conversation) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => {
            return Err(err).with_context(|| format!("reading {}", conversation.display()));
        }
    };
    for held in entries {
        let held = held
            .with_context(|| format!("reading {}", conversation.display()))?
            .file_name();
        if held.to_str().is_some_and(|name| name.starts_with(MARK)) {
            return Ok(false);
        }
        own |= held == super::EVENTS || held == super::FRAMES;
    }
    Ok(own)
}

/// What agent `name`, whose own folder is `own` and data `data`, keeps with
/// the drivers of `from`, written as files into `staging`: nothing where it
/// keeps all in its own folders. What a place has of a collection it keeps
/// in another now goes to `unread`.
pub(super) fn as_files(
    name: &str,
    own: &Path,
    data: &Path,
    staging: &Path,
    from: From,
    unread: &mut Unread,
) -> anyhow::Result<Vec<Made>> {
    let chats = data.join(Collection::Conversations.directory());
    let database = has_database(&chats)?;
    let settings = Settings::load_without_secrets(name)?;
    if settings.agent_id().is_none() {
        return Ok(Vec::new());
    }
    let places = places(&settings)?;
    let mut kept: BTreeMap<String, Vec<Collection>> = BTreeMap::new();
    for collection in CARRIED {
        let place = places.of(collection);
        // One nothing was kept in yet has no file.
        if place != FILE && (place != SQLITE || database) {
            kept.entry(place.into()).or_default().push(collection);
        }
    }
    let with_drivers = chats_held(name, &chats)?;
    for place in with_drivers.drivers {
        let with = kept.entry(place).or_default();
        if !with.contains(&Collection::Conversations) {
            with.push(Collection::Conversations);
        }
    }
    if let Some(why) = with_drivers.unlisted {
        match from {
            // What's left out would go with the agent.
            From::Here => return Err(link_format::refused(anyhow!(why))),
            From::Every => {
                unread.missing = true;
                unread
                    .notes
                    .push(format!("The archive holds no messages of these: {why}"));
            }
        }
    }
    match from {
        From::Here => kept.retain(|place, _| place == SQLITE),
        // One it keeps things in now is asked whether or not it's there.
        From::Every if !kept.contains_key(BUCKET) => match has_bucket(&settings) {
            Ok(true) if !link_core::module_present(module_for(BUCKET)) => {
                unread.notes.push(unknown(
                    name,
                    &anyhow!("{} isn't installed", module_for(BUCKET)),
                ));
            }
            Ok(true) => drop(kept.entry(BUCKET.into()).or_default()),
            Ok(false) => {}
            Err(err) => unread.notes.push(unknown(name, &err)),
        },
        From::Every => {}
    }
    let agent = agent_of(&settings)?;
    let mut made = Vec::new();
    for (place, collections) in kept {
        let staging = staging.join(&place);
        let none = staging.join("none");
        let nothing = link_store_contract::store::file::Folder::at(&none, &none, &agent.id)?;
        // Only chats its settings left there.
        let before = collections[..] == [Collection::Conversations]
            && places.of(Collection::Conversations) != place
            && place != SQLITE;
        let driver = match driver(&place, &chats, name) {
            Err(err) if before => {
                unread.out_of_reach(name, &place, err);
                continue;
            }
            driver => driver?,
        };
        let left = unread.add(name, &place, &staging, own, |to| {
            let mut found = Vec::new();
            for collection in AS_FILES {
                if places.of(collection) == place {
                    continue;
                }
                let files = held(&driver, &agent, collection)?;
                for (path, bytes) in &files {
                    let to = to.join(path);
                    link_files::create_private_dir(to.parent().context("a file has a folder")?)?;
                    link_files::write_private(&to, bytes)?;
                }
                if !files.is_empty() {
                    found.push(collection);
                }
            }
            Ok(found)
        });
        match left {
            Ok(()) if collections.is_empty() => continue,
            Ok(()) => {}
            // Its own things are elsewhere, so they go without it.
            Err(err) if collections.is_empty() => {
                unread.notes.push(unknown(name, &err));
                continue;
            }
            Err(err) if before => {
                unread.out_of_reach(name, &place, err);
                continue;
            }
            Err(err) => return Err(err),
        }
        let stream = staging.join("stream");
        link_files::create_private_dir(&stream)?;
        let read = Kept::new(agent.clone(), |collection| {
            match collections.contains(&collection) {
                true => &driver as &dyn Store,
                false => &nothing,
            }
        });
        let copied = collections::read(&read, true, |path, bytes| {
            anyhow::ensure!(
                Path::new(path)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_))),
                "{:?} isn't a path in an archive",
                link_format::clean(path)
            );
            let to = stream.join(path);
            link_files::create_private_dir(to.parent().context("a stream's file has a folder")?)?;
            Ok(link_files::write_private(&to, bytes)?)
        });
        match copied {
            Err(err) if before => {
                unread.out_of_reach(name, &place, err);
                continue;
            }
            copied => copied?,
        }
        let folder = Folder::new(&staging, &staging.join("data"), None);
        let stores: BTreeMap<Collection, _> = CARRIED
            .into_iter()
            .map(|collection| Ok((collection, on_file(&folder, collection, &agent.id)?)))
            .collect::<anyhow::Result<_>>()?;
        let write = Kept::new(agent.clone(), |collection| &stores[&collection]);
        collections::put(&write, &Stream(&stream))?;
        made.push(Made {
            instead_of: match place == SQLITE {
                true => ["", "-wal", "-shm", "-journal"]
                    .map(|beside| chats.join(format!("{DATABASE}{beside}")))
                    .into_iter()
                    .filter(|file| file.symlink_metadata().is_ok())
                    .collect(),
                false => Vec::new(),
            },
            folder,
            collections,
        });
    }
    Ok(made)
}

/// That whether agent `name`'s bucket holds what it no longer reads can't
/// be told.
fn unknown(name: &str, why: &anyhow::Error) -> String {
    format!(
        "Whether {name}'s bucket holds skills, instructions or notes it doesn't read now couldn't \
         be told, so the archive holds none from there: {why:#}"
    )
}

/// Every plain file in `dir`, in its folders too, by its path in `dir`.
pub(super) fn files_in(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    use collections::Staged as _;
    Ok(Stream(dir)
        .list("")?
        .into_iter()
        .map(PathBuf::from)
        .collect())
}

/// `names` as a person lists them: `skills and memory`.
fn listed(names: &[&str]) -> String {
    match names {
        [first @ .., before, last] => [first, &[&format!("{before} and {last}")]]
            .concat()
            .join(", "),
        one => one.concat(),
    }
}

/// Files an agent has but doesn't read, since it keeps their collections
/// somewhere else now: each by its path in a folder of the agent's own that
/// says what they are, and what's written of it.
#[derive(Default)]
pub(super) struct Unread {
    pub files: Vec<(PathBuf, PathBuf)>,
    /// The folders of its own whose files go there in place of where they
    /// are.
    pub instead_of: Vec<PathBuf>,
    pub notes: Vec<String>,
    /// Whether it has something the archive holds nowhere.
    pub missing: bool,
}

/// One collection's files: each path in the agent's own folder, and its
/// bytes.
type Held = Vec<(String, Vec<u8>)>;

impl Unread {
    /// Says that `place`, where agent `name`'s chats were kept before,
    /// couldn't be read: `err`.
    fn out_of_reach(&mut self, name: &str, place: &str, err: anyhow::Error) {
        let err = err.context(link_store_contract::storage::unanswered(place, name));
        self.missing = true;
        self.notes.push(format!(
            "The archive holds none of {name}'s chats there: {err:#}"
        ));
    }

    /// Adds what `place` has of agent `name`, whose own folder is `own`:
    /// what `write` writes into the folder it's given, in `staging`, and
    /// the collections it says that is.
    fn add(
        &mut self,
        name: &str,
        place: &str,
        staging: &Path,
        own: &Path,
        write: impl FnOnce(&Path) -> anyhow::Result<Vec<Collection>>,
    ) -> anyhow::Result<()> {
        // One of its own by that name, as an agent imported with one has.
        let folder = (1..)
            .map(|n| match n {
                1 => format!("unread-from-{place}"),
                n => format!("unread-from-{place}-{n}"),
            })
            .find(|folder| own.join(folder).symlink_metadata().is_err())
            .context("a folder's name is free")?;
        let to = staging.join(&folder);
        link_files::create_private_dir(&to)?;
        let collections: Vec<&str> = write(&to)?.iter().map(|c| c.name()).collect();
        for path in files_in(&to)? {
            self.files
                .push((Path::new(&folder).join(&path), to.join(&path)));
        }
        if !collections.is_empty() {
            self.notes.push(format!(
                "The archive holds {name}'s {} in {} too, which it doesn't read now: they're \
                 apart from the ones it uses, in its folder {folder}",
                listed(&collections),
                link_format::clean(place)
            ));
        }
        Ok(())
    }

    /// Adds what agent `name` has in its own folder `own` of each
    /// collection it keeps somewhere else, copied by path: no store reads
    /// them, so none refuses one.
    pub fn add_folder(&mut self, name: &str, staging: &Path, own: &Path) -> anyhow::Result<()> {
        let places = places(&Settings::load_without_secrets(name)?)?;
        let mut instead_of = Vec::new();
        self.add(name, FILE, staging, own, |to| {
            let mut found = Vec::new();
            for collection in AS_FILES {
                let from = own.join(collection.directory());
                if places.of(collection) == FILE || files_in(&from)?.is_empty() {
                    continue;
                }
                let to = to.join(collection.directory());
                link_files::create_private_dir(&to)?;
                link_files::nofollow::Dir::open_unlinked(&from)
                    .with_context(|| format!("reading {}", from.display()))?
                    .copy_into(
                        &link_files::nofollow::Dir::open_unlinked(&to)?,
                        &link_files::nofollow::Copying::private(
                            link_files::nofollow::Links::Refuse,
                        ),
                    )
                    .with_context(|| format!("copying {}", from.display()))?;
                instead_of.push(from);
                found.push(collection);
            }
            Ok(found)
        })?;
        self.instead_of.extend(instead_of);
        Ok(())
    }
}

/// Whether agent `settings` has a bucket here, as the storage module says:
/// none without that module.
fn has_bucket(settings: &Settings) -> anyhow::Result<bool> {
    let Some(id) = settings.agent_id() else {
        return Ok(false);
    };
    if !link_core::module_present("storage") {
        return Ok(false);
    }
    let asked = link_core::lnk()
        .args(["storage", "list", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
        .context("asking the storage module which buckets are here")?;
    anyhow::ensure!(
        asked.status.success(),
        "the storage module didn't say which buckets are here: {}",
        link_format::clean(String::from_utf8_lossy(&asked.stderr).trim())
    );
    #[derive(serde::Deserialize)]
    struct Account {
        buckets: Vec<Held>,
    }
    #[derive(serde::Deserialize)]
    struct Held {
        owner: Option<Owner>,
    }
    #[derive(serde::Deserialize)]
    struct Owner {
        workload: Option<String>,
    }
    let accounts: Vec<Account> =
        serde_json::from_slice(&asked.stdout).context("reading which buckets are here")?;
    let owner = crate::owners::agent(id)?.to_string();
    Ok(accounts
        .iter()
        .flat_map(|account| &account.buckets)
        .filter_map(|bucket| bucket.owner.as_ref()?.workload.as_ref())
        .any(|workload| *workload == owner))
}

/// What a place holds of an agent's chats.
pub struct HeldThere {
    pub chats: u64,
    /// Whether it holds none, nor a list of the tools one was narrowed to
    /// that its folder here doesn't keep to: a list outlives its chat, and
    /// one moved has its own in its folder.
    pub none: bool,
}

/// What `store` holds of `agent`'s chats, whose folders here are in `folders`.
pub fn held_there(store: &dyn Store, agent: &Agent, folders: &Path) -> anyhow::Result<HeldThere> {
    use link_store_contract::store::folder::folder_of;
    let chats = store.threads(agent)?.len() as u64;
    let none = chats == 0
        && store
            .tools_list(agent)?
            .iter()
            .all(|(thread, there)| keeps_to(&folders.join(folder_of(thread)), there));
    Ok(HeldThere { chats, none })
}

/// Whether the list of tools in chat's folder `chat` has none that `there`
/// lacks: one brought back by an older archive may. None there, or one that
/// can't be read, doesn't.
fn keeps_to(chat: &Path, there: &[String]) -> bool {
    use link_store_contract::store::folder::{TOOLS, TOOLS_FILE_MAX, read_tools};
    let bytes = match link_files::nofollow::Dir::open(chat)
        .and_then(|chat| chat.read(TOOLS.as_ref(), TOOLS_FILE_MAX))
    {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return false,
        Err(err) => {
            link_format::aside_failed("read the tools a chat is limited to", &err);
            return false;
        }
    };
    match read_tools(&bytes) {
        Ok(here) => here.iter().all(|tool| there.contains(tool)),
        Err(err) => {
            link_format::aside_failed("read the tools a chat is limited to", &format!("{err:#}"));
            false
        }
    }
}

/// Notes that agent `settings`' bucket keeps chats of its, where it holds
/// any: how many, once its record here is gone, as after a deletion. A
/// bucket that doesn't answer may, so it's noted before its error.
pub fn note_chats_in_its_bucket(settings: &Settings) -> anyhow::Result<u64> {
    use crate::settings::records;
    let name = &settings.name;
    let chats = settings.folder().state(Collection::Conversations);
    link_files::create_private_dir(&chats)?;
    let held = agent_of(settings)
        .and_then(|agent| held_there(&driver(BUCKET, &chats, name)?, &agent, &chats));
    if !held.as_ref().is_ok_and(|held| held.none) {
        records::note_chats_at(name, BUCKET)?;
    }
    let chats = held?.chats;
    records::note_chats_known(name, BUCKET, chats)?;
    Ok(chats)
}

/// What a deletion leaves of an agent where it's kept.
pub struct Elsewhere {
    /// The collections it keeps neither in its folders nor in its database,
    /// by the place each is at.
    pub kept: BTreeMap<String, BTreeSet<Collection>>,
    /// Whether its bucket may hold more it no longer reads.
    pub bucket: bool,
}

/// What a deletion of agent `settings` leaves where it's kept.
pub(crate) fn elsewhere(settings: &Settings) -> anyhow::Result<Elsewhere> {
    let mut kept: BTreeMap<String, BTreeSet<Collection>> = BTreeMap::new();
    let places = places(settings)?;
    for collection in Collection::ALL {
        kept.entry(places.of(collection).into())
            .or_default()
            .insert(collection);
    }
    let chats = settings.folder().state(Collection::Conversations);
    let marked = marked(&chats)?.into_iter().map(|(_, place)| place);
    for place in marked.chain(crate::settings::records::chats_at(&settings.name)?) {
        kept.entry(place)
            .or_default()
            .insert(Collection::Conversations);
    }
    kept.retain(|place, _| place != FILE && place != SQLITE);
    let bucket = has_bucket(settings).unwrap_or_else(|err| {
        // It may have one then: what it says of a bucket is said of any.
        link_format::aside_failed("ask which buckets are here", &format!("{err:#}"));
        true
    });
    Ok(Elsewhere { kept, bucket })
}

/// What of new agent `settings` came as files this machine has its agents
/// keep somewhere else, which it doesn't read.
pub(super) fn unread(settings: &Settings) -> anyhow::Result<Vec<String>> {
    let places = places(settings)?;
    let folder = settings.folder();
    let agent = agent_of(settings)?;
    let mut notes = Vec::new();
    for collection in AS_FILES {
        let place = places.of(collection);
        if place == FILE
            || held(
                &on_file(&folder, collection, &agent.id)?,
                &agent,
                collection,
            )?
            .is_empty()
        {
            continue;
        }
        notes.push(format!(
            "Its {} came as files, and this machine has every agent keep them in {}: it doesn't \
             read the ones in {}",
            collection.name(),
            link_format::clean(place),
            folder.of(collection).display()
        ));
    }
    Ok(notes)
}

/// What `store` holds of `collection`, one of [`AS_FILES`]: of memory, its
/// notes alone, since its engine's files are made again.
fn held(store: &dyn Store, agent: &Agent, collection: Collection) -> anyhow::Result<Held> {
    Ok(match collection {
        Collection::Memory => {
            let notes = link_harness_contract::harness::layout::NOTES;
            store
                .file_read(agent, notes)?
                .map(|(bytes, _)| (notes.to_string(), bytes))
                .into_iter()
                .collect()
        }
        _ => store
            .files_read(agent, &format!("{}/", collection.name()))?
            .into_iter()
            .map(|(path, bytes, _)| (path, bytes))
            .collect(),
    })
}
