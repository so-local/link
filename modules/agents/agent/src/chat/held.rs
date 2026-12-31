//! The answers held for the next chat on their thread, which nobody waited
//! for.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use link_format::WithinExt;
use serde::{Deserialize, Serialize};

use super::CONNECTION;

/// How many answers are held, the latest: a schedule firing in a thread
/// nobody chats on fills nothing.
const HELD_KEPT: usize = 1000;

/// The most of an answer held, in bytes: past it, the answer is cut, and
/// says where it is whole (its conversation).
const HELD_MAX: usize = 64 << 10;

/// An answer held for the next chat on its thread: a line of
/// `held.jsonl`, naming its schema.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HeldAnswer {
    thread: String,
    pub(super) text: String,
}

link_files::specification!(HeldAnswer, include_str!("held.schema.toml"));

/// Each held answer, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<HeldAnswer>()
}

/// The answers in `link` threads to messages from others, which nobody
/// waited for, held for the next chat on each thread: one JSON line each,
/// in the agent's own folder for the connection, which only its user reads
/// and its harness never reaches.
#[derive(Clone, Debug)]
pub struct Held {
    path: PathBuf,
}

impl Held {
    /// Agent `agent`'s: `~/.lnk/safe/agents/<agent>/connections/link/held.jsonl`.
    pub fn of(agent: &str) -> Self {
        Self::at(&crate::bridge::state(agent, CONNECTION).join("held.jsonl"))
    }

