//! Lossless native record envelopes beside a portable readable projection.
//! Each adapter owns its native format and chooses what it can expose.

use link_agent_state_protocol::acp::schema::v1::{
    ContentBlock, ContentChunk, SessionUpdate, TextContent,
};
use link_agent_state_protocol::forms::{COMMAND_META, COMMAND_RAN, Session};
use link_agent_state_protocol::{Kind, methods::NotTaken};
use serde_json::{Value, json};

/// Preserve the raw record and stable native correlation without promoting
/// system records, compaction metadata or vendor extensions into instructions.
pub fn original(adapter: &str, session: &str, record: &str, raw: Value) -> SessionUpdate {
    let chunk = serde_json::from_value(json!({"content":{"type":"text","text":""},
        "_meta":{"link":{"nativeRecord":raw,"source":{
            "adapter":adapter,"session":session,"record":record}}}}))
    .expect("native record metadata");
    SessionUpdate::AgentThoughtChunk(chunk)
}

/// The records of a native JSONL file, those that can be read.
#[derive(Debug, Default)]
pub struct Records {
    /// Each whole record, by its place in the file.
    pub whole: Vec<(usize, Value)>,
    /// How many can't be read, such as one cut off as it was written.
    pub unread: usize,
}

impl Records {
    /// The first record, where a file says what it is: none when that one
    /// can't be read.
    pub fn header(&self) -> Option<&Value> {
        self.whole
            .first()
            .filter(|(at, _)| *at == 0)
            .map(|(_, first)| first)
    }
}

/// The records of `raw`, a line each.
pub fn records(raw: &[u8]) -> Records {
    let mut records = Records::default();
    let lines = raw.split(|byte| *byte == b'\n');
    let lines = lines.filter(|line| !line.trim_ascii().is_empty());
    for (at, line) in lines.enumerate() {
        match serde_json::from_slice::<Value>(line) {
            Ok(record) => records.whole.push((at, record)),
            // The caller names how many.
            Err(_) => records.unread += 1,
        }
    }
    records
}

/// `read` of what `what` names, or none and why in `omissions`: what one
/// harness can't read never keeps the agent from leaving it.
pub fn or_left<T>(
    read: anyhow::Result<T>,
    kind: Kind,
    what: impl std::fmt::Display,
    omissions: &mut Vec<NotTaken>,
) -> Option<T> {
    match read {
        Ok(read) => Some(read),
        Err(err) => {
            omissions.push(NotTaken {
                kind,
                reason: format!("{what} stays where it is, as it can't be read: {err:#}"),
            });
            None
        }
    }
}

/// Names in `omissions` the `unread` records of the conversation `what`
/// names, if any.
pub fn left_records(what: impl std::fmt::Display, unread: usize, omissions: &mut Vec<NotTaken>) {
    if unread > 0 {
        omissions.push(NotTaken {
            kind: Kind::Sessions,
            reason: format!(
                "{what} comes without {unread} of its records, which can't be read whole and \
                 stay where they are"
            ),
        });
    }
}

/// The names of a harness's conversations taken so far, and what each says,
/// by its SHA-256: a harness may keep a conversation in two places.
#[derive(Default)]
pub struct Once(std::collections::BTreeMap<String, [u8; 32]>);

impl Once {
    /// Whether `session` is the first of its name. One that says something
    /// else under a name already taken is named in `omissions`, and never
    /// stops the rest.
    pub fn is_first(&mut self, session: &Session, omissions: &mut Vec<NotTaken>) -> bool {
        use std::collections::btree_map::Entry;
        let id = session.session_id.0.to_string();
        let says = serde_json::to_vec(&session.updates).expect("a conversation is JSON");
        let says = link_digest::sha256_bytes(&says);
        match self.0.entry(id) {
            Entry::Vacant(first) => {
                first.insert(says);
                return true;
            }
            Entry::Occupied(taken) if *taken.get() != says => omissions.push(NotTaken {
                kind: Kind::Sessions,
                reason: format!(
                    "A second conversation named {}, which says something else, stays where \
                     it is",
                    taken.key()
                ),
            }),
            Entry::Occupied(_) => {}
        }
        false
    }
}

/// `sessions` with each name once ([`Once`]), the first's.
pub fn once(mut sessions: Vec<Session>, omissions: &mut Vec<NotTaken>) -> Vec<Session> {
    let mut once = Once::default();
    sessions.retain(|session| once.is_first(session, omissions));
    sessions
}

/// The updates of the conversation a chat's `updates` are on now, by their
/// index: what a harness that has none of it is given. What was said before
/// a `/chat:reset` that ran isn't among them.
pub fn current(updates: &[SessionUpdate]) -> Vec<usize> {
    use link_store_contract::store::conversations::{self, Line};
    conversations::current(updates.iter().map(|update| match update {
        SessionUpdate::UserMessageChunk(ContentChunk {
            content: ContentBlock::Text(text),
            meta,
            ..
        }) => {
            let command = meta.as_ref().and_then(|meta| meta.get(COMMAND_META));
            Line {
                ran: command.is_some_and(|said| *said == COMMAND_RAN),
                owner: false,
                text: &text.text,
            }
        }
        _ => Line::default(),
    }))
}

pub fn text(user: bool, text: &str, record: &str) -> SessionUpdate {
    let mut chunk = ContentChunk::new(ContentBlock::Text(TextContent::new(text)));
    chunk.message_id = Some(record.to_string().into());
    if user {
        SessionUpdate::UserMessageChunk(chunk)
    } else {
        SessionUpdate::AgentMessageChunk(chunk)
    }
}

/// Text blocks shared by native message formats. Non-text blocks remain in
/// `original`; an adapter separately projects supported tools and media.
pub fn text_content(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_string();
    }
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| {
            matches!(
                part["type"].as_str(),
                Some("text" | "input_text" | "output_text")
            )
            .then(|| part["text"].as_str())
            .flatten()
        })
        .collect::<Vec<_>>()
        .join("")
}

pub fn source(update: &SessionUpdate) -> Option<(crate::store::context::Source, &Value)> {
    let SessionUpdate::AgentThoughtChunk(chunk) = update else {
        return None;
    };
    let link = chunk.meta.as_ref()?.get("link")?;
    let source = serde_json::from_value(link.get("source")?.clone()).ok()?;
    Some((source, link.get("nativeRecord")?))
}
