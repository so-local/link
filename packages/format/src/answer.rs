//! A JSON answer, as a person reads it: the answer another program gave
//! (an agent's action, a model's route) shown as blocks, each member by
//! its name, so only `--json` prints the JSON itself.

use serde_json::{Map, Value as Json};

use crate::{Align, Block, Column, Count, Fields, Foreign, List, Phrase, Section, Table, Value};
use crate::{Span, Verbatim, sentence};

/// The most items of a list of plain values shown in one field; a longer
/// one, such as an embedding's numbers, shows how many it holds.
const LISTED_MAX: usize = 16;

/// `answer` as blocks: an object's plain members as fields, its text of
/// more than one line, objects and lists of objects each under its name;
/// a list of flat objects as a table. Absent members (`null`) show
/// nothing. A tool's result (MCP's `content`, with its typed copy in
/// `structuredContent`) shows what it answered once: its typed copy, else
/// its text, never the envelope it came in.
pub fn blocks(answer: &Json) -> Vec<Block> {
    match answer {
        Json::Object(members) if let Some(said) = tool_result(members) => blocks(&said),
        Json::Object(members) => object(members),
        Json::Array(items) => items_of(items),
        Json::String(text) => vec![lines(text).into()],
        Json::Null => Vec::new(),
        other => vec![Verbatim::new().line(plain(other)).into()],
    }
}

/// What a tool's result (`members`) answered, when it is one: an object
/// of MCP's result members alone, its `content` a list of typed parts.
/// Its `structuredContent`, else the text of its text parts.
fn tool_result(members: &Map<String, Json>) -> Option<Json> {
    const MEMBERS: [&str; 4] = ["content", "structuredContent", "isError", "_meta"];
    let parts = members.get("content")?.as_array()?;
    if !members.keys().all(|name| MEMBERS.contains(&name.as_str()))
        || !parts
            .iter()
            .all(|part| part.get("type").is_some_and(Json::is_string))
    {
        return None;
    }
    if let Some(typed) = members.get("structuredContent").filter(|t| !t.is_null()) {
        return Some(typed.clone());
    }
    let text: Vec<&str> = parts
        .iter()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect();
    Some(Json::String(text.join("\n")))
}

fn object(members: &Map<String, Json>) -> Vec<Block> {
    let mut fields = Fields::new();
    let mut sections = Vec::new();
    // By name, whatever order the map keeps: serde_json keeps its
    // input's order only when a crate in the build turns on
    // `preserve_order`, so the order is decided here.
    let mut members: Vec<(&String, &Json)> = members.iter().collect();
    members.sort_by_key(|(name, _)| *name);
    for (name, member) in members {
        match member {
            Json::Null => {}
            Json::String(text) if text.contains('\n') => {
                sections.push(Section::new(label(name)).with(lines(text)).into());
            }
            Json::Object(inner) if !inner.is_empty() => {
                sections.push(within(name, object(inner)));
            }
            Json::Array(items) if !items.iter().all(flat) => {
                sections.push(within(name, items_of(items)));
            }
            _ => fields = fields.row(label(name), cell(member)),
        }
    }
    let mut blocks = Vec::new();
    if !fields.is_empty() {
        blocks.push(fields.into());
    }
    blocks.extend(sections);
    blocks
}

/// A list of objects, as a table when each is flat; else each by its
/// place, from 1.
fn items_of(items: &[Json]) -> Vec<Block> {
    if let Some(table) = table(items) {
        return vec![table.into()];
    }
    if items.iter().all(flat) {
        let list = items
            .iter()
            .fold(List::new(sentence!("None.")), |list, i| list.value(cell(i)));
        return vec![list.into()];
    }
    items
        .iter()
        .enumerate()
        .map(|(n, item)| within(&(n + 1).to_string(), blocks(item)))
        .collect()
}

