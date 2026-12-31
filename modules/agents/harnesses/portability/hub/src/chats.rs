//! A personal adapter's chats, for `lnk agent chat`: the conversations in
//! its hub's portable archive, and the chats made before their first
//! message. A conversation brought from elsewhere keeps its name and is
//! listed by a chat ID made from it, the same each time. Everything here
//! reads without a lock, so it answers while the hub runs.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agent_client_protocol::schema::v1::{ContentBlock, SessionUpdate};
use anyhow::Context as _;
use link_actions::answer::reply;
use link_api::types::{RemoteConversation, RemoteConversations};
use link_connection_contract::is_chat;
use link_format::time::rfc3339;
use link_format::{Out, Report};
use link_harness_contract::declared;
use link_harness_contract::harness::continuation::Context;
use link_store_contract::storage::Collection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::continuity::{Looked, look};
use crate::sessions::Sessions;

/// The longest a chat's title and its opening words are, in characters,
/// as the remote schema says.
const TITLE_MAX: usize = 120;
const OPENING_MAX: usize = 100;

/// The folder of the agent's conversation data that keeps the chats made
/// here. Its dot keeps it from being read as a conversation.
const CREATED: &str = ".created";

/// What a chat made here keeps before it has a message.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Created {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    made: String,
}

link_files::specification!(Created, include_str!("chats.schema.toml"));

/// The chats made here, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Created>()
}

/// The chat ID that `thread` is listed by: its own, or one made from the
/// name of a conversation carried from elsewhere. None for a connection's
/// conversation (`telegram:42`) or an app's.
fn chat_id(thread: &str) -> Option<String> {
    if is_chat(thread) {
        return Some(thread.to_string());
    }
    let carried =
        thread.starts_with("native:") || thread.starts_with("branch:") || thread.contains('~');
    carried.then(|| link_harness_wire::message::chat_from(&link_digest::sha256(thread.as_bytes())))
}

/// The one of `threads` that chat `asked` is: itself where it's one of
/// them or none is listed by it.
pub(crate) fn stored(threads: &[String], asked: String) -> String {
    if threads.contains(&asked) {
        return asked;
    }
    (threads.iter())
        .find(|thread| chat_id(thread).as_deref() == Some(&*asked))
        .cloned()
        .unwrap_or(asked)
}

