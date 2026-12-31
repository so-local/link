//! A stand-in for Anthropic's prompt cache: what it reads and writes of
//! each request's body, as its documentation describes it, so a test or
//! a benchmark measures the tokens a change costs without asking a model.
//!
//! A body is read in positions, in the order the provider reads it: each
//! tool, the system prompt's blocks, then each message's blocks, a run of
//! calls one position and a run of results another. A block marked with
//! `cache_control` is a cache point, kept for its `ttl` (five minutes
//! unless it names an hour). Each point looks back at most
//! [`LOOKBACK`] positions for the longest prefix an earlier request
//! cached at the same lifetime, and the request reads that; each point
//! past it writes what's new up to it. A change to `tool_choice` or to
//! how the model thinks changes every message's prefix, so the messages
//! are written again while the tools and the system prompt are read.
//! Tokens are about four bytes each.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use serde_json::Value;

use crate::chat::Tokens;

/// How many positions a cache point looks back for an earlier entry.
pub const LOOKBACK: usize = 20;

/// The lifetime a mark that names none is kept for.
const UNASKED: &str = "5m";

/// What the cache holds: each prefix cached, by its hash and lifetime,
/// with when it ends.
#[derive(Debug, Default)]
pub struct Held {
    entries: BTreeMap<(u64, String), Duration>,
}

/// One position of a body: its prefix's hash, its tokens so far, and the
/// lifetime it's marked for, where it's a cache point.
struct Position {
    hash: u64,
    tokens: u64,
    mark: Option<String>,
}

impl Held {
    /// What the cache reads and writes of `body`, an Anthropic Messages
    /// body, sent `at` its clock's time: the prompt's tokens in their
    /// buckets, the answer left out.
    pub fn ask(&mut self, body: &Value, at: Duration) -> Tokens {
        let positions = positions(body);
        let total = positions.last().map_or(0, |p| p.tokens);
        let live = |entries: &BTreeMap<(u64, String), Duration>, p: &Position, lasts: &str| {
            entries
                .get(&(p.hash, lasts.to_string()))
                .is_some_and(|ends| *ends > at)
        };
        // The furthest prefix any point finds within its lookback.
        let mut read: Option<(usize, String)> = None;
        for (i, point) in positions.iter().enumerate() {
            let Some(lasts) = &point.mark else { continue };
            let from = i.saturating_sub(LOOKBACK - 1);
            let found = (from..=i)
                .rev()
                .find(|j| live(&self.entries, &positions[*j], lasts));
            if let Some(j) = found
                && read.as_ref().is_none_or(|(at, _)| j > *at)
            {
                read = Some((j, lasts.clone()));
            }
        }
        let read_tokens = read.as_ref().map_or(0, |(j, _)| positions[*j].tokens);
        let mut written: BTreeMap<String, u64> = BTreeMap::new();
        let mut covered = read_tokens;
        for (i, point) in positions.iter().enumerate() {
            let Some(lasts) = &point.mark else { continue };
            let ends = at + crate::caching::duration(lasts).unwrap_or_default();
            if read.as_ref().is_some_and(|(j, _)| i <= *j) {
                // Read, or before what was: its entry lives on.
                if live(&self.entries, point, lasts) {
                    self.entries.insert((point.hash, lasts.clone()), ends);
                }
                continue;
            }
            *written.entry(lasts.clone()).or_default() += point.tokens.saturating_sub(covered);
            covered = covered.max(point.tokens);
            self.entries.insert((point.hash, lasts.clone()), ends);
        }
        if let Some((j, lasts)) = &read {
            let ends = at + crate::caching::duration(lasts).unwrap_or_default();
            self.entries
                .insert((positions[*j].hash, lasts.clone()), ends);
        }
        let wrote: u64 = written.values().sum();
        written.retain(|_, n| *n > 0);
        Tokens {
            uncached: Some(total - read_tokens - wrote),
            cache_read: Some(read_tokens),
            cache_write: written,
            ..Tokens::default()
        }
    }
}

