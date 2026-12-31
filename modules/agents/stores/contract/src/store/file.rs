//! The `file` place's driver (`lnk-file-store`): an agent's collections in its
//! folders on this machine, what a person reads and edits in its own, and
//! what its programs derive, add to or lease in its data. Run by the
//! storage bridge outside every sandbox, it reaches the folders only
//! through [`super::under`]: a link in them is never followed.
//!
//! In its own folder (`LNK_STORE_DIR`, `agent/`, [`crate::folder`]):
//!
//! ```text
//! <collection>/<path>                a file by its path, as written (instructions/instruction.md)
//! chats/<folder>/conversation.md     a conversation's copy for people, up to the agent's last answer
//! ```
//!
//! In its data (`LNK_STORE_DATA`, `~/.lnk/data/agents/<name>`):
//!
//! ```text
//! chats/<folder>/events.jsonl        a conversation's events, a line each, only added to
//! chats/<folder>/tools.json          the tools it was narrowed to
//! chats/<folder>/turn.json           its turn's lease
//! memory/<engine>/<path>             a memory engine's own files
//! schedule/jobs/<id>.json            a job waiting for its time
//! schedule/firing/<id>.json          a job being fired
//! schedule/firing/<id>.ending        a job whose firing ends
//! schedule/day.json                  the day's count of its messages
//! schedule/mark                      what changes with what waits
//! revisions/                         each file's revision, and the next
//! ```
//!
//! A conversation's folder is its thread's name, each `:` a `-`
//! ([`super::folder`]), in both. One kept `compact` (frames in
//! `events.zst`, [`super::compact`]) goes on compact, with no copy.
//! File revisions are reserved from a persistent counter under
//! `revisions/`, apart from the collections. Their records detect a
//! person's edits too; a revision never returns when the same contents
//! are written or a removed file is recreated. A job's file is the
//! contract's [`Job`], as JSON. Memory's notes live at `memory/notes.md`
//! in its own folder; an engine's own files at `memory/<engine>/` in its
//! data.

use std::io::{Read, Seek, Write};

use anyhow::{Context, bail};
use serde_json::Value;

use super::copy::{self, Said};
use super::folder::{self, EVENTS, MARKDOWN, TOOLS};
use super::under::{Dir, Kind, lock_fd};
use super::{
    EVENT_MAX, FILE_MAX, FILES_MAX, JOB_MAX, Job, Kept, Lease, Place, Reply, Request, Stored, Took,
    check_file_path, check_tools, file_data, lasts, seq_of,
};

#[cfg(feature = "compact")]
mod compact;
mod jobs;
mod logged;
mod revisions;
#[cfg(test)]
mod tests;
#[cfg(not(feature = "compact"))]
mod uncompact;

use jobs::mark_of;
use logged::*;
#[cfg(not(feature = "compact"))]
use uncompact as compact;

/// A conversation's turn's lease.
pub const TURN: &str = "turn.json";

/// The agent's scheduled jobs' folder, in its own.
pub const SCHEDULE: &str = "schedule";

/// The day's count, in [`SCHEDULE`].
const DAY: &str = "day.json";

/// The mark, in [`SCHEDULE`]: a number, moved on with each change to
/// what waits.
const MARK: &str = "mark";

/// The day's count of the agent's messages, as [`DAY`] holds it.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Day {
    day: u64,
    sent: u32,
}

/// The most a lease's file holds.
const LEASE_MAX: u64 = 4 << 10;

/// How many events before an answer the copy for people is brought up
/// to date from; past them it's made anew from every event.
const COPY_BACK: u64 = 64;

/// Driver-owned paths relative to its data, kept with the raw
/// collections in a backup. Raw collection transfer into another backend
/// does not transfer that backend's opaque version identity.
pub fn state_paths() -> [std::path::PathBuf; 1] {
    [std::path::PathBuf::from(revisions::FOLDER)]
}

/// The agent's folders on this machine.
pub struct Folder {
    /// Its own folder, what a person reads and edits.
    root: Dir,
    /// Its data, what its programs derive, add to or lease.
    data: Dir,
    /// The agent whose folders they are: any other's call is refused.
    agent: String,
    schedule: String,
}

