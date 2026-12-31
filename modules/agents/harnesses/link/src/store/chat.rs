//! The owner's chats, each a conversation on Link's own connection named
//! by its ID (`chat:<id>`): a record beside its events, its history, and
//! a fork, from the same store as a turn.

use super::*;
use anyhow::Context;
use link_api::types::{RemoteChat, RemoteConversation, RemoteConversations};
use link_connection_contract::is_chat;
use link_store_contract::store::folder::{CHAT_FILE_MAX, ChatRecord as Record};

/// A chat's record, in its folder: what it's called, its opening words,
/// and when it was made and last said to, so a list of chats reads no
/// history.
pub const CHAT_RECORD: &str = link_store_contract::store::folder::CHAT;

/// The longest a chat's title is, in characters.
pub const TITLE_MAX: usize = 120;

/// The longest a chat's opening words are, in characters.
pub const OPENING_MAX: usize = 100;

/// A chat's record whose first message is `event`.
fn begun(thread: &Thread, event: &Event) -> Record {
    Record {
        id: thread.name().to_string(),
        made: event.at.clone(),
        ..Record::default()
    }
}

/// Notes `event`, a message of `record`'s chat's: its opening words, from
/// the first, and the last's time.
fn note(record: &mut Record, event: &Event) {
    if record.opening.is_none() && event.role == crate::event::USER {
        record.opening = Some(opening(&event.text)).filter(|words| !words.is_empty());
    }
    record.last = Some(event.at.clone());
}

/// `record`, as a list of chats says it.
fn listed(record: &Record) -> anyhow::Result<RemoteChat> {
    Ok(serde_json::from_value(serde_json::to_value(record)?)?)
}

/// `title`, a chat's title, refused when it's empty or longer than
/// [`TITLE_MAX`], or holds what a terminal reads as more than text.
fn titled(title: &str) -> anyhow::Result<String> {
    let title = title.trim();
    anyhow::ensure!(
        !title.is_empty() && title.chars().count() <= TITLE_MAX,
        "a chat's title is 1 to {TITLE_MAX} characters"
    );
    anyhow::ensure!(
        link_format::clean(title) == title,
        "a chat's title is text alone"
    );
    Ok(title.to_string())
}

/// The opening words of `text`, a chat's first message: its words, one
/// space apart, cut at [`OPENING_MAX`] characters.
fn opening(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    link_format::clean(&words)
        .chars()
        .take(OPENING_MAX)
        .collect()
}

