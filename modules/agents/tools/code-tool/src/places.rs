//! Places in files, as an answer lists them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};

use crate::beneath::read_beneath;
use crate::limits::limits;
use crate::lsp::{self, capped};
use crate::{Code, FILES, fenced};

/// A place in a file, as the model is shown it.
pub(crate) struct Place {
    /// Its path from the files folder, or whole outside it.
    pub path: String,
    pub line: u64,
    pub column: u64,
    /// Its line, for a file in the files folder.
    pub text: Option<String>,
}

impl Place {
    pub(crate) fn value(&self) -> Value {
        let mut value = json!({"path": self.path, "line": self.line, "column": self.column});
        if let Some(text) = &self.text {
            value["text"] = json!(text);
        }
        value
    }

    pub(crate) fn line(&self) -> String {
        match &self.text {
            Some(text) => format!("{}:{}:{}: {text}", self.path, self.line, self.column),
            None => format!("{}:{}:{}", self.path, self.line, self.column),
        }
    }
}

/// The text of each file read for one call, each read once: only files in
/// the files folder or a folder granted, whatever a server names, and none
/// through a link; and none more past the call's `deadline`.
pub(crate) struct Texts<'a> {
    code: &'a Code,
    deadline: Instant,
    /// Whether a file was left unread for want of time.
    late: bool,
    held: HashMap<PathBuf, Option<String>>,
    bytes: usize,
}

impl<'a> Texts<'a> {
    pub(crate) fn new(code: &'a Code, deadline: Instant) -> Self {
        Self {
            code,
            deadline,
            late: false,
            held: HashMap::new(),
            bytes: 0,
        }
    }

    /// The text of `path`, where it's one read.
    pub(crate) fn of(&mut self, path: &Path) -> Option<&str> {
        if !self.held.contains_key(path) {
            if Instant::now() >= self.deadline {
                self.late = true;
                return None;
            }
            // A file that can't be read is a place shown without its line.
            let text = read_beneath(self.code, path).ok();
            let size = text.as_ref().map_or(0, String::len);
            if self.bytes + size > limits().texts_max {
                self.held.clear();
                self.bytes = 0;
            }
            self.bytes += size;
            self.held.insert(path.to_path_buf(), text);
        }
        self.held.get(path)?.as_deref()
    }
}

impl Texts<'_> {
    /// What an answer says where a file was left unread for want of time.
    pub(crate) fn unread(&self) -> &'static str {
        match self.late {
            true => "\n(the call's time ran out: some places are given without their lines)",
            false => "",
        }
    }
}

/// Where a place is, as a server names it: its file as it's shown, its
/// line and its character in UTF-16, each from 0. Nothing is read to know
/// it, so any number are put in order and counted.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Spot {
    shown: String,
    line: u64,
    character: u64,
    path: PathBuf,
}

impl Spot {
    /// The place `uri` names at LSP position `position`.
    pub(crate) fn of(code: &Code, uri: &str, position: &Value) -> Option<Spot> {
        let path = lsp::path_of(uri)?;
        Some(Spot {
            shown: capped(&shown(code, &path), limits().path_max),
            line: position.get("line")?.as_u64()?,
            character: position.get("character")?.as_u64()?,
            path,
        })
    }

    /// It as the model is shown it, its line read from `texts`.
    pub(crate) fn place(self, texts: &mut Texts) -> Place {
        let row = usize::try_from(self.line)
            .ok()
            .and_then(|line| texts.of(&self.path)?.lines().nth(line));
        let column = row.map_or(self.character, |row| chars_of(row, self.character));
        Place {
            text: row.map(|row| capped(row.trim(), limits().line_max)),
            path: self.shown,
            line: self.line.saturating_add(1),
            column: column.saturating_add(1),
        }
    }
}

/// How `path` is shown: from the files folder, else from the home folder
/// (`~/...`), else whole.
pub(crate) fn shown(code: &Code, path: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(&code.files) {
        return relative.display().to_string();
    }
    match code
        .home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(relative) => format!("~/{}", relative.display()),
        None => path.display().to_string(),
    }
}

/// How many characters of `row` its first `units` UTF-16 units are.
pub(crate) fn chars_of(row: &str, units: u64) -> u64 {
    let mut seen = 0u64;
    let mut chars = 0u64;
    for c in row.chars() {
        if seen >= units {
            break;
        }
        seen += c.len_utf16() as u64;
        chars += 1;
    }
    chars
}

/// What an answer says when its server hadn't settled: it may not be all.
pub(crate) const UNSETTLED: &str = "\n(the language server was still working when the call's time ran out: \
    this may not be all)";

/// The answer giving what `call` found, as [`listing`] lists it, saying
/// whether that's all the server has (`complete`) and `note`.
pub(crate) fn answer_places(
    call: &str,
    (mut text, mut value): (String, Value),
    complete: bool,
    note: Option<String>,
) -> (String, Value) {
    if value.is_null() {
        value = json!({"places": [], "total": 0});
    }
    if value["total"] == 0 {
        text = match call {
            "definition" => "No definition found.".to_string(),
            _ => "No references found.".to_string(),
        };
    }
    if let Some(note) = note {
        text.push('\n');
        text.push_str(&note);
    }
    if !complete {
        text.push_str(UNSETTLED);
    }
    value["complete"] = json!(complete);
    (text, value)
}

/// `spots` in order, each once, as text and as data: fenced, up to the
/// most listed and the most bytes, the rest counted with the `more` left
/// out before. Only what's listed is read. Empty text for none.
pub(crate) fn listing(
    texts: &mut Texts,
    mut spots: Vec<Spot>,
    more: usize,
) -> anyhow::Result<(String, Value)> {
    spots.sort();
    spots.dedup();
    let total = spots.len() + more;
    // Listed until the most listed or the most bytes: the rest counted.
    let mut listed: Vec<Place> = Vec::new();
    let mut bytes = 0;
    for spot in spots.into_iter().take(limits().listed_max) {
        let place = spot.place(texts);
        bytes += place.line().len() + 1;
        if bytes > limits().answer_max {
            break;
        }
        listed.push(place);
    }
    let mut text = match total {
        0 => String::new(),
        // Each place shows its line of a file: third-party text.
        _ => fenced(
            link_untrusted::Kind::File,
            FILES,
            &listed
                .iter()
                .map(|p| p.line())
                .collect::<Vec<_>>()
                .join("\n"),
        )?,
    };
    if total > listed.len() {
        text.push_str(&format!("\n…and {} more", total - listed.len()));
    }
    text.push_str(texts.unread());
    let values: Vec<Value> = listed.iter().map(|p| p.value()).collect();
    Ok((text, json!({"places": values, "total": total})))
}
