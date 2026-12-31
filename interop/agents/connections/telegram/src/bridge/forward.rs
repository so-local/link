//! Another's words in a message its sender didn't write.

use serde_json::Value;

/// Whether `message` holds another's words, whoever sent it: it was
/// forwarded, or an inline bot wrote it.
pub(crate) fn is_forward(message: &Value) -> bool {
    ["forward_origin", "forward_date", "via_bot"]
        .iter()
        .any(|key| !message[*key].is_null())
}

/// `text`, `message`'s own, quoted as forwarded where it's another's
/// words: never a command or an answer of the owner's.
pub(super) fn forwarded(message: &Value, text: Option<&str>) -> Option<String> {
    let text = text?;
    if !is_forward(message) {
        return Some(text.to_string());
    }
    let quoted: Vec<String> = text.lines().map(|line| format!("> {line}")).collect();
    Some(format!("Forwarded:\n{}", quoted.join("\n")))
}