/// Whether file `path` is a memory engine's own (`memory/<engine>/...`),
/// kept in the agent's data: of memory's files, only its notes are a
/// person's.
fn engines(path: &str) -> bool {
    path.split_once('/').is_some_and(|(top, rest)| {
        top == crate::storage::Collection::Memory.directory() && rest.contains('/')
    })
}

/// The folder conversation `thread` is kept in: an error for a thread
/// whose folder would be anything but one name.
fn conversation(thread: &str) -> anyhow::Result<String> {
    let name = folder::folder_of(thread);
    super::under::check_part(&name).with_context(|| {
        format!(
            "{:?} isn't a conversation's name",
            link_format::clean(thread)
        )
    })?;
    anyhow::ensure!(
        !name.starts_with('.'),
        "{:?} isn't a conversation's name",
        link_format::clean(thread)
    );
    Ok(name)
}

/// What a conversation's lease file holds.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Held {
    holder: String,
    thread: String,
    started: u64,
    renewed: u64,
    /// When it was renewed to the millisecond: a lease's lapse is
    /// judged by it, never by `renewed`'s whole second (up to a second
    /// early).
    renewed_ms: u64,
}

impl super::Store for Folder {
    fn name(&self) -> &str {
        "file"
    }

    fn call(&self, request: &Request) -> anyhow::Result<Reply> {
        self.answer(request)
    }

    fn attachments(&self) -> Option<&dyn super::Attachments> {
        Some(self)
    }

    fn chat_records(&self) -> Option<&dyn super::ChatRecords> {
        Some(self)
    }
}

/// In each chat's folder, as Link Harness keeps it.
impl super::ChatRecords for Folder {
    fn all(&self) -> anyhow::Result<Vec<folder::ChatRecord>> {
        let mut records = Vec::new();
        let Some(conversations) = self
            .data
            .sub(link_harness_base::layout::CONVERSATIONS, false)?
        else {
            return Ok(records);
        };
        for name in conversations.names()? {
            if name.starts_with('.') || conversations.kind(&name)? != Some(Kind::Dir) {
                continue;
            }
            let Some(conv) = conversations.sub(&name, false)? else {
                continue;
            };
            let record = conv
                .read(folder::CHAT, folder::CHAT_FILE_MAX)
                .map_err(anyhow::Error::from)
                .and_then(|bytes| bytes.map(|b| folder::ChatRecord::read(&b)).transpose())
                .and_then(|record| {
                    let own = |r: &folder::ChatRecord| folder::folder_of(&r.id) == name;
                    anyhow::ensure!(record.as_ref().is_none_or(own), "it's another chat's");
                    Ok(record)
                });
            match record {
                Ok(record) => records.extend(record),
                Err(err) => link_format::aside_failed(
                    &format!("read {name}/{}, so its title is left out", folder::CHAT),
                    &format!("{err:#}"),
                ),
            }
        }
        Ok(records)
    }

    fn keep(&self, record: &folder::ChatRecord) -> anyhow::Result<()> {
        let conv = self.conv(&record.id, true)?.context("no conversation")?;
        // Its name first, which lists a chat nothing was said in.
        conv.write(folder::THREAD, &serde_json::to_vec(&record.id)?)?;
        Ok(conv.write(folder::CHAT, &record.file()?)?)
    }
}

/// Beside its events, where Link Harness keeps them.
impl super::Attachments for Folder {
    fn names(&self, thread: &str) -> anyhow::Result<Vec<String>> {
        Ok(match self.parts(thread, false)? {
            Some(parts) => parts.names()?,
            None => Vec::new(),
        })
    }

    fn read(&self, thread: &str, name: &str, max: u64) -> anyhow::Result<Option<Vec<u8>>> {
        Ok(match self.parts(thread, false)? {
            Some(parts) => parts.read(name, max)?,
            None => None,
        })
    }

    fn write(&self, thread: &str, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
        let parts = self.parts(thread, true)?.context("no conversation")?;
        Ok(parts.write(name, bytes)?)
    }

    fn remove(&self, thread: &str, name: &str) -> anyhow::Result<()> {
        if let Some(parts) = self.parts(thread, false)? {
            parts.remove_all(name)?;
        }
        Ok(())
    }
}

