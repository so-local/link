//! The store contract over any bucket of versioned objects
//! ([`crate::files::Store`]): one agent's conversations, their leases and
//! narrowed tools, its jobs, and its files by path, each an object,
//! every change of one a write that names the version it read
//! ([`Expect`]). What the store promises follows from the bucket's: of
//! two writers of one version, it lets one write. The `bucket` place's
//! driver keeps an agent's collections this way, and the `file` place's
//! its files by path.
//!
//! The objects, under the agent's own bucket or folder:
//!
//! ```text
//! conversations/<thread>/events/<seq, 20 digits>   an event, as JSON
//! conversations/<thread>/blocks/<first>-<last>     a copy of those events ([`blocks`])
//! conversations/<thread>/tools.json                the tools it was narrowed to
//! leases/<thread>                                  its turn's lease, as JSON
//! schedule/<zone>/<job>                           a job, as JSON
//! schedule/day                                     the day's count
//! schedule/mark                                    moved on with each change to the waiting jobs
//! <collection>/<path>                              a file by its path (instructions/instruction.md)
//! ```
//!
//! A thread's and a job's name is escaped: a byte but a letter, a digit,
//! `-` or `_` is `%` and its two hex digits. Each file object is a typed
//! record with a monotonically increasing revision and optional base64
//! payload. Removal keeps a tombstone so an old revision cannot return.
//! Backend object versions remain the compare-and-swap fence.
//!
//! A bucket's calls are dear, each one a program run or a request, so what
//! a call costs never grows with what isn't asked for: an event is added
//! by looking at the one before it, leases are apart from the events, and
//! many objects are read at once ([`Store::get_many`]).

use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Agent, EVENT_MAX, FILES_MAX, Job, Kept, Lease, Place, Reply, Request, Stored, Took,
    check_file_path, check_job, check_job_id, check_tools, file_data, file_max, folder, seq_of,
};
use crate::constants::{READ_WITHIN, REMOVED_AT_ONCE, REMOVED_PAUSE, REMOVED_WITHIN};
use crate::files::{Expect, Store, Version, is_conflict};

mod blocks;
mod files;
mod jobs;
pub use blocks::to_fold;
pub use files::file_record_max;
#[cfg(all(test, feature = "files-bridge"))]
mod tests;

use jobs::{JobHeld, held_job};

/// Digits of an event's number in its object's name: a `u64`'s, so the
/// names sort as the numbers do.
const DIGITS: usize = 20;

/// Where the conversations are, a folder each.
const CONVERSATIONS: &str = "conversations/";

/// Where a conversation's events are, in its folder, an object each.
const EVENTS: &str = "events/";

/// Where the copies of many of them at once are.
const BLOCKS: &str = "blocks/";

/// Where the leases are, an object each.
const LEASES: &str = "leases/";

/// How many times a change that lost a race is read and tried again
/// before it's given up: many writers at once each win in turn.
const TRIES: usize = 64;

/// Told of a conversation, by its name.
type Told = Box<dyn Fn(&str) + Send + Sync>;

/// One agent's collections as objects in `store`, which holds that
/// agent's alone: a call for another agent is refused.
pub struct Objects<S> {
    store: S,
    agent: Agent,
    /// Milliseconds since 1970, the clock leases are judged by.
    now: fn() -> u64,
    /// How long a removal goes on in one call.
    remove_within: Duration,
    /// How long a read goes on while a conversation's blocks are made.
    read_within: Duration,
    /// Told of a conversation a read found without some of its blocks.
    unfolded: Option<Told>,
}

/// What a lease object holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Held {
    holder: String,
    /// Its thread's name, as the lease was taken: what `leases` answers.
    thread: String,
    started: u64,
    renewed: u64,
    /// When it was renewed to the millisecond: a lease's lapse is
    /// judged by it, never by `renewed`'s whole second (up to a second
    /// early).
    renewed_ms: u64,
}

/// The day's count, as `schedule/day` holds it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Day {
    day: u64,
    sent: u32,
}

