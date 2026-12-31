//! Compaction: what a conversation's oldest turns leave behind. Once the
//! conversation fills the share of the window its spec says (`[window]
//! compact_at`), the window's start moves on at a drop point, as it
//! always does, and what leaves is summarized. The turn answers first,
//! with the window it last sent, which the room `compact_at` leaves
//! still holds; then the model is asked, with that same prompt and its
//! answer, so the provider's cache holds for all of it, to save what
//! matters to its notes where it has a tool to (`[window] save_notes`),
//! and to write a summary of what leaves. The summary is an event of its
//! own, never changed, and the window starts with it until the next drop
//! point, so the provider's cache holds between the two. A window that
//! outgrew even that room is summarized first, from what leaves alone.
//!
//! The turn makes the calls ([`crate::turn`]); here is what they're made
//! of.

use crate::event::{self, Event};
use crate::window;

/// The tool that saves to the agent's notes: the only one called while
/// it compacts.
pub const REMEMBER: &str = "notepad__remember";

/// The start of a request for a summary.
macro_rules! leaves {
    () => {
        "[Link: everything above is about to leave your window. "
    };
}

/// What a summary holds, and how it's written. The one before leaves with
/// the rest, so what this one doesn't carry over is gone.
macro_rules! summary {
    () => {
        "nswer with a summary to keep in its place, as notes to yourself and nothing else: who \
and what this is about, what was asked and done, each decision with what was chosen, what your \
owner allowed or refused, what's still open, the names, numbers and dates that matter, and what \
still holds of an earlier summary. Say whose words aren't your owner's.]"
    };
}

/// What the model is asked to write, when it has no notes to save to.
pub const SUMMARIZE: &str = concat!(leaves!(), "A", summary!());

/// What it's asked when it has: to save first, then write.
pub const SAVE_AND_SUMMARIZE: &str = concat!(
    leaves!(),
    "First save anything in it worth remembering past this conversation to your notes, with \
notepad__remember: what you learned about your owner, their preferences, and what was \
decided. Then a",
    summary!()
);

/// The most files a summary names, the latest written.
const FILES_MAX: usize = 40;

/// What a summary's files are said with ([`with_files`]).
const FILES: &str = "[Link: the latest files you wrote in this conversation before this point, \
at most 40, the newest last. They may hold what the summary doesn't, so read them before you ask your owner \
again:]";

/// The files written by what a summary covers, the latest last: those the
/// summary `before` it names, then those of the calls in `leaving` that a
/// tool answered without failing.
pub fn files(before: Option<&Event>, leaving: &[Event]) -> Vec<String> {
    let mut files = before.map_or_else(Vec::new, |summary| summary.files.clone());
    let made = |id: &str| {
        let answered = |e: &&Event| e.role == event::TOOL && e.call.as_deref() == Some(id);
        leaving.iter().find(answered).is_some_and(|e| !e.failed)
    };
    for call in leaving.iter().flat_map(|event| &event.calls) {
        let Some(file) = crate::acp::history::written(call).filter(|_| made(&call.id)) else {
            continue;
        };
        let file = link_format::clean(file);
        files.retain(|named| *named != file);
        files.push(file);
    }
    files.split_off(files.len().saturating_sub(FILES_MAX))
}

/// About how many tokens `summary` takes at the window's head.
pub fn tokens(summary: &Event) -> usize {
    window::text_tokens(&with_files(summary))
}

/// `summary`'s words, then the files it names.
pub fn with_files(summary: &Event) -> String {
    let mut text = summary.text.clone();
    if !summary.files.is_empty() {
        text.push_str(&format!("\n\n{FILES}"));
        for file in &summary.files {
            text.push_str(&format!("\n- {file}"));
        }
    }
    text
}

/// A call of another tool while it compacts and saves.
pub const NOT_WHILE_SAVING: &str =
    "Not called: only notepad__remember is called while the conversation is summarized.";

/// A call while it compacts with nothing to save.
pub const NOT_WHILE_SUMMARIZING: &str =
    "Not called: nothing is called while the conversation is summarized.";

/// How much of the first message that stays a request quotes.
const QUOTED: usize = 80;

/// What the model is asked, saving first or not, when what's above it
/// leaves up to `staying`, the first message that stays: everything, with
/// none ([`SUMMARIZE`], [`SAVE_AND_SUMMARIZE`]); else everything before
/// that message, quoted by its start.
pub fn request(save: bool, staying: Option<&Event>) -> String {
    let whole = match save {
        true => SAVE_AND_SUMMARIZE,
        false => SUMMARIZE,
    };
    let Some(staying) = staying else {
        return whole.to_string();
    };
    let line = staying
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut start: String = line.chars().take(QUOTED).collect();
    if start.len() < line.len() {
        start.push_str("...");
    }
    let before = format!(
        "[Link: everything above the message that begins \"{}\" is about to leave your window; \
that message and what follows it stay.",
        start.replace('"', "'")
    );
    whole.replacen(
        "[Link: everything above is about to leave your window.",
        &before,
        1,
    )
}

/// The summary a window starts with: the latest of `events`.
pub fn head(events: &[Event]) -> Option<&Event> {
    events.iter().rev().find(|e| e.role == event::SUMMARY)
}

/// What leaves the window for a summary, when it starts at `events[start]`
/// and the summary before covers the events before number `covered`:
/// those in between.
pub fn leaving(events: &[Event], start: usize, covered: u64) -> &[Event] {
    let before = &events[..start.min(events.len())];
    let from = before
        .iter()
        .position(|e| e.seq >= covered)
        .unwrap_or(before.len());
    &before[from..]
}

