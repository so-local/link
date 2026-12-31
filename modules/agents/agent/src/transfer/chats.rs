//! An agent's conversations at a move's end, each where it's kept: a chat
//! stays where it was first kept when its specification's `[storage]
//! conversations` changes, so an agent may keep some in its folder and
//! others with a driver. [`Chats`] is all of them as one [`Store`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use link_format::WithinExt;
use link_store_contract::store::file::Folder;
use link_store_contract::store::folder::folder_of;
use link_store_contract::store::{Agent, Attachments, ChatRecords, Kept, Reply, Request, Store};

/// Every place an agent keeps conversations at here: a new one goes to
/// the place its settings say, and one kept already is read and added to
/// where it is.
pub(super) struct Chats {
    /// The agent's name.
    pub name: String,
    /// Its own folders: a log, a compact one, and beside any chat, what
    /// was sent in it.
    pub file: Folder,
    /// Each driver that keeps one, by its place's name.
    pub drivers: BTreeMap<String, Box<dyn Store>>,
    /// The place of a new one: none for its own folders.
    pub place: Option<String>,
    /// The driver each chat's folder names, by the folder.
    pub marked: BTreeMap<String, String>,
    /// Whether they're read to leave: what was sent in a chat goes from
    /// its folder, wherever its messages are kept.
    pub leaving: bool,
    pub listed: Mutex<Option<Arc<Vec<Listed>>>>,
}

/// One conversation, and where it is.
#[derive(Clone, Debug)]
pub(super) struct Listed {
    /// What it goes by here: its thread, or a name of its own where
    /// another place holds one of the same thread.
    name: String,
    thread: String,
    /// None for the agent's own folders.
    at: Option<String>,
    last: u64,
}

impl Chats {
    fn store(&self, at: Option<&String>) -> anyhow::Result<&dyn Store> {
        Ok(match at {
            None => &self.file,
            Some(name) => &**self
                .drivers
                .get(name)
                .within(format!("{} keeps no chats here", link_format::clean(name)))?,
        })
    }

    /// Each place, its own folders first.
    fn stores(&self) -> impl Iterator<Item = (Option<&String>, &dyn Store)> {
        std::iter::once((None, &self.file as &dyn Store)).chain(
            self.drivers
                .iter()
                .map(|(name, store)| (Some(name), &**store)),
        )
    }

    /// Every conversation, listed once. Two places may each hold one of a
    /// thread, begun again there when the setting changed: the one its
    /// folder names, else the folder's own, else its place's keeps the
    /// name, and another goes by its folder's and the first number free.
    fn listed(&self, agent: &Agent) -> anyhow::Result<Arc<Vec<Listed>>> {
        let mut held = self.listed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(listed) = &*held {
            return Ok(listed.clone());
        }
        let mut found = Vec::new();
        for (at, store) in self.stores() {
            let held = store.threads(agent);
            let held = match at.filter(|at| Some(*at) != self.place.as_ref()) {
                Some(at) => held.within(link_store_contract::storage::unanswered(at, &self.name)),
                None => held,
            };
            for Kept { thread, last } in held? {
                let rank = match at {
                    Some(_) if self.marked.get(&folder_of(&thread)) == at => 0,
                    None => 1,
                    Some(_) if self.place.as_ref() == at => 2,
                    Some(_) => 3,
                };
                found.push((thread, rank, at.cloned(), last));
            }
        }
        found.sort();
        let mut taken: BTreeSet<String> = found.iter().map(|(t, ..)| folder_of(t)).collect();
        let mut listed: Vec<Listed> = Vec::new();
        for (thread, _, at, last) in found {
            let mut name = thread.clone();
            if listed.last().is_some_and(|before| before.thread == thread) {
                let folder = folder_of(&thread);
                name = (2..)
                    .map(|n| format!("{folder}-{n}"))
                    .find(|name| !taken.contains(name))
                    .within("a chat's name is free")?;
                taken.insert(name.clone());
            }
            listed.push(Listed {
                name,
                thread,
                at,
                last,
            });
        }
        let listed = Arc::new(listed);
        *held = Some(listed.clone());
        Ok(listed)
    }

    /// Where the conversation `name` is, and its thread there: a new one's
    /// is where its folder says, else the place's.
    fn find(&self, agent: &Agent, name: &str) -> anyhow::Result<(Option<String>, String)> {
        if let Some(one) = self.listed(agent)?.iter().find(|one| one.name == name) {
            return Ok((one.at.clone(), one.thread.clone()));
        }
        let marked = self
            .marked
            .get(&folder_of(name))
            .filter(|driver| self.drivers.contains_key(*driver));
        Ok((marked.or(self.place.as_ref()).cloned(), name.to_string()))
    }

