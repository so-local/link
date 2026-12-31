//! The chat's prompt on a terminal: a line editor (rustyline) that edits
//! the line, recalls earlier messages with the arrow keys and keeps them,
//! each agent's, in its logs folder, which no sandbox is given.
//!
//! The editor owns the terminal only while it reads a line at the prompt.
//! While an answer streams, a line typed meanwhile (a question's code) is
//! read as the terminal gives it, so nothing the answer writes meets a
//! terminal in the editor's raw mode.

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use rustyline::ExternalPrinter;
use rustyline::error::ReadlineError;

/// How long the reader waits for a line typed while an answer streams
/// before it looks again whether the chat asks for the prompt.
const LOOK: Duration = Duration::from_millis(100);

/// A line editor's prompt, on a thread of its own: each line it reads
/// goes to `typed`, Ctrl-C at the prompt to `interrupted`, and Ctrl-D, or
/// a terminal gone, ends the lines.
pub(crate) struct Edited {
    wants: mpsc::Sender<()>,
    printer: Box<dyn ExternalPrinter + Send>,
}

impl link_agent::chat::Prompting for Edited {
    fn ask(&mut self) -> bool {
        self.wants.send(()).is_ok()
    }

    fn above(&mut self, text: &str) -> bool {
        self.printer.print(text.to_string()).is_ok()
    }
}

impl Edited {
    /// The editor for agent `agent`'s chat, its earlier messages read
    /// from its history file, reading on its own thread; None where
    /// rustyline can't start on this terminal.
    pub(crate) fn start(
        agent: &str,
        typed: tokio::sync::mpsc::Sender<String>,
        interrupted: tokio::sync::mpsc::Sender<()>,
    ) -> Option<Self> {
        let mut editor = rustyline::DefaultEditor::new().ok()?;
        let printer = Box::new(editor.create_external_printer().ok()?);
        let history = history(agent);
        // None kept yet is the first chat's, nothing to say.
        if history.exists() {
            link_format::Reported::reported(
                editor.load_history(&history),
                "read the chat's earlier lines",
            );
        }
        let (wants, asked) = mpsc::channel();
        std::thread::spawn(move || read(editor, &history, &asked, &typed, &interrupted));
        Some(Edited { wants, printer })
    }
}

/// `~/.lnk/data/agents/<agent>/logs/chat.history`: what the owner typed at
/// the agent's prompt, one message a line.
fn history(agent: &str) -> PathBuf {
    link_files::layout::AgentData::Logs
        .at(&link_files::installation_dir(), agent)
        .join(link_agent::constants::CHAT_HISTORY)
}

/// The reader: the editor at each prompt the chat asks for, and a line
/// typed while an answer streams read as the terminal gives it.
fn read(
    mut editor: rustyline::DefaultEditor,
    history: &std::path::Path,
    asked: &mpsc::Receiver<()>,
    typed: &tokio::sync::mpsc::Sender<String>,
    interrupted: &tokio::sync::mpsc::Sender<()>,
) {
    loop {
        match asked.try_recv() {
            Ok(()) => match editor.readline("> ") {
                Ok(line) => {
                    if !line.trim().is_empty() && editor.add_history_entry(line.as_str()).is_ok() {
                        if let Some(folder) = history.parent() {
                            link_format::Reported::reported(
                                std::fs::create_dir_all(folder),
                                "make the chat history's folder",
                            );
                        }
                        link_format::Reported::reported(
                            editor.append_history(history),
                            "keep the chat's lines",
                        );
                    }
                    if typed.blocking_send(line).is_err() {
                        return;
                    }
                }
                // Ctrl-C at the prompt leaves, as it does with no editor.
                Err(ReadlineError::Interrupted) => {
                    if interrupted.blocking_send(()).is_err() {
                        return;
                    }
                }
                Err(_) => return,
            },
            Err(mpsc::TryRecvError::Disconnected) => return,
            Err(mpsc::TryRecvError::Empty) => {
                if !waiting() {
                    continue;
                }
                let mut line = String::new();
                match std::io::stdin().lock().read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        let line = line.trim_end_matches(['\n', '\r']).to_string();
                        if typed.blocking_send(line).is_err() {
                            return;
                        }
                    }
                }
            }
        }
    }
}

/// Whether a line waits on stdin, after at most [`LOOK`].
fn waiting() -> bool {
    let mut fd = libc::pollfd {
        fd: libc::STDIN_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    let wait = i32::try_from(LOOK.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: one pollfd, ours, for the call's length.
    unsafe { libc::poll(&mut fd, 1, wait) > 0 }
}
