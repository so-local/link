//! What a harness from outside Link is given of a tool's answer. An answer
//! says itself twice, as text and as a typed copy, and Link's tools put
//! what a page, a file or a program said in the text alone, inside Link's
//! fence. A client may show its model the typed copy alone, as Claude Code
//! does, and then the model never sees those words, or sees them with no
//! fence. So such a client is given the fenced text, and no copy beside it.

use serde_json::Value;

use crate::constants::OWN_CLIENTS;

/// Whether the client that said `initialize` is one of Link's programs,
/// which read an answer's text and its typed copy each for its own use.
pub(super) fn own_client(initialize: &Value) -> bool {
    initialize["params"]["clientInfo"]["name"]
        .as_str()
        .is_some_and(|name| OWN_CLIENTS.contains(&name))
}

/// Takes the typed copy from `answer` where its text holds a fence.
pub(super) fn text_alone(answer: &mut Value) {
    let Some(result) = answer.get_mut("result").and_then(Value::as_object_mut) else {
        return;
    };
    let fenced = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .any(|text| link_untrusted::fenced(text).is_some());
    if fenced {
        result.remove("structuredContent");
    }
}