/// What `lnk agent chat` asks an adapter of its chats.
pub enum Asked<'a> {
    /// `conversations list`.
    List,
    /// `conversations create`, with its `--title`.
    Create(Option<&'a str>),
    /// `conversation <thread>`, its typed history with `json`.
    Conversation { thread: &'a str, json: bool },
}

/// An adapter's chats, as `conversations list`, `conversations create`
/// and `conversation` answer.
pub struct Chats {
    /// The harness's home, which holds the archive.
    home: PathBuf,
    context: Context,
    /// The hub's sessions file.
    sessions: PathBuf,
    /// Where the chats made here are kept.
    created: PathBuf,
}

impl Chats {
    /// The chats of the agent whose harness's home is `home`, served
    /// through a hub keeping its sessions at `sessions`, its data `data`.
    pub fn at(home: &Path, adapter: &str, sessions: PathBuf, data: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            home: home.to_path_buf(),
            context: Context::archival(adapter)?,
            sessions,
            created: data
                .join(Collection::Conversations.directory())
                .join(CREATED),
        })
    }

    /// The chats of the agent this program is run for.
    pub fn here(adapter: &str, sessions: PathBuf) -> anyhow::Result<Self> {
        let variable = link_harness_contract::harness::AGENT_DATA_ENV;
        let data = std::env::var_os(variable)
            .with_context(|| format!("{variable} isn't set, which Link sets as it runs this"))?;
        Self::at(&link_files::home_dir(), adapter, sessions, Path::new(&data))
    }

    /// What the adapter prints for `asked`: a line of JSON, or a
    /// conversation as a person reads it.
    pub fn answer(&self, asked: Asked<'_>) -> anyhow::Result<String> {
        let line = match asked {
            Asked::List => serde_json::to_string(&self.list()?)?,
            Asked::Create(title) => serde_json::to_string(&self.create(title)?)?,
            Asked::Conversation { thread, json: true } => {
                serde_json::to_string(&self.history(thread)?)?
            }
            Asked::Conversation { thread, .. } => return self.text(thread),
        };
        Ok(format!("{line}\n"))
    }

    /// Prints [`Chats::answer`]. With `--json`, which `lnk agent` passes,
    /// it is the reply itself, as its declared output, never text about it.
    pub fn print(&self, out: &mut Out, asked: Asked<'_>) -> Result<(), Report> {
        if !out.is_json() {
            out.data(self.answer(asked)?.as_bytes());
            return Ok(());
        }
        match asked {
            Asked::List => reply::<declared::Conversations>(out, &self.list()?),
            Asked::Create(title) => reply::<declared::History>(out, &self.create(title)?),
            Asked::Conversation { thread, .. } => {
                reply::<declared::History>(out, &self.history(thread)?)
            }
        }
    }

    /// Each chat, the latest first, by its title or opening words.
    pub fn list(&self) -> anyhow::Result<RemoteConversations> {
        let mut chats = std::collections::BTreeMap::<String, Value>::new();
        for (id, created) in self.created()? {
            chats.insert(id.clone(), record(&id, &created));
        }
        let listed = |thread: &str| chat_id(thread).is_some();
        look(&self.home, &self.context, listed, |looked| {
            let Some(id) = chat_id(&looked.session.session_id.0) else {
                return;
            };
            let at = rfc3339(looked.modified);
            let chat = chats
                .entry(id.clone())
                .or_insert_with(|| json!({"id": id, "made": at}));
            chat["last"] = at.into();
            if chat.get("title").is_none()
                && let Some(title) = looked.session.title.as_deref().and_then(title_of)
            {
                chat["title"] = title.into();
            }
            let opening = messages(&looked.session.updates)
                .into_iter()
                .find(|(user, _)| *user)
                .map(|(_, text)| words(&text, OPENING_MAX));
            if let Some(opening) = opening.filter(|words| !words.is_empty()) {
                chat["opening"] = opening.into();
            }
        })?;
        let mut chats: Vec<Value> = chats.into_values().collect();
        let at = |chat: &Value, key: &str| chat[key].as_str().unwrap_or_default().to_string();
        chats.sort_by_cached_key(|chat| std::cmp::Reverse((at(chat, "last"), at(chat, "made"))));
        Ok(serde_json::from_value(json!({ "chats": chats }))?)
    }

    /// A new chat, titled `title` if it's given one, kept at once.
    pub fn create(&self, title: Option<&str>) -> anyhow::Result<RemoteConversation> {
        let title = title
            .map(|title| {
                let title = title.trim();
                anyhow::ensure!(
                    !title.is_empty()
                        && title.chars().count() <= TITLE_MAX
                        && link_format::clean(title) == title,
                    "a chat's title is 1 to {TITLE_MAX} characters of text"
                );
                Ok(title.to_string())
            })
            .transpose()?;
        let id = link_connection_contract::new_chat()?;
        let created = Created {
            title,
            made: rfc3339(SystemTime::now()),
        };
        let file = self.record_file(&id)?;
        std::fs::create_dir_all(&self.created)
            .with_context(|| format!("creating {}", self.created.display()))?;
        link_files::saved::write(&file, &created)
            .with_context(|| format!("writing {}", file.display()))?;
        let mut chat = record(&id, &created);
        chat["messages"] = json!([]);
        Ok(serde_json::from_value(chat)?)
    }

    /// Chat `chat`, with what its owner and its agent said. A saved
    /// message holds no time, so each has its log's last write.
    pub fn history(&self, chat: &str) -> anyhow::Result<RemoteConversation> {
        link_connection_contract::check_chat(chat)?;
        let thread = self.thread(chat)?;
        let created = self.created()?.remove(chat);
        let looked = self.looked(&thread)?;
        anyhow::ensure!(
            created.is_some() || looked.is_some(),
            "there's no chat {chat}"
        );
        let at = looked.as_ref().map(|looked| rfc3339(looked.modified));
        let made = |at: &Option<String>| Created {
            title: None,
            made: at.clone().unwrap_or_default(),
        };
        let mut out = record(chat, &created.unwrap_or_else(|| made(&at)));
        let mut said = Vec::new();
        if let (Some(looked), Some(at)) = (looked, at) {
            if out.get("title").is_none()
                && let Some(title) = looked.session.title.as_deref().and_then(title_of)
            {
                out["title"] = title.into();
            }
            for (n, (user, text)) in messages(&looked.session.updates).into_iter().enumerate() {
                let digest = link_digest::sha256(format!("{chat}/{n}").as_bytes());
                let id = link_harness_wire::message::chat_from(&digest);
                let role = if user { "user" } else { "assistant" };
                said.push(json!({"id": id.replacen("chat", "message", 1),
                    "role": role, "text": text, "at": at}));
            }
            out["last"] = at.into();
        }
        out["messages"] = said.into();
        Ok(serde_json::from_value(out)?)
    }

    /// Conversation `named`, a chat or a connection's, as a person reads it.
    pub fn text(&self, named: &str) -> anyhow::Result<String> {
        let thread = self.thread(named)?;
        let looked = self.looked(&thread)?;
        anyhow::ensure!(
            looked.is_some() || self.created()?.contains_key(named),
            "there's no conversation {named}"
        );
        let mut text = String::new();
        for (user, said) in looked
            .map(|looked| messages(&looked.session.updates))
            .unwrap_or_default()
        {
            let who = if user { "You" } else { "Agent" };
            let lines: Vec<String> = said.split('\n').map(link_format::clean).collect();
            text.push_str(&format!("{who}: {}\n\n", lines.join("\n")));
        }
        Ok(text)
    }

    /// The stored name of the conversation `named` names.
    fn thread(&self, named: &str) -> anyhow::Result<String> {
        if !is_chat(named) {
            return Ok(named.to_string());
        }
        let mut threads = Sessions::at(self.sessions.clone()).threads()?;
        let named_so = |thread: &str| thread == named || chat_id(thread).as_deref() == Some(named);
        if threads.iter().any(|thread| named_so(thread)) {
            return Ok(stored(&threads, named.to_string()));
        }
        look(&self.home, &self.context, named_so, |looked| {
            threads.push(looked.session.session_id.0.to_string());
        })?;
        Ok(stored(&threads, named.to_string()))
    }

    fn looked(&self, thread: &str) -> anyhow::Result<Option<Looked>> {
        let mut found = None;
        look(
            &self.home,
            &self.context,
            |of| of == thread,
            |looked| found = Some(looked),
        )?;
        Ok(found)
    }

    fn record_file(&self, chat: &str) -> anyhow::Result<PathBuf> {
        link_connection_contract::check_chat(chat)?;
        let id = chat.split_once(':').map_or(chat, |(_, id)| id);
        Ok(self.created.join(format!("{id}.json")))
    }

    /// The chats made here, by ID.
    fn created(&self) -> anyhow::Result<std::collections::BTreeMap<String, Created>> {
        let mut made = std::collections::BTreeMap::new();
        let reading = || format!("reading {}", self.created.display());
        let entries = match std::fs::read_dir(&self.created) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(made),
            Err(err) => return Err(err).with_context(reading),
        };
        for entry in entries {
            let path = entry.with_context(reading)?.path();
            let Some(id) = (path.file_name().and_then(|name| name.to_str()))
                .and_then(|name| name.strip_suffix(".json"))
                .map(|id| format!("{}:{id}", link_connection_contract::CHAT))
                .filter(|id| is_chat(id))
            else {
                continue;
            };
            let read = link_files::saved::read_optional::<Created>(&path);
            match read {
                Ok(Some(created)) => {
                    made.insert(id, created);
                }
                // Gone since it was listed.
                Ok(None) => {}
                Err(err) => crate::warned(
                    link_format::sentence!("A chat was left out of the list."),
                    &format!("{}: {err:#}", path.display()),
                ),
            }
        }
        Ok(made)
    }
}