/// Leaves the store to whoever waits for it, for a moment.
#[expect(
    clippy::disallowed_methods,
    reason = "a lock says nothing of who waits"
)]
fn give_way() {
    std::thread::sleep(REMOVED_PAUSE);
}

/// The object of conversation `thread`'s lease.
fn lease(thread: &str) -> String {
    format!("{LEASES}{}", escape(thread))
}

/// `name` escaped for an object's name: a byte but a letter, a digit,
/// `-` or `_` is `%` and its two hex digits.
pub fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// What [`escape`] made, back: none for what it never makes, so a name
/// reads back from one spelling only (its escapes in uppercase hex).
pub fn unescape(escaped: &str) -> Option<String> {
    let name = unescaped(escaped)?;
    (escape(&name) == escaped).then_some(name)
}

fn unescaped(escaped: &str) -> Option<String> {
    let mut out = Vec::with_capacity(escaped.len());
    let bytes = escaped.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = escaped.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// An object's version as the contract's number: the first eight bytes
/// of its SHA-256, never 0, which says there's none.
pub fn version_of(version: &Version) -> u64 {
    let mut first = [0u8; 8];
    first.copy_from_slice(&link_digest::sha256_bytes(version.as_bytes())[..8]);
    u64::from_be_bytes(first).max(1)
}

fn place_name(place: Place) -> &'static str {
    match place {
        Place::Waiting => "waiting",
        Place::Firing => "firing",
        Place::Ending => "ending",
        Place::Ended => "ended",
    }
}

impl<S: Store> Objects<S> {
    /// Agent `agent`'s collections in `store`.
    pub fn new(store: S, agent: Agent) -> Self {
        Self {
            store,
            agent,
            now: super::now_ms,
            remove_within: REMOVED_WITHIN,
            read_within: READ_WITHIN,
            unfolded: None,
        }
    }

    /// The same, leases judged by `now`'s clock, in milliseconds (tests).
    pub fn with_clock(mut self, now: fn() -> u64) -> Self {
        self.now = now;
        self
    }