    /// Those kept at `path`.
    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }

    /// Holds `text`, an answer in `thread`, for the next chat on it.
    /// Past [`HELD_MAX`], it's cut, saying where it's whole. A question is
    /// held as a terminal shows it.
    pub fn keep(&self, thread: &str, text: &str) -> anyhow::Result<()> {
        let text = &link_connection_contract::rich::unmarked(text);
        let (_lock, mut held) = self.locked()?;
        held.push(HeldAnswer {
            thread: thread.to_string(),
            text: cut(text, thread),
        });
        let extra = held.len().saturating_sub(HELD_KEPT);
        held.drain(..extra);
        self.write(&held)
    }

    /// The answers held for `thread`, in order, no longer held.
    pub fn take(&self, thread: &str) -> anyhow::Result<Vec<String>> {
        self.take_if(thread, |_| true)
    }

    /// [`Self::take`], of those `wanted` alone.
    pub(super) fn take_if(
        &self,
        thread: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> anyhow::Result<Vec<String>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let (_lock, held) = self.locked()?;
        let (taken, kept): (Vec<HeldAnswer>, Vec<HeldAnswer>) = held
            .into_iter()
            .partition(|answer| answer.thread == thread && wanted(&answer.text));
        if !taken.is_empty() {
            self.write(&kept)?;
        }
        Ok(taken.into_iter().map(|answer| answer.text).collect())
    }

    /// Whether any is held for `thread`.
    pub(super) fn any(&self, thread: &str) -> anyhow::Result<bool> {
        if !self.path.exists() {
            return Ok(false);
        }
        let (_lock, held) = self.locked()?;
        Ok(held.iter().any(|answer| answer.thread == thread))
    }

    /// What a chat on `thread` shows under [`WHILE_AWAY`] of what's held:
    /// the thread's own, then those sent to the terminal, where it's to show
    /// them (`terminal`). Each is held still, until the chat has shown it
    /// ([`Self::let_go`]). The caller holds the lock of each thread it shows
    /// ([`Self::taking`]).
    pub(super) fn waiting(&self, thread: &str, terminal: bool) -> anyhow::Result<Vec<HeldAnswer>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let (_lock, held) = self.locked()?;
        let (own, rest): (Vec<_>, Vec<_>) =
            held.into_iter().partition(|answer| answer.thread == thread);
        let sent = rest
            .into_iter()
            .filter(|one| terminal && one.thread == CONNECTION);
        Ok(own.into_iter().chain(sent).collect())
    }

    /// How many are held for each of the owner's chats but `thread`. A
    /// webhook's conversation is told apart, in its own words.
    pub(super) fn elsewhere(&self, thread: &str) -> anyhow::Result<BTreeMap<String, usize>> {
        let mut waiting = BTreeMap::new();
        if self.path.exists() {
            let (_lock, held) = self.locked()?;
            for one in held {
                if super::is_chat(&one.thread) && one.thread != thread {
                    *waiting.entry(one.thread).or_default() += 1;
                }
            }
        }
        Ok(waiting)
    }

    /// Holds each of `shown` no longer: a chat showed it. One held since in
    /// the same words is another, and stays.
    pub(super) fn let_go(&self, shown: &[HeldAnswer]) -> anyhow::Result<()> {
        if shown.is_empty() {
            return Ok(());
        }
        let (_lock, mut held) = self.locked()?;
        for answer in shown {
            // None: another chat's turn printed it meanwhile.
            if let Some(at) = held.iter().position(|one| one == answer) {
                held.remove(at);
            }
        }
        self.write(&held)
    }

    /// For a test: what [`Self::waiting`] says, shown at once.
    #[cfg(test)]
    pub fn away(&self, thread: &str) -> anyhow::Result<Vec<String>> {
        let waiting = self.waiting(thread, true)?;
        self.let_go(&waiting)?;
        Ok(waiting.into_iter().map(|answer| answer.text).collect())
    }

    /// Marks `text`, the answer a chat on `thread` printed as its turn
    /// ended, seen: what that turn held in its words for the thread or the
    /// terminal (the same message sent to `cli`) is no longer held, so it
    /// never shows under [`WHILE_AWAY`]. An answer held after, in the same
    /// words, is another, and shows.
    pub fn seen(&self, thread: &str, text: &str) -> anyhow::Result<()> {
        if !self.path.exists() {
            return Ok(());
        }
        let (_lock, held) = self.locked()?;
        let before = held.len();
        let kept: Vec<HeldAnswer> = held
            .into_iter()
            .filter(|answer| {
                let here = answer.thread == thread || answer.thread == CONNECTION;
                !(here && answer.text.trim() == cut(text, &answer.thread).trim())
            })
            .collect();
        if kept.len() == before {
            return Ok(());
        }
        self.write(&kept)
    }

    /// Thread `thread`'s lock, held while a chat on it takes what its
    /// harness kept: two chats on one thread never both show one answer.
    pub(super) fn taking(&self, thread: &str) -> anyhow::Result<std::fs::File> {
        let lock = self.lock_of(thread)?;
        lock.lock()?;
        Ok(lock)
    }

    /// [`Self::taking`], none while another chat holds it.
    pub(super) fn taking_now(&self, thread: &str) -> anyhow::Result<Option<std::fs::File>> {
        let lock = self.lock_of(thread)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
        }
    }

    fn lock_of(&self, thread: &str) -> anyhow::Result<std::fs::File> {
        let dir = self.path.parent().within("no folder for held answers")?;
        link_files::create_private_dir(dir).within(format!("making {}", dir.display()))?;
        let hex: String = thread.bytes().map(|b| format!("{b:02x}")).collect();
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(format!("{hex}.lock")))?;
        Ok(lock)
    }

    /// Its answers, locked for one reader and writer. Those that can't be
    /// read are logged, and one line for the terminal stands for them.
    fn locked(&self) -> anyhow::Result<(std::fs::File, Vec<HeldAnswer>)> {
        let dir = self.path.parent().within("no folder for held answers")?;
        link_files::create_private_dir(dir).within(format!("making {}", dir.display()))?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.path.with_extension("lock"))?;
        lock.lock()?;
        let mut unread = 0;
        let mut held: Vec<HeldAnswer> = match std::fs::read(&self.path) {
            Ok(lines) => lines
                .split(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
                .filter_map(|line| match link_files::saved::parse_line(line) {
                    Ok(answer) => Some(answer),
                    Err(err) => {
                        let at = self.path.display();
                        link_format::daemon::warn!("an answer held in {at} is left out: {err:#}");
                        unread += 1;
                        None
                    }
                })
                .collect(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(err) => return Err(err).within("reading the held answers"),
        };
        if unread > 0 {
            held.push(HeldAnswer {
                thread: CONNECTION.into(),
                text: left_out(unread),
            });
        }
        Ok((lock, held))
    }

    /// `held` written, or the file gone when there are none.
    fn write(&self, held: &[HeldAnswer]) -> anyhow::Result<()> {
        if held.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                _ => Ok(()),
            };
        }
        let mut text = Vec::new();
        for answer in held {
            text.extend(link_files::saved::line(answer)?);
        }
        link_files::write_private(&self.path, &text)
            .within(format!("writing {}", self.path.display()))
    }
}

/// What stands for `unread` held answers that couldn't be read.
fn left_out(unread: usize) -> String {
    let answers = match unread {
        1 => "1 answer".to_string(),
        unread => format!("{unread} answers"),
    };
    format!(
        "[left out {answers} held for you that couldn't be read: lnk agent chat list names \
         the conversations, which have every answer whole]"
    )
}

