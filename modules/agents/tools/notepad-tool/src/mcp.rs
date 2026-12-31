//! Link Notepad as an MCP server: a JSON-RPC message a line, each way.
//! Its one tool, `remember`, adds a note to the agent's notes, changes
//! one or forgets one ([`crate::notes`]), which its prompt holds from its
//! next message on.

use std::io::{BufRead, Read, Write};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::notes::Notes;

/// The MCP versions it speaks, the newest first.
const VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Its one call, which writes the agent's notes and nothing else.
pub const REMEMBER: &str = "remember";

/// The most one message may be, in bytes: a note is a line, and a call
/// carries little else.
const MESSAGE_MAX: u64 = 1 << 20;

/// How it serves: the agent's notes, and whether its harness is sent
/// messages from others (`--from-others`): then `remember` writes only in
/// a conversation of the owner's ([`owners`]).
#[derive(Clone, Debug)]
pub struct Options {
    pub notes: Notes,
    pub from: bool,
}

/// Answers each MCP message on `input` on `output`, until `input` ends.
pub fn session(options: &Options, mut input: impl BufRead, mut output: impl Write) -> Result<()> {
    loop {
        let mut read = Vec::new();
        (&mut input)
            .take(MESSAGE_MAX + 1)
            .read_until(b'\n', &mut read)
            .context("reading a message")?;
        if read.is_empty() {
            return Ok(());
        }
        anyhow::ensure!(
            read.len() as u64 <= MESSAGE_MAX,
            "a message past {MESSAGE_MAX} bytes: the session is ended"
        );
        let line = String::from_utf8(read).context("a message that isn't text")?;
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = answer(options, line) {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
}

/// Whether a call made in the conversation `meta` names (its `_meta`'s
/// `link.local/thread`), answering a message of the standing it names
/// (`link.local/standing`), may write the agent's notes: only one of the
/// owner's, answering the owner. Never a teammate's (`agent-<id>`), a
/// team's (`team-<id>`), a subagent's (`task-<id>`, which can't show its
/// parent was the owner's) or a stranger's (named as its sender,
/// `webhook:<name>`), never a firing a member or a stranger set off, such
/// as a schedule a teammate's message made, and never a call that names
/// no conversation or no standing: the harness names both, so one that
/// doesn't isn't taken for the owner's.
fn owners(meta: Option<&Value>) -> Result<()> {
    use link_connection_contract::access::{STANDING_META, Standing, THREAD_META};
    let thread = meta
        .and_then(|meta| meta.get(THREAD_META))
        .and_then(Value::as_str)
        .filter(|thread| !thread.is_empty());
    let standing = meta
        .and_then(|meta| meta.get(STANDING_META))
        .and_then(|standing| serde_json::from_value::<Standing>(standing.clone()).ok());
    let others = !thread.is_some_and(link_connection_contract::access::is_owners_thread)
        || standing != Some(Standing::Owner);
    anyhow::ensure!(
        !others,
        "remembering is the owner's alone, and this conversation isn't the owner's (a \
         teammate's, a team's, a subagent's or a stranger's, one set off by them, or one the \
         call doesn't name, as some harnesses never do): nothing was noted, and it won't be \
         here. The owner can add the note themselves to memory/notes.md in the agent's \
         own folder"
    );
    Ok(())
}

/// The reply to message `line`: `None` for a notification, or a reply the
/// client sent to a request of ours (it sends none: we ask nothing).
pub fn answer(options: &Options, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "not JSON".into()));
    };
    if !message.is_object() {
        return Some(error(Value::Null, -32600, "not a JSON-RPC message".into()));
    }
    let method = message.get("method").and_then(Value::as_str)?;
    let id = message.get("id")?.clone();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS
                .iter()
                .find(|v| Some(**v) == asked)
                .unwrap_or(&VERSIONS[0]);
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "link-notepad", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => match offered(options.notes.most) {
            Ok(tools) => result(id, json!({"tools": tools})),
            Err(why) => error(id, -32603, format!("{why:#}")),
        },
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if name != REMEMBER {
                return Some(error(id, -32602, format!("no tool {name:?}")));
            }
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let meta = params.get("_meta");
            // Its arguments, refused by their declaration before its handler.
            let outcome = crate::cli::check_call(name, &arguments)
                .map_err(anyhow::Error::from)
                .and_then(|()| match options.from {
                    true => owners(meta),
                    false => Ok(()),
                })
                .and_then(|()| remember(&options.notes, &arguments, meta));
            result(
                id,
                match outcome {
                    Ok(value) => json!({
                        "content": [{"type": "text", "text": value.to_string()}],
                        "structuredContent": value,
                    }),
                    Err(err) => json!({
                        "content": [{"type": "text", "text": format!("{err:#}")}],
                        "isError": true,
                    }),
                },
            )
        }
        other => error(id, -32601, format!("no method {other:?}")),
    })
}

/// `remember`'s call, made in the conversation `meta` names, which the
/// note says it was saved in.
fn remember(notes: &Notes, arguments: &Value, meta: Option<&Value>) -> Result<Value> {
    let text = |key: &str| match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => anyhow::bail!("'{key}' is text"),
    };
    let note = text("note")?.unwrap_or_default();
    let thread = meta
        .and_then(|meta| meta.get(link_connection_contract::access::THREAD_META))
        .and_then(Value::as_str);
    Ok(serde_json::to_value(notes.remember_from(
        note,
        text("replaces")?,
        thread,
    )?)?)
}

/// The tools, as `tools/list` gives them, from `actions.toml`: the notes'
/// most filled in. Not the notes' path: the notes reach the model in its
/// instructions, never as a file it reads.
fn offered(most: u64) -> Result<Value> {
    use link_actions::tools::{Fill, Fills};
    let fills = Fills {
        values: [("most", Fill::Text(most.to_string()))].into(),
        conditions: Default::default(),
    };
    link_actions::tools::offer(link_notepad_tool_contract::TOOLS, &fills)
}

fn result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `remember` is offered with the most the notes hold, never their
    /// path, as a call that changes them.
    #[test]
    fn remember_is_offered_with_the_notes_most() {
        let tools = offered(4096).unwrap();
        let tools = tools.as_array().unwrap();
        assert_eq!(tools.len(), 1);
        let said = tools[0]["description"].as_str().unwrap();
        assert!(
            said.contains("4096 bytes") && !said.contains("notes.md"),
            "{said}"
        );
        assert_eq!(tools[0]["name"], REMEMBER);
        assert_eq!(tools[0]["annotations"]["destructiveHint"], true);
    }
}