    /// The bucket it's kept in.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// One call, answered: an error to refuse it.
    pub fn answer(&self, request: &Request) -> anyhow::Result<Reply> {
        anyhow::ensure!(
            request.agent() == &self.agent,
            "agent {} asked for another agent's collections: refused",
            link_format::clean(&request.agent().id)
        );
        Ok(match request {
            // A batch is its one-file calls: each object's own
            // conditional write keeps it apart from the rest.
            Request::FilesRead { .. } | Request::FilesWrite { .. } => {
                super::answer_by_one(request, |one| self.answer(one))?
            }
            Request::Append { thread, event, .. } => self.append(thread, event)?,
            Request::Read { thread, first, .. } => Reply::Events {
                events: self.read(thread, *first)?,
            },
            Request::Last { thread, .. } => Reply::Last {
                last: self.last(thread)?,
            },
            Request::Threads { .. } => Reply::Threads {
                threads: self.threads()?,
            },
            Request::Remove { thread, .. } => {
                self.remove(thread)?;
                Reply::Done
            }
            Request::Take {
                thread,
                holder,
                lapse_ms,
                ..
            } => Reply::Took {
                took: self.take(thread, holder, *lapse_ms)?,
            },
            Request::Renew { thread, holder, .. } => self.renew(thread, holder)?,
            Request::End { thread, holder, .. } => {
                let name = lease(thread);
                if let Some((bytes, version)) = self.store.get(&name)? {
                    let held: Held = serde_json::from_slice(&bytes)?;
                    if held.holder == *holder {
                        match self.store.delete(&name, &Expect::Version(version)) {
                            // Taken over meanwhile: not this holder's to end.
                            Err(err) if is_conflict(&err) => {}
                            other => other?,
                        }
                    }
                }
                Reply::Done
            }
            Request::Leases { lapse_ms, .. } => Reply::Leases {
                leases: self.leases(*lapse_ms)?,
            },
            Request::JobPut { place, job, .. } => {
                check_job(job)?;
                if let Some((bytes, _)) = self.store.get(&self.job(*place, &job.id))?
                    && matches!(held_job(&bytes)?, JobHeld::Job(_))
                {
                    self.finish_claim(&bytes)?;
                }
                self.store.put(
                    &self.job(*place, &job.id),
                    &serde_json::to_vec(job)?,
                    &Expect::Any,
                )?;
                self.moved(*place)?;
                Reply::Done
            }
            Request::JobGet { place, id, .. } => {
                check_job_id(id)?;
                Reply::Job {
                    job: self.job_at(*place, id)?.map(|(job, _)| job),
                }
            }
            Request::JobList { place, .. } => Reply::Jobs {
                jobs: self.jobs(*place)?,
            },
            Request::JobCount { place, .. } => Reply::Count {
                count: self.jobs(*place)?.len() as u64,
            },
            Request::JobShift { id, from, to, .. } => {
                check_job_id(id)?;
                Reply::Found {
                    found: self.shift(id, *from, *to)?,
                }
            }
            Request::JobRemove { place, id, .. } => {
                check_job_id(id)?;
                let name = self.job(*place, id);
                let found = match self.store.get(&name)? {
                    None => false,
                    Some((bytes, version)) if matches!(held_job(&bytes)?, JobHeld::Moving(_)) => {
                        self.settle_stopped(&name, &bytes, &version)?;
                        false
                    }
                    Some((bytes, version)) => {
                        self.finish_claim(&bytes)?;
                        match self.store.delete(&name, &Expect::Version(version)) {
                            Ok(()) => true,
                            Err(err) if is_conflict(&err) => false,
                            Err(err) => return Err(err),
                        }
                    }
                };
                if found {
                    self.moved(*place)?;
                }
                Reply::Found { found }
            }
            Request::JobNext { .. } => Reply::Next {
                next: self.jobs(Place::Waiting)?.iter().map(|j| j.due).min(),
            },
            Request::JobDay { .. } => {
                let day: Day = match self.store.get("schedule/day")? {
                    Some((bytes, _)) => serde_json::from_slice(&bytes)?,
                    None => Day::default(),
                };
                Reply::Day {
                    day: day.day,
                    sent: day.sent,
                }
            }
            Request::JobSetDay { day, sent, .. } => {
                let day = Day {
                    day: *day,
                    sent: *sent,
                };
                self.store
                    .put("schedule/day", &serde_json::to_vec(&day)?, &Expect::Any)?;
                Reply::Done
            }
            Request::JobMark { .. } => Reply::Mark {
                mark: self.mark()?.0,
            },
            Request::FileRead { path, .. } => {
                check_file_path(path, false)?;
                Reply::File {
                    file: self.file(path)?.map(|(bytes, version)| {
                        use base64::Engine as _;
                        Stored {
                            data: base64::engine::general_purpose::STANDARD.encode(bytes),
                            version,
                        }
                    }),
                }
            }
            Request::FileList { folder, .. } => {
                check_file_path(folder, true)?;
                let prefix = match folder.ends_with('/') {
                    true => folder.clone(),
                    false => format!("{folder}/"),
                };
                let files = self.files_in(&prefix)?;
                anyhow::ensure!(
                    files.len() <= FILES_MAX,
                    "{} holds more than {FILES_MAX} files",
                    link_format::clean(folder)
                );
                Reply::Files { files }
            }
            Request::FileWrite {
                path,
                data,
                version,
                ..
            } => {
                check_file_path(path, false)?;
                self.write(path, &file_data(path, data)?, *version)?
            }
            Request::FileRemove { path, version, .. } => {
                check_file_path(path, false)?;
                let found = self.remove_file(path, *version)?;
                Reply::Found { found }
            }
            Request::FileAppend { path, data, .. } => {
                check_file_path(path, false)?;
                let data = file_data(path, data)?;
                Reply::Wrote {
                    version: self.append_file(path, &data)?,
                }
            }
            Request::ToolsRead { thread, .. } => Reply::Tools {
                tools: self.tools(thread)?.map(|(tools, _)| tools),
            },
            Request::ToolsList { .. } => {
                let threads: Vec<String> = self
                    .store
                    .folders(CONVERSATIONS)?
                    .iter()
                    .filter_map(|escaped| unescape(escaped))
                    .collect();
                let tools =
                    |thread: &str| format!("{}{}", self.conversation(thread), folder::TOOLS);
                let names: Vec<String> = threads.iter().map(|thread| tools(thread)).collect();
                let kept = self.store.get_many(CONVERSATIONS, &names)?;
                let mut narrowed = std::collections::BTreeMap::new();
                for thread in threads {
                    if let Some((bytes, _)) = kept.get(&tools(&thread)) {
                        narrowed.insert(thread, folder::read_tools(bytes)?);
                    }
                }
                Reply::Narrowed { narrowed }
            }
            Request::ToolsNarrow { thread, tools, .. } => {
                check_tools(tools)?;
                let name = format!("{}{}", self.conversation(thread), folder::TOOLS);
                let mut narrowed = Vec::new();
                self.change(&name, |had| {
                    narrowed = match had {
                        Some(bytes) => {
                            let had = folder::read_tools(&bytes)?;
                            tools.iter().filter(|t| had.contains(t)).cloned().collect()
                        }
                        None => tools.clone(),
                    };
                    Ok(Some(folder::tools_file(&narrowed)?))
                })?;
                Reply::Tools {
                    tools: Some(narrowed),
                }
            }
        })
    }