    /// The tools each conversation was narrowed to, by what it goes by
    /// here: its folder may hold a list and a driver another, and it has
    /// only the tools in every one.
    fn narrowed(&self, agent: &Agent) -> anyhow::Result<BTreeMap<String, Vec<String>>> {
        let listed = self.listed(agent)?;
        let mut narrowed: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (_, store) in self.stores() {
            for (thread, tools) in store.tools_list(agent)? {
                // A folder names its thread only as a folder's name can.
                let named = |same: &dyn Fn(&Listed) -> bool| -> Vec<String> {
                    listed
                        .iter()
                        .filter(|one| same(one))
                        .map(|one| one.name.clone())
                        .collect()
                };
                let mut names = named(&|one| one.thread == thread);
                if names.is_empty() {
                    names = named(&|one| folder_of(&one.thread) == folder_of(&thread));
                }
                if names.is_empty() {
                    names.push(thread);
                }
                for name in names {
                    match narrowed.get_mut(&name) {
                        Some(had) => had.retain(|tool| tools.contains(tool)),
                        None => drop(narrowed.insert(name, tools.clone())),
                    }
                }
            }
        }
        Ok(narrowed)
    }
}

impl Store for Chats {
    fn name(&self) -> &str {
        self.place.as_deref().unwrap_or(self.file.name())
    }

    fn call(&self, request: &Request) -> anyhow::Result<Reply> {
        let agent = request.agent();
        let mut request = request.clone();
        match &mut request {
            Request::Threads { .. } => {
                let mut threads: Vec<Kept> = self
                    .listed(agent)?
                    .iter()
                    .map(|one| Kept {
                        thread: one.name.clone(),
                        last: one.last,
                    })
                    .collect();
                threads.sort();
                Ok(Reply::Threads { threads })
            }
            Request::Leases { .. } => {
                let mut leases = Vec::new();
                for (_, store) in self.stores() {
                    match store.call(&request)? {
                        Reply::Leases { leases: held } => leases.extend(held),
                        other => return Ok(other),
                    }
                }
                Ok(Reply::Leases { leases })
            }
            Request::ToolsList { .. } => Ok(Reply::Narrowed {
                narrowed: self.narrowed(agent)?,
            }),
            Request::ToolsRead { thread, .. } => Ok(Reply::Tools {
                tools: self.narrowed(agent)?.remove(thread),
            }),
            Request::ToolsNarrow { thread, .. } => {
                // The place's list is what a turn reads, and the folder's
                // is where one kept in it was narrowed.
                let (at, own) = self.find(agent, thread)?;
                *thread = own;
                let narrowed = self.store(self.place.as_ref())?.call(&request)?;
                match at.is_none() && self.place.is_some() {
                    true => self.file.call(&request),
                    false => Ok(narrowed),
                }
            }
            Request::Remove { thread, .. } => {
                let (at, own) = self.find(agent, thread)?;
                // Its folder names the driver, or holds a chat's record,
                // unless it's another chat's of the same thread.
                let beside = at.is_some()
                    && !self
                        .listed(agent)?
                        .iter()
                        .any(|one| one.thread == own && one.at.is_none());
                *thread = own;
                let removed = self.store(at.as_ref())?.call(&request)?;
                match beside {
                    true => self.file.call(&request),
                    false => Ok(removed),
                }
            }
            Request::Append { thread, .. }
            | Request::Read { thread, .. }
            | Request::Last { thread, .. }
            | Request::Take { thread, .. }
            | Request::Renew { thread, .. }
            | Request::End { thread, .. } => {
                let (at, own) = self.find(agent, thread)?;
                *thread = own;
                self.store(at.as_ref())?.call(&request)
            }
            _ => self.store(self.place.as_ref())?.call(&request),
        }
    }

    fn attachments(&self) -> Option<&dyn Attachments> {
        (self.leaving || self.place.is_none()).then_some(self)
    }

    /// In each chat's folder, whichever place has its messages.
    fn chat_records(&self) -> Option<&dyn ChatRecords> {
        self.file.chat_records()
    }
}

/// Beside each chat's folder, whichever place has its messages.
impl Attachments for Chats {
    fn names(&self, thread: &str) -> anyhow::Result<Vec<String>> {
        Attachments::names(&self.file, &self.folder_thread(thread))
    }

    fn read(&self, thread: &str, name: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        Attachments::read(&self.file, &self.folder_thread(thread), name, max)
    }

    fn write(&self, thread: &str, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
        Attachments::write(&self.file, &self.folder_thread(thread), name, bytes)
    }

    fn remove(&self, thread: &str, name: &str) -> anyhow::Result<()> {
        Attachments::remove(&self.file, &self.folder_thread(thread), name)
    }
}

