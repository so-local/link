//! An agent's collections but Home in a move's stream: each read through
//! the store of the place the sender keeps it at, and written through the
//! receiver's. Every end of a move does both here (`lnk agent state-send` and
//! `receive`, a cloud's `agent-send` and `agent-receive`), so what's kept
//! with one driver arrives whole at another: `file` is a place like any
//! other, its store [`link_store_contract::store::file::Folder`].
//!
//! In the stream:
//!
//! - `files/instructions/<path>`, `files/skills/<path>`: each file, as
//!   the agent sees it ([`crate::folder::SEEN`]);
//! - `files/chats/<folder>/`: each conversation, as
//!   [`link_store_contract::store::folder`] makes its files, an owner's
//!   chat's record among them, and in `parts/`, each image and document
//!   one of its events names;
//! - `schedule/<zone>/<id>.json`: each scheduled job in its place
//!   (`waiting`, `firing`, `ending`), the contract's [`Job`], in a switch
//!   alone, while the agent is paused.
//!
//! Each event and job is written in one form ([`canonical`]), so two
//! builds of `lnk` send the same bytes for the same conversation.

use link_format::WithinExt;
use std::collections::{BTreeMap, BTreeSet};

use anyhow::ensure;
use serde::{Serialize, Serializer};
use serde_json::Value;

use link_model_contract::chat::media::{Media, PART_MAX, PARTS_MAX, Part};
use link_store_contract::storage::Collection;
use link_store_contract::store::folder::{ChatRecord, Conversation, PARTS, folder_of, part_name};
use link_store_contract::store::{Agent, Appended, Attachments, Job, Place, Store, Written};

/// Where the stream holds what the agent sees.
pub const FILES: &str = "files";

/// Where the stream holds its scheduled jobs.
pub const SCHEDULE: &str = "schedule";

/// The places a job may be in, as the stream names them.
pub const PLACES: [Place; 4] = [Place::Waiting, Place::Firing, Place::Ending, Place::Ended];

/// The collections carried here: every one but Home, which is carried as
/// the files it is; memory's engine index travels separately.
pub const CARRIED: [Collection; 5] = [
    Collection::Instructions,
    Collection::Skills,
    Collection::Conversations,
    Collection::Schedule,
    Collection::Memory,
];

/// An agent's collections at one end of a move: for each carried
/// ([`CARRIED`]), the store of the place it's kept at there.
pub struct Kept<'a> {
    pub agent: Agent,
    stores: BTreeMap<Collection, &'a dyn Store>,
}

impl<'a> Kept<'a> {
    /// Agent `agent`'s, each collection's store given by `store_of`.
    pub fn new(agent: Agent, mut store_of: impl FnMut(Collection) -> &'a dyn Store) -> Self {
        let stores = CARRIED.into_iter().map(|c| (c, store_of(c))).collect();
        Self { agent, stores }
    }

    fn store(&self, collection: Collection) -> &'a dyn Store {
        self.stores[&collection]
    }
}

/// A place's name in the stream (`waiting`).
fn place_name(place: Place) -> &'static str {
    match place {
        Place::Waiting => "waiting",
        Place::Firing => "firing",
        Place::Ending => "ending",
        Place::Ended => "ended",
    }
}

/// The place `name` names in the stream.
fn place_named(name: &str) -> Option<Place> {
    PLACES.into_iter().find(|p| place_name(*p) == name)
}

/// The stream's path of job `id` in `place`: an error for an ID that
/// isn't one plain name.
pub fn job_path(place: Place, id: &str) -> anyhow::Result<String> {
    ensure!(
        !id.is_empty()
            && id.len() <= link_store_contract::store::JOB_ID_MAX
            && id != "."
            && id != ".."
            && !id.contains(['/', '\0']),
        "{:?} isn't a job's ID a move carries",
        link_format::clean(id)
    );
    Ok(format!("{SCHEDULE}/{}/{id}.json", place_name(place)))
}

/// The collection carried at a stream path, apart from Home.
pub fn at_path(path: &str) -> Option<Collection> {
    if let Some(path) = path.strip_prefix("files/") {
        return crate::folder::seen_collection(path);
    }
    if path.starts_with("memory/") {
        return Some(Collection::Memory);
    }
    if path.starts_with("schedule/") {
        return Some(Collection::Schedule);
    }
    None
}