    /// The prefix of conversation `thread`'s objects.
    fn conversation(&self, thread: &str) -> String {
        format!("{CONVERSATIONS}{}/", escape(thread))
    }

    fn event(&self, thread: &str, seq: u64) -> String {
        format!("{}{EVENTS}{seq:0DIGITS$}", self.conversation(thread))
    }

    fn last(&self, thread: &str) -> anyhow::Result<u64> {
        let listing = self.listing(&self.store, thread)?;
        Ok(listing.entries.keys().last().copied().unwrap_or(0))
    }

    /// Removes conversation `thread`: its events and lease. The tools it
    /// was narrowed to stay, so it's never made again with more. Its blocks
    /// go before any event, so none keeps what's removed. The last events
    /// go first, a part at a time, so what's left when it's stopped
    /// is the first ones, which [`Objects::append`] counts on. It says how
    /// many are left rather than be stopped.
    fn remove(&self, thread: &str) -> anyhow::Result<()> {
        let started = std::time::Instant::now();
        let folder = self.conversation(thread);
        let tools = format!("{folder}{}", folder::TOOLS);
        loop {
            let hold = self.store.hold()?;
            let store = held(&hold, &self.store);
            store.removing()?;
            let mut counted = store.removals()?;
            let (blocks, mut names): (Vec<String>, Vec<String>) = store
                .list(&folder)?
                .into_iter()
                .map(|object| object.path)
                .filter(|name| *name != tools)
                .partition(|name| name[folder.len()..].starts_with(BLOCKS));
            for part in blocks.chunks(REMOVED_AT_ONCE) {
                store.delete_many(&folder, part)?;
            }
            names.sort_unstable_by(|a, b| b.cmp(a));
            // Few enough to be the end of it, with nothing added since.
            if names.len() <= REMOVED_AT_ONCE {
                store.delete_many(&folder, &names)?;
                return store.delete(&lease(thread), &Expect::Any);
            }
            drop(hold);
            // Each part under a hold of its own, for others to have a turn:
            // none can add to a conversation whose last event is gone.
            let mut left = names.len();
            for part in names.chunks(REMOVED_AT_ONCE) {
                anyhow::ensure!(
                    started.elapsed() < self.remove_within,
                    "it's a long conversation, and {left} of its events are left: remove it again \
                     to go on"
                );
                give_way();
                let hold = self.store.hold()?;
                let store = held(&hold, &self.store);
                // A block may have been written between two parts, and goes
                // before the events it copies.
                if store.removals()? != counted {
                    let written = store.list(&format!("{folder}{BLOCKS}"))?;
                    let written: Vec<String> = written.into_iter().map(|b| b.path).collect();
                    store.delete_many(&folder, &written)?;
                }
                store.removing()?;
                counted = store.removals()?;
                store.delete_many(&folder, part)?;
                left -= part.len();
            }
            give_way();
        }
    }

