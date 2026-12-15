//! The look: every role, symbol and spacing in one place, so tuning how
//! `lnk` looks is this file, and no command moves. And output's
//! settings, the formatter's axes: `[output]` in `~/Link/Safe/Link/settings.toml`,
//! each also a variable of its key's name (`LNK_OUTPUT_COLOR`).

use anstyle::{AnsiColor, Style};

use crate::Tone;

/// Where a block starts: the left edge. A heading, a paragraph, a
/// question and a marked line all start here.
pub const MARGIN: &str = "";
/// How far what a block holds is indented under it: a heading's block, a
/// report's why, Next's commands, a choice's options.
pub const INDENT: &str = "  ";
/// A list item's bullet, shared by terminal and plain output.
pub const BULLET: &str = "- ";
/// How wide a terminal's output grows unless `[output] width` says
/// otherwise, and a terminal's width when it can't be told.
pub const WIDTH: usize = 80;
/// The narrowest `[output] width` takes: below it, a field's label
/// leaves its value no room.
pub const NARROWEST: usize = 20;
/// Next's heading.
pub const NEXT: &str = "Next";
/// At most this many suggestions show.
pub const MOST_NEXT: usize = 5;
/// A spinner's frames, and how often one turns.
pub const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
pub const SPIN_EVERY: std::time::Duration = std::time::Duration::from_millis(100);
/// How often a wait with no terminal to draw on says it's still going,
/// so a log or a pipe never goes quiet for minutes.
pub const STILL_EVERY: std::time::Duration = std::time::Duration::from_secs(60);
/// A bar's width, in characters, and what it's drawn with: ASCII, so
/// every font has it.
pub const BAR: usize = 16;
pub const BAR_DONE: char = '#';
pub const BAR_LEFT: char = '-';
/// Between a table's columns, a tree's cells and a field's label and
/// value.
pub const GAP: &str = "  ";
/// Between a Next's command and its why, the whys lined up after it.
pub const WHY_GAP: usize = 3;
/// The one ellipsis: the end of a progress line, still going.
pub const ELLIPSIS: &str = "...";
/// Between the parts of a report's context line.
pub const SEPARATOR: &str = " \u{b7} ";
/// A tree's branches: a child, the last child, and the line past a child
/// with more below.
pub const BRANCH: &str = "\u{251c}\u{2500}\u{2500} ";
pub const LAST_BRANCH: &str = "\u{2514}\u{2500}\u{2500} ";
pub const TRUNK: &str = "\u{2502}   ";

/// The color of a tone's word: the terminal's own 16, so its theme sets
/// the shade.
pub const fn tone(tone: Tone) -> Style {
    match tone {
        Tone::Good => AnsiColor::Green.on_default(),
        Tone::Quiet => Style::new(),
        Tone::Warn => AnsiColor::Yellow.on_default(),
        Tone::Bad => AnsiColor::Red.on_default(),
    }
}

/// Faint: what places a line rather than says it, such as a log line's
/// time and IDs.
pub const FAINT: Style = Style::new().dimmed();

/// Bold: every command, a report's headline, the one key value, headings.
pub const BOLD: Style = Style::new().bold();

/// What a report or a success opens with, or a cell holds as a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Success,
    /// Done as far as it can go: the rest waits on the person.
    Waiting,
    Warning,
    Error,
    Refusal,
}

/// A mark in a setting of `symbols`, and its tone. `None` writes a word.
pub fn mark(mark: Mark, symbols: Symbols) -> (&'static str, Tone) {
    match (mark, symbols) {
        (Mark::Success, Symbols::Emoji) => ("\u{2705}", Tone::Good),
        (Mark::Waiting, Symbols::Emoji) => ("\u{231b}", Tone::Warn),
        // Two spaces: many terminals draw ⚠️ wider than they count it.
        (Mark::Warning, Symbols::Emoji) => ("\u{26a0}\u{fe0f} ", Tone::Warn),
        (Mark::Error, Symbols::Emoji) => ("\u{274c}", Tone::Bad),
        (Mark::Refusal, Symbols::Emoji) => ("\u{26d4}", Tone::Bad),
        (Mark::Success, Symbols::Plain) => ("\u{2713}", Tone::Good),
        (Mark::Waiting, Symbols::Plain) => ("\u{2026}", Tone::Warn),
        (Mark::Warning, Symbols::Plain) => ("!", Tone::Warn),
        (Mark::Error | Mark::Refusal, Symbols::Plain) => ("\u{2717}", Tone::Bad),
        (Mark::Success, Symbols::None) => ("", Tone::Quiet),
        (Mark::Waiting, Symbols::None) => ("waiting:", Tone::Warn),
        (Mark::Warning, Symbols::None) => ("warning:", Tone::Warn),
        (Mark::Error, Symbols::None) => ("error:", Tone::Bad),
        (Mark::Refusal, Symbols::None) => ("refused:", Tone::Bad),
    }
}