/// As many of the newest of `leaving` as fit `budget`, from a message or a
/// round of calls, and at least the last of those: a request to summarize
/// them never outgrows the window.
pub fn newest(leaving: &[Event], budget: usize) -> &[Event] {
    let mut kept = 0usize;
    let mut first = leaving.len();
    for (i, event) in leaving.iter().enumerate().rev() {
        kept = kept.saturating_add(window::tokens(event));
        if kept > budget {
            break;
        }
        first = i;
    }
    // Never from a tool's answer, which would be left without its call.
    let begins = |i: &usize| leaving[*i].role == event::ASSISTANT || window::opens(leaving, *i);
    let first = (first..leaving.len())
        .find(begins)
        .or_else(|| (0..first).rev().find(begins))
        .unwrap_or(0);
    &leaving[first..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(seq: u64, role: &str, words: usize) -> Event {
        Event {
            seq,
            role: role.into(),
            text: "word ".repeat(words),
            ..Event::default()
        }
    }

    #[test]
    fn a_request_says_what_stays() {
        assert_eq!(request(false, None), SUMMARIZE);
        assert_eq!(request(true, None), SAVE_AND_SUMMARIZE);
        let staying = said(9, event::USER, 40);
        let asked = request(true, Some(&staying));
        assert!(asked.starts_with("[Link: everything above the message that begins \"word word"));
        assert!(asked.contains("...\" is about to leave your window; that message"));
        assert!(asked.contains("notepad__remember"));
        assert!(asked.ends_with("aren't your owner's.]"));
        assert!(!request(false, Some(&staying)).contains("notepad__remember"));
    }

    /// Every file written is named, once, where it was last written, with
    /// those the summary before named. A read, and a write that failed or
    /// was never answered, isn't.
    #[test]
    fn a_summary_names_the_files_written() {
        let call = |id: &str, name: &str, file: &str| event::Call {
            id: id.into(),
            name: name.into(),
            arguments: serde_json::json!({"file_path": file}),
        };
        let answer = |id: &str, failed: bool| Event {
            role: event::TOOL.into(),
            call: Some(id.into()),
            failed,
            ..Event::default()
        };
        let before = Event {
            files: vec!["old.md".into(), "trip.md".into()],
            ..said(1, event::SUMMARY, 4)
        };
        let leaving = [
            Event {
                calls: vec![
                    call("1", "file__write", "plan.md"),
                    call("2", "file__edit", "trip.md"),
                    call("3", "file__read", "read.md"),
                    call("4", "file__write", "refused.md"),
                    call("5", "file__write", "unanswered.md"),
                ],
                ..said(2, event::ASSISTANT, 4)
            },
            answer("1", false),
            answer("2", false),
            answer("3", false),
            answer("4", true),
        ];
        let named = files(Some(&before), &leaving);
        assert_eq!(named, ["old.md", "plan.md", "trip.md"]);
        let text = with_files(&Event {
            files: named,
            ..before.clone()
        });
        assert!(text.starts_with(&before.text), "{text}");
        assert!(text.ends_with("- old.md\n- plan.md\n- trip.md"), "{text}");
        let none = said(3, event::SUMMARY, 4);
        assert_eq!(with_files(&none), none.text);
        // Only the latest, however many there are.
        let many = Event {
            files: (0..100).map(|n| format!("{n}.md")).collect(),
            ..before
        };
        let latest = files(Some(&many), &leaving);
        assert_eq!(latest.len(), FILES_MAX);
        assert!(FILES.contains(&format!("at most {FILES_MAX},")));
        assert_eq!(latest.last().unwrap(), "trip.md");
    }

    #[test]
    fn the_head_is_the_latest_summary() {
        let mut events: Vec<Event> = (1..=6)
            .map(|n| said(n, [event::USER, event::ASSISTANT][n as usize % 2], 4))
            .collect();
        assert!(head(&events).is_none());
        events.push(Event {
            covers: 3,
            ..said(7, event::SUMMARY, 4)
        });
        events.push(said(8, event::USER, 4));
        events.push(Event {
            covers: 5,
            ..said(9, event::SUMMARY, 4)
        });
        assert_eq!(head(&events).unwrap().covers, 5);
    }

    #[test]
    fn what_leaves_is_what_the_summary_before_didnt_cover() {
        // 1 user, 2 agent, 3 user, 4 agent, 5 summary (covers 3), 6 user ...
        let mut events = vec![
            said(1, event::USER, 40),
            said(2, event::ASSISTANT, 40),
            said(3, event::USER, 40),
            said(4, event::ASSISTANT, 40),
            Event {
                covers: 3,
                ..said(5, event::SUMMARY, 40)
            },
            said(6, event::USER, 40),
            said(7, event::ASSISTANT, 40),
            said(8, event::USER, 40),
        ];
        // The window starts at 8: 3, 4, 6 and 7 leave, the summary not.
        let left: Vec<u64> = leaving(&events, 7, 3)
            .iter()
            .filter(|e| e.role != event::SUMMARY)
            .map(|e| e.seq)
            .collect();
        assert_eq!(left, [3, 4, 6, 7]);
        // No summary before: from the first.
        assert_eq!(leaving(&events, 7, 1)[0].seq, 1);
        // Only the newest that fit, and the last at least.
        let all = leaving(&events, 7, 1);
        assert_eq!(newest(all, 10_000)[0].seq, 1);
        assert_eq!(newest(all, 120)[0].seq, 6);
        assert_eq!(newest(all, 5)[0].seq, 7);
        assert!(newest(&[], 5).is_empty());
        // Nothing leaves at the start.
        events.truncate(2);
        assert!(leaving(&events, 0, 1).is_empty());
    }
}
