//! The Markdown an agent writes (CommonMark, with tables, strikethrough
//! and task lists), read once into a [`Document`] of blocks and spans.
//! Each place that shows an answer renders the document its own way: a
//! chat service's markup, or a terminal's styles. [`settled`] says how
//! much of an answer still being written is finished, so a renderer
//! shows each block once, when it's whole.

mod parse;
mod settled;
#[cfg(test)]
mod tests;

pub use settled::settled;

/// An answer's Markdown, parsed: its blocks, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub blocks: Vec<Block>,
}

impl Document {
    /// `markdown` as CommonMark reads it, with tables, strikethrough and
    /// task lists. Raw HTML stays text, shown as written; an image is a
    /// link to it.
    pub fn parse(markdown: &str) -> Self {
        Self {
            blocks: parse::blocks(markdown),
        }
    }
}

/// One block of a [`Document`].
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(Vec<Span>),
    /// A heading, its level 1 to 6.
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    /// Code, shown as written, in `language` when the fence names one.
    Code {
        language: Option<String>,
        text: String,
    },
    /// A list: numbered from `start`, or bulleted when there's none.
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Quote(Vec<Block>),
    Table(Table),
    /// A thematic break (`---`).
    Rule,
}

/// A table: its head's cells, then each row's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub head: Vec<Vec<Span>>,
    pub rows: Vec<Vec<Vec<Span>>>,
}

impl Table {
    /// The table as aligned text, for a monospace font: each column as
    /// wide as its widest cell, the head ruled off from the rows.
    pub fn monospace(&self) -> String {
        let cell = |spans: &Vec<Span>| plain(spans).replace('\n', " ");
        let lines: Vec<Vec<String>> = std::iter::once(&self.head)
            .chain(&self.rows)
            .map(|row| row.iter().map(cell).collect())
            .collect();
        let columns = lines.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<usize> = (0..columns)
            .map(|c| {
                lines
                    .iter()
                    .filter_map(|line| line.get(c))
                    .map(|text| text.chars().count())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let row = |line: &Vec<String>| {
            let cells: Vec<String> = (0..columns)
                .map(|c| {
                    let text = line.get(c).map_or("", String::as_str);
                    let pad = widths[c] - text.chars().count();
                    format!("{text}{}", " ".repeat(pad))
                })
                .collect();
            cells.join(" | ").trim_end().to_string()
        };
        let mut out = vec![row(&lines[0])];
        let rule: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
        out.push(rule.join("-+-"));
        out.extend(lines[1..].iter().map(row));
        out.join("\n")
    }
}

/// Text marked the same way throughout: bold, a link, or none.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    /// Its marks, the outermost first.
    pub marks: Vec<Mark>,
}

/// What a span is marked as.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Bold,
    Italic,
    Strike,
    /// Inline code: the innermost mark, holding no other.
    Code,
    /// A link to its URL, as written: whoever shows it decides whether it
    /// may be followed.
    Link(String),
}

/// Spans as a tree again, for a renderer that opens and closes marks:
/// adjacent spans sharing a mark are one node of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Marked(Mark, Vec<Inline>),
}

/// `spans` as a tree of [`Inline`]s.
pub fn inlines(spans: &[Span]) -> Vec<Inline> {
    nest(spans, 0)
}

fn nest(spans: &[Span], depth: usize) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < spans.len() {
        match spans[i].marks.get(depth) {
            None => {
                out.push(Inline::Text(spans[i].text.clone()));
                i += 1;
            }
            Some(mark) => {
                let end = spans[i..]
                    .iter()
                    .position(|s| s.marks.get(depth) != Some(mark))
                    .map_or(spans.len(), |n| i + n);
                out.push(Inline::Marked(
                    mark.clone(),
                    nest(&spans[i..end], depth + 1),
                ));
                i = end;
            }
        }
    }
    out
}

/// The text of `spans`, unmarked.
pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The text of `inlines`, unmarked.
pub fn plain_inlines(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text(text) => text.clone(),
            Inline::Marked(_, inner) => plain_inlines(inner),
        })
        .collect()
}

#[cfg(test)]
link_test_kit::program!(unit);