/// The collection's file path in the move stream.
fn stream_path(collection: Collection, path: &str) -> String {
    match collection {
        Collection::Memory => path.to_string(),
        _ => format!("{FILES}/{path}"),
    }
}

/// The engine's SQLite backup, carried by its own index transfer.
pub fn is_index(path: &str) -> bool {
    let parts: Vec<_> = path.split('/').collect();
    parts.len() == 3 && parts[0] == "memory" && parts[2] == "index.sqlite"
}

/// Each entry of the stream `kept` holds, in order, its path and bytes,
/// handed to `entry` one at a time: its instructions, skills and
/// conversations, and in a switch (`with_jobs`) its jobs.
pub fn read(
    kept: &Kept,
    with_jobs: bool,
    mut entry: impl FnMut(&str, &[u8]) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let agent = &kept.agent;
    let mut old_notes = None;
    let mut notes = None;
    for collection in [
        Collection::Instructions,
        Collection::Skills,
        Collection::Memory,
    ] {
        for (path, (bytes, _)) in kept_files(kept.store(collection), agent, collection)? {
            if path == "instructions/notes.md" {
                old_notes = Some(bytes);
                continue;
            }
            if path == link_harness_contract::harness::layout::NOTES {
                notes = Some(bytes);
                continue;
            }
            entry(&stream_path(collection, &path), &bytes)?;
        }
    }
    if let Some(mut notes) = notes.or_else(|| old_notes.take()) {
        if let Some(old) = old_notes
            && old != notes
        {
            notes.push(b'\n');
            notes.extend(old);
        }
        entry(link_harness_contract::harness::layout::NOTES, &notes)?;
    }
    let store = kept.store(Collection::Conversations);
    // Each with events, and each a list narrowed, events or none (one
    // removed keeps its narrowing): every tool there would widen it.
    let mut narrowed = store.tools_list(agent)?;
    let mut threads: Vec<String> = store
        .threads(agent)?
        .into_iter()
        .map(|k| k.thread)
        .collect();
    threads.extend(
        narrowed
            .keys()
            .filter(|t| !threads.contains(t))
            .cloned()
            .collect::<Vec<_>>(),
    );
    // And each chat its owner made, one nothing was said in yet too.
    let mut chats = chat_records(store)?;
    threads.extend(chats.keys().cloned());
    threads.sort();
    threads.dedup();
    let mut named = own_names(&threads);
    for thread in threads {
        let thread_there = named.remove(&thread).unwrap_or_else(|| thread.clone());
        let conversation = Conversation {
            // One that goes by another name is no chat there.
            chat: chats.remove(&thread).filter(|_| thread_there == thread),
            events: store
                .read(agent, &thread, 1)?
                .iter()
                .map(canonical)
                .collect::<Result<_, _>>()?,
            tools: narrowed.remove(&thread),
            thread: thread_there,
        };
        let folder = format!(
            "{FILES}/{}/{}",
            Collection::Conversations.directory(),
            folder_of(&conversation.thread)
        );
        for (name, bytes) in conversation.files()? {
            entry(&format!("{folder}/{name}"), &bytes)?;
        }
        let Some(attachments) = store.attachments() else {
            continue;
        };
        for (name, part) in parts_named(&conversation)? {
            // What it's kept as here, whatever it goes by in the stream.
            let bytes = match attachments.read(&thread, &name, PART_MAX) {
                // Gone from here: its event says what it was.
                Ok(None) => continue,
                Ok(Some(bytes)) => vouched(&part, bytes),
                Err(err) => Err(err),
            };
            match bytes {
                Ok(bytes) => entry(&format!("{folder}/{PARTS}/{name}"), &bytes)?,
                // One the other end would refuse keeps no agent here.
                Err(err) => link_format::aside_failed(
                    &format!("move {name}, sent in {thread}, so it stays behind"),
                    &format!("{err:#}"),
                ),
            }
        }
    }
    if with_jobs {
        let store = kept.store(Collection::Schedule);
        let (day, sent) = store.job_day(agent)?;
        entry("schedule/day.json", canonical(&(day, sent))?.as_bytes())?;
        for place in PLACES {
            let mut jobs = store.job_list(agent, place)?;
            jobs.sort_by(|a, b| a.id.cmp(&b.id));
            for job in jobs {
                entry(&job_path(place, &job.id)?, canonical(&job)?.as_bytes())?;
            }
        }
    }
    Ok(())
}

