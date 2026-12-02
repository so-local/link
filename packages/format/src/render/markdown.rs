//! An agent's Markdown, read by `link-markdown` into blocks, as a
//! terminal shows it, in the look: bold is the only emphasis, so a
//! heading, strong text and inline code are bold, and italic and
//! strikethrough show as plain text. A link's address follows its text.
//! Code is indented and never wrapped; prose wraps at the context's
//! width, the terminal's capped by `[output] width`.

use link_markdown::{Block, Inline, Mark, Table, inlines, plain_inlines};

use super::{Ctx, width};
use crate::look;

/// A quote's lines start with this.
const QUOTE: &str = "\u{2502} ";
/// The narrowest a nested block wraps to, however deep it is.
const NARROWEST: usize = 20;

/// `blocks` as a terminal shows them, a blank line apart, each line
/// ending in a newline.
pub fn blocks(blocks: &[Block], ctx: &Ctx) -> String {
    lines_of(blocks, ctx, room(ctx), true)
        .into_iter()
        .map(|line| line + "\n")
        .collect()
}

/// Where prose wraps.
fn room(ctx: &Ctx) -> usize {
    ctx.width
}

/// `blocks` as lines no wider than `room` where they wrap: a blank line
/// between them when `apart`, as a document's or a quote's are; a tight
/// list's item keeps its blocks together.
fn lines_of(blocks: &[Block], ctx: &Ctx, room: usize, apart: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 && apart {
            lines.push(String::new());
        }
        lines.extend(lines_of_block(block, ctx, room));
    }
    lines
}

fn lines_of_block(block: &Block, ctx: &Ctx, room: usize) -> Vec<String> {
    match block {
        Block::Paragraph(spans) => wrap(&words(&inlines(spans), ctx, false), room),
        Block::Heading { spans, .. } => wrap(&words(&inlines(spans), ctx, true), room),
        Block::Code { text, .. } => text
            .split('\n')
            .map(|line| match line.is_empty() {
                true => String::new(),
                false => format!("{}{}", look::INDENT, code_line(line)),
            })
            .collect(),
        Block::List { start, items } => {
            let mut lines = Vec::new();
            for (n, item) in items.iter().enumerate() {
                let bullet = match start {
                    Some(first) => format!("{}. ", first.saturating_add(n as u64)),
                    None => look::BULLET.to_string(),
                };
                let under = " ".repeat(bullet.chars().count());
                let inner = lines_of(item, ctx, narrower(room, &bullet), false);
                for (i, line) in inner.into_iter().enumerate() {
                    lines.push(match (i, line.is_empty()) {
                        (0, _) => format!("{bullet}{line}"),
                        (_, true) => line,
                        (_, false) => format!("{under}{line}"),
                    });
                }
            }
            lines
        }
        Block::Quote(inner) => lines_of(inner, ctx, narrower(room, QUOTE), true)
            .into_iter()
            .map(|line| format!("{QUOTE}{line}").trim_end().to_string())
            .collect(),
        Block::Table(table) => table_lines(table, ctx, room),
        Block::Rule => vec!["\u{2500}".repeat(room.min(look::WIDTH))],
    }
}

/// `room` less what `prefix` takes, never under [`NARROWEST`].
fn narrower(room: usize, prefix: &str) -> usize {
    match room {
        usize::MAX => usize::MAX,
        room => room.saturating_sub(width(prefix)).max(NARROWEST),
    }
}

/// A line of code as a terminal may show it: its tabs as spaces, and no
/// control character.
fn code_line(line: &str) -> String {
    crate::clean(&line.replace('\t', "    "))
}

/// What prose is made of, to wrap.
enum Token {
    /// A word, styled, and how wide it shows.
    Word(String, usize),
    Space,
    /// A line break the text asked for.
    Break,
}

/// `nodes` as words, bold where `bold` says or a mark does.
fn words(nodes: &[Inline], ctx: &Ctx, bold: bool) -> Vec<Token> {
    let mut tokens = Vec::new();
    add_words(nodes, ctx, bold, &mut tokens);
    tokens
}