/// Flat objects, one a row, a column for each member any of them has.
fn table(items: &[Json]) -> Option<Table> {
    let rows: Vec<&Map<String, Json>> = items.iter().map(Json::as_object).collect::<Option<_>>()?;
    let one_line = |v: &Json| flat(v) && v.as_str().is_none_or(|text| !text.contains('\n'));
    if rows.is_empty() || !rows.iter().all(|row| row.values().all(one_line)) {
        return None;
    }
    let mut names: Vec<&String> = Vec::new();
    for row in &rows {
        for name in row.keys() {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names.sort();
    let columns = names
        .iter()
        .map(|name| Column {
            header: words(name),
            align: match rows
                .iter()
                .all(|r| r.get(*name).is_none_or(Json::is_number))
            {
                true => Align::Right,
                false => Align::Left,
            },
        })
        .collect();
    let rows = rows
        .iter()
        .map(|row| {
            names
                .iter()
                .map(|name| row.get(*name).map_or(Value::Text(String::new()), cell))
                .collect()
        })
        .collect();
    Some(Table {
        columns,
        rows,
        empty: sentence!("None."),
    })
}

/// What a field or a cell holds: a plain value, or a list of them (or of
/// lists of them, such as an embedding's vectors).
fn flat(value: &Json) -> bool {
    match value {
        Json::Object(members) => members.is_empty(),
        Json::Array(items) => items
            .iter()
            .all(|i| !i.is_object() && (!i.is_array() || flat(i))),
        _ => true,
    }
}

fn within(name: &str, blocks: Vec<Block>) -> Block {
    blocks
        .into_iter()
        .fold(Section::new(label(name)), Section::with)
        .into()
}

/// A plain value as a field or a cell shows it: text as it came, cleaned.
fn cell(value: &Json) -> Value {
    match value {
        Json::String(text) => Foreign::new(text).into(),
        Json::Array(items) if items.is_empty() => Value::Text("none".into()),
        Json::Array(items) if items.len() > LISTED_MAX => {
            Count::new(items.len() as u64, "item", "items").into()
        }
        Json::Array(items) => Value::List(items.iter().map(cell).collect()),
        Json::Object(members) if members.is_empty() => Value::Text("none".into()),
        other => Value::Text(plain(other)),
    }
}

fn plain(value: &Json) -> String {
    match value {
        Json::Bool(true) => "yes".into(),
        Json::Bool(false) => "no".into(),
        Json::Null => String::new(),
        // In full, however small: never as `7e-6`.
        Json::Number(n) if n.is_f64() => n.as_f64().unwrap_or_default().to_string(),
        other => other.to_string(),
    }
}

/// Text of its own, a line at a time, as it came.
fn lines(text: &str) -> Verbatim {
    text.trim_end_matches('\n')
        .split('\n')
        .fold(Verbatim::new(), |lines, line| lines.line(line))
}

/// A member's name as a label: `base_url` is `Base url`.
fn label(name: &str) -> Phrase {
    Phrase(vec![Span::Value(Value::Text(words(name)))])
}

/// A member's name as words, cleaned: the other program chose it.
fn words(name: &str) -> String {
    let spaced = crate::clean(name).replace(['_', '-'], " ");
    let mut chars = spaced.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(answer: Json) -> String {
        blocks(&answer)
            .iter()
            .map(|b| crate::render::block(b, &crate::render::Ctx::plain()))
            .collect()
    }

    #[test]
    fn an_object_shows_its_members_by_name() {
        let said = shown(serde_json::json!({
            "ready": true, "loaded": ["qwen3:8b"], "base_url": "http://x", "gone": null,
        }));
        assert_eq!(
            said,
            "Base url  http://x\nLoaded    qwen3:8b\nReady     yes\n"
        );
    }

    #[test]
    fn nested_members_and_flat_lists_take_their_own_blocks() {
        let said = shown(serde_json::json!({
            "tokens": {"input": 3, "output": 4},
            "sent": [{"to": "owner", "id": "a1"}, {"to": "team", "id": "a2"}],
            "text": "one\ntwo",
        }));
        for part in [
            "Tokens", "Input", "Sent", "TO", "owner", "team", "Text", "one\n", "two\n",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(!said.contains('{'), "{said}");
    }

    #[test]
    fn a_small_number_is_written_in_full() {
        let said = shown(serde_json::json!({"rate": 7.5e-6, "half": 0.5}));
        assert_eq!(said, "Half  0.5\nRate  0.0000075\n");
    }

    #[test]
    fn a_long_list_shows_its_count() {
        let said = shown(serde_json::json!({"vectors": [vec![0.5; 40]]}));
        assert!(said.contains("40 items"), "{said}");
    }

    /// A tool's result, as `lnk agent cron list` gets its scheduler's,
    /// shows its typed copy once, never MCP's envelope or its JSON text.
    #[test]
    fn a_tool_result_shows_what_it_answered() {
        let said = shown(serde_json::json!({
            "content": [{"type": "text", "text": "{\"jobs\":[]}"}],
            "structuredContent": {"jobs": []},
        }));
        assert_eq!(said, "Jobs  none\n");
        let said = shown(serde_json::json!({
            "content": [{"type": "text", "text": "No background commands."}],
            "isError": false,
        }));
        assert_eq!(said.trim(), "No background commands.");
        // An object that only has a member named content is no tool's.
        let said = shown(serde_json::json!({"content": "plain", "size": 3}));
        assert!(said.contains("Content") && said.contains("Size"), "{said}");
    }

    #[test]
    fn text_from_elsewhere_is_cleaned() {
        let said = shown(serde_json::json!({"said": "a\u{1b}[31mred"}));
        assert!(!said.contains('\u{1b}'), "{said}");
    }

    /// A member's name is another program's words wherever it shows: as a
    /// column's head, a field's label and a section's heading.
    #[test]
    fn a_members_name_is_cleaned_wherever_it_shows() {
        let name = "si\x1b]0;x\x07ze\u{9b}2J\u{202e}";
        for answer in [
            serde_json::json!([{name: 1}, {name: 2}]),
            serde_json::json!({name: 1}),
            serde_json::json!({name: {"a": 1}}),
        ] {
            let said = shown(answer);
            assert!(said.to_lowercase().contains("si]0;xze2j"), "{said:?}");
            assert!(
                !said.contains(['\x1b', '\x07', '\u{9b}', '\u{202e}']),
                "{said:?}"
            );
        }
    }
}
