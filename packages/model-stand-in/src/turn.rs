//! A request's turn, read in any of the formats the stand-in speaks:
//! the owner's last message, whether a tool's result came after it, the
//! tools offered, and what the owner said before.

use serde_json::{Value, json};

/// What a request asks, whatever its format.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// The owner's turn: their last message, with the messages of theirs
    /// right before it (a harness may split a question from its context).
    pub text: String,
    /// Whether a tool's result came after the owner's turn.
    pub answered: bool,
    /// The text of each tool's result after the owner's turn, in order.
    pub results: Vec<String>,
    /// The tools offered, by name.
    pub tools: Vec<String>,
    /// Every message of the owner's in the conversation, oldest first.
    pub said: Vec<String>,
    /// What the request's instructions say: its system prompt.
    pub instructions: String,
    /// The text of the conversation's last tool result, wherever it came.
    pub latest: Option<String>,
    /// Whether the request tells the model to call no tool: its
    /// `tool_choice` is `none`, or its last message says no tool can be
    /// called now, as Link's last round of a turn does.
    pub none: bool,
}

/// The turn `body` asks, sent to `path`: Responses' (`/responses`),
/// Anthropic's Messages (`/messages`), or Chat Completions' and Ollama's
/// (anything else).
pub fn read(path: &str, body: &Value) -> Turn {
    if path.ends_with("/responses") {
        let items = match &body["input"] {
            Value::String(text) => vec![json!({"role": "user", "content": text})],
            Value::Array(items) => items.clone(),
            _ => Vec::new(),
        };
        let asked = items.iter().rposition(owner);
        let from = asked.map_or(0, |i| i + 1);
        let results: Vec<String> = items[from..]
            .iter()
            .filter(|m| m["type"] == "function_call_output")
            .map(|m| text_of(&m["output"]))
            .collect();
        return Turn {
            text: turn_text(&items, asked),
            answered: !results.is_empty(),
            results,
            tools: names(&body["tools"], |t| {
                s(&t["name"]).or_else(|| s(&t["function"]["name"]))
            }),
            said: said(&items),
            instructions: [text_of(&body["instructions"]), system(&items)].join("\n"),
            latest: (items.iter())
                .rfind(|m| m["type"] == "function_call_output")
                .map(|m| text_of(&m["output"])),
            none: none(body, items.last()),
        };
    }
    let empty = Vec::new();
    let messages = body["messages"].as_array().unwrap_or(&empty);
    if path.ends_with("/messages") {
        let (mut asked, mut answered) = (None, Vec::new());
        for (i, m) in messages.iter().enumerate() {
            if owner(m) {
                asked = Some(i);
                answered.clear();
            } else if results(m) && asked.is_some() {
                let parts = m["content"].as_array().into_iter().flatten();
                answered.extend(
                    parts
                        .filter(|p| p["type"] == "tool_result")
                        .map(|p| text_of(&p["content"])),
                );
            }
        }
        return Turn {
            text: turn_text(messages, asked),
            answered: !answered.is_empty(),
            results: answered,
            tools: names(&body["tools"], |t| s(&t["name"])),
            said: said(messages),
            instructions: [text_of(&body["system"]), system(messages)].join("\n"),
            latest: (messages.iter())
                .flat_map(|m| m["content"].as_array().into_iter().flatten())
                .rfind(|p| p["type"] == "tool_result")
                .map(|p| text_of(&p["content"])),
            none: none(body, messages.last()),
        };
    }
    let asked = messages.iter().rposition(owner);
    let from = asked.map_or(0, |i| i + 1);
    let results: Vec<String> = messages[from..]
        .iter()
        .filter(|m| m["role"] == "tool")
        .map(|m| text_of(&m["content"]))
        .collect();
    Turn {
        text: turn_text(messages, asked),
        answered: !results.is_empty(),
        results,
        tools: names(&body["tools"], |t| {
            s(&t["function"]["name"]).or_else(|| s(&t["name"]))
        }),
        said: said(messages),
        instructions: system(messages),
        latest: (messages.iter())
            .rfind(|m| m["role"] == "tool")
            .map(|m| text_of(&m["content"])),
        none: none(body, messages.last()),
    }
}

/// What a message telling the model it may call nothing says.
pub const NO_CALLS: &str = "no tool can be called now";

/// Whether `body` tells the model to call no tool: `"none"`, or
/// Anthropic's `{"type": "none"}`, or its `last` message saying so.
fn none(body: &Value, last: Option<&Value>) -> bool {
    let told = last.is_some_and(|m| text_of(&m["content"]).contains(NO_CALLS));
    told || body["tool_choice"] == "none" || body["tool_choice"]["type"] == "none"
}

/// The text of a message's content: a string, or its parts' text.
pub fn text_of(content: &Value) -> String {
    match content {
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p.is_object())
            .map(|p| match p["text"].as_str() {
                Some(text) if !text.is_empty() => text.to_string(),
                _ => text_of(&p["content"]),
            })
            .collect::<Vec<_>>()
            .join(" "),
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

fn results(message: &Value) -> bool {
    message["content"]
        .as_array()
        .is_some_and(|parts| parts.iter().any(|p| p["type"] == "tool_result"))
}

fn owner(message: &Value) -> bool {
    message["role"] == "user" && !results(message)
}

/// The text of the instructions among `messages`: a system's or a
/// developer's.
fn system(messages: &[Value]) -> String {
    messages
        .iter()
        .filter(|m| m["role"] == "system" || m["role"] == "developer")
        .map(|m| text_of(&m["content"]))
        .collect::<Vec<_>>()
        .join("\n")
}

fn said(messages: &[Value]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| owner(m))
        .map(|m| text_of(&m["content"]))
        .collect()
}

/// The owner's consecutive messages ending at `asked`, read together and
/// stopping at the turn before, so an earlier turn's words never count.
fn turn_text(messages: &[Value], asked: Option<usize>) -> String {
    let Some(last) = asked else {
        return String::new();
    };
    let first = messages[..last]
        .iter()
        .rposition(|message| !owner(message))
        .map_or(0, |before| before + 1);
    messages[first..=last]
        .iter()
        .map(|message| text_of(&message["content"]))
        .collect::<Vec<_>>()
        .join(" ")
}

fn names(tools: &Value, of: impl Fn(&Value) -> Option<String>) -> Vec<String> {
    tools
        .as_array()
        .map(|t| t.iter().filter_map(&of).filter(|n| !n.is_empty()).collect())
        .unwrap_or_default()
}

fn s(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}
