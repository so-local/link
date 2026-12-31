//! An open chat in a terminal: each line sent, its answer shown as it
//! comes, and what came meanwhile shown above the prompt.

use super::*;

/// A conversation, in a terminal: each line from `lines` sent in `chat`,
/// its answer written to `out` as it comes, until the lines end (Ctrl-D)
/// or an interrupt (Ctrl-C) comes at the prompt. An interrupt while an
/// answer comes stops it. Meanwhile, each answer nobody
/// waited for (a reminder) shows as it's handed over.
#[expect(
    clippy::disallowed_methods,
    reason = "the chat's own period of looking"
)]
pub async fn converse(
    chat: &mut Chat,
    first: Option<String>,
    lines: &mut tokio::sync::mpsc::Receiver<String>,
    interrupts: &mut tokio::sync::mpsc::Receiver<()>,
    prompt: &mut dyn Prompting,
    out: &mut dyn Screen,
) -> anyhow::Result<()> {
    let _live = chat.live();
    chat.show_away(out, true).await?;
    chat.say_elsewhere(out)?;
    // Why those answers couldn't be asked for, said once while it lasts.
    let mut said = None;
    // Lines typed while a turn ran, its questions' codes aside.
    let mut typed = std::collections::VecDeque::new();
    let mut first = first;
    loop {
        // The first message given, shown as though typed.
        let line = if let Some(first) = first.take() {
            writeln!(out, "> {}", printable(&first))?;
            Some(first)
        } else if let Some(line) = typed.pop_front() {
            // Shown already, as it was typed.
            write!(out, "> ")?;
            Some(line)
        } else {
            if !prompt.ask() {
                write!(out, "> ")?;
                out.flush()?;
            }
            loop {
                tokio::select! {
                    line = lines.recv() => break line,
                    Some(()) = interrupts.recv() => break None,
                    () = tokio::time::sleep(LOOK_EVERY * 4) => {
                        // A reminder come meanwhile, above the prompt.
                        let mut above = Vec::new();
                        let handed = match chat.handed().await {
                            Ok(handed) => {
                                said = None;
                                show_come(&mut above, &handed.answers)?;
                                handed
                            }
                            // Started again: the next look reaches it.
                            Err(_) if chat.follows() => Handed::default(),
                            Err(err) => {
                                say_unasked(&mut above, &err, &mut said)?;
                                Handed::default()
                            }
                        };
                        if !above.is_empty() {
                            let above = String::from_utf8_lossy(&above).into_owned();
                            if !prompt.above(&above) {
                                writeln!(out)?;
                                out.write_all(above.as_bytes())?;
                                write!(out, "> ")?;
                                out.flush()?;
                            }
                            chat.shown(handed).await?;
                        }
                    }
                }
            }
        };
        let Some(line) = line else {
            writeln!(out)?;
            return Ok(());
        };
        if line.trim() == "/quit" {
            return Ok(());
        }
        if line.trim().is_empty() {
            continue;
        }
        chat.follows();
        let mut away = chat.show_away(out, false).await;
        // It was starting again as it was asked.
        if away.is_err() && chat.follows() {
            away = chat.show_away(out, false).await;
        }
        match away {
            Ok(()) => said = None,
            Err(err) => say_unasked(out, &err, &mut said)?,
        }
        match chat
            .turn_answering(&line, out, interrupts, Some((&mut *lines, &mut typed)))
            .await
        {
            Ok(Said::Answered(answer)) if answer.trim().is_empty() => {
                writeln!(out, "(no answer: lnk agent log show shows why)")?
            }
            Ok(Said::Answered(_) | Said::Commanded) => {}
            Ok(Said::Stopped(told)) => writeln!(out, "{}", printable(&told))?,
            Err(err) => writeln!(out, "{}", printable(&format!("{err:#}")))?,
        }
    }
}

/// How a chat's prompt asks for the next line: as a plain line it writes
/// `> ` before, read as the terminal gives it, or by a line editor that
/// writes its own prompt and edits and recalls the line.
pub trait Prompting: Send {
    /// Asks for the next line, which comes on the chat's lines; false when
    /// the chat writes its prompt itself.
    fn ask(&mut self) -> bool;
    /// Writes `text` above a prompt being edited; false when the chat
    /// writes it itself.
    fn above(&mut self, text: &str) -> bool;
}

/// A prompt the chat writes itself, its line read as the terminal or a
/// pipe gives it.
pub struct Plain;

impl Prompting for Plain {
    fn ask(&mut self) -> bool {
        false
    }

    fn above(&mut self, _text: &str) -> bool {
        false
    }
}
