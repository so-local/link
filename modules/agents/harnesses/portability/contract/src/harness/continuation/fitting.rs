//! What's given within the budget: what the agent remembers, and a text cut
//! to its beginning and end.

use super::{Context, DEFAULTS, PREAMBLE};

impl Context {
    /// What's left of the budget beside a prompt of `prompt_bytes`.
    pub(super) fn room(&self, prompt_bytes: usize) -> usize {
        (self.max_bytes).saturating_sub(prompt_bytes.saturating_add(DEFAULTS.record_overhead))
    }

    /// Current memory, and how it and the history after it are to be read,
    /// beside a prompt of `prompt_bytes`: with how many notes are left out or
    /// cut. History of `history` bytes leaves memory at least half the room.
    /// The notes go in the order they're kept in, what matters most first.
    pub(super) fn opening(
        &self,
        prompt_bytes: usize,
        history: usize,
    ) -> anyhow::Result<(String, usize)> {
        let left = self.room(prompt_bytes).saturating_sub(PREAMBLE.len());
        let mut room = (left / 2)
            .max(left.saturating_sub(history))
            .max(self.max_bytes / DEFAULTS.memory_fraction);
        let mut given = Vec::new();
        let mut short = 0;
        for note in &self.memory {
            let whole = serde_json::to_string(note)?;
            let fits = match whole.len() < room {
                true => Some(whole),
                false => {
                    short += 1;
                    cut(&note.text, room / 2, |text| {
                        let note = serde_json::json!({
                            "path": note.path, "text": text, "source": note.source,
                        });
                        note.to_string()
                    })
                }
            };
            if let Some(note) = fits {
                room -= note.len() + 1;
                given.push(note);
            }
        }
        let mut text = format!("{PREAMBLE}[{}]\n", given.join(","));
        if short > 0 {
            text.push_str(&format!(
                "[{short} of {} notes left out or cut here. See them whole with: lnk agent notepad show]\n",
                self.memory.len()
            ));
        }
        Ok((text, short))
    }
}

/// `text` as `written`, its middle left out so that it takes at most `room`
/// bytes: none where that leaves too little of it.
pub(super) fn cut(text: &str, room: usize, written: impl Fn(&str) -> String) -> Option<String> {
    let mut most = room.min(text.len());
    while most >= DEFAULTS.least_part {
        let start = &text[..text.floor_char_boundary(most / 2)];
        let end = &text[text.ceil_char_boundary(text.len() - most / 2)..];
        let left = text.len() - start.len() - end.len();
        let line = written(&format!("{start}\n[{left} bytes left out here]\n{end}"));
        if line.len() <= room {
            return Some(line);
        }
        most = most.saturating_sub(line.len() - room);
    }
    None
}