    fn append(&self, thread: &str, event: &Value) -> anyhow::Result<Reply> {
        let seq = seq_of(event).context("an event without its number")?;
        let bytes = serde_json::to_vec(event)?;
        anyhow::ensure!(
            bytes.len() as u64 <= EVENT_MAX,
            "the event is {} bytes, larger than {EVENT_MAX}",
            bytes.len()
        );
        // The one before it still there as it's written, whoever removes.
        let hold = self.store.hold()?;
        let store = held(&hold, &self.store);
        // The numbers have no gap, so it's next when the one before it is
        // there and its own isn't, whatever came before.
        let follows = match seq {
            0 => false,
            // None before it, and none after: a removal may have stopped.
            1 => self.listing(store, thread)?.entries.is_empty(),
            _ => match store.get(&self.event(thread, seq - 1))? {
                None => false,
                Some((held, _)) => numbered(&held, seq - 1).map(|_| true)?,
            },
        };
        if !follows {
            return Ok(Reply::Taken {
                last: self.last(thread)?,
            });
        }
        match store.put(&self.event(thread, seq), &bytes, &Expect::Absent) {
            Ok(_) => Ok(Reply::Done),
            Err(err) if is_conflict(&err) => Ok(Reply::Taken {
                last: self.last(thread)?,
            }),
            Err(err) => Err(err),
        }
    }

    fn read(&self, thread: &str, first: u64) -> anyhow::Result<Vec<Value>> {
        let first = first.max(1);
        let started = std::time::Instant::now();
        let mut gap = (first, first);
        // Twice: a removal may have been taking them as they were read.
        for _ in 0..2 {
            let listing = self.listing(&self.store, thread)?;
            match blocks::events_of(self.entries(thread, &listing, first, started)?, first) {
                Ok(events) => return Ok(events),
                Err(found) => gap = found,
            }
        }
        let (missing, next) = gap;
        bail!(
            "event {missing} of this conversation is gone and event {next} isn't, as when removing \
             it is stopped: remove it again"
        )
    }

    fn threads(&self) -> anyhow::Result<Vec<Kept>> {
        let mut kept: std::collections::BTreeMap<String, u64> = Default::default();
        self.store.list_each(CONVERSATIONS, &mut |object| {
            let rest = &object.path[CONVERSATIONS.len()..];
            let Some((escaped, event)) = rest.split_once("/events/") else {
                return;
            };
            if let (Some(thread), Ok(seq)) = (unescape(escaped), event.parse::<u64>()) {
                let last = kept.entry(thread).or_default();
                *last = (*last).max(seq);
            }
        })?;
        Ok(kept
            .into_iter()
            .map(|(thread, last)| Kept { thread, last })
            .collect())
    }

    fn take(&self, thread: &str, holder: &str, lapse_ms: u64) -> anyhow::Result<Took> {
        let name = lease(thread);
        let now = (self.now)();
        let fresh = Held {
            holder: holder.to_string(),
            thread: thread.to_string(),
            started: now / 1000,
            renewed: now / 1000,
            renewed_ms: now,
        };
        let (expect, took) = match self.store.get(&name)? {
            None => (Expect::Absent, Took::Took),
            Some((bytes, version)) => {
                let held: Held = serde_json::from_slice(&bytes)?;
                if !lapsed(&held, now, lapse_ms) {
                    return Ok(Took::Held);
                }
                (Expect::Version(version), Took::Lapsed)
            }
        };
        match self.store.put(&name, &serde_json::to_vec(&fresh)?, &expect) {
            Ok(_) => Ok(took),
            // Another took it first.
            Err(err) if is_conflict(&err) => Ok(Took::Held),
            Err(err) => Err(err),
        }
    }

    fn renew(&self, thread: &str, holder: &str) -> anyhow::Result<Reply> {
        let name = lease(thread);
        for _ in 0..TRIES {
            let Some((bytes, version)) = self.store.get(&name)? else {
                return Ok(Reply::Lost);
            };
            let mut held: Held = serde_json::from_slice(&bytes)?;
            if held.holder != holder {
                return Ok(Reply::Lost);
            }
            let now = (self.now)();
            held.renewed = now / 1000;
            held.renewed_ms = now;
            match self.store.put(
                &name,
                &serde_json::to_vec(&held)?,
                &Expect::Version(version),
            ) {
                Ok(_) => return Ok(Reply::Done),
                Err(err) if is_conflict(&err) => continue,
                Err(err) => return Err(err),
            }
        }
        bail!("its lease kept changing as it was renewed")
    }

