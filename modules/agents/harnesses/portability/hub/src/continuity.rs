//! An append-only portable archive beside the native session engine: one
//! log for each conversation. A person's message is synced before it's
//! forwarded. An answer's pieces are gathered in memory, and synced as one
//! line when the harness says it calls a tool and when the turn ends. A
//! harness that asks no permission may be running the tool by then. Memory
//! holds where each log stands, never what it holds.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    io::Write,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_client_protocol::schema::v1::{
    ContentChunk, PromptRequest, SessionUpdate, ToolCallStatus, ToolCallUpdate,
};
use anyhow::{bail, ensure};
use link_files::nofollow::Dir;
use link_harness_contract::{
    asp::{Kind, State, forms::Session, methods::NotTaken, parts::Pages},
    harness::continuation::{Context, Prepared},
};
use serde::{Deserialize, Serialize};

mod aligning;
mod backfilling;
mod files;
mod fitting;
mod joining;
mod last;
mod reading;

use crate::sessions::Owed;
pub(crate) use aligning::{CHECK, FROM_LINK};
use files::{is_log, log_name};
pub(crate) use fitting::LeftOut;
use joining::join;
pub(crate) use last::Cut;
use last::Last;
pub(crate) use reading::{Looked, look};
use reading::{Whole, is_said};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    folder: String,
    extension: String,
    damaged: String,
    another: String,
    record_max: u64,
    gathered_most: usize,
}

static SETTINGS: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(|| {
    let settings: Settings =
        toml::from_str(include_str!("continuity.toml")).expect("checked portable capture settings");
    #[cfg(test)]
    let settings = Settings {
        // Short, so what's longer than a line is quick to write.
        record_max: tests::LINE as u64,
        ..settings
    };
    settings
});

#[cfg(test)]
pub(crate) mod tests {
    /// The longest line of a test's log.
    pub(crate) const LINE: usize = 3 << 20;
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    adapter: String,
    #[serde(default)]
    agent: Option<link_harness_contract::store::Agent>,
    thread: String,
    change: Change,
}

link_files::specification!(Record, include_str!("continuity/record.schema.toml"));

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Change {
    Import {
        session: Session,
        pending: bool,
    },
    Append {
        updates: Vec<SessionUpdate>,
        delivery: Option<String>,
        /// It's a command, which goes to its harness by itself: how the turn
        /// before it was cut off is still to be told.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alone: bool,
    },
    /// What only the harness kept: each answer that was missing, in order,
    /// and what goes after all that's kept. How the last turn ended stays.
    Filled {
        missing: Vec<Missing>,
        rest: Vec<SessionUpdate>,
    },
    Supplied {
        context: Prepared,
        memory: String,
    },
    /// The last message was a command: whether it ran, and so whether what
    /// was said before it was `cleared`.
    Command {
        ran: bool,
        cleared: bool,
    },
    /// The last turn ended with its harness there, its answer or its calls
    /// unfinished.
    Ended,
}

/// An answer that was missing.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Missing {
    /// The update it goes before, of those kept before its line.
    before: usize,
    updates: Vec<SessionUpdate>,
}

/// Where a conversation's log stands.
#[derive(Clone)]
struct Index {
    /// How long it is, up to the end of its last whole line.
    bytes: u64,
    updates: usize,
    pending: bool,
    /// Whether the harness was last supplied the memory this run holds.
    current: bool,
    /// Whether there was more of that memory than fitted.
    more: bool,
    last: Last,
}

impl Index {
    fn stands(self) -> Log {
        match self.bytes {
            0 => Log::Absent,
            _ => Log::Open(self),
        }
    }
}

enum Log {
    /// There's none.
    Absent,
    /// Not read since the hub started.
    Closed,
    /// Its last write failed: what follows its last whole line is cut off
    /// before it's used, so nothing is taken as kept that isn't on disk.
    Doubtful(Index),
    Open(Index),
}

/// A conversation's log, locked alone: one that's read or synced never
/// holds another up.
struct Conversation {
    name: OsString,
    log: Mutex<Log>,
    kept: AtomicBool,
}

impl Conversation {
    fn new(thread: &str, log: Log) -> Arc<Self> {
        Arc::new(Self {
            name: log_name(thread),
            kept: AtomicBool::new(!matches!(log, Log::Absent)),
            log: Mutex::new(log),
        })
    }

