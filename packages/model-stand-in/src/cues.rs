//! What a script's cues and judgements add to a turn: a goal judged, a
//! cued note saved, an answer slowed or broken off partway.

use std::time::Duration;

use serde_json::{Value, json};

use crate::deciding::{self, Call, Said};
use crate::turn::{Turn, text_of};
use crate::{Piece, Script};

/// What `script` says to `turn`, read from `body`: a judgement, a note
/// saved, else what [`deciding::decide`] says.
pub fn decide(script: &Script, echo: Option<&regex::Regex>, turn: &Turn, body: &Value) -> Said {
    if let Some(judge) = &script.judge {
        let every = every_text(body);
        if every.contains(&judge.asked) {
            let said = match every.contains(&judge.holds) {
                true => &judge.holding,
                false => &judge.going,
            };
            return Said::Text(said.clone());
        }
    }
    if let Some(notes) = &script.notes
        && !turn.answered
        && !turn.none
        && turn.text.contains(&notes.asked)
        && turn.tools.contains(&notes.tool)
        && let Some(note) = (turn.said.iter())
            .flat_map(|said| said.lines())
            .filter_map(|line| line.strip_prefix(notes.cue.as_str()))
            .map(str::trim)
            .rfind(|note| !note.is_empty())
    {
        return Said::calls(vec![Call {
            name: notes.tool.clone(),
            arguments: json!({ notes.argument.clone(): note }),
            id: None,
        }]);
    }
    if let Some(skills) = &script.skills
        && turn.tools.contains(&skills.tool)
    {
        return skilled(skills, turn);
    }
    deciding::decide(script, echo, turn)
}

/// What a turn offering `skills`' tool is answered: the skill its owner's
/// words pick read, then `say` once it's read.
fn skilled(skills: &crate::Skills, turn: &Turn) -> Said {
    if turn.answered || turn.none {
        return Said::Text(skills.say.clone());
    }
    let words: Vec<String> = (turn.text.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| word.chars().count() > 3)
        .map(str::to_lowercase)
        .collect();
    // The list, a line `- <name>: <description>` each, until the next
    // heading.
    let listed = (turn.instructions.split_once(skills.listed.as_str()))
        .map(|(_, list)| list)
        .unwrap_or_default();
    let picked = (listed.lines().skip(1))
        .take_while(|line| !line.starts_with('#'))
        .filter_map(|line| line.strip_prefix("- ")?.split_once(": "))
        .find(|(_, about)| words.iter().any(|word| about.to_lowercase().contains(word)));
    match picked {
        Some((name, _)) => Said::calls(vec![Call {
            name: skills.tool.clone(),
            arguments: json!({ skills.argument.clone(): skills.path.replace("{name}", name) }),
            id: None,
        }]),
        None => Said::Text(skills.none.clone()),
    }
}

/// The script a streamed answer to `turn` is written by, and how long its
/// pieces come apart: `slow`'s two pieces its seconds apart, or
/// `partway`'s two pieces, the second never sent.
pub fn paced(script: &Script, turn: &Turn, body: &Value) -> (Script, Option<Duration>) {
    let mut paced = script.clone();
    if broken_off(script, body) {
        paced.pieces = 2;
        return (paced, None);
    }
    let seconds = script.slow.as_deref().and_then(|cue| {
        turn.text
            .lines()
            .map(|line| line.trim_start().trim_start_matches('>').trim_start())
            .filter_map(|line| line.strip_prefix(cue)?.strip_prefix(' '))
            .find_map(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
    });
    match seconds {
        Some(seconds) => {
            paced.pieces = 2;
            (paced, Some(Duration::from_secs(seconds)))
        }
        None => (paced, None),
    }
}

/// The status and message a line `<status cue> <code> <message>` in
/// `turn` asks it to be refused with, quoted with `> ` or not: none for a
/// script with no such cue, a turn with no such line, or a code that
/// isn't an HTTP error's.
pub fn status(script: &Script, turn: &Turn) -> Option<(u16, String)> {
    let cue = script.status.as_deref()?;
    turn.text
        .lines()
        .map(|line| line.trim_start().trim_start_matches('>').trim_start())
        .filter_map(|line| line.strip_prefix(cue)?.strip_prefix(' '))
        .find_map(|rest| {
            let (code, message) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
            let code = code
                .parse::<u16>()
                .ok()
                .filter(|c| (400..=599).contains(c))?;
            let message = match message.trim() {
                "" => "refused",
                said => said,
            };
            Some((code, message.to_string()))
        })
}

/// Whether the request's last message ends with the script's `partway`
/// cue.
pub fn broken_off(script: &Script, body: &Value) -> bool {
    let Some(cue) = script.partway.as_deref() else {
        return false;
    };
    let last = (body["messages"].as_array().or(body["input"].as_array()))
        .and_then(|messages| messages.last())
        .map(|message| text_of(&message["content"]))
        .or_else(|| body["input"].as_str().map(str::to_string))
        .unwrap_or_default();
    last.trim_end().ends_with(cue)
}

/// A streamed answer to `path` broken off after its first piece of text:
/// that piece, then an error as that API streams one, and nothing after.
pub fn broken(path: &str, pieces: Vec<Piece>) -> Vec<Piece> {
    let Some(first) = pieces.iter().position(|p| p.text) else {
        return pieces;
    };
    let mut kept: Vec<Piece> = pieces.into_iter().take(first + 1).collect();
    let error = if path.ends_with("/messages") {
        "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n".to_string()
    } else if path.ends_with("/chat/completions") {
        "data: {\"error\":{\"message\":\"Overloaded\",\"type\":\"server_error\"}}\n\n".to_string()
    } else if path.ends_with("/responses") {
        "event: error\ndata: {\"type\":\"error\",\"code\":\"server_error\",\"message\":\"Overloaded\"}\n\n".to_string()
    } else {
        "{\"error\":\"Overloaded\"}\n".to_string()
    };
    kept.push(Piece {
        bytes: error.into_bytes(),
        text: false,
    });
    kept
}

/// Every text anywhere in a request, its instructions included.
fn every_text(body: &Value) -> String {
    let mut texts = Vec::new();
    let mut stack = vec![body];
    while let Some(value) = stack.pop() {
        match value {
            Value::String(text) => texts.push(text.as_str()),
            Value::Array(items) => stack.extend(items.iter().rev()),
            Value::Object(fields) => stack.extend(fields.values().rev()),
            _ => {}
        }
    }
    texts.join("\n")
}

#[cfg(test)]
mod tests;