    fn leases(&self, lapse_ms: u64) -> anyhow::Result<Vec<Lease>> {
        let now = (self.now)();
        let mut leases = Vec::new();
        for (bytes, _) in self.all_in(LEASES)?.values() {
            let held: Held = serde_json::from_slice(bytes)?;
            leases.push(Lease {
                lapsed: lapsed(&held, now, lapse_ms),
                thread: held.thread,
                holder: held.holder,
                started: held.started,
                renewed: held.renewed,
            });
        }
        leases.sort_by(|a, b| a.thread.cmp(&b.thread));
        Ok(leases)
    }

    /// Every object in folder `folder` (ending `/`), by name.
    fn all_in(
        &self,
        folder: &str,
    ) -> anyhow::Result<std::collections::BTreeMap<String, (Vec<u8>, Version)>> {
        let names: Vec<String> = self
            .store
            .list(folder)?
            .into_iter()
            .map(|object| object.path)
            .collect();
        match names.is_empty() {
            true => Ok(Default::default()),
            false => self.store.get_many(folder, &names),
        }
    }

    fn tools(&self, thread: &str) -> anyhow::Result<Option<(Vec<String>, Version)>> {
        let name = format!("{}{}", self.conversation(thread), folder::TOOLS);
        match self.store.get(&name)? {
            None => Ok(None),
            Some((bytes, version)) => Ok(Some((folder::read_tools(&bytes)?, version))),
        }
    }

    /// Object `name` made what `change` makes of what it holds (none for
    /// none), written only at the version read, read again and changed
    /// again when another wrote first: its new version.
    #[expect(
        clippy::disallowed_methods,
        reason = "backs off after a conflicting write"
    )]
    fn change(
        &self,
        name: &str,
        mut change: impl FnMut(Option<Vec<u8>>) -> anyhow::Result<Option<Vec<u8>>>,
    ) -> anyhow::Result<u64> {
        for _ in 0..TRIES {
            let (had, expect) = match self.store.get(name)? {
                None => (None, Expect::Absent),
                Some((bytes, version)) => (Some(bytes), Expect::Version(version)),
            };
            let Some(next) = change(had)? else {
                return Ok(0);
            };
            match self.store.put(name, &next, &expect) {
                Ok(version) => return Ok(version_of(&version)),
                Err(err) if is_conflict(&err) => {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        bail!(
            "{} kept changing as it was written: try again",
            link_format::clean(name)
        )
    }
}

/// What to work with while `hold` is held: it, or `store` where the store
/// has none ([`Store::hold`]).
fn held<'a>(hold: &'a Option<Box<dyn Store + '_>>, store: &'a dyn Store) -> &'a dyn Store {
    match hold {
        Some(held) => &**held,
        None => store,
    }
}

/// The event in `bytes`, entry `entry`'s: an error for one of another
/// number, or that holds more than one event, which would hide all but
/// the first.
fn numbered(bytes: &[u8], entry: u64) -> anyhow::Result<Value> {
    anyhow::ensure!(
        !bytes.trim_ascii_end().contains(&b'\n'),
        "event {entry} is kept with others after it, which this version of Link can't read"
    );
    let event: Value =
        serde_json::from_slice(bytes).with_context(|| format!("reading event {entry}"))?;
    let seq = seq_of(&event).with_context(|| format!("event {entry} has no number"))?;
    anyhow::ensure!(seq == entry, "event {entry} is kept as event {seq}");
    Ok(event)
}

/// Whether `held` lapsed by `now`, not renewed for `lapse_ms`.
fn lapsed(held: &Held, now_ms: u64, lapse_ms: u64) -> bool {
    super::lapsed(held.renewed_ms, now_ms, lapse_ms)
}