    fn stands(&self, log: &mut Log, now: Log) {
        self.kept
            .store(!matches!(now, Log::Absent), Ordering::SeqCst);
        *log = now;
    }
}

/// A native record, and its content, by their SHA-256.
type Sources = BTreeMap<[u8; 32], [u8; 32]>;

/// Writes a line at the end of a log, and syncs it.
pub(crate) type Append = fn(&mut std::fs::File, &[u8]) -> std::io::Result<()>;

/// Copies a log, and syncs the copy.
pub(crate) type Copy = fn(&mut std::fs::File, &mut std::fs::File) -> std::io::Result<()>;

/// A turn under way: what it has said since its last line, and why its
/// answer couldn't be kept.
#[derive(Default)]
struct Turn {
    said: Vec<SessionUpdate>,
    bytes: usize,
    failed: Option<String>,
    /// The tools it announced, and those it said run.
    tools: BTreeSet<(String, bool)>,
}

pub(crate) struct Archive {
    _lock: std::fs::File,
    dir: Dir,
    context: Context,
    /// This run's memory, as a supplied record keeps it.
    memory: String,
    conversations: Mutex<BTreeMap<String, Arc<Conversation>>>,
    /// Every native record kept, read from every log when one comes in and
    /// let go at the next message, or once all is given or its caller is
    /// gone. Locked before a log, never after.
    sources: Mutex<Option<Sources>>,
    pub(crate) append: Append,
    pub(crate) copy: Copy,
    /// The logs that couldn't be read as the hub started: a newer Link's, or
    /// one that couldn't be opened. Each is left as it is, and refuses its
    /// own conversation while it can't be read.
    unread: BTreeSet<OsString>,
    /// Apart from what's kept, so that a piece never waits for the disk.
    turns: Mutex<BTreeMap<String, Turn>>,
}

impl Archive {
    pub fn at(home: &Path, context: Context) -> anyhow::Result<Self> {
        let folder = link_harness_contract::harness::continuation::folder(home);
        let lock = link_files::lock_file(&folder.join("handoff.lock"))?;
        let parent = Dir::open_unlinked(&folder)?;
        let dir = parent.create_folder(OsStr::new(&SETTINGS.folder), 0o700)?;
        parent.sync_all()?;
        let mut archive = Self {
            _lock: lock,
            dir,
            memory: serde_json::to_string(&context.memory)?,
            context,
            conversations: Mutex::default(),
            sources: Mutex::default(),
            append: |file, line| {
                file.write_all(line)?;
                file.sync_data()
            },
            copy: |from, to| {
                std::io::copy(from, to)?;
                to.sync_all()
            },
            unread: BTreeSet::new(),
            turns: Mutex::default(),
        };
        for name in archive.dir.names()? {
            if name.to_str().is_some_and(link_files::layout::is_temporary) {
                // A log written again when the hub stopped: the log itself stands.
                archive.dir.remove_file(&name)?;
            } else if is_log(&name) {
                match archive.first(&name) {
                    Ok(Some(thread)) => {
                        let conversation = Conversation::new(&thread, Log::Closed);
                        crate::harness::lock(&archive.conversations).insert(thread, conversation);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        crate::warned(
                            link_format::sentence!(
                                "A conversation's portable history couldn't be read. It's left as {}.",
                                link_format::Foreign::new(&name.to_string_lossy())
                            ),
                            &format!("{error:#}"),
                        );
                        archive.unread.insert(name);
                    }
                }
            }
        }
        Ok(archive)
    }

    pub fn rest_after(&self) -> Option<std::time::Duration> {
        self.context
            .rest_after_ms
            .map(std::time::Duration::from_millis)
    }

    pub fn adapter(&self) -> &str {
        &self.context.adapter
    }

    /// Every conversation kept, by name.
    pub fn threads(&self) -> Vec<String> {
        let conversations = crate::harness::lock(&self.conversations);
        (conversations.iter())
            .filter(|(_, conversation)| conversation.kept.load(Ordering::SeqCst))
            .map(|(thread, _)| thread.clone())
            .collect()
    }

    /// Every conversation that can be read, and what's missing.
    pub fn export(&self) -> anyhow::Result<(Vec<Session>, Vec<NotTaken>)> {
        let (mut sessions, mut missing) = (Vec::new(), Vec::new());
        for thread in self.threads() {
            sessions.extend(self.readable(&thread, &mut missing));
        }
        missing.extend(self.missing()?);
        Ok((sessions, missing))
    }