/// Each owner's chat's record `store` keeps, by its thread.
fn chat_records(store: &dyn Store) -> anyhow::Result<BTreeMap<String, ChatRecord>> {
    Ok(match store.chat_records() {
        Some(records) => records.all()?,
        None => Vec::new(),
    }
    .into_iter()
    .map(|record| (record.id.clone(), record))
    .collect())
}

/// Each part the events of `conversation` name, by its name in
/// [`PARTS`]: at most [`PARTS_MAX`] of an event, as one holds. An event
/// whose parts don't read as parts names none.
fn parts_named(conversation: &Conversation) -> anyhow::Result<BTreeMap<String, Part>> {
    let mut named = BTreeMap::new();
    for line in &conversation.events {
        // The one key, or none holds it: most events are never parsed.
        if !line.contains("\"parts\"") {
            continue;
        }
        let event: Value = serde_json::from_str(line).within(format!(
            "an event of conversation {}",
            link_format::clean(&conversation.thread)
        ))?;
        let parts = event.get("parts").cloned().unwrap_or_default();
        let parts: Vec<Part> = serde_json::from_value(parts).unwrap_or_default();
        for part in parts.into_iter().take(PARTS_MAX) {
            if let Ok(name) = part_name(&part.file) {
                named.entry(name.to_string()).or_insert(part);
            }
        }
    }
    Ok(named)
}

/// `bytes`, when they're what `part`, of an event, says they are: its
/// size, and its type, one a message holds, by what they hold.
fn vouched(part: &Part, bytes: Vec<u8>) -> anyhow::Result<Vec<u8>> {
    ensure!(
        bytes.len() as u64 == part.bytes,
        "it's {} bytes, and its message says {}",
        bytes.len(),
        part.bytes
    );
    let media = Media::new(&part.media, None, bytes).map_err(anyhow::Error::msg)?;
    ensure!(
        media.kind == part.kind,
        "it's {}, and its message says {}",
        media.kind.word(),
        part.kind.word()
    );
    Ok(media.bytes)
}

/// The name each of `threads` goes by where its own makes the folder of
/// another, `a-b` beside `a:b`: that folder and the first number free. The
/// one with the `:`, as a connection names its chat, keeps its name.
fn own_names(threads: &[String]) -> BTreeMap<String, String> {
    let mut kept: BTreeMap<String, &String> = BTreeMap::new();
    for thread in threads {
        let keeps = kept.entry(folder_of(thread)).or_insert(thread);
        // `:` is after `-`.
        *keeps = (*keeps).max(thread);
    }
    let mut taken: BTreeSet<String> = kept.keys().cloned().collect();
    let mut named = BTreeMap::new();
    for thread in threads {
        let folder = folder_of(thread);
        if kept.get(&folder) == Some(&thread) {
            continue;
        }
        let free = (2..)
            .map(|n| format!("{folder}-{n}"))
            .find(|name| !taken.contains(name));
        if let Some(free) = free {
            taken.insert(free.clone());
            named.insert(thread.clone(), free);
        }
    }
    named
}

/// The files `collection` keeps in `store`, each path with its bytes and
/// version, read at once: a folder in one call a page
/// ([`Store::files_read`]), and memory's notes alone of memory, whose
/// engine's files travel separately.
fn kept_files(
    store: &dyn Store,
    agent: &Agent,
    collection: Collection,
) -> anyhow::Result<BTreeMap<String, (Vec<u8>, u64)>> {
    Ok(match collection {
        Collection::Memory => {
            let notes = link_harness_contract::harness::layout::NOTES;
            store
                .file_read(agent, notes)?
                .map(|kept| (notes.to_string(), kept))
                .into_iter()
                .collect()
        }
        _ => store
            .files_read(agent, &format!("{}/", collection.name()))?
            .into_iter()
            .map(|(path, bytes, version)| (path, (bytes, version)))
            .collect(),
    })
}