/// `text`, cut at [`HELD_MAX`] (on a character's edge) with a line saying
/// `lnk agent chat show <thread>` has it whole.
fn cut(text: &str, thread: &str) -> String {
    if text.len() <= HELD_MAX {
        return text.to_string();
    }
    let mut end = HELD_MAX;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n[cut at {} KB: lnk agent chat show {thread} has it whole]",
        &text[..end],
        HELD_MAX >> 10
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A held answer that can't be read is said to be left out, once, and
    /// the others still show.
    #[test]
    fn a_held_answer_that_cant_be_read_is_said_to_be_left_out() {
        let dir = link_test_kit::TempDir::new("chat-held-unread");
        let held = Held::at(&dir.join("held.jsonl"));
        held.keep("link:main", "First.").unwrap();
        let mut lines = std::fs::read(&held.path).unwrap();
        lines.extend(b"{\"thread\": \"link:main\", \xff\n");
        std::fs::write(&held.path, lines).unwrap();
        held.keep("link:main", "Second.").unwrap();
        let away = held.away("link:main").unwrap();
        assert_eq!(away, ["First.", "Second.", left_out(1).as_str()]);
        assert!(held.away("link:main").unwrap().is_empty());
    }

    /// A question's block is a chat's Markdown, which a terminal shows set in.
    #[test]
    fn a_held_question_is_its_words_alone() {
        let dir = link_test_kit::TempDir::new("chat-held-question");
        let held = Held::at(&dir.join("held.jsonl"));
        let block = link_connection_contract::rich::verbatim("question", "run ```wipe```?");
        held.keep("link:main", &format!("{block}\nReply ab12 for yes."))
            .unwrap();
        assert_eq!(
            held.take("link:main").unwrap(),
            ["  run ```wipe```?\n\nReply ab12 for yes."]
        );
    }

    #[test]
    fn only_the_latest_are_held() {
        let dir = link_test_kit::TempDir::new("chat-held-cap");
        let held = Held::at(&dir.join("held.jsonl"));
        for n in 0..HELD_KEPT + 2 {
            held.keep("chat:mainmainmain", &n.to_string()).unwrap();
        }
        let taken = held.take("chat:mainmainmain").unwrap();
        assert_eq!(taken.len(), HELD_KEPT);
        assert_eq!(taken[0], "2");
    }

    #[test]
    fn a_held_answer_is_cut_saying_where_it_is_whole() {
        assert_eq!(cut("short", "chat:mainmainmain"), "short");
        let long = "é".repeat(HELD_MAX);
        let held = cut(&long, "chat:mainmainmain");
        assert!(held.len() < HELD_MAX + 100, "{}", held.len());
        assert!(
            held.ends_with("\n[cut at 64 KB: lnk agent chat show chat:mainmainmain has it whole]")
        );
    }

    #[test]
    fn a_later_answer_with_a_printed_answers_words_still_shows() {
        let dir = link_test_kit::TempDir::new("chat-held-again");
        let held = Held::at(&dir.join("held.jsonl"));
        // A chat printed its turn's answer; later a background command's
        // ending is answered in the same words, held for the next chat.
        held.seen("link:main", "test-ok").unwrap();
        held.keep("link:main", "test-ok").unwrap();
        assert_eq!(held.away("link:main").unwrap(), ["test-ok"]);
    }

    #[test]
    fn a_message_sent_to_the_terminal_in_the_turn_a_chat_printed_never_shows_again() {
        let dir = link_test_kit::TempDir::new("chat-held-relay");
        let held = Held::at(&dir.join("held.jsonl"));
        // The turn sends its answer to `cli` too, held as it runs; then the
        // chat prints the turn's answer.
        held.keep(CONNECTION, "Sent.").unwrap();
        held.keep(CONNECTION, "Something else.").unwrap();
        held.seen("link:main", "Sent.").unwrap();
        assert_eq!(held.away("link:main").unwrap(), ["Something else."]);
    }

    /// A chat that's paused as it prints holds up no other of the agent's:
    /// what's sent to the terminal is its to show, or a later chat's.
    #[test]
    fn a_paused_chat_holds_up_no_other() {
        let dir = link_test_kit::TempDir::new("chat-held-paused");
        let held = Held::at(&dir.join("held.jsonl"));
        let paused = held.taking_now(CONNECTION).unwrap();
        assert!(paused.is_some());
        assert!(held.taking_now(CONNECTION).unwrap().is_none());
        held.keep(CONNECTION, "To the terminal.").unwrap();
        held.keep("chat:mainmainmain", "Its own.").unwrap();
        let texts = |terminal| -> Vec<String> {
            let waiting = held.waiting("chat:mainmainmain", terminal).unwrap();
            waiting.into_iter().map(|one| one.text).collect()
        };
        assert_eq!(texts(false), ["Its own."]);
        drop(paused);
        assert!(held.taking_now(CONNECTION).unwrap().is_some());
        assert_eq!(texts(true), ["Its own.", "To the terminal."]);
    }
}
