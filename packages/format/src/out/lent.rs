//! The terminal shared by the spinners this process turns, its
//! [`aside`](crate::aside)s and the programs it lends the terminal to: a
//! spinner draws only while the terminal isn't lent, and an aside or a
//! lending takes the spinner's row first, so another program's lines and
//! a spinner's frames never share a row.

use std::io::Write;
use std::sync::Mutex;

/// What's on the terminal: how many spinners turn, and how many lendings
/// hold it.
#[derive(Default)]
struct Drawing {
    spinning: usize,
    lent: usize,
}

impl Drawing {
    /// Whether what's written now must first erase a spinner's row.
    fn erases(&self) -> bool {
        self.lent == 0 && self.spinning > 0
    }

    /// The terminal lent once more: what to write first.
    fn lend(&mut self) -> &'static str {
        let erase = match self.erases() {
            true => ERASE,
            false => "",
        };
        self.lent += 1;
        erase
    }

    /// An aside's `text`, as it's written now.
    fn aside(&self, text: &str) -> String {
        match self.erases() {
            true => format!("{ERASE}{text}"),
            false => text.to_string(),
        }
    }

    /// Whether a spinner may draw a frame now.
    fn draws(&self) -> bool {
        self.lent == 0
    }
}

static DRAWING: Mutex<Drawing> = Mutex::new(Drawing {
    spinning: 0,
    lent: 0,
});

/// Erases the row a spinner turns on, so what's written next starts it.
const ERASE: &str = "\r\x1b[2K";

fn drawing() -> std::sync::MutexGuard<'static, Drawing> {
    DRAWING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The terminal, lent to another program: see [`Out::hand_over`](crate::Out::hand_over).
/// Until it's dropped no spinner of this process draws, and the row one
/// was on is erased first, so the program's lines start where it was.
pub struct HandOver(());

/// Lends the terminal to another program, for code that holds no
/// [`Out`](crate::Out): a module installing another while its caller's
/// spinner turns.
pub fn hand_over() -> HandOver {
    let mut drawing = drawing();
    let first = drawing.lend();
    if !first.is_empty() {
        let mut err = std::io::stderr();
        super::terminal::shown(err.write_all(first.as_bytes()).and_then(|_| err.flush()));
    }
    HandOver(())
}

impl Drop for HandOver {
    fn drop(&mut self) {
        drawing().lent -= 1;
    }
}

/// `text` written to `to` by an aside: first erasing a turning spinner's
/// row, so the aside takes it and the spinner turns below.
pub(crate) fn aside(text: &str, to: &mut impl Write) {
    let shown = drawing().aside(text);
    super::terminal::shown(to.write_all(shown.as_bytes()).and_then(|_| to.flush()));
}

/// One spinner turning, until dropped.
pub(crate) struct Spinning(());

impl Spinning {
    pub(crate) fn start() -> Self {
        drawing().spinning += 1;
        Spinning(())
    }

    /// Runs `draw`, a frame, unless the terminal is lent.
    pub(crate) fn draw(&self, draw: impl FnOnce()) {
        let drawing = drawing();
        if drawing.draws() {
            draw();
        }
    }
}

impl Drop for Spinning {
    fn drop(&mut self) {
        drawing().spinning -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lending and an aside erase a turning spinner's row first, and
    /// nothing when none turns; while the terminal is lent, no frame
    /// draws and nothing more is erased, and once it's back frames draw.
    #[test]
    fn a_lent_terminal_stops_frames_and_takes_the_spinners_row() {
        let mut drawing = Drawing::default();
        assert_eq!(drawing.aside("note\n"), "note\n");
        assert_eq!(drawing.lend(), "");
        drawing.lent = 0;
        drawing.spinning = 1;
        assert_eq!(drawing.aside("note\n"), "\r\x1b[2Knote\n");
        assert!(drawing.draws());
        assert_eq!(drawing.lend(), ERASE);
        assert!(!drawing.draws());
        assert_eq!(drawing.aside("note\n"), "note\n");
        assert_eq!(drawing.lend(), "");
        drawing.lent = 0;
        assert!(drawing.draws());
    }
}
