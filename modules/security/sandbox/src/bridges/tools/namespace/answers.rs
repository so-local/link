//! What a namespace says for its providers: their instructions, a
//! broadcast's answers joined into one, and what a held call answers.

use std::collections::BTreeMap;
use std::sync::Arc;

use link_sandbox_bridge::meta::STOPS_META;
use link_sandbox_client::namespace::Namespace;
use serde_json::{Value, json};

use super::{Peer, stopping};
use crate::bridges::asks::Stopped;

/// A broadcast's one answer: what each target answered, its typed copy
/// (`structuredContent`) else its text, under its kind, so the answer holds
/// no tool result inside another. Its text says each kind's text in turn.
pub(super) fn joined(results: Vec<(String, Value)>) -> Value {
    let mut content = Vec::new();
    let mut combined = serde_json::Map::new();
    let mut failed = false;
    for (kind, mut result) in results {
        failed |= result["isError"].as_bool().unwrap_or(false);
        let text = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|part| part["type"] == "text")
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        content.push(json!({"type": "text", "text": format!("{kind}:\n{text}")}));
        let said = match result.get_mut("structuredContent").map(Value::take) {
            Some(typed) if !typed.is_null() => typed,
            _ => json!(text),
        };
        combined.insert(kind, said);
    }
    json!({"content": content, "structuredContent": {"results": combined}, "isError": failed})
}

/// Each provider's instructions, under the kinds that reach it: a
/// provider's guidance names its own tools, which the namespace serves
/// under its actions. None when no provider gives any.
pub(super) fn instructions(
    namespace: &Namespace,
    peers: &BTreeMap<String, Arc<Peer>>,
) -> Option<String> {
    let mut kinds: BTreeMap<&str, std::collections::BTreeSet<&str>> = BTreeMap::new();
    for action in namespace.actions.values() {
        for (kind, target) in &action.targets {
            kinds.entry(&target.server).or_default().insert(kind);
        }
    }
    let parts: Vec<String> = peers
        .iter()
        .filter_map(|(server, peer)| {
            let text = peer.instructions.as_deref()?;
            let kinds: Vec<String> = kinds
                .get(server.as_str())
                .into_iter()
                .flatten()
                .map(|kind| format!("{kind:?}"))
                .collect();
            Some(format!(
                "With kind {}, from {server}, whose tools are this server's actions:\n{text}",
                kinds.join(" or ")
            ))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// What a call of several kinds answers where `kind` is refused for `why`,
/// after those of `results` were made: a held conversation is said in the
/// result, beside what they answered.
pub(super) fn held_after(
    mut results: Vec<(String, Value)>,
    kind: String,
    why: anyhow::Error,
) -> anyhow::Result<Value> {
    let Some(stopped) = why.downcast_ref::<Stopped>() else {
        return Err(why);
    };
    let held = stopping::held(stopped);
    if results.is_empty() {
        return Ok(held);
    }
    let news = held["_meta"][STOPS_META].clone();
    results.push((kind, held));
    let mut joined = joined(results);
    joined["_meta"] = json!({STOPS_META: news});
    Ok(joined)
}
