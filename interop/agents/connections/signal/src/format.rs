//! An answer as Signal shows it. Signal takes no markup: a message is
//! plain text, and the ranges of it shown bold, italic, struck through
//! or monospace go beside it, as `signal-cli send`'s `textStyle`
//! (`<start>:<length>:<STYLE>`, counted in UTF-16 code units). A heading
//! is bold, code and tables monospace, and a link's address follows its
//! text ([`rich::styled`]).

use link_connection_contract::rich::{self, Block, Channel, Dialect, Style, Styled};
use serde::Deserialize;
use serde_json::Value;

/// What `formatting.toml` says of Signal's messages.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Formatting {
    channel: Channel,
}

static FORMATTING: std::sync::LazyLock<Formatting> = std::sync::LazyLock::new(|| {
    link_spec::parse(include_str!("formatting.toml")).expect("formatting.toml reads")
});

/// Signal's text and its styles.
pub(crate) struct Signal;

impl Dialect for Signal {
    type Out = Styled;
    fn render(&self, blocks: &[Block]) -> Styled {
        rich::styled(blocks)
    }
    fn text<'a>(&self, out: &'a Styled) -> &'a str {
        &out.text
    }
    fn channel(&self) -> &Channel {
        &FORMATTING.channel
    }
}

/// `answer` as Signal's messages, in order.
pub(crate) fn pieces(answer: &str) -> Vec<Styled> {
    rich::pieces(answer, &Signal)
        .into_iter()
        .map(|piece| piece.out)
        .collect()
}

/// `params`, a `send`'s, with `message`'s text and its styles.
pub(crate) fn with(mut params: Value, message: &Styled) -> Value {
    params["message"] = message.text.clone().into();
    let styles: Vec<Value> = message
        .utf16()
        .into_iter()
        .map(|(start, length, style)| {
            let style = match style {
                Style::Bold => "BOLD",
                Style::Italic => "ITALIC",
                Style::Strike => "STRIKETHROUGH",
                Style::Monospace => "MONOSPACE",
            };
            format!("{start}:{length}:{style}").into()
        })
        .collect();
    if !styles.is_empty() {
        params["textStyle"] = styles.into();
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sent(markdown: &str) -> Value {
        let pieces = pieces(markdown);
        assert_eq!(pieces.len(), 1, "{pieces:#?}");
        with(json!({"recipient": ["+15551234567"]}), &pieces[0])
    }

    #[test]
    fn styles_go_beside_the_text() {
        assert_eq!(
            sent("**Bold** and *it* and ~~gone~~ and `code`"),
            json!({
                "recipient": ["+15551234567"],
                "message": "Bold and it and gone and code",
                "textStyle": ["0:4:BOLD", "9:2:ITALIC", "16:4:STRIKETHROUGH", "25:4:MONOSPACE"],
            })
        );
        assert_eq!(sent("plain")["textStyle"], Value::Null);
    }

    /// Signal counts a style's start and length in UTF-16 code units: an
    /// emoji outside the Basic Multilingual Plane is two.
    #[test]
    fn styles_count_utf16_units() {
        assert_eq!(
            sent("🎉🎉 **yes** 👍🏽 _ok_"),
            json!({
                "recipient": ["+15551234567"],
                "message": "🎉🎉 yes 👍🏽 ok",
                "textStyle": ["5:3:BOLD", "14:2:ITALIC"],
            })
        );
    }

    #[test]
    fn headings_code_and_tables() {
        let sent = sent("# Plan\n\n```sh\nls\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |");
        assert_eq!(sent["message"], "Plan\n\nls\n\na | b\n--+--\n1 | 2");
        assert_eq!(
            sent["textStyle"],
            json!(["0:4:BOLD", "6:2:MONOSPACE", "10:17:MONOSPACE"])
        );
    }

    /// An answer over 2,000 characters comes in more than one message, each
    /// within the limit, and a code block is cut between its lines: the
    /// lines of every message, in order, are the lines written. Each
    /// message's styles lie inside its own text.
    #[test]
    fn a_long_answer_is_cut_within_signals_limit_between_lines() {
        let lines: Vec<String> = (0..300)
            .map(|n| format!("line {n:04} {}", "w".repeat(n % 30)))
            .collect();
        let pieces = pieces(&format!("```sh\n{}\n```", lines.join("\n")));
        assert!(pieces.len() > 1, "{} message", pieces.len());
        let mut sent = Vec::new();
        for piece in &pieces {
            assert!(
                piece.text.chars().count() <= 2000,
                "{}",
                piece.text.chars().count()
            );
            let message = with(json!({}), piece);
            let units = piece.text.encode_utf16().count();
            for style in message["textStyle"].as_array().unwrap() {
                let parts: Vec<usize> = style
                    .as_str()
                    .unwrap()
                    .split(':')
                    .take(2)
                    .map(|n| n.parse().unwrap())
                    .collect();
                assert!(parts[0] + parts[1] <= units, "{style} past {units}");
            }
            sent.extend(piece.text.lines().map(str::to_string));
        }
        assert_eq!(sent, lines);
    }

    /// Prose over the limit is cut within it, and no word is cut.
    #[test]
    fn a_long_answer_of_prose_never_cuts_a_word() {
        let words: Vec<String> = (0..1200).map(|n| format!("word{n}")).collect();
        let paragraphs: Vec<String> = words.chunks(40).map(|c| c.join(" ")).collect();
        let pieces = pieces(&paragraphs.join("\n\n"));
        assert!(pieces.len() > 1);
        let mut seen = Vec::new();
        for piece in &pieces {
            assert!(piece.text.chars().count() <= 2000);
            seen.extend(piece.text.split_whitespace().map(str::to_string));
        }
        assert_eq!(seen, words);
    }

    /// Every character of a question reaches the owner, whatever markup it
    /// holds and however many messages it takes.
    #[test]
    fn a_question_is_shown_whole() {
        use link_connection_contract::questions;
        for review in questions::fake::reviews() {
            let asked = questions::fake::asked(&review);
            let messages: Vec<_> = pieces(&questions::markdown(&asked))
                .iter()
                .map(|message| {
                    let monospace = message.styles.iter();
                    let code = monospace
                        .filter(|s| s.style == Style::Monospace)
                        .map(|s| message.text[s.start..s.end].to_string())
                        .collect();
                    (message.text.clone(), code)
                })
                .collect();
            questions::fake::shown_whole(&asked, &messages);
        }
    }

    /// Signal's apps show the first 800 characters or so of a message, and
    /// `signal-cli` sends one of 2,000 bytes or more as a file.
    #[test]
    fn a_question_is_cut_where_signal_shows_all_of_it() {
        use link_connection_contract::questions;
        let asked = questions::fake::asked(&"\u{e9}\u{4e2d}".repeat(2_000));
        for message in pieces(&questions::markdown(&asked)) {
            assert!(message.text.chars().count() <= 750, "{}", message.text);
            assert!(message.text.len() < 2_000, "{}", message.text);
        }
        for message in pieces(&"\u{4e2d}".repeat(5_000)) {
            assert!(message.text.len() < 2_000, "{} bytes", message.text.len());
        }
    }
}