    /// Puts the next of `pages`' conversations in `state`, beside what that
    /// holds: the pages after it, if there are any. One conversation is read
    /// at a time.
    pub fn page(&self, state: &mut State, pages: Pages) -> anyhow::Result<Option<Pages>> {
        let mut missing = Vec::new();
        let read = |thread: &str| Ok(self.readable(thread, &mut missing));
        let (sessions, next) = pages.next(state, read)?;
        if next.is_none() {
            // Reading them all finds what's damaged.
            missing.extend(self.missing()?);
        }
        state.sessions = Some(sessions);
        state.omissions.extend(missing);
        Ok(next)
    }

    /// `thread`'s conversation, or what's `missing` where it can't be read.
    fn readable(&self, thread: &str, missing: &mut Vec<NotTaken>) -> Option<Session> {
        self.session(thread).unwrap_or_else(|error| {
            missing.push(omitted(format!(
                "the portable history of {thread} couldn't be read: {error:#}"
            )));
            None
        })
    }

    /// The logs that are no conversation's here, or only part of one.
    fn missing(&self) -> anyhow::Result<Vec<NotTaken>> {
        self.let_go();
        let mut omissions = Vec::new();
        let named: BTreeMap<_, _> = (self.threads().into_iter())
            .map(|thread| (log_name(&thread), thread))
            .collect();
        for name in &self.unread {
            if !named.contains_key(name) {
                omissions.push(omitted(format!(
                    "a conversation's portable history couldn't be read; it's left as {}",
                    name.to_string_lossy()
                )));
            }
        }
        for name in self.dir.names()? {
            let name = name.to_string_lossy();
            if let Some((log, _)) = name.split_once(&SETTINGS.damaged) {
                let of = named.get(OsStr::new(log)).map_or("a conversation", |t| t);
                omissions.push(omitted(format!(
                    "part of the portable history of {of} was damaged; it's kept as {name}"
                )));
            } else if name.contains(&SETTINGS.another) {
                omissions.push(omitted(format!(
                    "a conversation's portable history is another adapter's or agent's; it's kept as {name}"
                )));
            }
        }
        Ok(omissions)
    }

    pub fn session(&self, thread: &str) -> anyhow::Result<Option<Session>> {
        Ok(self.standing(thread)?.map(|(session, _)| session))
    }

    /// `thread`'s conversation, and where its log ends.
    fn standing(&self, thread: &str) -> anyhow::Result<Option<(Session, u64)>> {
        let Some(conversation) = self.conversation(thread) else {
            return Ok(None);
        };
        let log = &mut crate::harness::lock(&conversation.log);
        self.mend(&conversation, log)?;
        if matches!(**log, Log::Absent) {
            return Ok(None);
        }
        let mut whole = Whole::new(thread);
        let index = self.read(thread, |change| whole.take(change))?;
        let bytes = index.bytes;
        conversation.stands(log, index.stands());
        Ok((bytes > 0).then_some((whole.session, bytes)))
    }

    fn conversation(&self, thread: &str) -> Option<Arc<Conversation>> {
        let mut conversations = crate::harness::lock(&self.conversations);
        if !conversations.contains_key(thread) && self.unread.contains(&log_name(thread)) {
            conversations.insert(thread.into(), Conversation::new(thread, Log::Closed));
        }
        conversations.get(thread).cloned()
    }

    /// What each of `sessions` goes on without, too long to give whole.
    pub fn limitations(&self, sessions: &[Session]) -> Vec<NotTaken> {
        let left = |session: &Session| {
            let reason = match self.context.prepare(session, 0) {
                Ok(given) => format!(
                    "{} is too long to give the agent whole: it goes on {}. Link keeps them",
                    session.session_id.0,
                    given.without()?
                ),
                Err(error) => format!("{}: {error:#}", session.session_id.0),
            };
            Some(NotTaken {
                kind: Kind::Sessions,
                reason,
            })
        };
        sessions.iter().filter_map(left).collect()
    }

