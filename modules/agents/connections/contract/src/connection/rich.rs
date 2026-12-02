//! An agent's answer as a chat shows it. Agents write Markdown
//! (CommonMark, with tables and strikethrough); each chat formats text
//! its own way. [`Document::parse`] (`link-markdown`) reads the Markdown
//! once into a [`Document`] of blocks and spans, [`pieces`] cuts it into messages no
//! longer than the chat takes, never inside a code block or a table's
//! line, and the connection's [`Dialect`] renders each piece: Telegram's
//! HTML, Slack's mrkdwn, Discord's Markdown, or Signal's text with
//! styles ([`styled`]).

mod fit;
mod markup;
mod styled;
#[cfg(test)]
mod tests;

use serde::Deserialize;

pub use link_markdown::{
    Block, Document, Inline, Mark, Span, Table, inlines, plain, plain_inlines,
};
pub use markup::{Markup, Quoted, markup, unfenced};
pub use styled::{Style, Styled, Styling, styled};

/// What every chat may link, as `rich.toml` says.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Links {
    schemes: Vec<String>,
    encoded: String,
}

static LINKS: std::sync::LazyLock<Links> = std::sync::LazyLock::new(|| {
    link_files::schema::parse(include_str!("rich.toml")).expect("rich.toml reads")
});

/// `url` as a chat may link it: its scheme one `rich.toml` names, it
/// holding no control character, and each character that could end the
/// link early in a chat's markup percent-encoded. Else none, and the
/// link is shown as text.
pub fn web_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once(':')?;
    let known = LINKS.schemes.iter().any(|s| s.eq_ignore_ascii_case(scheme));
    if !known || rest.is_empty() || url.chars().any(char::is_control) {
        return None;
    }
    Some(
        url.chars()
            .map(|c| match LINKS.encoded.contains(c) {
                true => format!("%{:02X}", c as u32),
                false => c.to_string(),
            })
            .collect(),
    )
}

/// What a chat takes in one message: its `limit`, as it `counted`s.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub limit: usize,
    pub counted: Counted,
}

/// How a chat counts a message's length.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Counted {
    /// In characters (Unicode scalar values).
    Chars,
    /// In UTF-16 code units: an emoji outside the Basic Multilingual
    /// Plane counts two.
    Utf16,
}

impl Counted {
    /// `text`'s length as counted.
    pub fn count(self, text: &str) -> usize {
        match self {
            Self::Chars => text.chars().count(),
            Self::Utf16 => text.encode_utf16().count(),
        }
    }
}

/// How one chat formats text: its renderer, and what one message takes.
pub trait Dialect {
    /// A rendered message: its text, and anything sent beside it.
    type Out: Clone + std::fmt::Debug + PartialEq;
    /// `blocks`, one message's, as the chat takes them.
    fn render(&self, blocks: &[Block]) -> Self::Out;
    /// The text of `out` whose length the chat limits.
    fn text<'a>(&self, out: &'a Self::Out) -> &'a str;
    /// What one message takes.
    fn channel(&self) -> &Channel;
}

/// One message of an answer: its blocks, and them rendered.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece<O> {
    pub blocks: Vec<Block>,
    pub out: O,
}

/// `markdown` as the messages `dialect`'s chat shows it, in order, each
/// within its limit: whole blocks together while they fit, and a block
/// longer than one message cut between its lines, words or items (a code
/// block closed and opened again, a table a code block of its lines). A
/// piece is the same however much text follows it once its blocks are
/// complete, so an answer shown while it's written edits mostly its
/// last. None for an answer of no text.
pub fn pieces<D: Dialect>(markdown: &str, dialect: &D) -> Vec<Piece<D::Out>> {
    fit::pieces(Document::parse(markdown), dialect)
}
