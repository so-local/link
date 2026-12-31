//! What the stand-in says to a turn, as its [`Script`] decides.

use regex::Regex;
use serde_json::{Value, json};

use crate::Script;
use crate::turn::Turn;

/// What it says: text, or calls of offered tools with what it says
/// before them (empty for nothing).
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Text(String),
    Calls { before: String, calls: Vec<Call> },
}

impl Said {
    /// Calls of offered tools, with nothing said before them.
    pub fn calls(calls: Vec<Call>) -> Self {
        Self::Calls {
            before: String::new(),
            calls,
        }
    }
}

/// A call of an offered tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub name: String,
    pub arguments: Value,
    /// Its own ID, where a script names one.
    pub id: Option<String>,
}

/// What `script` says to `turn`, `echo` its compiled pattern.
pub fn decide(script: &Script, echo: Option<&Regex>, turn: &Turn) -> Said {
    let cued_by = &script.cues;
    if let Some(cue) = &cued_by.call
        && !turn.answered
        && !turn.none
    {
        match cued(cue, turn) {
            Ok(calls) if !calls.is_empty() => return Said::calls(calls),
            Ok(_) => {}
            // Said back, so the cue's author reads what was wrong.
            Err(why) => return Said::Text(why),
        }
    }
    if let Some(cue) = &cued_by.holds
        && let Some(text) = cues(turn).find_map(|line| after_cue(line, cue))
    {
        let text = text.trim();
        let holds = !text.is_empty() && turn.instructions.contains(text);
        return Said::Text(format!("{} {text}", if holds { "holds" } else { "lacks" }));
    }
    if let Some(cue) = &cued_by.results
        && turn.answered
        && cues(turn).any(|line| line.trim() == cue)
    {
        return Said::Text(turn.results.join("\n"));
    }
    // A turn's calls in order, each where its tool is offered: the next
    // after as many as were answered.
    if !turn.none
        && let Some(call) = script.turn.get(turn.results.len())
        && turn.tools.contains(&call.name)
    {
        return Said::calls(vec![Call {
            name: call.name.clone(),
            arguments: call.arguments.clone().unwrap_or_else(|| json!({})),
            id: call.id.clone(),
        }]);
    }
    for rule in &script.rules {
        if let Some(said) = ruled(rule, turn) {
            return said;
        }
    }
    if script.search
        && !turn.answered
        && !turn.none
        // Link Memory's search first (`memory__search`, an MCP tool), else
        // a harness's own memory search.
        && let Some(search) = turn
            .tools
            .iter()
            .find(|t| t.ends_with("memory__search"))
            .or_else(|| turn.tools.iter().find(|t| t.contains("memory") && t.contains("search")))
    {
        return Said::calls(vec![Call {
            name: search.clone(),
            arguments: json!({"query": "plans"}),
            id: None,
        }]);
    }
    let recall = &script.recall;
    if turn.text.contains(&recall.asked) {
        let told = turn
            .said
            .iter()
            .filter(|said| !said.contains(&recall.asked))
            .filter_map(|said| word_after(said, &recall.told))
            .next_back();
        return Said::Text(told.unwrap_or_else(|| recall.forgot.clone()));
    }
    if let Some(word) = word_after(&turn.text, &recall.told) {
        return Said::Text(word);
    }
    if script.exactly
        && let Some(word) = word_after(&turn.text, "Reply with exactly")
    {
        return Said::Text(word);
    }
    let mark = echo.and_then(|echo| echo.find(&turn.text));
    Said::Text(match mark {
        Some(mark) => format!("{} {}", script.otherwise, mark.as_str()),
        None => script.otherwise.clone(),
    })
}