    /// What `thread`'s next message is given first, if anything: what fits
    /// of the conversation where its harness is `owed` it or it came from
    /// elsewhere, and only what's remembered where just that changed.
    pub fn prepare(
        &self,
        thread: &str,
        prompt_bytes: usize,
        owed: Option<Owed>,
    ) -> anyhow::Result<Option<Prepared>> {
        if let Some(conversation) = self.conversation(thread) {
            let log = &mut crate::harness::lock(&conversation.log);
            if let Some(index) = self.open(&conversation, log, thread)?
                && !index.pending
                && owed.is_none()
            {
                let given = || {
                    let id = thread.to_string().into();
                    (self.context).remembered(id, index.updates, prompt_bytes)
                };
                return (!index.current).then(given).transpose();
            }
        }
        let session = match self.session(thread)? {
            Some(session) => session,
            None if !self.context.memory.is_empty() => empty(thread),
            None => return Ok(None),
        };
        self.context.prepare(&session, prompt_bytes).map(Some)
    }

    /// Whether `thread`'s person was told that its agent remembers more than
    /// fits.
    pub fn told_of_more(&self, thread: &str) -> anyhow::Result<bool> {
        let Some(conversation) = self.conversation(thread) else {
            return Ok(false);
        };
        let log = &mut crate::harness::lock(&conversation.log);
        let index = self.open(&conversation, log, thread)?;
        Ok(index.is_some_and(|index| index.more))
    }

    /// Keep `prompt`, before it's sent to `thread`'s harness: one that's a
    /// command goes `alone`.
    pub fn admit(&self, thread: &str, prompt: &PromptRequest, alone: bool) -> anyhow::Result<()> {
        let said = link_connection_contract::acp::Said::of(prompt.meta.as_ref())?;
        let delivery = said
            .delivery
            .map(|id| serde_json::to_string(&id))
            .transpose()?;
        // Native records come in between turns: they aren't needed now.
        self.let_go();
        let conversation = self.made(thread)?;
        let log = &mut crate::harness::lock(&conversation.log);
        let admitted = link_id::candidate()?;
        let updates = prompt
            .prompt
            .iter()
            .enumerate()
            .map(|(index, content)| {
                let mut chunk = ContentChunk::new(content.clone());
                chunk.meta = prompt.meta.clone();
                chunk.message_id = Some(format!("portable-{admitted}-{index}").into());
                SessionUpdate::UserMessageChunk(chunk)
            })
            .collect();
        self.write_in(
            &conversation,
            log,
            thread,
            Change::Append {
                updates,
                delivery,
                alone,
            },
        )?;
        crate::harness::lock(&self.turns).insert(thread.into(), Turn::default());
        Ok(())
    }

    /// Gather an update the harness sent, to be kept with the rest of its
    /// answer. What came before a tool, and the tool's call, is kept now.
    pub fn gather(&self, thread: &str, mut update: SessionUpdate) -> anyhow::Result<()> {
        if !crate::harness::lock(&self.turns).contains_key(thread) {
            // After its turn: never joined to an answer already exported.
            return self.append(thread, vec![update], None);
        }
        let checked = self.check(std::slice::from_ref(&update));
        {
            let mut turns = crate::harness::lock(&self.turns);
            let turn = turns.entry(thread.into()).or_default();
            if turn.failed.is_some() {
                return Ok(());
            }
            if let Err(error) = checked {
                turn.failed = Some(format!("{error:#}"));
                return Err(error);
            }
            let runs = turn.runs_a_tool(&update);
            turn.bytes += serde_json::to_vec(&update)?.len();
            if !turn
                .said
                .last_mut()
                .is_some_and(|last| join(last, &mut update))
            {
                turn.said.push(update);
            }
            if !runs && turn.bytes < SETTINGS.gathered_most {
                return Ok(());
            }
        }
        self.settle(thread)
    }

    /// Keep what `thread`'s turn has said so far: an error if any of it
    /// couldn't be.
    pub fn settle(&self, thread: &str) -> anyhow::Result<()> {
        let conversation = self.made(thread)?;
        let log = &mut crate::harness::lock(&conversation.log);
        let said = match crate::harness::lock(&self.turns).get_mut(thread) {
            Some(turn) => {
                if let Some(why) = &turn.failed {
                    bail!("the answer couldn't be kept: {why}");
                }
                turn.bytes = 0;
                std::mem::take(&mut turn.said)
            }
            None => return Ok(()),
        };
        if said.is_empty() {
            return Ok(());
        }
        let change = Change::Append {
            updates: said,
            delivery: None,
            alone: false,
        };
        let written = self.write_in(&conversation, log, thread, change);
        if let (Err(error), Some(turn)) =
            (&written, crate::harness::lock(&self.turns).get_mut(thread))
        {
            turn.failed = Some(format!("{error:#}"));
        }
        written
    }