impl Folder {
    /// Agent `agent`'s (its ID) folders: its own at `path`, and its data
    /// at `data`, each made (700) if it isn't there. One path for both
    /// keeps them in one folder.
    pub fn at(path: &std::path::Path, data: &std::path::Path, agent: &str) -> anyhow::Result<Self> {
        let open = |path: &std::path::Path| -> anyhow::Result<Dir> {
            anyhow::ensure!(path.is_absolute(), "{} isn't absolute", path.display());
            link_files::create_private_dir(path)
                .with_context(|| format!("making {}", path.display()))?;
            Dir::root(path)?.with_context(|| format!("{} isn't there", path.display()))
        };
        Ok(Self {
            root: open(path)?,
            data: open(data)?,
            agent: agent.to_string(),
            schedule: SCHEDULE.to_string(),
        })
    }

    /// The folder file `path` is kept under: a memory engine's in its
    /// data ([`engines`]), any other in its own folder.
    fn root_of(&self, path: &str) -> &Dir {
        match engines(path) {
            true => &self.data,
            false => &self.root,
        }
    }

    /// One call, answered: an error to refuse it.
    pub fn answer(&self, request: &Request) -> anyhow::Result<Reply> {
        anyhow::ensure!(
            request.agent().id == self.agent,
            "this is agent {}'s folder: agent {}'s call is refused",
            link_format::clean(&self.agent),
            link_format::clean(&request.agent().id)
        );
        Ok(match request {
            // Kept beside its caller: a batch is its one-file calls.
            Request::FilesRead { .. } | Request::FilesWrite { .. } => {
                super::answer_by_one(request, |one| self.answer(one))?
            }
            Request::Append { thread, event, .. } => self.append(thread, event)?,
            Request::Read { thread, first, .. } => Reply::Events {
                events: self.read(thread, *first)?,
            },
            Request::Last { thread, .. } => Reply::Last {
                last: match self.conv(thread, false)? {
                    Some(conv) => last_of(&conv)?,
                    None => 0,
                },
            },
            Request::Threads { .. } => Reply::Threads {
                threads: self.threads()?,
            },
            Request::Remove { thread, .. } => {
                let name = conversation(thread)?;
                let mut narrowed = false;
                if let Some(conversations) = self
                    .data
                    .sub(link_harness_base::layout::CONVERSATIONS, false)?
                    && let Some(conv) = conversations.sub(&name, false)?
                {
                    // What was sent in it first: a removal that stops
                    // leaves its events, to remove again.
                    conv.remove_all(folder::PARTS)?;
                    // Its events and lease; the tools it was narrowed to
                    // stay, so it's never made again with more.
                    narrowed = conv.kind(TOOLS)? == Some(Kind::File);
                    for file in conv.names()? {
                        if file != TOOLS && conv.kind(&file)? != Some(Kind::Dir) {
                            conv.remove(&file)?;
                        }
                    }
                    if !narrowed {
                        conversations.remove_dir(&name)?;
                    }
                }
                // Its copy, but for its name where it was narrowed.
                if let Some(copies) = self
                    .root
                    .sub(link_harness_base::layout::CONVERSATIONS, false)?
                    && let Some(copy) = copies.sub(&name, false)?
                {
                    match narrowed {
                        true => copy.write(MARKDOWN, copy::header(thread).as_bytes())?,
                        false => {
                            for file in copy.names()? {
                                if copy.kind(&file)? != Some(Kind::Dir) {
                                    copy.remove(&file)?;
                                }
                            }
                            copies.remove_dir(&name)?;
                        }
                    }
                }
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
            Request::Renew { thread, holder, .. } => {
                let Some(conv) = self.conv(thread, false)? else {
                    return Ok(Reply::Lost);
                };
                let _locked = conv.lock(libc::LOCK_EX)?;
                match lease(&conv)? {
                    Some(mut held) if held.holder == *holder => {
                        let now = super::now_ms();
                        held.renewed = now / 1000;
                        held.renewed_ms = now;
                        conv.write(TURN, &serde_json::to_vec(&held)?)?;
                        Reply::Done
                    }
                    _ => Reply::Lost,
                }
            }
            Request::End { thread, holder, .. } => {
                if let Some(conv) = self.conv(thread, false)? {
                    let _locked = conv.lock(libc::LOCK_EX)?;
                    if lease(&conv)?.is_some_and(|held| held.holder == *holder) {
                        conv.remove(TURN)?;
                    }
                }
                Reply::Done
            }
            Request::Leases { lapse_ms, .. } => Reply::Leases {
                leases: self.leases(*lapse_ms)?,
            },
            Request::ToolsRead { thread, .. } => Reply::Tools {
                tools: match self.conv(thread, false)? {
                    Some(conv) => conv
                        .read(TOOLS, folder::TOOLS_FILE_MAX)?
                        .map(|bytes| folder::read_tools(&bytes))
                        .transpose()?,
                    None => None,
                },
            },
            Request::ToolsList { .. } => Reply::Narrowed {
                narrowed: self.narrowed()?,
            },
            Request::ToolsNarrow { thread, tools, .. } => {
                check_tools(tools)?;
                let conv = self.conv(thread, true)?.context("no conversation")?;
                let _locked = conv.lock(libc::LOCK_EX)?;
                let narrowed: Vec<String> = match conv.read(TOOLS, folder::TOOLS_FILE_MAX)? {
                    Some(bytes) => {
                        let had = folder::read_tools(&bytes)?;
                        tools.iter().filter(|t| had.contains(t)).cloned().collect()
                    }
                    None => tools.clone(),
                };
                conv.write(TOOLS, &folder::tools_file(&narrowed)?)?;
                // Narrowed before its first event, its copy's first line
                // names its thread: its folder's name can't.
                let copy = self.copy_of(thread, true)?.context("no conversation")?;
                if copy.kind(MARKDOWN)?.is_none() {
                    copy.write(MARKDOWN, copy::header(thread).as_bytes())?;
                }
                Reply::Tools {
                    tools: Some(narrowed),
                }
            }
            Request::FileRead { path, .. } => {
                check_file_path(path, false)?;
                let revisions = self.revisions()?;
                let _locked = revisions.lock(libc::LOCK_EX)?;
                let file = match self.found(path)? {
                    Some((dir, name)) => revisions::read(&dir, &name, super::file_max(path))?,
                    None => None,
                };
                let version = revisions::current(&revisions, path, file.as_ref())?;
                Reply::File {
                    file: file.map(|file| {
                        use base64::Engine as _;
                        Stored {
                            version,
                            data: base64::engine::general_purpose::STANDARD.encode(file.bytes),
                        }
                    }),
                }
            }
            Request::FileList { folder, .. } => {
                check_file_path(folder, true)?;
                let folder = folder.trim_end_matches('/');
                let mut files = Vec::new();
                if let Some(dir) = self.root_of(&format!("{folder}/")).walk(folder, false)? {
                    listed(&dir, folder, &mut files)?;
                }
                // Memory's folder: its notes, and its engines' files.
                if folder == crate::storage::Collection::Memory.directory()
                    && let Some(dir) = self.data.walk(folder, false)?
                {
                    listed(&dir, folder, &mut files)?;
                }
                files.sort();
                Reply::Files { files }
            }
            Request::FileWrite {
                path,
                data,
                version: expected,
                ..
            } => {
                check_file_path(path, false)?;
                let data = file_data(path, data)?;
                let revisions = self.revisions()?;
                let _revision_lock = revisions.lock(libc::LOCK_EX)?;
                let (dir, name) = self.place_of(path, true)?;
                let _locked = dir.lock(libc::LOCK_EX)?;
                let now = revisions::current(
                    &revisions,
                    path,
                    revisions::read(&dir, &name, super::file_max(path))?.as_ref(),
                )?;
                if now != *expected {
                    return Ok(Reply::Stale { version: now });
                }
                let version = revisions::reserve(&revisions)?;
                dir.write(&name, &data)?;
                revisions::remember(&revisions, path, &dir, &name, version)?;
                Reply::Wrote { version }
            }
            Request::FileRemove {
                path,
                version: expected,
                ..
            } => {
                check_file_path(path, false)?;
                let revisions = self.revisions()?;
                let _revision_lock = revisions.lock(libc::LOCK_EX)?;
                let Some((dir, name)) = self.found(path)? else {
                    return Ok(Reply::Found { found: false });
                };
                let _locked = dir.lock(libc::LOCK_EX)?;
                let now = revisions::current(
                    &revisions,
                    path,
                    revisions::read(&dir, &name, super::file_max(path))?.as_ref(),
                )?;
                let found = now != 0 && now == *expected && dir.remove(&name)?;
                Reply::Found { found }
            }
            Request::FileAppend { path, data, .. } => {
                check_file_path(path, false)?;
                let data = file_data(path, data)?;
                let revisions = self.revisions()?;
                let _revision_lock = revisions.lock(libc::LOCK_EX)?;
                let (dir, name) = self.place_of(path, true)?;
                let _locked = dir.lock(libc::LOCK_EX)?;
                let image = revisions::read(&dir, &name, super::file_max(path))?;
                revisions::current(&revisions, path, image.as_ref())?;
                let mut body = image.map(|image| image.bytes).unwrap_or_default();
                anyhow::ensure!(
                    (body.len() + data.len()) as u64 <= super::file_max(path),
                    "{} would be larger than {FILE_MAX} bytes",
                    link_format::clean(path)
                );
                body.extend_from_slice(&data);
                let version = revisions::reserve(&revisions)?;
                dir.write(&name, &body)?;
                revisions::remember(&revisions, path, &dir, &name, version)?;
                Reply::Wrote { version }
            }
            Request::JobPut { place, job, .. } => {
                self.job_put(*place, job)?;
                Reply::Done
            }
            Request::JobGet { place, id, .. } => Reply::Job {
                job: self.job_get(*place, id)?,
            },
            Request::JobList { place, .. } => Reply::Jobs {
                jobs: self.job_list(*place)?,
            },
            Request::JobCount { place, .. } => Reply::Count {
                count: self.job_list(*place)?.len() as u64,
            },
            Request::JobShift { id, from, to, .. } => Reply::Found {
                found: self.job_shift(id, *from, *to)?,
            },
            Request::JobRemove { place, id, .. } => Reply::Found {
                found: self.job_remove(*place, id)?,
            },
            Request::JobNext { .. } => Reply::Next {
                next: self.job_list(Place::Waiting)?.iter().map(|j| j.due).min(),
            },
            Request::JobDay { .. } => {
                let day: Day = match self.data.walk(&self.schedule, false)? {
                    Some(schedule) => schedule
                        .read(DAY, LEASE_MAX)?
                        .map(|bytes| serde_json::from_slice(&bytes))
                        .transpose()
                        .context("reading the day's count")?
                        .unwrap_or_default(),
                    None => Day::default(),
                };
                Reply::Day {
                    day: day.day,
                    sent: day.sent,
                }
            }
            Request::JobSetDay { day, sent, .. } => {
                let schedule = self.schedule()?;
                let day = Day {
                    day: *day,
                    sent: *sent,
                };
                schedule.write(DAY, &serde_json::to_vec(&day)?)?;
                Reply::Done
            }
            Request::JobMark { .. } => Reply::Mark {
                mark: match self.data.walk(&self.schedule, false)? {
                    Some(schedule) => mark_of(&schedule)?,
                    None => 0,
                },
            },
        })
    }

    /// File `path`'s folder and name: the folder made when `make`.
    fn place_of(&self, path: &str, make: bool) -> anyhow::Result<(Dir, String)> {
        let (folder, name) = path.rsplit_once('/').context("a file needs a folder")?;
        let dir = self
            .root_of(path)
            .walk(folder, make)?
            .with_context(|| format!("{} isn't there", link_format::clean(folder)))?;
        Ok((dir, name.to_string()))
    }

    /// File `path`'s folder and name, none when its folder isn't there; an
    /// error for a link on the way.
    fn found(&self, path: &str) -> anyhow::Result<Option<(Dir, String)>> {
        let (folder, name) = path.rsplit_once('/').context("a file needs a folder")?;
        Ok(self
            .root_of(path)
            .walk(folder, false)?
            .map(|dir| (dir, name.to_string())))
    }

    /// Version state stays in its data, outside every collection a caller
    /// can list.
    fn revisions(&self) -> anyhow::Result<Dir> {
        let mut at = self.data.walk("", false)?.context("driver data")?;
        for component in state_paths()[0].components() {
            let std::path::Component::Normal(name) = component else {
                bail!("driver state must be a child-relative path");
            };
            let next = at
                .sub(name.to_str().context("driver state path is text")?, true)?
                .context("driver revision state")?;
            at.sync_all()?;
            at = next;
        }
        Ok(at)
    }

    /// Conversation `thread`'s folder in its data, its events, tools and
    /// lease: made when `make`, else none when it isn't there.
    fn conv(&self, thread: &str, make: bool) -> anyhow::Result<Option<Dir>> {
        Self::conv_in(&self.data, thread, make)
    }

    /// The folder of what was sent in conversation `thread`, beside its
    /// events: made when `make`, else none when it isn't there.
    fn parts(&self, thread: &str, make: bool) -> anyhow::Result<Option<Dir>> {
        match self.conv(thread, make)? {
            Some(conv) => Ok(conv.sub(folder::PARTS, make)?),
            None => Ok(None),
        }
    }

    /// Conversation `thread`'s folder in its own folder, its copy for
    /// people: made when `make`, else none when it isn't there.
    fn copy_of(&self, thread: &str, make: bool) -> anyhow::Result<Option<Dir>> {
        Self::conv_in(&self.root, thread, make)
    }

    /// Conversation `thread`'s folder in `chats/` of `root`.
    fn conv_in(root: &Dir, thread: &str, make: bool) -> anyhow::Result<Option<Dir>> {
        let name = conversation(thread)?;
        let Some(conversations) = root.sub(link_harness_base::layout::CONVERSATIONS, make)? else {
            return Ok(None);
        };
        Ok(conversations.sub(&name, make)?)
    }

    fn append(&self, thread: &str, event: &Value) -> anyhow::Result<Reply> {
        let seq = seq_of(event).context("an event without its number")?;
        let line = line_of(event)?;
        let conv = self.conv(thread, true)?.context("no conversation")?;
        if compacted(&conv)? {
            let done = compact::append(&conv, seq, &line, lasts(event))?;
            if lasts(event) {
                self.last(&conv)?;
            }
            return Ok(done);
        }
        let mut file = conv.open(EVENTS, libc::O_RDWR | libc::O_CREAT, 0o600)?;
        // One writer at a time, of any process: the last number is read
        // and the next written while it's held.
        lock_fd(std::os::fd::AsRawFd::as_raw_fd(&file), libc::LOCK_EX)?;
        let last = last_seq(&mut file, true)?.unwrap_or(0);
        if last.checked_add(1) != Some(seq) {
            return Ok(Reply::Taken { last });
        }
        file.seek(std::io::SeekFrom::End(0))?;
        file.write_all(&line)?;
        if lasts(event) {
            file.sync_data()?;
            self.last(&conv)?;
        }
        drop(file);
        // It's kept, so that's the answer whatever becomes of its copy: the
        // next answer's makes that anew.
        let copied = self
            .copy_of(thread, true)
            .and_then(|copy| self.copy(&conv, &copy.context("no conversation")?, thread, event));
        if let Err(err) = copied {
            link_format::aside_failed(
                &format!("bring {thread}'s {MARKDOWN} up to its last message"),
                &format!("{err:#}"),
            );
        }
        Ok(Reply::Done)
    }

    /// Puts the names that lead to the log in `conv` on the disk: its own,
    /// its folder's and the conversations'.
    fn last(&self, conv: &Dir) -> anyhow::Result<()> {
        conv.sync_all()?;
        let conversations = self
            .data
            .sub(link_harness_base::layout::CONVERSATIONS, false)?;
        conversations.context("no conversations")?.sync_all()?;
        self.data.sync_all()?;
        Ok(())
    }

    fn read(&self, thread: &str, first: u64) -> anyhow::Result<Vec<Value>> {
        let Some(conv) = self.conv(thread, false)? else {
            return Ok(Vec::new());
        };
        read_conv(&conv, first)
    }

    fn threads(&self) -> anyhow::Result<Vec<Kept>> {
        let Some(conversations) = self
            .data
            .sub(link_harness_base::layout::CONVERSATIONS, false)?
        else {
            return Ok(Vec::new());
        };
        let mut kept = Vec::new();
        for name in conversations.names()? {
            if name.starts_with('.') || conversations.kind(&name)? != Some(Kind::Dir) {
                continue;
            }
            let Some(conv) = conversations.sub(&name, false)? else {
                continue;
            };
            let last = last_of(&conv)?;
            if last == 0 {
                continue;
            }
            kept.push(Kept {
                thread: self.thread_in(&conv, &name),
                last,
            });
        }
        kept.sort();
        Ok(kept)
    }

    /// Each conversation a list narrowed, events or none.
    fn narrowed(&self) -> anyhow::Result<std::collections::BTreeMap<String, Vec<String>>> {
        let mut narrowed = std::collections::BTreeMap::new();
        let Some(conversations) = self
            .data
            .sub(link_harness_base::layout::CONVERSATIONS, false)?
        else {
            return Ok(narrowed);
        };
        for name in conversations.names()? {
            if name.starts_with('.') || conversations.kind(&name)? != Some(Kind::Dir) {
                continue;
            }
            let Some(conv) = conversations.sub(&name, false)? else {
                continue;
            };
            if let Some(bytes) = conv.read(TOOLS, folder::TOOLS_FILE_MAX)? {
                narrowed.insert(self.thread_in(&conv, &name), folder::read_tools(&bytes)?);
            }
        }
        Ok(narrowed)
    }

    fn take(&self, thread: &str, holder: &str, lapse_ms: u64) -> anyhow::Result<Took> {
        let conv = self.conv(thread, true)?.context("no conversation")?;
        // One taker at a time, of any process.
        let _locked = conv.lock(libc::LOCK_EX)?;
        let now = super::now_ms();
        let took = match lease(&conv)? {
            None => Took::Took,
            Some(held) if !lapsed(&held, now, lapse_ms) => return Ok(Took::Held),
            Some(_) => Took::Lapsed,
        };
        let held = Held {
            holder: holder.to_string(),
            thread: thread.to_string(),
            started: now / 1000,
            renewed: now / 1000,
            renewed_ms: now,
        };
        conv.write(TURN, &serde_json::to_vec(&held)?)?;
        Ok(took)
    }

    fn leases(&self, lapse_ms: u64) -> anyhow::Result<Vec<Lease>> {
        let Some(conversations) = self
            .data
            .sub(link_harness_base::layout::CONVERSATIONS, false)?
        else {
            return Ok(Vec::new());
        };
        let now = super::now_ms();
        let mut leases = Vec::new();
        for name in conversations.names()? {
            let Ok(Some(conv)) = conversations.sub(&name, false) else {
                continue;
            };
            let Ok(Some(held)) = lease(&conv) else {
                continue;
            };
            // Only a thread whose folder this is: a lease naming another
            // is no one's.
            if folder::folder_of(&held.thread) != name {
                continue;
            }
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

    /// Brings the copy for people, in `people` (its folder in the agent's
    /// own), up to `event`, just written in `conv`: the sections since the
    /// agent's last answer added to its end when the copy ends with that
    /// answer, else the copy made anew from every event. Only an answer
    /// adds to it.
    fn copy(&self, conv: &Dir, people: &Dir, thread: &str, event: &Value) -> anyhow::Result<()> {
        let exists = people.kind(MARKDOWN)? == Some(Kind::File);
        if exists && !Said::of(event).is_answer() {
            return Ok(());
        }
        let seq = seq_of(event).unwrap_or_default();
        let first = seq.saturating_sub(COPY_BACK).max(1);
        let mut before = read_conv(conv, first)?;
        before.retain(|e| seq_of(e).is_some_and(|s| s < seq));
        let whole = first == 1;
        let said: Vec<Said> = before.iter().map(Said::of).collect();
        let last = said.iter().rposition(Said::is_answer);
        let so_far = match last {
            Some(i) => copy::section(&said[i]),
            None if whole => Some(copy::header(thread)),
            None => None,
        };
        if exists
            && let Some(so_far) = so_far
            && ends_with(people, MARKDOWN, so_far.as_bytes(), last.is_none())?
        {
            let from = last.map_or(0, |i| i + 1);
            let mut added = String::new();
            for one in said[from..].iter().chain([&Said::of(event)]) {
                added += &copy::section(one).unwrap_or_default();
            }
            let mut file = people.open(MARKDOWN, libc::O_WRONLY | libc::O_APPEND, 0)?;
            file.write_all(added.as_bytes())?;
            return Ok(());
        }
        let every = match whole {
            true => [before, vec![event.clone()]].concat(),
            false => read_conv(conv, 1)?,
        };
        let said: Vec<Said> = every.iter().map(Said::of).collect();
        people.write(MARKDOWN, copy::markdown(thread, &said).as_bytes())?;
        Ok(())
    }
}

/// Every file under `dir` (whose path is `at`), by its path, never a link,
/// a file written aside, or more than [`FILES_MAX`].
fn listed(dir: &Dir, at: &str, files: &mut Vec<String>) -> anyhow::Result<()> {
    for name in dir.names()? {
        if link_files::layout::is_temporary(&name) {
            continue;
        }
        let path = format!("{at}/{name}");
        match dir.kind(&name)? {
            Some(Kind::File) => {
                anyhow::ensure!(
                    files.len() < FILES_MAX,
                    "{} holds more than {FILES_MAX} files",
                    link_format::clean(at)
                );
                files.push(path);
            }
            Some(Kind::Dir) => {
                if let Some(sub) = dir.sub(&name, false)? {
                    listed(&sub, &path, files)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The frames of a conversation kept compact ([`super::compact`]).
const FRAMES: &str = "events.zst";

/// Whether the conversation in `conv` is kept compact.
fn compacted(conv: &Dir) -> anyhow::Result<bool> {
    Ok(conv.kind(FRAMES)?.is_some())
}

/// The conversation in `conv`, numbered `first` and on.
fn read_conv(conv: &Dir, first: u64) -> anyhow::Result<Vec<Value>> {
    if compacted(conv)? {
        return compact::read(conv, first);
    }
    read_log(conv, first)
}

/// The number of the conversation's last event, 0 for none.
fn last_of(conv: &Dir) -> anyhow::Result<u64> {
    if compacted(conv)? {
        return compact::last(conv);
    }
    let last = match conv.open(EVENTS, libc::O_RDONLY, 0) {
        Ok(mut file) => {
            lock_fd(std::os::fd::AsRawFd::as_raw_fd(&file), libc::LOCK_SH)?;
            last_seq(&mut file, false)?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    Ok(last.unwrap_or(0))
}

impl Folder {
    /// The thread the conversation in `conv`, folder `name`, is of: its
    /// copy's first line, or its compact frames' name, where that names
    /// this folder; else the folder's name.
    fn thread_in(&self, conv: &Dir, name: &str) -> String {
        thread_in(conv, self.copy_of_folder(name).as_ref(), name)
    }

    /// The folder `name` of a conversation's copy, if it's there.
    fn copy_of_folder(&self, name: &str) -> Option<Dir> {
        self.root
            .sub(link_harness_base::layout::CONVERSATIONS, false)
            .ok()??
            .sub(name, false)
            .ok()?
    }
}

/// The thread the conversation in `conv`, its copy in `copy`, folder
/// `name`, is of: its copy's first line, or its compact frames' name,
/// where that names this folder; else the folder's name.
fn thread_in(conv: &Dir, copy: Option<&Dir>, name: &str) -> String {
    let from_copy = copy
        .and_then(|copy| copy.open(MARKDOWN, libc::O_RDONLY, 0).ok())
        .and_then(|file| {
            let mut head = Vec::new();
            file.take(8 << 10).read_to_end(&mut head).ok()?;
            let first = String::from_utf8_lossy(&head).lines().next()?.to_string();
            first.strip_prefix("# ").map(str::to_string)
        });
    from_copy
        .or_else(|| compact::thread(conv))
        .filter(|t| folder::folder_of(t) == name)
        .unwrap_or_else(|| name.to_string())
}

/// The lease in `conv`, if one is there.
fn lease(conv: &Dir) -> anyhow::Result<Option<Held>> {
    match conv.read(TURN, LEASE_MAX)? {
        None => Ok(None),
        // Unreadable, it's no one's lease: taken over as lapsed.
        Some(bytes) => Ok(Some(serde_json::from_slice(&bytes).unwrap_or(Held {
            holder: String::new(),
            thread: String::new(),
            started: 0,
            renewed: 0,
            renewed_ms: 0,
        }))),
    }
}

/// Whether `held` lapsed by `now`, not renewed for `lapse_ms`.
fn lapsed(held: &Held, now_ms: u64, lapse_ms: u64) -> bool {
    super::lapsed(held.renewed_ms, now_ms, lapse_ms)
}