/// A mark as a value, in a cell or a field (a check, a row's state):
/// never an emoji, whose width a terminal may draw wider than it counts,
/// so columns stay lined up.
pub fn value_mark(mark: Mark, symbols: Symbols) -> (&'static str, Tone) {
    match (mark, symbols) {
        (Mark::Success, Symbols::None) => ("ok", Tone::Good),
        (Mark::Waiting, Symbols::None) => ("wait", Tone::Warn),
        (Mark::Warning, Symbols::None) => ("warn", Tone::Warn),
        (Mark::Error | Mark::Refusal, Symbols::None) => ("fail", Tone::Bad),
        (mark, _) => self::mark(mark, Symbols::Plain),
    }
}

/// `auto`, `always` or `never`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Auto,
    Always,
    Never,
}

/// `emoji`, `plain` (✓ ! ✗) or `none`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Symbols {
    Emoji,
    Plain,
    None,
}

/// How wide output on a terminal grows: at most `columns`, or, `off`,
/// as wide as the terminal. Written as a number of columns (`80`) or
/// `"off"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Columns(usize),
    Off,
}

impl Width {
    /// The word for no limit.
    const OFF: &str = "off";

    /// How wide output grows on a terminal `terminal` columns wide.
    pub fn on(self, terminal: usize) -> usize {
        match self {
            Width::Columns(columns) => terminal.min(columns),
            Width::Off => terminal,
        }
    }

    /// `text` as a width: `off`, or a number of columns no fewer than
    /// [`NARROWEST`].
    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            Self::OFF => Some(Width::Off),
            columns => columns
                .parse()
                .ok()
                .filter(|n| *n >= NARROWEST)
                .map(Width::Columns),
        }
    }
}

impl serde::Serialize for Width {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Width::Columns(columns) => serializer.serialize_u64(*columns as u64),
            Width::Off => serializer.serialize_str(Self::OFF),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Width {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Written {
            Columns(u64),
            Word(String),
        }
        let expected = || {
            serde::de::Error::custom(format!(
                "a width is a number of columns, at least {NARROWEST}, or \"{}\"",
                Width::OFF
            ))
        };
        match Written::deserialize(deserializer)? {
            Written::Columns(n) => Width::parse(&n.to_string()).ok_or_else(expected),
            Written::Word(word) => Width::parse(&word).ok_or_else(expected),
        }
    }
}

/// Output's settings, `[output]` in `~/Link/Safe/Link/settings.toml`, each key
/// also a variable ([`variable`]): a variable wins over the file, and
/// the file over the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub color: Choice,
    pub emphasis: Choice,
    pub symbols: Symbols,
    pub links: Choice,
    pub width: Width,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            color: Choice::Auto,
            emphasis: Choice::Auto,
            symbols: Symbols::Emoji,
            links: Choice::Auto,
            width: Width::Columns(WIDTH),
        }
    }
}

/// The variable a setting is also: `LNK_`, its table and its key, in
/// capitals (`[output] color` is `LNK_OUTPUT_COLOR`). Every setting's
/// name comes from here, so a key and its variable never drift.
pub fn variable(table: &str, key: &str) -> String {
    format!("LNK_{table}_{key}")
        .to_uppercase()
        .replace('-', "_")
}

/// The table output's settings are in.
pub const TABLE: &str = "output";

impl Settings {
    /// The defaults, under the variables.
    pub fn from_env() -> Self {
        Settings::default().under_env()
    }

    /// These, from the settings file, under the variables.
    pub fn under_env(self) -> Self {
        self.under(|name| std::env::var(name).ok())
    }

    /// The defaults, under the variables `var` gives.
    pub fn from(var: impl Fn(&str) -> Option<String>) -> Self {
        Settings::default().under(var)
    }