fn add_words(nodes: &[Inline], ctx: &Ctx, bold: bool, tokens: &mut Vec<Token>) {
    for node in nodes {
        match node {
            Inline::Text(text) => add_text(text, ctx, bold, tokens),
            Inline::Marked(Mark::Bold, inner) => add_words(inner, ctx, true, tokens),
            Inline::Marked(Mark::Code, inner) => add_text(&plain_inlines(inner), ctx, true, tokens),
            Inline::Marked(Mark::Italic | Mark::Strike, inner) => {
                add_words(inner, ctx, bold, tokens)
            }
            Inline::Marked(Mark::Link(url), inner) => {
                let shown = plain_inlines(inner);
                let url = crate::clean(url);
                match shown.trim().is_empty() {
                    true => add_text(&url, ctx, bold, tokens),
                    false => {
                        add_words(inner, ctx, bold, tokens);
                        if shown.trim() != url {
                            tokens.push(Token::Space);
                            add_text(&format!("({url})"), ctx, false, tokens);
                        }
                    }
                }
            }
        }
    }
}

/// `text`'s words, its line breaks kept.
fn add_text(text: &str, ctx: &Ctx, bold: bool, tokens: &mut Vec<Token>) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            tokens.push(Token::Break);
        }
        for (j, word) in line.split(' ').enumerate() {
            if j > 0 {
                tokens.push(Token::Space);
            }
            let word = crate::clean(word);
            if word.is_empty() {
                continue;
            }
            let wide = width(&word);
            let styled = match bold {
                true => ctx.bold(&word),
                false => word,
            };
            tokens.push(Token::Word(styled, wide));
        }
    }
}

/// `tokens` as lines no wider than `room`, but for a word wider alone.
fn wrap(tokens: &[Token], room: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let (mut line, mut wide, mut space) = (String::new(), 0, false);
    for token in tokens {
        match token {
            Token::Space => space = wide > 0,
            Token::Break => {
                lines.push(std::mem::take(&mut line));
                (wide, space) = (0, false);
            }
            Token::Word(word, w) => {
                if wide > 0 && wide + usize::from(space) + w > room {
                    lines.push(std::mem::take(&mut line));
                    (wide, space) = (0, false);
                }
                if space {
                    line.push(' ');
                    wide += 1;
                }
                line.push_str(word);
                wide += w;
                space = false;
            }
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// A table as aligned columns, its head bold; a table wider than `room`
/// shows each row as its head's words beside its cells, so every cell
/// stays readable.
fn table_lines(table: &Table, ctx: &Ctx, room: usize) -> Vec<String> {
    let cell = |spans: &Vec<link_markdown::Span>, bold: bool| {
        wrap(&words(&inlines(spans), ctx, bold), usize::MAX).join(" ")
    };
    let head: Vec<String> = table.head.iter().map(|c| cell(c, true)).collect();
    let rows: Vec<Vec<String>> = table
        .rows
        .iter()
        .map(|row| row.iter().map(|c| cell(c, false)).collect())
        .collect();
    let columns = rows.iter().map(Vec::len).chain([head.len()]).max();
    let columns = columns.unwrap_or(0);
    let mut wide = vec![0; columns];
    for line in std::iter::once(&head).chain(&rows) {
        for (c, text) in line.iter().enumerate() {
            wide[c] = wide[c].max(width(text));
        }
    }
    let total = wide.iter().sum::<usize>() + width(look::GAP) * columns.saturating_sub(1);
    if total > room {
        let mut lines = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            if r > 0 {
                lines.push(String::new());
            }
            for (c, text) in row.iter().enumerate() {
                let label = head.get(c).map_or("", String::as_str);
                lines.push(format!("{label}{}{text}", look::GAP).trim().to_string());
            }
        }
        return lines;
    }
    std::iter::once(&head)
        .chain(&rows)
        .map(|line| {
            let cells: Vec<String> = (0..columns)
                .map(|c| {
                    let text = line.get(c).map_or("", String::as_str);
                    format!("{text}{}", " ".repeat(wide[c] - width(text)))
                })
                .collect();
            cells.join(look::GAP).trim_end().to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests;
