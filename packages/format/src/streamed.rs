//! An agent's answer shown as it's written: the tools it calls, a line
//! each, then its text. A terminal gets the text as Markdown rendered a
//! block at a time ([`render::markdown`]): each block once it's finished
//! ([`link_markdown::settled`]), and meanwhile the end of the block still
//! being written, faint, on one line rewritten in place. Anywhere else
//! (a pipe, a file, a stream another program reads) gets the text as it
//! comes, as written.
//!
//! [`Answer`] only works out what to write; whoever holds the stream
//! writes it ([`crate::Live::show`]), from [`crate::Out::streamed`].

use link_markdown::{Document, settled};

use crate::render::{Ctx, markdown};

/// Text made safe to write to a terminal by this module: its own
/// styles, and none of the answer's control characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown(String);

impl Shown {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One answer, being shown.
#[derive(Debug)]
pub struct Answer {
    /// The terminal's context, to render Markdown with; none for text
    /// written as it comes.
    terminal: Option<Ctx>,
    /// The answer's text so far.
    text: String,
    /// How much of [`Self::text`] is shown: on a terminal, its rendered
    /// blocks; elsewhere, all of it.
    shown: usize,
    /// How many of the tools it called are shown.
    calls: usize,
    last: Last,
    /// On a terminal: a preview of the block being written is on the
    /// screen's last line.
    preview: bool,
}

/// What was written last, so what comes next is spaced from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    Nothing,
    /// A tool's call line.
    Call,
    /// A block, or the answer's text.
    Text,
    /// The space after something, with nothing written in it yet.
    Space,
}

impl Answer {
    /// An answer for a terminal, its Markdown rendered as `ctx` says.
    pub fn terminal(ctx: Ctx) -> Self {
        Self::new(Some(ctx))
    }

    /// An answer written as it comes, as the agent wrote it.
    pub fn plain() -> Self {
        Self::new(None)
    }

    /// Whether the answer shows on a terminal, rendered, rather than
    /// written as it comes.
    pub fn on_terminal(&self) -> bool {
        self.terminal.is_some()
    }

    fn new(terminal: Option<Ctx>) -> Self {
        Self {
            terminal,
            text: String::new(),
            shown: 0,
            calls: 0,
            last: Last::Nothing,
            preview: false,
        }
    }

    /// What to write now that the answer has called `calls` and its text
    /// is `text`, each the whole so far.
    pub fn grow(&mut self, calls: &[String], text: &str) -> Shown {
        let mut out = self.pause().0;
        for call in calls.iter().skip(self.calls) {
            out += self.space(Last::Call);
            let line = crate::clean(call);
            match &self.terminal {
                Some(ctx) => out += &ctx.faint(&line),
                None => out += &line,
            }
            out.push('\n');
            self.last = Last::Call;
        }
        self.calls = self.calls.max(calls.len());
        // Not what was shown and more (written again): shown from its
        // start, below what was.
        if !text.starts_with(&self.text[..self.shown]) {
            out += self.end_line();
            self.shown = 0;
        }
        self.text = text.to_string();
        match self.terminal.clone() {
            Some(ctx) => {
                let finished = self.shown + settled(&self.text[self.shown..]);
                out += &self.blocks(finished, &ctx);
                out += &self.preview(&ctx);
            }
            None => out += &self.rest(),
        }
        Shown(out)
    }

    /// What to write before anything else is written to the stream while
    /// the answer is being written: the preview taken off its line.
    pub fn pause(&mut self) -> Shown {
        match std::mem::take(&mut self.preview) {
            true => Shown("\r\x1b[2K".into()),
            false => Shown::default(),
        }
    }

    /// What to write once the answer has ended, its whole text `whole`
    /// (none: stopped while it was written): the rest of it, ending its
    /// line. A whole answer that doesn't end with the text shown, or one
    /// with none shown, is shown whole, below anything that was.
    pub fn end(&mut self, whole: Option<&str>) -> Shown {
        let mut out = self.pause().0;
        if let Some(whole) = whole
            && (self.text.trim().is_empty() || !whole.ends_with(self.text.as_str()))
        {
            out += self.end_line();
            self.text = whole.to_string();
            self.shown = 0;
        }
        match self.terminal.clone() {
            Some(ctx) => out += &self.blocks(self.text.len(), &ctx),
            None => out += &self.rest(),
        }
        out += self.end_line();
        Shown(out)
    }

    /// The blocks of the text from what's shown to `upto`, rendered.
    fn blocks(&mut self, upto: usize, ctx: &Ctx) -> String {
        let mut out = String::new();
        for block in Document::parse(&self.text[self.shown..upto]).blocks {
            out += self.space(Last::Text);
            out += &markdown::blocks(std::slice::from_ref(&block), ctx);
            self.last = Last::Text;
        }
        self.shown = upto;
        out
    }

    /// The end of the block being written, faint, on a line of its own
    /// no wider than the terminal, so it's rewritten in place.
    fn preview(&mut self, ctx: &Ctx) -> String {
        let open = self.text[self.shown..].trim();
        let Some(line) = open.lines().last().map(|l| crate::clean(l.trim())) else {
            return String::new();
        };
        if line.is_empty() {
            return String::new();
        }
        let most = ctx.width.saturating_sub(1).max(1);
        let count = line.chars().count();
        let line = match count > most {
            true => {
                let end: String = line.chars().skip(count + 1 - most).collect();
                format!("\u{2026}{end}")
            }
            false => line,
        };
        let space = self.space(Last::Text);
        self.last = Last::Space;
        self.preview = true;
        format!("{space}{}", ctx.faint(&line))
    }

    /// The text not yet written, as it came.
    fn rest(&mut self) -> String {
        if self.shown == self.text.len() {
            return String::new();
        }
        let space = self.space(Last::Text);
        let rest = crate::clean_lines(&self.text[self.shown..]);
        self.shown = self.text.len();
        self.last = Last::Text;
        format!("{space}{rest}")
    }

    /// What goes before `next`, after what was written last: a blank line
    /// between the calls and the text, and between blocks.
    fn space(&mut self, next: Last) -> &'static str {
        let space = match (self.last, next) {
            (Last::Nothing | Last::Space, _) | (Last::Call, Last::Call) => "",
            // More of the text as it came goes right after it.
            (Last::Text, Last::Text) if self.terminal.is_none() => "",
            // Text as it came may end mid-line.
            (Last::Text, _) if self.terminal.is_none() && !self.text.ends_with('\n') => "\n\n",
            (Last::Text, _) if self.terminal.is_none() && !self.text.ends_with("\n\n") => "\n",
            (Last::Text, _) if self.terminal.is_none() => "",
            _ => "\n",
        };
        if self.last != Last::Nothing {
            self.last = Last::Space;
        }
        space
    }

    /// A line break, if what was written last ends mid-line.
    fn end_line(&mut self) -> &'static str {
        match self.terminal.is_none() && self.last == Last::Text && !self.text.ends_with('\n') {
            true => {
                self.last = Last::Space;
                "\n"
            }
            false => "",
        }
    }
}

#[cfg(test)]
mod tests;