/// What `rule` says to `turn`: none when the turn isn't its. It calls
/// before the tools' results come, or again after them, unless told to
/// call none.
fn ruled(rule: &crate::Rule, turn: &Turn) -> Option<Said> {
    if !turn.text.contains(&rule.when) {
        return None;
    }
    let picked = match rule.pick.as_deref() {
        Some(pick) => Some(picked(pick, &turn.text)?),
        None => None,
    };
    let calling = rule.tool.is_some() || !rule.calls.is_empty();
    if !calling || turn.none || (turn.answered && !rule.again) {
        return Some(Said::Text(rule.say.clone()));
    }
    let arguments = |given: &Option<Value>| {
        let mut arguments = given.clone().unwrap_or_else(|| json!({}));
        if let (Some(fields), Some(picked)) = (arguments.as_object_mut(), &picked) {
            fields.extend(picked.clone());
        }
        arguments
    };
    let first = (rule.tool.as_deref()).and_then(|pattern| {
        let pattern = tool_pattern(pattern);
        let tool = turn.tools.iter().find(|t| pattern.is_match(t))?;
        Some(Call {
            name: tool.clone(),
            arguments: arguments(&rule.arguments),
            id: None,
        })
    });
    let named = (rule.calls.iter())
        .filter(|call| turn.tools.contains(&call.name))
        .map(|call| Call {
            name: call.name.clone(),
            arguments: arguments(&call.arguments),
            id: call.id.clone(),
        });
    let calls: Vec<Call> = first.into_iter().chain(named).collect();
    Some(match calls.is_empty() {
        true => Said::Text(rule.no_tool.clone()),
        false => Said::Calls {
            before: rule.before.clone(),
            calls,
        },
    })
}

/// The groups `pick` names, as `text` matches it: none when it doesn't,
/// or isn't a pattern ([`picks`] refuses a script with one).
fn picked(pick: &str, text: &str) -> Option<serde_json::Map<String, Value>> {
    let pattern = Regex::new(pick).ok()?;
    let found = pattern.captures(text)?;
    Some(
        (pattern.capture_names().flatten())
            .filter_map(|name| Some((name.to_string(), found.name(name)?.as_str().into())))
            .collect(),
    )
}

/// Why a rule's `pick` isn't a pattern, if one isn't.
pub fn picks(script: &Script) -> Result<(), String> {
    for pick in script.rules.iter().filter_map(|rule| rule.pick.as_deref()) {
        Regex::new(pick).map_err(|err| format!("a rule's pick isn't a pattern: {err}"))?;
    }
    Ok(())
}

/// The word after `before` in `text`, without a sentence's last stop.
fn word_after(text: &str, before: &str) -> Option<String> {
    let (_, after) = text.rsplit_once(before)?;
    let word = after
        .trim_start()
        .trim_start_matches(':')
        .split_whitespace()
        .next()?;
    let word = word.trim_end_matches(['.', '!', '?', ',']);
    (!word.is_empty()).then(|| word.to_string())
}

/// The calls the owner's turn cues: one for each line `<cue> <part of a
/// tool's name> <JSON arguments>`, quoted (`> `) or not, whose part names
/// an offered tool, in order; why, when a cue's arguments aren't JSON.
fn cued(cue: &str, turn: &Turn) -> Result<Vec<Call>, String> {
    let mut calls = Vec::new();
    for rest in cues(turn).filter_map(|line| after_cue(line, cue)) {
        let rest = rest.trim();
        let (part, arguments) = rest.split_once(char::is_whitespace).unwrap_or((rest, "{}"));
        let Some(name) = turn.tools.iter().find(|t| t.contains(part)) else {
            continue;
        };
        let arguments = serde_json::from_str(arguments.trim())
            .map_err(|err| format!("{cue} {part}: its arguments aren't JSON: {err}"))?;
        calls.push(Call {
            name: name.clone(),
            arguments,
            id: None,
        });
    }
    Ok(calls)
}

/// What follows `cue` and a space at the start of `line`: none for a line
/// that doesn't start with the cue.
fn after_cue<'a>(line: &'a str, cue: &str) -> Option<&'a str> {
    line.strip_prefix(cue)?.strip_prefix(' ')
}

/// The lines of the owner's turn, each quoted (`> `) or not, unquoted.
fn cues(turn: &Turn) -> impl Iterator<Item = &str> {
    turn.text
        .lines()
        .map(|line| line.trim_start().trim_start_matches('>').trim_start())
}

/// A rule's tool pattern, ignoring case; one that isn't a pattern matches
/// nothing.
fn tool_pattern(pattern: &str) -> Regex {
    Regex::new(&format!("(?i){pattern}"))
        .unwrap_or_else(|_| Regex::new("^$").expect("a pattern matching nothing"))
}

/// `text` in `n` pieces, the last one shorter.
pub fn pieces_of(text: &str, n: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let n = n.min(chars.len()).max(1);
    let size = chars.len().div_ceil(n).max(1);
    chars.chunks(size).map(|c| c.iter().collect()).collect()
}

/// A stand-in's count of a request's tokens: about four bytes a token.
pub fn tokens(body: &Value) -> usize {
    (body.to_string().len() / 4).max(1)
}

#[cfg(test)]
mod tests;