    /// These under the variables `var` gives: each key's, then
    /// `NO_COLOR` and `CLICOLOR_FORCE`. A variable whose value its key
    /// doesn't take is passed over.
    pub fn under(self, var: impl Fn(&str) -> Option<String>) -> Self {
        let mut s = self;
        for key in KEYS {
            if let Some(value) = var(&variable(TABLE, key))
                && let Ok(set) = s.set(key, &value)
            {
                s = set;
            }
        }
        if var("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            s.color = Choice::Never;
        } else if var("CLICOLOR_FORCE").is_some_and(|v| !v.is_empty() && v != "0") {
            s.color = Choice::Always;
        }
        s
    }

    /// `key`'s value, as the settings file writes it: none for a key
    /// that isn't one of [`KEYS`].
    pub fn get(&self, key: &str) -> Option<String> {
        let choice = |c: Choice| {
            match c {
                Choice::Auto => "auto",
                Choice::Always => "always",
                Choice::Never => "never",
            }
            .to_string()
        };
        Some(match key {
            "color" => choice(self.color),
            "emphasis" => choice(self.emphasis),
            "links" => choice(self.links),
            "symbols" => match self.symbols {
                Symbols::Emoji => "emoji",
                Symbols::Plain => "plain",
                Symbols::None => "none",
            }
            .to_string(),
            "width" => match self.width {
                Width::Columns(columns) => columns.to_string(),
                Width::Off => Width::OFF.to_string(),
            },
            _ => return None,
        })
    }

    /// These with `key` set to `value`, or what `key` takes, to say why
    /// it can't be.
    pub fn set(self, key: &str, value: &str) -> Result<Self, Takes> {
        let mut s = self;
        let value = value.trim();
        let choice = || match value {
            "always" | "on" | "1" | "true" | "yes" => Ok(Choice::Always),
            "never" | "off" | "0" | "false" | "no" => Ok(Choice::Never),
            "auto" => Ok(Choice::Auto),
            _ => Err(Takes::Choice),
        };
        match key {
            "color" => s.color = choice()?,
            "emphasis" => s.emphasis = choice()?,
            "links" => s.links = choice()?,
            "symbols" => {
                s.symbols = match value {
                    "emoji" => Symbols::Emoji,
                    "plain" => Symbols::Plain,
                    "none" => Symbols::None,
                    _ => return Err(Takes::Symbols),
                }
            }
            "width" => s.width = Width::parse(value).ok_or(Takes::Width)?,
            _ => return Err(Takes::Key),
        }
        Ok(s)
    }

    /// Where `key`'s value comes from, these being the settings file's,
    /// under the variables `var` gives.
    pub fn source(&self, key: &str, var: impl Fn(&str) -> Option<String>) -> Source {
        let set = |name: &str| var(name).is_some_and(|v| !v.is_empty());
        if key == "color" && set("NO_COLOR") {
            return Source::Variable("NO_COLOR".into());
        }
        if key == "color" && var("CLICOLOR_FORCE").is_some_and(|v| !v.is_empty() && v != "0") {
            return Source::Variable("CLICOLOR_FORCE".into());
        }
        let name = variable(TABLE, key);
        if var(&name).is_some_and(|value| Settings::default().set(key, &value).is_ok()) {
            return Source::Variable(name);
        }
        match self.get(key) == Settings::default().get(key) {
            true => Source::Default,
            false => Source::File,
        }
    }
}

/// Each of output's settings, by its key, in the order they're listed.
pub const KEYS: [&str; 5] = ["color", "emphasis", "links", "symbols", "width"];

/// What a setting takes, when it's given something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// `auto`, `always` or `never`.
    Choice,
    /// `emoji`, `plain` or `none`.
    Symbols,
    /// A number of columns, at least [`NARROWEST`], or `off`.
    Width,
    /// One of [`KEYS`]: the key isn't a setting.
    Key,
}

impl std::fmt::Display for Takes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Takes::Choice => write!(f, "auto, always or never"),
            Takes::Symbols => write!(f, "emoji, plain or none"),
            Takes::Width => write!(f, "a number of columns, at least {NARROWEST}, or off"),
            Takes::Key => write!(f, "one of {}", KEYS.join(", ")),
        }
    }
}

