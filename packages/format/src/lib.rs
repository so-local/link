//! Everything `lnk` prints, as typed blocks one formatter renders: styled
//! to a terminal, plain to a pipe or a file, and as `--json`.
//!
//! A command writes blocks to an [`Out`] as they come and returns how it
//! ended, [`Done`] or a [`Report`]; [`run`] does the rest. Text in a block
//! is never a bare `String`: it's a [`Sentence`], a [`Phrase`] or
//! [`Prose`], each checked where it's made, holding typed [`Value`]s. How
//! any of it looks is [`look`]'s, one file.
//!
//! ```text
//! fn main() -> std::process::ExitCode {
//!     link_format::run(|out| {
//!         let agent = Name::new("agent", "my-otter");
//!         out.block(Fields::new().row("Name", &agent).key("Model", "qwen3:8b"));
//!         Ok(Done::success(sentence!("Started {}.", &agent))
//!             .next(cmd!("lnk agent show"), "see what it's doing"))
//!     })
//! }
//! ```

pub mod answer;
mod ask;
mod block;
mod command;
mod constants;
pub mod daemon;
mod failed;
pub mod inner;
pub mod issue;
pub mod log;
pub mod look;
pub mod nexts;
mod out;
mod panics;
pub mod record;
pub mod render;
mod report;
pub mod scrub;
mod state;
mod stop;
pub mod streamed;
pub mod streams;
pub mod time;
mod trace;
mod value;
mod words;

pub use block::*;
pub use command::{Command, Short, Word, set_words};
pub use failed::{
    Reported, answered, answered_aloud, aside_ended, aside_failed, aside_unless_missing, keep_said,
    keep_stderr, said, said_as_written, said_bytes, said_tail,
};
pub use inner::{HAND_UP, INNER};
pub use out::{
    Activity, Answer, Bar, Captured, Done, HandOver, Live, Notes, OnStop, Out, Question, Steps,
    hand_over, select_json, set_invocation,
};
pub use record::Record;
pub use report::{
    Exit, Kind, MODULE_CODES, NotInstalled, Refused, Refuser, Report, Stopped, Usage, child_failed,
    child_said, disk_full, refused,
};
pub use state::{State, Tone, words_are_lowercase};
pub use stop::stopping;
pub use trace::{Step, Trace, Within, WithinExt};
pub use value::*;
pub use words::{Phrase, Prose, Sentence, Span};

use std::process::ExitCode;

/// Runs a command: its blocks rendered, its report if it failed, a panic
/// made a report too, and its exit code.
pub fn run(command: impl FnOnce(&mut Out) -> Result<Done, Report>) -> ExitCode {
    run_with(Machine::default(), command)
}

/// What this machine gives a run, which `link_settings::output::run`
/// reads from its folder: `[output]` from its settings file, and the
/// folder a failure's record is written to.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Machine {
    pub output: look::Settings,
    pub records: Option<std::path::PathBuf>,
    /// Prepare a record destination only when a bug needs a record.
    pub prepare_records: Option<fn(&std::path::Path) -> anyhow::Result<()>>,
}

impl Machine {
    pub fn new(output: look::Settings, records: Option<std::path::PathBuf>) -> Self {
        Machine {
            output,
            records,
            prepare_records: None,
        }
    }
}

/// [`run`], on this machine as its folder has it.
pub fn run_with(
    machine: Machine,
    command: impl FnOnce(&mut Out) -> Result<Done, Report>,
) -> ExitCode {
    let mut out = Out::with(machine);
    // Until what it returned is written, so a thread it left is heard too.
    let _running = panics::Running::start();
    let result = panics::catch(|| command(&mut out));
    ExitCode::from(out.finish(result))
}