    /// Keep what `thread` has said so far, and the `call` its harness asks
    /// leave to make, which it may never have announced: an error if any of
    /// it couldn't be, and then the call isn't made.
    pub fn permits(&self, thread: &str, call: ToolCallUpdate) -> anyhow::Result<()> {
        let id = call.tool_call_id.0.to_string();
        let update = SessionUpdate::ToolCallUpdate(call);
        {
            let mut turns = crate::harness::lock(&self.turns);
            let Some(turn) = turns.get_mut(thread) else {
                drop(turns);
                return self.append(thread, vec![update], None);
            };
            if !turn.tools.iter().any(|(known, _)| *known == id) {
                turn.tools.insert((id, false));
                turn.said.push(update);
            }
        }
        self.settle(thread)
    }

    /// Keep what every turn has said so far, as the hub stops.
    pub fn settle_all(&self) {
        let threads: Vec<_> = (crate::harness::lock(&self.turns).iter())
            .filter(|(_, turn)| turn.failed.is_none())
            .map(|(thread, _)| thread.clone())
            .collect();
        for thread in threads {
            if let Err(error) = self.settle(&thread) {
                crate::warned(
                    link_format::sentence!("The start of an answer couldn't be kept."),
                    &error,
                );
            }
        }
    }

    /// The turn of `thread` ended, however it did: what it said is kept, and
    /// one whose answer couldn't be kept fails. That one stays failed until
    /// the next message, so what its harness still does is given no leave.
    pub fn finish(&self, thread: &str) -> anyhow::Result<()> {
        let settled = self.settle(thread);
        let mut turns = crate::harness::lock(&self.turns);
        let failed = turns.get(thread).and_then(|turn| turn.failed.clone());
        if let Some(why) = failed {
            bail!("the answer couldn't be kept: {why}");
        }
        turns.remove(thread);
        settled
    }

    fn append(
        &self,
        thread: &str,
        updates: Vec<SessionUpdate>,
        delivery: Option<String>,
    ) -> anyhow::Result<()> {
        self.check(&updates)?;
        let alone = false;
        let change = Change::Append {
            updates,
            delivery,
            alone,
        };
        self.write(thread, change)
    }

    pub fn supplied(&self, thread: &str, context: Prepared) -> anyhow::Result<()> {
        self.write(
            thread,
            Change::Supplied {
                context,
                memory: self.memory.clone(),
            },
        )
    }

    /// `thread`'s last message was a command, which `ran` or didn't, and
    /// began its conversation anew where it `clears`.
    pub fn commanded(&self, thread: &str, ran: bool, clears: bool) -> anyhow::Result<()> {
        let cleared = ran && clears;
        self.write(thread, Change::Command { ran, cleared })
    }

    /// `thread`'s conversation, and an empty one if it has none.
    fn made(&self, thread: &str) -> anyhow::Result<Arc<Conversation>> {
        crate::serving::thread_of(&thread.to_string().into())?;
        if let Some(conversation) = self.conversation(thread) {
            return Ok(conversation);
        }
        let mut conversations = crate::harness::lock(&self.conversations);
        let made = || Conversation::new(thread, Log::Absent);
        Ok(conversations
            .entry(thread.into())
            .or_insert_with(made)
            .clone())
    }