/// Where a setting's value comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Link's default: neither the file nor a variable sets it.
    Default,
    /// The settings file.
    File,
    /// This variable, which wins over the file while it's set.
    Variable(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> Settings {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Settings::from(move |n| pairs.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()))
    }

    #[test]
    fn a_setting_is_its_tables_variable_and_wins_over_the_file() {
        assert_eq!(variable("output", "color"), "LNK_OUTPUT_COLOR");
        let file: Settings = from_json(r#"{"symbols": "plain", "color": "never"}"#);
        assert_eq!(file.under(|_| None).symbols, Symbols::Plain);
        let over = file.under(|n| (n == "LNK_OUTPUT_SYMBOLS").then(|| "none".into()));
        assert_eq!((over.symbols, over.color), (Symbols::None, Choice::Never));
        assert!(serde_json::from_str::<Settings>(r#"{"colour": "never"}"#).is_err());
    }

    fn from_json(json: &str) -> Settings {
        serde_json::from_str(json).unwrap()
    }

    /// Each key reads back as it was set, a value its key doesn't take
    /// says what it takes, and a value's source is the variable that sets
    /// it, else the file, else the default.
    #[test]
    fn a_setting_is_set_read_and_traced_to_its_source() {
        let file = Settings::default().set("width", "100").unwrap();
        assert_eq!(file.get("width").as_deref(), Some("100"));
        let file = file.set("color", "on").unwrap();
        assert_eq!(file.get("color").as_deref(), Some("always"));
        for key in KEYS {
            let value = Settings::default().get(key).unwrap();
            assert_eq!(
                Settings::default().set(key, &value),
                Ok(Settings::default())
            );
        }
        assert_eq!(file.set("symbols", "fancy"), Err(Takes::Symbols));
        assert_eq!(file.set("width", "10"), Err(Takes::Width));
        assert_eq!(file.set("colour", "never"), Err(Takes::Key));
        assert_eq!(file.get("colour"), None);
        let none = |_: &str| None;
        assert_eq!(file.source("width", none), Source::File);
        assert_eq!(file.source("links", none), Source::Default);
        let width = |n: &str| (n == "LNK_OUTPUT_WIDTH").then(|| "off".to_string());
        assert_eq!(
            file.source("width", width),
            Source::Variable("LNK_OUTPUT_WIDTH".into())
        );
        let unread = |n: &str| (n == "LNK_OUTPUT_WIDTH").then(|| "wide".to_string());
        assert_eq!(file.source("width", unread), Source::File);
        let no_color = |n: &str| (n == "NO_COLOR").then(|| "1".to_string());
        assert_eq!(
            file.source("color", no_color),
            Source::Variable("NO_COLOR".into())
        );
    }

    /// A width is a number of columns, or `off` for the terminal's own;
    /// one too narrow to read is refused in the file and passed over in a
    /// variable.
    #[test]
    fn a_width_caps_a_terminal_or_is_off() {
        assert_eq!(Settings::default().width.on(200), WIDTH);
        assert_eq!(Settings::default().width.on(60), 60);
        assert_eq!(from_json(r#"{"width": 100}"#).width, Width::Columns(100));
        assert_eq!(from_json(r#"{"width": "off"}"#).width.on(200), 200);
        assert!(serde_json::from_str::<Settings>(r#"{"width": 5}"#).is_err());
        assert!(serde_json::from_str::<Settings>(r#"{"width": "wide"}"#).is_err());
        assert_eq!(with(&[("LNK_OUTPUT_WIDTH", "off")]).width, Width::Off);
        assert_eq!(
            with(&[("LNK_OUTPUT_WIDTH", "5")]).width,
            Width::Columns(WIDTH)
        );
        let written = serde_json::to_string(&Settings::default()).unwrap();
        assert!(written.contains(r#""width":80"#), "{written}");
    }

    #[test]
    fn settings_come_from_their_variables() {
        assert_eq!(with(&[]), Settings::default());
        assert_eq!(with(&[("LNK_OUTPUT_COLOR", "never")]).color, Choice::Never);
        assert_eq!(
            with(&[("NO_COLOR", "1"), ("LNK_OUTPUT_COLOR", "always")]).color,
            Choice::Never
        );
        assert_eq!(
            with(&[("LNK_OUTPUT_SYMBOLS", "plain")]).symbols,
            Symbols::Plain
        );
        assert_eq!(
            with(&[("LNK_OUTPUT_SYMBOLS", "none")]).symbols,
            Symbols::None
        );
    }
}
