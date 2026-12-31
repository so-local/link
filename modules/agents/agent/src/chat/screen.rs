//! Where a chat shows itself.

use std::io::Write;

use link_format::streamed;

/// A question that a turn asks its owner.
#[derive(Clone, Debug)]
pub struct Asked {
    /// The agent the chat is with.
    pub agent: String,
    /// The question, and how it's answered.
    pub text: String,
}

/// Where a chat shows itself: its lines, written to it, and each answer
/// as it's written, laid out as its [`streamed::Answer`] says.
pub trait Screen: Write + Send {
    /// How an answer shows here: its text as it comes, unless the screen
    /// is a terminal that renders its Markdown.
    fn answer(&self) -> streamed::Answer {
        streamed::Answer::plain()
    }

    /// Whether what it shows can be taken back once the answer is
    /// finished: a terminal's calls, shown above it and rewritten, not a
    /// pipe's or a stream's, which keeps every byte it was given.
    fn takes_back(&self) -> bool {
        self.answer().on_terminal()
    }

    /// Whether the person sees what it's given.
    fn shows(&self) -> bool {
        true
    }

    /// Shows a question the turn asks its owner.
    fn ask(&mut self, asked: &Asked) -> std::io::Result<()> {
        writeln!(self, "\n{}\n", asked.text)
    }

    /// Tells the person at the chat `notice`, which is no part of an answer.
    fn tell(&mut self, notice: &str) -> std::io::Result<()> {
        writeln!(self, "\n{notice}\n")
    }

    /// Writes what an answer being shown says to.
    fn show(&mut self, shown: &streamed::Shown) -> std::io::Result<()> {
        self.write_all(shown.as_str().as_bytes())?;
        self.flush()
    }
}

impl Screen for Vec<u8> {}

impl Screen for std::io::Sink {}

/// The screen of a message whose caller is only returned the answer.
pub(super) struct Unshown;

impl Write for Unshown {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Screen for Unshown {
    fn shows(&self) -> bool {
        false
    }

    fn ask(&mut self, asked: &Asked) -> std::io::Result<()> {
        super::ask_aside(asked);
        Ok(())
    }

    fn tell(&mut self, notice: &str) -> std::io::Result<()> {
        super::notice_aside(notice);
        Ok(())
    }
}