/// `body`'s positions, in the order the provider reads them.
fn positions(body: &Value) -> Vec<Position> {
    let mut hasher = DefaultHasher::new();
    let mut bytes = 0u64;
    let mut all = Vec::new();
    let mut add = |block: &Value, hasher: &mut DefaultHasher, run: Option<&'static str>| {
        let mark = block.get("cache_control");
        let mut text = String::new();
        canonical(block, Some("cache_control"), &mut text);
        text.hash(hasher);
        bytes += text.len() as u64;
        let mark = mark.map(|m| m["ttl"].as_str().unwrap_or(UNASKED).to_string());
        let position = Position {
            hash: hasher.finish(),
            tokens: bytes.div_ceil(4),
            mark,
        };
        // A block of a run of calls, or of results, joins the position
        // before it, its mark its own.
        match (run, all.last_mut()) {
            (Some(_), Some((last_run, last))) if *last_run == run => {
                let last: &mut Position = last;
                last.hash = position.hash;
                last.tokens = position.tokens;
                last.mark = position.mark.or(last.mark.take());
            }
            _ => all.push((run, position)),
        }
    };
    for tool in body["tools"].as_array().into_iter().flatten() {
        add(tool, &mut hasher, None);
    }
    match &body["system"] {
        Value::Array(blocks) => blocks.iter().for_each(|b| add(b, &mut hasher, None)),
        Value::String(text) => add(&Value::String(text.clone()), &mut hasher, None),
        _ => {}
    }
    // What changes every message's prefix and nothing before them.
    let messages_by = [
        &body["tool_choice"],
        &body["thinking"],
        &body["output_config"],
    ];
    let mut by = String::new();
    canonical(
        &Value::Array(messages_by.into_iter().cloned().collect()),
        None,
        &mut by,
    );
    by.hash(&mut hasher);
    for message in body["messages"].as_array().into_iter().flatten() {
        message["role"].to_string().hash(&mut hasher);
        for block in message["content"].as_array().into_iter().flatten() {
            let run = match block["type"].as_str() {
                Some("tool_use") => Some("tool_use"),
                Some("tool_result") => Some("tool_result"),
                _ => None,
            };
            add(block, &mut hasher, run);
        }
    }
    all.into_iter().map(|(_, position)| position).collect()
}

