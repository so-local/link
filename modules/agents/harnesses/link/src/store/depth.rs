//! How deep an event's JSON nests. A line is written at any depth, and
//! read back at 127 levels at most, so what nests past [`EVENT_DEPTH`] is
//! left out of a line before it's kept, and of a line that holds it
//! already as it's read: the rest of the event stands.

use std::borrow::Cow;

use super::EVENT_DEPTH;

/// What stands in an event for what nested too deeply.
pub(crate) const LEFT_OUT: &str = "[left out: nested too deeply]";

/// `lines`, events' JSON a line each, with every object and array nested
/// past [`EVENT_DEPTH`] left out ([`LEFT_OUT`] in its place): borrowed
/// when there's none.
pub(super) fn clipped(lines: &[u8]) -> Cow<'_, [u8]> {
    let mut kept: Option<Vec<u8>> = None;
    // Where what's kept is copied from next.
    let mut from = 0;
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    for (at, byte) in lines.iter().enumerate() {
        match byte {
            // Never inside a value: each line starts afresh, whatever a
            // writer that stopped left before it.
            b'\n' => {
                if depth > EVENT_DEPTH {
                    from = at;
                }
                (depth, quoted, escaped) = (0, false, false);
            }
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'{' | b'[' => {
                depth += 1;
                if depth == EVENT_DEPTH + 1 {
                    let kept = kept.get_or_insert_default();
                    kept.extend_from_slice(&lines[from..at]);
                    kept.extend_from_slice(format!("\"{LEFT_OUT}\"").as_bytes());
                }
            }
            b'}' | b']' => {
                if depth == EVENT_DEPTH + 1 {
                    from = at + 1;
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    match kept {
        None => Cow::Borrowed(lines),
        Some(mut kept) => {
            if depth <= EVENT_DEPTH {
                kept.extend_from_slice(&lines[from..]);
            }
            Cow::Owned(kept)
        }
    }
}

/// Whether `value` nests past `most` levels of objects and arrays.
pub(crate) fn deeper(value: &serde_json::Value, most: usize) -> bool {
    use serde_json::Value;
    match value {
        Value::Array(held) => most == 0 || held.iter().any(|v| deeper(v, most - 1)),
        Value::Object(held) => most == 0 || held.values().any(|v| deeper(v, most - 1)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nested(levels: usize) -> String {
        format!("{}{}", "[".repeat(levels), "]".repeat(levels))
    }

    #[test]
    fn only_what_nests_past_the_most_is_left_out() {
        let most = nested(EVENT_DEPTH);
        assert!(matches!(clipped(most.as_bytes()), Cow::Borrowed(_)));
        // Brackets in a string nest nothing, and a line cut short leaves
        // the next as it is.
        let lines = format!(
            "{{\"seq\":1,\"text\":\"{}\\\"[\",\"deep\":[{}],\"after\":[1]}}\n{{\"cut\":[\"\n{{\"seq\":2}}\n",
            "[{".repeat(EVENT_DEPTH),
            nested(EVENT_DEPTH + 9),
        );
        let read = clipped(lines.as_bytes()).into_owned();
        let read = String::from_utf8(read).unwrap();
        let first: serde_json::Value = serde_json::from_str(read.lines().next().unwrap()).unwrap();
        assert_eq!(first["after"], serde_json::json!([1]));
        assert!(first["text"].as_str().unwrap().ends_with("{\"["));
        assert!(!deeper(&first, EVENT_DEPTH) && deeper(&first, EVENT_DEPTH - 1));
        assert!(read.contains(LEFT_OUT));
        assert!(read.ends_with("\n{\"cut\":[\"\n{\"seq\":2}\n"), "{read}");
        // One cut short past the most ends where it's left out.
        let cut = format!("{}\n{{\"seq\":3}}\n", "[".repeat(EVENT_DEPTH + 2));
        let read = String::from_utf8(clipped(cut.as_bytes()).into_owned()).unwrap();
        assert!(
            read.ends_with(&format!("\"{LEFT_OUT}\"\n{{\"seq\":3}}\n")),
            "{read}"
        );
    }
}