/// `value` as the stream writes it, whatever the build: compact JSON,
/// each object's keys in order. `serde_json` keeps a parsed object's keys
/// as they came when any package built with it turns on `preserve_order`,
/// and sorts them otherwise: written as parsed, the same event would hash
/// differently on two machines, and a move would send it again.
pub fn canonical(value: &impl Serialize) -> anyhow::Result<String> {
    struct Sorted<'a>(&'a Value);
    impl Serialize for Sorted<'_> {
        fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
            match self.0 {
                Value::Array(items) => to.collect_seq(items.iter().map(Sorted)),
                Value::Object(object) => {
                    let mut keys: Vec<_> = object.iter().collect();
                    keys.sort_unstable_by_key(|(key, _)| *key);
                    to.collect_map(keys.into_iter().map(|(key, value)| (key, Sorted(value))))
                }
                scalar => scalar.serialize(to),
            }
        }
    }
    Ok(serde_json::to_string(&Sorted(&serde_json::to_value(
        value,
    )?))?)
}

/// What a receiver has staged of a stream: each file by its path in it.
pub trait Staged: Sync {
    /// The paths staged under `prefix` (`files/skills/`), in any order.
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<String>>;

    /// What `path` holds.
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>>;
}

impl Staged for BTreeMap<String, Vec<u8>> {
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<String>> {
        Ok(self
            .range(prefix.to_string()..)
            .take_while(|(path, _)| path.starts_with(prefix))
            .map(|(path, _)| path.clone())
            .collect())
    }

    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        self.get(path)
            .cloned()
            .within(format!("{} isn't staged", link_format::clean(path)))
    }
}

/// Validates the carried collections before a receiver changes any of
/// them or its settings. Home and the engine index are checked by their
/// streaming receiver.
pub fn check(staged: &dyn Staged) -> anyhow::Result<()> {
    checked(staged).map(|_| ())
}

/// [`check`], and the threads of the conversations staged.
fn checked(staged: &dyn Staged) -> anyhow::Result<BTreeSet<String>> {
    for prefix in ["files/instructions/", "files/skills/"] {
        for path in staged.list(prefix)? {
            let file = path
                .strip_prefix("files/")
                .within("a collection path has no files prefix")?;
            link_store_contract::store::check_file_path(file, false)?;
            link_store_contract::store::check_file_size(file, staged.read(&path)?.len())?;
        }
    }
    if staged
        .list("memory/")?
        .iter()
        .any(|p| p == link_harness_contract::harness::layout::NOTES)
    {
        let notes = link_harness_contract::harness::layout::NOTES;
        link_store_contract::store::check_file_size(notes, staged.read(notes)?.len())?;
    }
    let threads = threads(staged)?;
    jobs(staged)?;
    day(staged)?;
    Ok(threads)
}