/// Whether anything was written [`aside`], for the blank line before a
/// command's result.
pub(crate) static ASIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A block from code that holds no [`Out`], such as a library's warning
/// or a step it takes: shown at once on stderr, as an `Out` shows what's
/// about the run, styled on a terminal as the variables set, plain
/// elsewhere. The one place such code writes.
pub fn aside(block: impl Into<Block>) {
    use std::io::IsTerminal;
    let ctx = match std::io::stderr().is_terminal() {
        true => render::Ctx::terminal(&look::Settings::from_env(), out::terminal_width()),
        false => render::Ctx::plain(),
    };
    aside_to(&mut std::io::stderr(), &block.into(), &ctx);
}

/// [`Out::on_stop`] for code that holds no [`Out`]: work that undoes
/// itself when stopped, until the [`OnStop`] is dropped. A command run by
/// another's undoes its own work too.
pub fn on_stop(now: impl Into<Block>, again: impl Into<Block>) -> OnStop {
    use std::io::IsTerminal;
    let terminal = std::io::stderr().is_terminal();
    let ctx = match terminal {
        true => render::Ctx::terminal(&look::Settings::from_env(), out::terminal_width()),
        false => render::Ctx::plain(),
    };
    OnStop::holding(terminal, &ctx, &now.into(), &again.into())
}

fn aside_to(to: &mut impl std::io::Write, block: &Block, ctx: &render::Ctx) {
    out::lent::aside(&render::block(block, ctx), to);
    ASIDE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// A question from code that holds no [`Out`], as [`aside`] shows a
/// block: asked as [`Out::ask`] asks, on this terminal, and never where
/// there's none to answer it.
pub fn ask_aside<A: Answer>(q: Question<A>) -> Result<A, Report> {
    Out::from_env().ask(q)
}

/// `text` safe to show: without control characters, or characters that
/// show nothing themselves but change how text around them shows (a
/// zero-width one, or one that reverses its direction). One that joins
/// the two it's between stays, as a family emoji and a Persian word are
/// written.
pub fn clean(text: &str) -> String {
    cleaned(text, |c| !c.is_control())
}

/// `text` safe to show as it was laid out: [`clean`], but its newlines and
/// tabs kept.
pub fn clean_lines(text: &str) -> String {
    cleaned(text, |c| matches!(c, '\n' | '\t') || !c.is_control())
}

fn cleaned(text: &str, keep: impl Fn(char) -> bool) -> String {
    let mut before = None;
    let mut chars = text.chars().peekable();
    let mut out = String::with_capacity(text.len());
    while let Some(c) = chars.next() {
        let kept = keep(c) && (!invisible(c) || joins(before, c, chars.peek().copied()));
        before = kept.then_some(c);
        out.extend(before);
    }
    out
}

/// Whether `c` joins, or keeps apart, the two characters it's between: a
/// joiner between two emoji or two letters of a script written joined up,
/// or an emoji's own form. Two in a row join nothing, so none can hide.
pub fn joins(before: Option<char>, c: char, after: Option<char>) -> bool {
    // Arabic's blocks (Persian's and Urdu's letters among them), then
    // those of India's scripts and Sinhala.
    let letter = |c: char| {
        !invisible(c)
            && matches!(c, '\u{0620}'..='\u{06FF}' | '\u{0750}'..='\u{077F}'
                | '\u{08A0}'..='\u{08FF}' | '\u{0900}'..='\u{0DFF}')
    };
    // Unicode's emoji, less the digits: a line or an arrow beside them in
    // its blocks is none.
    let emoji = |c: char| {
        matches!(c, '\u{2194}'..='\u{2199}' | '\u{21A9}' | '\u{21AA}' | '\u{231A}' | '\u{231B}'
            | '\u{2328}' | '\u{23CF}' | '\u{23E9}'..='\u{23F3}' | '\u{23F8}'..='\u{23FA}'
            | '\u{24C2}' | '\u{25AA}' | '\u{25AB}' | '\u{25B6}' | '\u{25C0}'
            | '\u{25FB}'..='\u{25FE}' | '\u{2600}'..='\u{27BF}' | '\u{2934}' | '\u{2935}'
            | '\u{2B05}'..='\u{2B07}' | '\u{2B1B}' | '\u{2B1C}' | '\u{2B50}' | '\u{2B55}'
            | '\u{1F000}'..='\u{1FAFF}')
    };
    let formed = |c: char| emoji(c) || c == '\u{FE0F}';
    match c {
        '\u{FE0F}' => before.is_some_and(emoji),
        '\u{200D}' if before.is_some_and(formed) => after.is_some_and(emoji),
        '\u{200C}' | '\u{200D}' => before.is_some_and(letter) && after.is_some_and(letter),
        _ => false,
    }
}

/// JSON as `--json` prints it: DEL, the C1 controls and characters that
/// hide or turn text around them written as `\uXXXX`, so a terminal shown
/// the line draws what's in it.
pub(crate) fn escaped(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        match ('\u{7f}'..='\u{9f}').contains(&c) || invisible(c) {
            true => {
                let mut units = [0u16; 2];
                for u in c.encode_utf16(&mut units) {
                    out += &format!("\\u{u:04x}");
                }
            }
            false => out.push(c),
        }
    }
    out
}