/// Chat `id`'s record, as the remote API's chat.
fn record(id: &str, created: &Created) -> Value {
    let mut chat = json!({"id": id, "made": created.made});
    if let Some(title) = &created.title {
        chat["title"] = title.as_str().into();
    }
    chat
}

/// `text`'s words, one space apart, cut at `most` characters.
fn words(text: &str, most: usize) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    link_format::clean(&words).chars().take(most).collect()
}

/// A carried conversation's title, as a chat's.
fn title_of(title: &str) -> Option<String> {
    Some(words(title, TITLE_MAX)).filter(|title| !title.is_empty())
}

/// What the owner and the agent said, in order: each message's words, and
/// whether the owner's. Thinking and tool calls are never among them.
fn messages(updates: &[SessionUpdate]) -> Vec<(bool, String)> {
    let mut said: Vec<(bool, String)> = Vec::new();
    let mut last_id = None;
    for update in updates {
        let (user, chunk) = match update {
            SessionUpdate::UserMessageChunk(chunk) => (true, chunk),
            SessionUpdate::AgentMessageChunk(chunk) => (false, chunk),
            _ => continue,
        };
        let ContentBlock::Text(text) = &chunk.content else {
            continue;
        };
        if text.text.is_empty() {
            continue;
        }
        let id = chunk.message_id.as_ref().map(|id| id.0.to_string());
        // The blocks of one prompt are numbered after its ID.
        let group = |id: &Option<String>| {
            id.as_ref().map(|id| match id.strip_prefix("portable-") {
                Some(rest) => rest.rsplit_once('-').map_or(rest, |(of, _)| of).to_string(),
                None => id.clone(),
            })
        };
        match said.last_mut() {
            Some((by, words)) if *by == user && (!user || group(&id) == group(&last_id)) => {
                if id != last_id {
                    words.push_str("\n\n");
                }
                words.push_str(&text.text);
            }
            _ => said.push((user, text.text.clone())),
        }
        last_id = id;
    }
    said
}