/// Makes each collection of `kept` hold what `staged` does, a switch's
/// whole stream: what it holds that isn't staged removed, each file
/// written, each conversation's events past those it has added, each
/// conversation narrowed as the stream's is, each job kept in its place.
///
/// Its store may be a region away, so each collection is put at once
/// beside the others, each folder read in one call and written in
/// another ([`Store::files_read`], [`Store::files_write`]).
pub fn put(kept: &Kept, staged: &dyn Staged) -> anyhow::Result<Option<Unkept>> {
    let threads = &checked(staged)?;
    let agent = &kept.agent;
    std::thread::scope(|scope| {
        let mut putting = Vec::new();
        for collection in [
            Collection::Instructions,
            Collection::Skills,
            Collection::Memory,
        ] {
            putting.push(
                scope.spawn(move || put_files(kept.store(collection), agent, collection, staged)),
            );
        }
        let conversations = scope.spawn(move || {
            put_conversations(
                kept.store(Collection::Conversations),
                agent,
                staged,
                threads,
            )
        });
        putting
            .push(scope.spawn(move || put_jobs(kept.store(Collection::Schedule), agent, staged)));
        let put = conversations
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        let (unkept, conversations) = match put {
            Ok(unkept) => (unkept, Ok(())),
            Err(err) => (None, Err(err)),
        };
        all(putting
            .into_iter()
            .map(|put| {
                put.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .chain([conversations]))?;
        Ok(unkept)
    })
}

/// Each of `results`, done: the first failure, saying the others.
fn all(results: impl Iterator<Item = anyhow::Result<()>>) -> anyhow::Result<()> {
    let mut failed: Vec<anyhow::Error> = results.filter_map(Result::err).collect();
    if failed.is_empty() {
        return Ok(());
    }
    let first = failed.remove(0);
    match failed.is_empty() {
        true => Err(first),
        false => Err(first.context(format!(
            "and: {}",
            failed
                .iter()
                .map(|error| format!("{error:#}"))
                .collect::<Vec<_>>()
                .join("; ")
        ))),
    }
}

fn put_files(
    store: &dyn Store,
    agent: &Agent,
    collection: Collection,
    staged: &dyn Staged,
) -> anyhow::Result<()> {
    let prefix = format!("{FILES}/{}/", collection.name());
    let paths = match collection {
        Collection::Memory => staged
            .list("memory/")?
            .into_iter()
            .filter(|p| p == link_harness_contract::harness::layout::NOTES)
            .collect(),
        _ => staged.list(&prefix)?,
    };
    let mut wanted = BTreeMap::new();
    for path in paths {
        let bytes = staged.read(&path)?;
        let path = if collection == Collection::Memory {
            path
        } else {
            path[FILES.len() + 1..].to_string()
        };
        wanted.insert(path, bytes);
    }
    let kept = kept_files(store, agent, collection)?;
    for (path, (_, version)) in &kept {
        if !wanted.contains_key(path) {
            store.file_remove(agent, path, *version)?;
        }
    }
    // Each written over the version read, unless it holds the bytes
    // already; one written between the read and the write is read again
    // and tried again, twice.
    let mut writes: Vec<(String, Vec<u8>, u64)> = wanted
        .into_iter()
        .filter_map(|(path, bytes)| match kept.get(&path) {
            Some((had, _)) if *had == bytes => None,
            Some((_, version)) => Some((path, bytes, *version)),
            None => Some((path, bytes, 0)),
        })
        .collect();
    for _ in 0..3 {
        if writes.is_empty() {
            return Ok(());
        }
        let written = store.files_write(agent, &writes)?;
        let mut again = Vec::new();
        for ((path, bytes, _), written) in writes.into_iter().zip(written) {
            if let Written::Stale(_) = written {
                match store.file_read(agent, &path)? {
                    Some((had, _)) if had == bytes => {}
                    Some((_, version)) => again.push((path, bytes, version)),
                    None => again.push((path, bytes, 0)),
                }
            }
        }
        writes = again;
    }
    match writes.first() {
        None => Ok(()),
        Some((path, _, _)) => anyhow::bail!(
            "{} kept changing while it was written",
            link_format::clean(path)
        ),
    }
}

/// The files staged of one conversation, by name.
#[derive(Default)]
struct Names {
    own: Vec<String>,
    /// Those a folder inside its own holds: what was sent in it.
    inside: Vec<String>,
}

/// The folders of the conversations staged, each with the names of its
/// files: what they hold is read a conversation at a time
/// ([`conversation`]), as together they may be more than memory holds.
fn conversation_folders(staged: &dyn Staged) -> anyhow::Result<BTreeMap<String, Names>> {
    let prefix = format!("{FILES}/{}/", Collection::Conversations.directory());
    let mut folders: BTreeMap<String, Names> = BTreeMap::new();
    for path in staged.list(&prefix)? {
        if let Some((folder, name)) = path[prefix.len()..].split_once('/') {
            let names = folders.entry(folder.to_string()).or_default();
            match name.contains('/') {
                true => names.inside.push(name.to_string()),
                false => names.own.push(name.to_string()),
            }
        }
    }
    Ok(folders)
}

/// What's staged of a conversation's images and documents: each one's
/// path in the stream and what the event naming it says of it, by its
/// name. Their bytes are read one at a time ([`attached_bytes`]).
type Attached = BTreeMap<String, (String, Part)>;

/// The bytes of `name`, of `attached`, as its event vouches for them.
fn attached_bytes(staged: &dyn Staged, attached: &Attached, name: &str) -> anyhow::Result<Vec<u8>> {
    let (path, part) = &attached[name];
    vouched(part, staged.read(path)?)
}

/// The conversation staged in `folder`, of the files `names`, with what was
/// sent in it: none when it holds neither events nor a narrowed list. An
/// error for one out of order, or a file no event of it names.
fn conversation(
    staged: &dyn Staged,
    folder: &str,
    names: &Names,
) -> anyhow::Result<Option<(Conversation, Attached)>> {
    let within = format!("{FILES}/{}/{folder}", Collection::Conversations.directory());
    let mut files = BTreeMap::new();
    for name in &names.own {
        files.insert(name.clone(), staged.read(&format!("{within}/{name}"))?);
    }
    let Some(conversation) = Conversation::from_files(folder, &files)? else {
        ensure!(
            names.inside.is_empty(),
            "{}/{} is in no conversation",
            link_format::clean(folder),
            link_format::clean(&names.inside.join(", "))
        );
        return Ok(None);
    };
    for (i, line) in conversation.events.iter().enumerate() {
        let event: Value = serde_json::from_str(line).within(format!(
            "an event of conversation {}",
            link_format::clean(&conversation.thread)
        ))?;
        ensure!(
            link_store_contract::store::seq_of(&event) == Some(i as u64 + 1),
            "conversation {} has an event out of order",
            link_format::clean(&conversation.thread)
        );
    }
    let mut attached = Attached::new();
    if !names.inside.is_empty() {
        let mut named = parts_named(&conversation)?;
        for file in &names.inside {
            let (name, part) = part_name(file)
                .ok()
                .and_then(|name| named.remove_entry(name))
                .within(format!(
                    "{} is in conversation {}, and none of its messages names it",
                    link_format::clean(file),
                    link_format::clean(&conversation.thread)
                ))?;
            attached.insert(name, (format!("{within}/{file}"), part));
        }
    }
    Ok(Some((conversation, attached)))
}

/// Gives `each` every conversation staged, read one at a time.
pub fn each_conversation(
    staged: &dyn Staged,
    mut each: impl FnMut(Conversation) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    for (folder, names) in conversation_folders(staged)? {
        if let Some((conversation, _)) = conversation(staged, &folder, &names)? {
            each(conversation)?;
        }
    }
    Ok(())
}

/// Checks each conversation staged, and each file sent in it: their
/// threads.
fn threads(staged: &dyn Staged) -> anyhow::Result<BTreeSet<String>> {
    let mut threads = BTreeSet::new();
    for (folder, names) in conversation_folders(staged)? {
        let Some((conversation, attached)) = conversation(staged, &folder, &names)? else {
            continue;
        };
        for name in attached.keys() {
            attached_bytes(staged, &attached, name).within(format!(
                "{}, sent in conversation {}",
                link_format::clean(name),
                link_format::clean(&conversation.thread)
            ))?;
        }
        threads.insert(conversation.thread);
    }
    Ok(threads)
}

/// What an agent's chats were sent that stayed behind: images and
/// documents, where it's kept by a store that keeps messages alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Unkept {
    pub attachments: u64,
    /// The store.
    pub store: String,
}

/// Makes the conversations kept those staged, of `threads`, which
/// [`threads`] read of the same.
fn put_conversations(
    store: &dyn Store,
    agent: &Agent,
    staged: &dyn Staged,
    threads: &BTreeSet<String>,
) -> anyhow::Result<Option<Unkept>> {
    let mut kept: BTreeSet<String> = chat_records(store)?.into_keys().collect();
    kept.extend(store.threads(agent)?.into_iter().map(|kept| kept.thread));
    for thread in kept.difference(threads) {
        store.remove(agent, thread)?;
    }
    let mut unkept = 0;
    for (folder, files) in conversation_folders(staged)? {
        let Some((conversation, attached)) = conversation(staged, &folder, &files)? else {
            continue;
        };
        let thread = &conversation.thread;
        // Before the events that name them, so none names one missing.
        match store.attachments() {
            Some(attachments) => put_attached(attachments, thread, &attached, staged)?,
            None => unkept += attached.len(),
        }
        let existing = store.read(agent, thread, 1)?;
        let last = store.last(agent, thread)?;
        ensure!(
            existing.len() <= conversation.events.len(),
            "conversation {} has events beyond the stream",
            link_format::clean(thread)
        );
        for (had, line) in existing.iter().zip(&conversation.events) {
            let sent: Value = serde_json::from_str(line)?;
            ensure!(
                *had == sent,
                "an event of conversation {} differs from the stream",
                link_format::clean(thread)
            );
        }
        for line in &conversation.events {
            let event: Value = serde_json::from_str(line).within(format!(
                "an event of conversation {}",
                link_format::clean(thread)
            ))?;
            let seq = link_store_contract::store::seq_of(&event).within(format!(
                "an event of conversation {} without its number",
                link_format::clean(thread)
            ))?;
            if seq <= last {
                continue;
            }
            match store.append(agent, thread, &event)? {
                Appended::Written => {}
                Appended::Taken(at) => anyhow::bail!(
                    "conversation {} holds event {at} already: its events there aren't the \
                     stream's",
                    link_format::clean(thread)
                ),
            }
        }
        if let Some(tools) = &conversation.tools {
            store.tools_narrow(agent, thread, tools)?;
        }
        if let (Some(records), Some(chat)) = (store.chat_records(), &conversation.chat) {
            records.keep(chat)?;
        }
    }
    Ok((unkept > 0).then(|| Unkept {
        attachments: unkept as u64,
        store: store.name().to_string(),
    }))
}

/// Makes `attachments` hold for conversation `thread` what `attached` of
/// the stream does, a file at a time.
fn put_attached(
    attachments: &dyn Attachments,
    thread: &str,
    attached: &Attached,
    staged: &dyn Staged,
) -> anyhow::Result<()> {
    for name in attachments.names(thread)? {
        if !attached.contains_key(&name) {
            attachments.remove(thread, &name)?;
        }
    }
    for name in attached.keys() {
        let bytes = attached_bytes(staged, attached, name)?;
        // One that isn't whole there, or can't be read, is written over.
        let had = attachments.read(thread, name, PART_MAX);
        if !had.is_ok_and(|had| had.as_ref() == Some(&bytes)) {
            attachments.write(thread, name, &bytes)?;
        }
    }
    Ok(())
}

/// Each job staged, by its place and ID, checked.
pub fn jobs(staged: &dyn Staged) -> anyhow::Result<BTreeMap<(Place, String), Job>> {
    let mut wanted: BTreeMap<(Place, String), Job> = BTreeMap::new();
    for path in staged.list(&format!("{SCHEDULE}/"))? {
        if path == "schedule/day.json" {
            continue;
        }
        let rest = &path[SCHEDULE.len() + 1..];
        let (place, name) = rest
            .split_once('/')
            .and_then(|(place, name)| Some((place_named(place)?, name.strip_suffix(".json")?)))
            .within(format!(
                "{} isn't a job in the stream",
                link_format::clean(&path)
            ))?;
        let job: Job = serde_json::from_slice(&staged.read(&path)?)
            .within(format!("reading {}", link_format::clean(&path)))?;
        ensure!(
            job.id == name && job_path(place, &job.id)? == path,
            "{} holds another job",
            link_format::clean(&path)
        );
        link_store_contract::store::check_job(&job)?;
        wanted.insert((place, job.id.clone()), job);
    }
    Ok(wanted)
}

fn day(staged: &dyn Staged) -> anyhow::Result<(u64, u32)> {
    if staged
        .list("schedule/")?
        .iter()
        .any(|p| p == "schedule/day.json")
    {
        Ok(serde_json::from_slice(&staged.read("schedule/day.json")?)?)
    } else {
        Ok((0, 0))
    }
}

fn put_jobs(store: &dyn Store, agent: &Agent, staged: &dyn Staged) -> anyhow::Result<()> {
    let wanted = jobs(staged)?;
    // Each place listed at once, beside the others.
    let listed = std::thread::scope(|scope| {
        PLACES
            .map(|place| scope.spawn(move || store.job_list(agent, place)))
            .map(|list| {
                list.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
    });
    for (place, listed) in PLACES.into_iter().zip(listed) {
        for job in listed? {
            if !wanted.contains_key(&(place, job.id.clone())) {
                store.job_remove(agent, place, &job.id)?;
            }
        }
    }
    let (day, sent) = day(staged)?;
    store.job_set_day(agent, day, sent)?;
    for ((place, _), job) in &wanted {
        store.job_put(agent, *place, job)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