/// Writes `value` with every object's keys in order, leaving out a key
/// `skip` at its top, so a block hashes alike whatever order its keys were
/// built in and whether or not it carries a cache point.
fn canonical(value: &Value, skip: Option<&str>, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().filter(|k| Some(k.as_str()) != skip).collect();
            keys.sort();
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                canonical(&map[key], None, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(item, None, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(words: &str, mark: Option<&str>) -> Value {
        let mut block = json!({"type": "text", "text": words});
        if let Some(ttl) = mark {
            block["cache_control"] = json!({"type": "ephemeral", "ttl": ttl});
        }
        block
    }

    /// A body of a system prompt and `messages`, each a block, the system
    /// and the last marked for `ttl`.
    fn body(messages: &[&str], ttl: &str) -> Value {
        let last = messages.len() - 1;
        let messages: Vec<Value> = messages
            .iter()
            .enumerate()
            .map(|(i, said)| {
                let role = if i % 2 == 0 { "user" } else { "assistant" };
                json!({"role": role, "content": [text(said, (i == last).then_some(ttl))]})
            })
            .collect();
        json!({"system": [text(&"Be brief. ".repeat(100), Some(ttl))], "messages": messages})
    }

    #[test]
    fn a_block_is_the_same_position_whatever_its_keys_order_or_mark() {
        let mut marked = serde_json::Map::new();
        marked.insert(
            "cache_control".into(),
            json!({"type": "ephemeral", "ttl": "1h"}),
        );
        marked.insert("type".into(), json!("text"));
        marked.insert("text".into(), json!("hello"));
        let plain = json!({"text": "hello", "type": "text"});
        let (mut a, mut b) = (String::new(), String::new());
        canonical(&Value::Object(marked), Some("cache_control"), &mut a);
        canonical(&plain, Some("cache_control"), &mut b);
        assert_eq!(a, b);
        assert_eq!(a, r#"{"text":"hello","type":"text"}"#);
    }

    #[test]
    fn a_request_reads_what_the_last_wrote_and_writes_only_whats_new() {
        let mut held = Held::default();
        let first = held.ask(&body(&["hello there"], "1h"), Duration::ZERO);
        assert_eq!(first.cache_read, Some(0));
        let wrote = first.cache_write["1h"];
        let second = held.ask(
            &body(&["hello there", "hi", "and now?"], "1h"),
            Duration::from_secs(60),
        );
        assert_eq!(second.cache_read, Some(wrote));
        assert!(second.cache_write["1h"] < wrote / 10, "{second:?}");
        assert_eq!(second.uncached, Some(0));
    }

    #[test]
    fn a_cache_ends_with_its_lifetime_and_another_lifetime_writes_it_all_again() {
        let mut held = Held::default();
        let said = ["hello there"];
        held.ask(&body(&said, "5m"), Duration::ZERO);
        let late = held.ask(&body(&said, "5m"), Duration::from_secs(301));
        assert_eq!(late.cache_read, Some(0), "it ended");
        let hour = held.ask(&body(&said, "1h"), Duration::from_secs(302));
        assert_eq!(
            hour.cache_read,
            Some(0),
            "a five-minute entry isn't the hour's"
        );
        assert!(hour.cache_write["1h"] > 0);
    }

    #[test]
    fn a_change_to_tool_choice_writes_the_messages_again_and_reads_the_system() {
        let mut held = Held::default();
        let said = ["hello there", "hi", "more"];
        let plain = body(&said, "5m");
        held.ask(&plain, Duration::ZERO);
        let mut none = plain.clone();
        none["tool_choice"] = json!({"type": "none"});
        let changed = held.ask(&none, Duration::from_secs(1));
        let system = positions(&plain)[0].tokens;
        assert_eq!(changed.cache_read, Some(system));
        assert!(changed.cache_write["5m"] > 0);
    }

    #[test]
    fn a_point_past_the_lookback_finds_nothing() {
        let mut held = Held::default();
        let few: Vec<String> = (0..3).map(|n| format!("said {n}")).collect();
        let few: Vec<&str> = few.iter().map(String::as_str).collect();
        held.ask(&body(&few, "5m"), Duration::ZERO);
        let many: Vec<String> = (0..3 + LOOKBACK).map(|n| format!("said {n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let far = held.ask(&body(&many, "5m"), Duration::from_secs(1));
        // Only the system prompt's own point is within reach of an entry.
        assert_eq!(far.cache_read, Some(positions(&body(&few, "5m"))[0].tokens));
    }

    #[test]
    fn a_round_of_many_calls_in_parallel_is_one_position_within_reach() {
        let mut held = Held::default();
        let asked = json!({"role": "user", "content": [text("look it all up", None)]});
        let first = json!({"system": [text(&"Be brief. ".repeat(100), Some("1h"))],
            "messages": [{"role": "user", "content": [text("look it all up", Some("1h"))]}]});
        let wrote = held.ask(&first, Duration::ZERO).cache_write["1h"];
        let calls: Vec<Value> = (0..2 * LOOKBACK)
            .map(|n| json!({"type": "tool_use", "id": format!("c{n}"), "name": "search", "input": {}}))
            .collect();
        let mut results: Vec<Value> = (0..2 * LOOKBACK)
            .map(|n| json!({"type": "tool_result", "tool_use_id": format!("c{n}"), "content": "found"}))
            .collect();
        if let Some(last) = results.last_mut() {
            last["cache_control"] = json!({"type": "ephemeral", "ttl": "1h"});
        }
        let round = json!({"system": [text(&"Be brief. ".repeat(100), Some("1h"))],
            "messages": [asked, {"role": "assistant", "content": calls},
                {"role": "user", "content": results}]});
        assert_eq!(
            positions(&round).len(),
            4,
            "the system, the message, the calls, the results"
        );
        let next = held.ask(&round, Duration::from_secs(1));
        assert_eq!(next.cache_read, Some(wrote), "{next:?}");
    }
}