    /// Where a log stands, read when it's first needed.
    fn open<'a>(
        &self,
        conversation: &Conversation,
        log: &'a mut MutexGuard<'_, Log>,
        thread: &str,
    ) -> anyhow::Result<Option<&'a Index>> {
        self.mend(conversation, log)?;
        if matches!(**log, Log::Closed) {
            let index = self.read(thread, drop)?;
            conversation.stands(log, index.stands());
        }
        Ok(match &**log {
            Log::Open(index) => Some(index),
            _ => None,
        })
    }

    /// Cut off what a failed write left after a log's last whole line.
    fn mend(&self, conversation: &Conversation, log: &mut Log) -> anyhow::Result<()> {
        let Log::Doubtful(index) = log else {
            return Ok(());
        };
        if index.bytes == 0 {
            // Its first write failed: there's nothing to keep.
            if let Err(error) = self.dir.remove_file(&conversation.name)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
            self.dir.sync_all()?;
            conversation.stands(log, Log::Absent);
            return Ok(());
        }
        let file = self.dir.open_file(&conversation.name, libc::O_RDWR, 0)?;
        if file.metadata()?.len() < index.bytes {
            // Something else cut it.
            conversation.stands(log, Log::Closed);
            return Ok(());
        }
        file.set_len(index.bytes)?;
        file.sync_all()?;
        let index = std::mem::replace(index, self.new_index());
        conversation.stands(log, Log::Open(index));
        Ok(())
    }

    fn new_index(&self) -> Index {
        Index {
            bytes: 0,
            updates: 0,
            pending: false,
            current: self.context.memory.is_empty(),
            more: false,
            last: Last::default(),
        }
    }

    /// Refuse a `change` that can't follow what `index` holds.
    fn takes(&self, index: &Index, thread: &str, change: &Change) -> anyhow::Result<()> {
        match change {
            Change::Import { session, .. } => ensure!(
                *session.session_id.0 == *thread,
                "a portable import names another conversation"
            ),
            Change::Append { .. } | Change::Command { .. } | Change::Ended => {}
            Change::Filled { missing, .. } => ensure!(
                missing.is_sorted_by(|one, next| one.before < next.before)
                    && (missing.last()).is_none_or(|last| last.before <= index.updates),
                "an answer that was missing has no place in the conversation"
            ),
            Change::Supplied { context, .. } => ensure!(
                *context.session_id.0 == *thread && context.through_updates <= index.updates,
                "portable continuation has an invalid archive cursor"
            ),
        }
        Ok(())
    }

    /// `index` after `change`, a line of `bytes`.
    fn apply(&self, index: &mut Index, change: &Change, bytes: u64) {
        index.bytes += bytes;
        match change {
            Change::Import { session, pending } => {
                index.updates = session.updates.len();
                index.pending |= pending;
                index.last = Last::default();
            }
            Change::Append { updates, alone, .. } => {
                index.updates += updates.len();
                index.last.goes_on(updates, *alone);
                for update in updates {
                    index.last.follow(update);
                }
            }
            Change::Filled { missing, rest } => {
                let missing = missing.iter().map(|missing| missing.updates.len());
                index.updates += missing.sum::<usize>() + rest.len();
                index.last.goes_on(rest, false);
                for update in rest {
                    index.last.follow(update);
                }
            }
            Change::Supplied { memory, context } => {
                index.pending = false;
                index.more = context.unremembered > 0;
                index.current = *memory == self.memory;
            }
            // It has nothing of what was cleared, and what's remembered went
            // with the rest.
            Change::Command { cleared: true, .. } => {
                index.pending = false;
                index.last = Last::default();
                index.current = self.context.memory.is_empty();
            }
            Change::Command { .. } => {}
            Change::Ended => index.last.ended(),
        }
    }

    fn write(&self, thread: &str, change: Change) -> anyhow::Result<()> {
        let conversation = self.made(thread)?;
        let log = &mut crate::harness::lock(&conversation.log);
        self.write_in(&conversation, log, thread, change)
    }

    /// `change` to `thread` as a record, and the line it's written as.
    fn line_with(&self, thread: &str, change: Change) -> anyhow::Result<(Record, Vec<u8>)> {
        let record = Record {
            adapter: self.adapter().into(),
            agent: self.context.agent.clone(),
            thread: thread.into(),
            change,
        };
        let line = link_files::saved::line(&record)?;
        ensure!(
            line.len() as u64 <= SETTINGS.record_max,
            "portable capture is too large; native originals are retained"
        );
        Ok((record, line))
    }

    /// Append `change` to `thread`'s log, synced. A write that fails leaves
    /// that log doubtful, never the archive: the next use of this
    /// conversation cuts off what it left.
    fn write_in(
        &self,
        conversation: &Conversation,
        log: &mut MutexGuard<'_, Log>,
        thread: &str,
        change: Change,
    ) -> anyhow::Result<()> {
        // The archive refuses it before a byte is written.
        let new = match self.open(conversation, log, thread)? {
            Some(index) => {
                self.takes(index, thread, &change)?;
                false
            }
            None => {
                self.takes(&self.new_index(), thread, &change)?;
                true
            }
        };
        let (record, line) = self.line_with(thread, change)?;
        let index = match std::mem::replace(&mut **log, Log::Absent) {
            Log::Open(index) => index,
            _ => self.new_index(),
        };
        **log = Log::Doubtful(index);
        let mut file = self.dir.open_file(
            &conversation.name,
            libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT,
            0o600,
        )?;
        (self.append)(&mut file, &line)?;
        if new {
            self.dir.sync_all()?;
        }
        if let Log::Doubtful(mut index) = std::mem::replace(&mut **log, Log::Closed) {
            self.apply(&mut index, &record.change, line.len() as u64);
            conversation.stands(log, Log::Open(index));
        }
        Ok(())
    }

    /// Let go of the native records read to check what came in, unless some
    /// is coming in now.
    pub fn let_go(&self) {
        if let Ok(mut sources) = self.sources.try_lock() {
            *sources = None;
        }
    }

    #[cfg(test)]
    pub fn holds_records(&self) -> bool {
        crate::harness::lock(&self.sources).is_some()
    }

    /// [`Self::check_sources`], reading nothing for updates that hold none.
    fn check(&self, updates: &[SessionUpdate]) -> anyhow::Result<()> {
        let sourced = |update| link_harness_contract::harness::transcript::source(update).is_some();
        match updates.iter().any(sourced) {
            true => self.check_sources(&mut crate::harness::lock(&self.sources), updates),
            false => Ok(()),
        }
    }

    /// Refuse a native record already kept with other content, in any
    /// conversation.
    fn check_sources<'a>(
        &self,
        sources: &mut Option<Sources>,
        updates: impl IntoIterator<Item = &'a SessionUpdate>,
    ) -> anyhow::Result<()> {
        let incoming: Vec<_> = updates.into_iter().filter_map(source).collect();
        if incoming.is_empty() {
            return Ok(());
        }
        if sources.is_none() {
            let mut known = Sources::new();
            for thread in self.threads() {
                let session = match self.session(&thread) {
                    Ok(session) => session,
                    Err(error) => {
                        // What can't be read refuses its own conversation.
                        crate::warned(
                            link_format::sentence!(
                                "A conversation wasn't compared with what came in."
                            ),
                            &format!("{error:#}"),
                        );
                        continue;
                    }
                };
                known.extend(session.iter().flat_map(|s| &s.updates).filter_map(source));
            }
            *sources = Some(known);
        }
        let known = sources.get_or_insert_default();
        let mut seen = Sources::new();
        for (record, content) in incoming {
            ensure!(
                known
                    .get(&record)
                    .or_else(|| seen.get(&record))
                    .is_none_or(|old| *old == content),
                LeftOut(
                    "the harness changed a record of it that Link had kept, which Link never \
                     writes over"
                        .into()
                )
            );
            seen.insert(record, content);
        }
        known.extend(seen);
        Ok(())
    }
}