/// Whether `c` shows nothing itself but can hide, turn or change the text
/// around it.
pub fn invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_aside_is_a_block_on_its_own() {
        let mut said = Vec::new();
        let warning = Report::warning(sentence!("The Keychain refused it."));
        aside_to(&mut said, &warning.into(), &render::Ctx::plain());
        assert_eq!(
            String::from_utf8(said).unwrap(),
            "! The Keychain refused it.\n"
        );
        assert!(ASIDE.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn clean_drops_what_could_hide_text() {
        assert_eq!(clean("a\x1b]52;c;x\x07b\n"), "a]52;c;xb");
        assert_eq!(clean("ok\u{202E}gpj.exe\u{200B}"), "okgpj.exe");
        // One joiner stays between two characters it joins, as a family
        // and a Persian or Hindi word are written, and nowhere else.
        for name in [
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}.png",
            "\u{2764}\u{FE0F}\u{200D}\u{1F525}",
            "\u{26D3}\u{FE0F}\u{200D}\u{1F4A5}",
            "\u{1F642}\u{200D}\u{2194}\u{FE0F}",
            "\u{1F9D1}\u{200D}\u{27A1}\u{FE0F}",
            "\u{0645}\u{06CC}\u{200C}\u{062E}\u{0648}\u{0627}\u{0647}\u{0645}",
            "\u{0915}\u{094D}\u{200D}\u{0937}",
        ] {
            assert_eq!(clean(name), name);
            assert_eq!(clean_lines(name), name);
        }
        for (hidden, shown) in [
            ("a\u{200D}b\u{200C}c", "abc"),
            ("\u{0645}\u{200C}\u{200C}\u{062E}", "\u{0645}\u{062E}"),
            ("\u{0645}\u{200C}", "\u{0645}"),
            ("\u{1F468}\u{200D}a\u{FE0F}", "\u{1F468}a"),
            ("\u{1F468}\u{200C}\u{1F469}", "\u{1F468}\u{1F469}"),
            // An arrow, a line and a sign of mathematics are no emoji.
            ("\u{2192}\u{200D}\u{2192}\u{FE0F}", "\u{2192}\u{2192}"),
            ("\u{2500}\u{200D}\u{2500}", "\u{2500}\u{2500}"),
            ("\u{2264}\u{FE0F}\u{2A2F}\u{FE0F}", "\u{2264}\u{2A2F}"),
        ] {
            assert_eq!(clean(hidden), shown);
        }
        assert_eq!(
            clean_lines("a\x1b]52;c;x\x07b\r\n\tc\u{9b}2J\u{202E}"),
            "a]52;c;xb\n\tc2J"
        );
    }
}

#[cfg(test)]
link_test_kit::program!(system);