impl Chats {
    /// The thread whose folder holds what was sent in conversation `name`.
    fn folder_thread(&self, name: &str) -> String {
        let held = self.listed.lock().unwrap_or_else(|e| e.into_inner());
        held.iter()
            .flat_map(|listed| listed.iter())
            .find(|one| one.name == name)
            .map_or(name, |one| &one.thread)
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    const ID: &str = "a1b2c3d4e5f6";

    fn whose() -> Agent {
        Agent {
            id: ID.into(),
            owner: "tester@computer".into(),
        }
    }

    /// The chats of `dir`: its own folders, and a driver's, here another
    /// folder's, whose store answers as any does.
    fn chats(dir: &link_test_kit::TempDir, place: Option<&str>, marked: &[&str]) -> Chats {
        let at = |name: &str| Folder::at(&dir.join(name), &dir.join(name), ID).unwrap();
        Chats {
            name: "coder".into(),
            file: at("own"),
            drivers: [("sqlite".to_string(), Box::new(at("rows")) as Box<dyn Store>)].into(),
            place: place.map(String::from),
            marked: marked
                .iter()
                .map(|folder| (folder.to_string(), "sqlite".to_string()))
                .collect(),
            leaving: true,
            listed: Default::default(),
        }
    }

    fn say(store: &dyn Store, thread: &str, seq: u64, text: &str) {
        let event = json!({"seq": seq, "role": "assistant", "text": text});
        store.append(&whose(), thread, &event).unwrap();
    }

    fn said(store: &dyn Store, thread: &str) -> Vec<String> {
        let read = store.read(&whose(), thread, 1).unwrap();
        read.iter()
            .map(|event| event["text"].as_str().unwrap().to_string())
            .collect()
    }

    /// Whichever way is set, the chats kept the other way are listed, read
    /// and added to where they are, and a new one starts the way set.
    #[test]
    fn each_chat_is_read_and_added_to_where_its_kept() {
        for place in [None, Some("sqlite")] {
            let dir = link_test_kit::TempDir::new("chats-kept");
            let kept = chats(&dir, place, &[]);
            say(&kept.file, "telegram:1", 1, "in a log");
            say(&*kept.drivers["sqlite"], "telegram:2", 1, "in rows");
            let listed: Vec<String> = kept
                .threads(&whose())
                .unwrap()
                .into_iter()
                .map(|kept| kept.thread)
                .collect();
            assert_eq!(listed, ["telegram:1", "telegram:2"], "{place:?}");
            for thread in ["telegram:1", "telegram:2"] {
                say(&kept, thread, 2, "more");
            }
            say(&kept, "telegram:3", 1, "new");
            assert_eq!(said(&kept.file, "telegram:1"), ["in a log", "more"]);
            let rows = &*kept.drivers["sqlite"];
            assert_eq!(said(rows, "telegram:2"), ["in rows", "more"]);
            let new: &dyn Store = if place.is_some() { rows } else { &kept.file };
            assert_eq!(said(new, "telegram:3"), ["new"]);
        }
    }

    /// A chat begun again when the setting changed is two of one thread:
    /// both go, the one its folder names under its own name.
    #[test]
    fn two_places_chats_of_one_thread_are_both_listed() {
        for (marked, own, other) in [
            (&["telegram-1"][..], "in rows", "in a log"),
            (&[], "in a log", "in rows"),
        ] {
            let dir = link_test_kit::TempDir::new("chats-twice");
            let kept = chats(&dir, None, marked);
            say(&kept.file, "telegram:1", 1, "in a log");
            say(&*kept.drivers["sqlite"], "telegram:1", 1, "in rows");
            assert_eq!(said(&kept, "telegram:1"), [own]);
            assert_eq!(said(&kept, "telegram-1-2"), [other]);
            assert_eq!(kept.threads(&whose()).unwrap().len(), 2);
        }
    }

    /// A chat narrowed in its folder, its messages a driver's, is narrowed
    /// as one, by both lists where the driver has one too.
    #[test]
    fn a_drivers_chat_keeps_the_tools_its_folder_narrowed_it_to() {
        let dir = link_test_kit::TempDir::new("chats-tools");
        let kept = chats(&dir, None, &["telegram-1"]);
        let rows = &*kept.drivers["sqlite"];
        say(rows, "telegram:1", 1, "hi");
        std::fs::create_dir_all(dir.join("own/chats/telegram-1")).unwrap();
        // As Link Harness writes it: no copy there names its thread.
        std::fs::write(
            dir.join("own/chats/telegram-1/tools.json"),
            link_store_contract::store::folder::tools_file(&["a".into(), "b".into()]).unwrap(),
        )
        .unwrap();
        let list = kept.tools_list(&whose()).unwrap();
        assert_eq!(
            list,
            [("telegram:1".into(), vec!["a".into(), "b".into()])].into()
        );
        rows.tools_narrow(&whose(), "telegram:1", &["b".into(), "c".into()])
            .unwrap();
        let list = kept.tools_list(&whose()).unwrap();
        assert_eq!(list, [("telegram:1".into(), vec!["b".into()])].into());
    }

    /// A turn is found running wherever its chat is kept.
    #[test]
    fn a_turn_is_found_in_every_place() {
        for (place, at_rows) in [(None, true), (Some("sqlite"), false)] {
            let dir = link_test_kit::TempDir::new("chats-turns");
            let kept = chats(&dir, place, &[]);
            let store = if at_rows {
                &*kept.drivers["sqlite"]
            } else {
                &kept.file
            };
            let minute = Duration::from_secs(60);
            store.take(&whose(), "telegram:1", "turn", minute).unwrap();
            let leases = kept.leases(&whose(), minute).unwrap();
            assert_eq!(leases.len(), 1, "{place:?}");
            assert!(!leases[0].lapsed);
        }
    }
}