impl Files {
    /// `thread`'s record, when it's a chat that has one. What it doesn't
    /// say, its events do: all but a title where there's none, as of one
    /// kept with a driver its folder doesn't name, or one a move brought.
    fn record(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Option<Record>> {
        let folder = self.folder(agent, thread, false)?;
        let mut record = match &folder {
            Some(folder) => record_in(folder)?,
            None => None,
        };
        let noted = record.as_ref().is_some_and(|record| record.last.is_some());
        let unsaid = match folder.as_ref().map_or(Ok(None), kept_in)? {
            Some(_) => !noted,
            None => match self.apart(agent, thread) {
                // One titled here and not begun is what its record says; a
                // list names the place that didn't answer, and opening it
                // fails with why.
                Err(_) if record.is_some() => return Ok(record),
                found => found?.is_some(),
            },
        };
        if !is_chat(thread.name()) || !unsaid {
            return Ok(record);
        }
        for event in self.read(agent, thread)? {
            if event.is_message() {
                note(record.get_or_insert_with(|| begun(thread, &event)), &event);
            }
        }
        // Written down, so the next list reads no history: but where the
        // chat is kept here, and no turn noted more meanwhile.
        if let (Some(folder), Some(record)) = (&folder, &record)
            && kept_in(folder)?.is_some()
            && record_in(folder)?.is_none_or(|now| now.last.is_none())
            && let Err(err) = self.keep_record(agent, thread, record)
        {
            let kind = err.root_cause().downcast_ref().map(std::io::Error::kind);
            // A command that only lists can't write: the harness will.
            use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
            if !matches!(kind, Some(PermissionDenied | ReadOnlyFilesystem)) {
                crate::warn!(crate::said::in_chat(agent, thread) => "keeping its record: {err:#}");
            }
        }
        Ok(record)
    }

    /// Keeps `record` as `thread`'s, its folder made, and the thread
    /// named in it, so it's listed before its first message.
    fn keep_record(&self, agent: &Agent, thread: &Thread, record: &Record) -> anyhow::Result<()> {
        let folder = self.made(agent, thread)?;
        let writing = || format!("writing {}", folder.at(CHAT_RECORD).display());
        if folder
            .kind(link_store_contract::store::folder::THREAD)
            .is_none()
        {
            name_thread(&folder, thread).within(When(&writing))?;
        }
        folder
            .write(CHAT_RECORD, &record.file()?)
            .within(When(&writing))
    }

    /// A new chat of `agent`'s, titled `title` if it's given one, named by
    /// an ID minted now.
    pub fn create_chat(
        &self,
        agent: &Agent,
        title: Option<&str>,
    ) -> anyhow::Result<RemoteConversation> {
        let record = Record {
            id: link_connection_contract::new_chat()?,
            title: title.map(titled).transpose()?,
            made: crate::event::now(),
            ..Record::default()
        };
        let thread = Thread::new(&record.id)?;
        self.make_for_place(agent, &thread)?;
        self.keep_record(agent, &thread, &record)?;
        conversation(&record, Vec::new())
    }

    /// Noted once `event` is written to `thread`: a chat's opening words,
    /// from its first message, and its last message's time. A chat whose
    /// record was lost has one again. One kept off this machine is noted
    /// where it's kept.
    pub(super) fn noted(
        &self,
        agent: &Agent,
        thread: &Thread,
        event: &Event,
    ) -> anyhow::Result<()> {
        if !is_chat(thread.name()) || !event.is_message() || self.marked_apart(agent, thread) {
            return Ok(());
        }
        let mut record = self
            .record(agent, thread)?
            .unwrap_or_else(|| begun(thread, event));
        note(&mut record, event);
        self.keep_record(agent, thread, &record)
    }

    /// The owner's chats, the latest last message first, then the latest
    /// made; never another connection's conversations.
    pub fn list_conversations(&self, agent: &Agent) -> anyhow::Result<RemoteConversations> {
        let mut records = Vec::new();
        for thread in self.listed(agent)? {
            if !is_chat(thread.name()) {
                continue;
            }
            match self.record(agent, &thread) {
                Ok(record) => records.extend(record),
                Err(err) => {
                    crate::warn!(crate::said::in_chat(agent, &thread) => "its chat left out of the list: {err:#}");
                }
            }
        }
        records.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| b.made.cmp(&a.made)));
        Ok(RemoteConversations {
            chats: records.iter().map(listed).collect::<anyhow::Result<_>>()?,
        })
    }

    /// Chat `thread`, with its messages as they were said: the owner's
    /// and the agent's answers, each by its ID. Tool arguments, hidden
    /// thinking and summaries never leave it.
    pub fn history(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<RemoteConversation> {
        anyhow::ensure!(
            is_chat(thread.name()),
            "only a chat, chat:<id>, may be opened here"
        );
        anyhow::ensure!(
            self.folder(agent, thread, false)?
                .is_none_or(|folder| folder.kind("fork.pending").is_none()),
            "fork is not complete"
        );
        let record = self
            .record(agent, thread)?
            .with_context(|| format!("there's no chat {}", thread.name()))?;
        let messages = self
            .read(agent, thread)?
            .into_iter()
            .filter(|event| {
                (event.role == crate::event::USER && event.from.is_none()) || event.is_answer()
            })
            .collect();
        conversation(&record, messages)
    }

    /// A new chat holding a copy of every event of `source` before the
    /// owner's message `before`, each message under a new ID. Keeping
    /// every other event unchanged keeps the model's cacheable prefix,
    /// thinking, tool calls, summaries and window marks among it.
    pub fn fork_conversation(
        &self,
        agent: &Agent,
        source: &Thread,
        before: &str,
    ) -> anyhow::Result<RemoteConversation> {
        anyhow::ensure!(
            is_chat(source.name()),
            "only a chat, chat:<id>, may be forked here"
        );
        let events = self.read(agent, source)?;
        let at = events
            .iter()
            .find(|e| {
                e.id.as_deref() == Some(before) && e.role == crate::event::USER && e.from.is_none()
            })
            .map(|e| e.seq)
            .context("fork before an owner's message in this chat")?;
        let record = Record {
            id: link_connection_contract::new_chat()?,
            made: crate::event::now(),
            ..Record::default()
        };
        let thread = Thread::new(&record.id)?;
        self.make_for_place(agent, &thread)?;
        let holder = link_files::random_token()?;
        anyhow::ensure!(
            self.take_turn(agent, &thread, &holder)? == Took::Took,
            "new chat is busy"
        );
        let copied = (|| {
            anyhow::ensure!(
                self.read(agent, &thread)?.is_empty(),
                "new chat already exists"
            );
            let folder = self.made(agent, &thread)?;
            folder.write("fork.pending", b"")?;
            self.keep_record(agent, &thread, &record)?;
            if let Some(tools) = self.tools(agent, source)? {
                self.narrow_tools(agent, &thread, &tools)?;
            }
            let mut prefix = Vec::new();
            for mut event in events.into_iter().take_while(|e| e.seq < at) {
                // Its images and documents first, under the same names.
                for part in &event.parts {
                    let bytes = self.part(agent, source, &part.file)?;
                    self.keep_part(agent, &thread, &part.file, &bytes)?;
                }
                // A copy is a message of its own.
                event.id = None;
                event.origin = None;
                event.name_message()?;
                self.append(agent, &thread, &event, &prefix)?;
                prefix.push(event);
            }
            folder.dir.remove_file(OsStr::new("fork.pending"))?;
            self.history(agent, &thread)
        })();
        self.end_turn(agent, &thread, &holder)?;
        copied
    }
}

/// `record` with `events`, each a message with its ID, as a chat's
/// typed history.
fn conversation(record: &Record, events: Vec<Event>) -> anyhow::Result<RemoteConversation> {
    let mut messages = Vec::new();
    for event in events {
        let id = event
            .id
            .clone()
            .with_context(|| format!("message {} of {} has no ID", event.seq, record.id))?;
        messages.push(serde_json::json!({
            "id": id, "role": event.copied_role(), "text": event.text, "at": event.at,
        }));
    }
    let mut chat = serde_json::to_value(record)?;
    chat["messages"] = messages.into();
    Ok(serde_json::from_value(chat)?)
}

/// Names `thread` in its `folder`, for what reads the folder alone.
pub(super) fn name_thread(folder: &Held, thread: &Thread) -> anyhow::Result<()> {
    let name = serde_json::to_vec(thread.name())?;
    Ok(folder.write(link_store_contract::store::folder::THREAD, &name)?)
}

/// The record a chat's `folder` holds.
fn record_in(folder: &Held) -> anyhow::Result<Option<Record>> {
    let reading = || format!("reading {}", folder.at(CHAT_RECORD).display());
    match folder.read(CHAT_RECORD, CHAT_FILE_MAX) {
        Ok(bytes) => Ok(Some(Record::read(&bytes).within(When(&reading))?)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).within(When(&reading)),
    }
}
