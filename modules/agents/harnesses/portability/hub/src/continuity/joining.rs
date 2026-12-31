//! The pieces of one message, gathered into one.

use agent_client_protocol::schema::v1::{ContentBlock, SessionUpdate};

/// The text of a piece of an answer or of thinking.
fn text(update: &mut SessionUpdate) -> Option<&mut String> {
    match update {
        SessionUpdate::AgentMessageChunk(chunk) | SessionUpdate::AgentThoughtChunk(chunk) => {
            match &mut chunk.content {
                ContentBlock::Text(text) => Some(&mut text.text),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Join `next` to `last` when they're the same but for their text: one
/// message's. Otherwise both are left as they were.
pub(super) fn join(last: &mut SessionUpdate, next: &mut SessionUpdate) -> bool {
    let Some(more) = text(next).map(std::mem::take) else {
        return false;
    };
    let Some(mut said) = text(last).map(std::mem::take) else {
        *text(next).expect("it has text") = more;
        return false;
    };
    let one = last == next;
    if one {
        said.push_str(&more);
    } else {
        *text(next).expect("it has text") = more;
    }
    *text(last).expect("it has text") = said;
    one
}
