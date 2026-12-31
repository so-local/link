//! Symbols found by name (`workspace/symbol`), for a definition or
//! references call that names a symbol rather than a place.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use anyhow::bail;
use serde_json::{Value, json};

use crate::limits::limits;
use crate::lsp::{self, Lsp, capped};
use crate::places::{Texts, chars_of};

/// A symbol found: the server that knows it, its file's URI and the
/// position of its name.
pub(crate) type Found = (Arc<Lsp>, String, Value);

/// Every symbol of one name.
pub(crate) struct Named {
    /// The first `listed-max` of them.
    pub found: Vec<Found>,
    /// How many more there are.
    pub more: usize,
    /// Whether each server had settled, and there was time for them all.
    pub complete: bool,
}

/// Every symbol named `symbol`, asked of `lsps` (`workspace/symbol`); none
/// is an error naming close ones.
pub(crate) fn named(
    texts: &mut Texts,
    lsps: &[Arc<Lsp>],
    symbol: &str,
    deadline: Instant,
) -> anyhow::Result<Named> {
    let mut close = Vec::new();
    // Each as its server gave it, once: a server may name any number, so
    // no file is read for one past the most listed.
    let mut given: HashSet<(String, String)> = HashSet::new();
    let mut first: Vec<Found> = Vec::new();
    let mut complete = true;
    for lsp in lsps {
        complete &= lsp.settle(None, limits().settle_by(deadline));
        let found = lsp.request("workspace/symbol", json!({"query": symbol}), deadline)?;
        for item in found.as_array().into_iter().flatten() {
            if Instant::now() >= deadline {
                complete = false;
                break;
            }
            let name = item.get("name").and_then(Value::as_str).unwrap_or("");
            let (Some(uri), Some(start)) = (
                item.pointer("/location/uri").and_then(Value::as_str),
                item.pointer("/location/range/start"),
            ) else {
                continue;
            };
            if name != symbol {
                if close.len() < limits().close_names_max {
                    let name = capped(name, limits().line_max);
                    if !close.contains(&name) {
                        close.push(name);
                    }
                }
                continue;
            }
            if given.insert((uri.to_string(), start.to_string()))
                && first.len() < limits().listed_max
            {
                first.push((lsp.clone(), uri.to_string(), start.clone()));
            }
        }
    }
    let more = given.len() - first.len();
    let mut named: Vec<Found> = Vec::new();
    for (lsp, uri, start) in first {
        // Past the time, where its declaration starts is where it is.
        let position = match Instant::now() < deadline {
            true => name_at(texts, &uri, &start, symbol).unwrap_or(start),
            false => {
                complete = false;
                start
            }
        };
        if !named.iter().any(|(_, u, p)| *u == uri && *p == position) {
            named.push((lsp, uri, position));
        }
    }
    if !named.is_empty() {
        return Ok(Named {
            found: named,
            more,
            complete,
        });
    }
    match close.is_empty() {
        true => bail!("no symbol named {symbol} found"),
        false => bail!(
            "no symbol named {symbol} found; close ones:\n{}",
            lsp::server_said(&close.join(", "))
        ),
    }
}

/// The position of `name` itself, at or after `start` in `uri`'s file
/// (a declaration's range starts at its keyword): only in the files
/// folder.
fn name_at(texts: &mut Texts, uri: &str, start: &Value, name: &str) -> Option<Value> {
    let path = lsp::path_of(uri)?;
    let text = texts.of(&path)?;
    let first = start.get("line")?.as_u64()? as usize;
    let character = start.get("character")?.as_u64()?;
    for (n, row) in text
        .lines()
        .enumerate()
        .skip(first)
        .take(limits().name_lines)
    {
        let from = match n == first {
            true => chars_of(row, character) as usize,
            false => 0,
        };
        let from_byte = row.char_indices().nth(from).map_or(row.len(), |(i, _)| i);
        let mut search = from_byte;
        while let Some(at) = row[search..].find(name) {
            let byte = search + at;
            let before = row[..byte].chars().next_back();
            let after = row[byte + name.len()..].chars().next();
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            if !word(before) && !word(after) {
                let units: usize = row[..byte].chars().map(char::len_utf16).sum();
                return Some(json!({"line": n, "character": units}));
            }
            search = byte + name.len();
        }
    }
    None
}