/// What a stopped hub had gathered is kept too.
impl Drop for Archive {
    fn drop(&mut self) {
        self.settle_all();
    }
}

/// Whether opening a log failed since what's there isn't one: a link, or
/// something that's no file.
pub(crate) fn no_log(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::InvalidData
        || matches!(error.raw_os_error(), Some(libc::ELOOP | libc::ENXIO))
}

fn omitted(reason: String) -> NotTaken {
    NotTaken {
        kind: Kind::Sessions,
        reason,
    }
}

fn empty(thread: &str) -> Session {
    Session {
        evidence: None,
        session_id: thread.to_string().into(),
        title: None,
        updates: Vec::new(),
        harness: None,
        tools: None,
    }
}

fn source(update: &SessionUpdate) -> Option<([u8; 32], [u8; 32])> {
    let (source, raw) = link_harness_contract::harness::transcript::source(update)?;
    let digest =
        |value: &serde_json::Value| link_digest::sha256_bytes(value.to_string().as_bytes());
    let record = serde_json::json!([source.adapter, source.session, source.record]);
    Some((digest(&record), digest(raw)))
}

impl Turn {
    /// Whether the harness says for the first time, in `update`, that it
    /// calls a tool or that the tool runs.
    fn runs_a_tool(&mut self, update: &SessionUpdate) -> bool {
        let (id, runs) = match update {
            SessionUpdate::ToolCall(call) => (
                &call.tool_call_id,
                call.status == ToolCallStatus::InProgress,
            ),
            SessionUpdate::ToolCallUpdate(update)
                if update.fields.status == Some(ToolCallStatus::InProgress) =>
            {
                (&update.tool_call_id, true)
            }
            _ => return false,
        };
        self.tools.insert((id.0.to_string(), runs))
    }
}
