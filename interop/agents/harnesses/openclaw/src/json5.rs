//! `openclaw.json` as OpenClaw reads it: JSON, or the JSON5 a person
//! writes by hand (comments, trailing commas, bare and single-quoted
//! names and strings).

use serde_json::Value;

/// The settings `text` holds. Its error says where it breaks, never what
/// it holds.
pub(crate) fn parse(text: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str(text).or_else(|_| serde_json::from_str(&as_json(text)))
}

/// JSON5 `text` as JSON: comments and trailing commas dropped, names and
/// strings double-quoted. What's neither stays, for the parser to refuse.
fn as_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' => string(c, &mut chars, &mut out),
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|c| *c != '\n').is_some() {},
            '/' if chars.next_if_eq(&'*').is_some() => {
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            '}' | ']' => {
                out.truncate(out.trim_end().len());
                if out.ends_with(',') {
                    out.pop();
                }
                out.push(c);
            }
            c if c.is_alphabetic() || c == '_' || c == '$' => {
                let mut word = String::from(c);
                while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || "_$-".contains(*c)) {
                    word.push(c);
                }
                // A number's exponent and the literals are JSON's own.
                if matches!(word.as_str(), "true" | "false" | "null")
                    || out.ends_with(|c: char| c.is_ascii_digit())
                {
                    out.push_str(&word);
                } else {
                    out.push('"');
                    out.push_str(&word);
                    out.push('"');
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// The string `quote` opened, double-quoted.
fn string(quote: char, chars: &mut std::iter::Peekable<std::str::Chars>, out: &mut String) {
    out.push('"');
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\'') => out.push('\''),
                // A line continued.
                Some('\n') => {}
                Some(next) => out.extend(['\\', next]),
                None => return,
            },
            c if c == quote => {
                out.push('"');
                return;
            }
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_written_by_hand_are_read() {
        let text = r#"// mine
        {
          agents: { entries: { work: { name: 'work "w"', }, }, },
          /* the bot */
          "channels": {telegram: {botToken: 'it\'s // no comment', on: true, n: -1.5e3, x: null}},
          list: [1, 2,],
        }"#;
        assert_eq!(
            parse(text).unwrap(),
            json!({"agents": {"entries": {"work": {"name": "work \"w\""}}},
                "channels": {"telegram": {"botToken": "it's // no comment", "on": true,
                    "n": -1500.0, "x": null}},
                "list": [1, 2]})
        );
        assert_eq!(parse(r#"{"a": "é, }"}"#).unwrap(), json!({"a": "é, }"}));
        assert!(parse("{a: ").is_err());
    }
}
