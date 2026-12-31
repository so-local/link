//! What leaves the machine in `lnk issue create`, scrubbed in two passes. The
//! first is by type and certain: a [`Name`] a person chose is its kind and
//! a number, the same all through the issue; a [`Path`] under home is
//! `~/...`, anywhere else `<path>`; an [`Address`] is `<address>`; what
//! was typed after a command's own words is its flag's kind and a number;
//! a secret was never there. The second is by pattern, over text that came
//! from elsewhere: the home folder, any other folder but the system's own,
//! links, the username, the hostname, IP and email addresses and anything
//! shaped like a token, each its kind in angle brackets, and a line that
//! still looks like a secret left out whole. It errs to removing: a line too few costs a question, a secret
//! too many can't be taken back.
//!
//! [`Name`]: crate::Name
//! [`Path`]: crate::Path
//! [`Address`]: crate::Address

use std::cell::RefCell;
use std::path::PathBuf;

use crate::{Command, Span, Value, Word};

mod routes;
use routes::{api_route, queries, query};

/// What the scrubber takes for a secret, from `scrub.toml`.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Shapes {
    /// The words that make a line look like a secret, lowercase.
    secret_like: Vec<String>,
    /// The openings of credentials whose shape is known.
    token_openings: Vec<String>,
    /// Words that name a code that opens something, lowercase.
    code_words: Vec<String>,
    /// The fewest digits in a row that a code is taken to be.
    code_digits: usize,
    /// How many words from a code word its digits may be.
    code_reach: usize,
    /// The longest part a name made of words has between its dashes.
    name_part_longest: usize,
    /// The kinds a typed value's or block's JSON says that hold no name.
    value_kinds: Vec<String>,
    /// The kinds of name a module of Link's has.
    module_kinds: Vec<String>,
    /// The other kinds of name there are, which a flag may be.
    name_kinds: Vec<String>,
    /// The words an argument may be that are no one's name.
    plain_arguments: Vec<String>,
    /// The routes of model APIs and runtimes, alike on every machine.
    api_routes: Vec<String>,
    /// The pairs of a route's query that say nothing private.
    api_queries: Vec<String>,
    /// The folders of `/` that are the system's own, alike on every
    /// machine.
    system_folders: Vec<String>,
    /// The system's own files in any other folder.
    system_files: Vec<String>,
    /// How a file's name of two parts ends, which a host's could too.
    file_endings: Vec<String>,
}

/// The shapes, read once.
fn shapes() -> &'static Shapes {
    static SHAPES: std::sync::LazyLock<Shapes> = std::sync::LazyLock::new(|| {
        toml::from_str(include_str!("scrub.toml")).expect("scrub.toml is the scrubber's shapes")
    });
    &SHAPES
}

/// Whether `lower`, a line in lowercase, holds a word a secret is said
/// with.
fn secret_like(lower: &str) -> bool {
    shapes()
        .secret_like
        .iter()
        .any(|w| lower.contains(w.as_str()))
}

/// Why `text` looks like it holds a secret, for what's kept where a model
/// reads it again (notes kept for later): a word a secret is said with
/// (`password`, `pw:`), a word shaped like a credential, an identity
/// number, or a code that opens something (`the locker code is 4821`),
/// its digits within a few words of the word for it. None when it looks
/// like none: a path, a UUID or a commit's hash is not a credential.
pub fn secret_shaped(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if secret_like(&lower) {
        return Some("it names a password, a token or a key");
    }
    let apart = |c: char| c.is_whitespace() || "\"'`()[]{}<>,;=|".contains(c);
    let words = || {
        text.split(apart)
            .map(|word| word.trim_end_matches(['.', ':', '!', '?']))
    };
    if words().any(|word| signed_in(word) || bot_key(word) || token(word) && !ordinary(word)) {
        return Some("it holds something shaped like a credential");
    }
    if words().any(identity_number) {
        return Some("it holds something shaped like an identity number");
    }
    let shapes = shapes();
    let said: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let digits = |word: &str| {
        let mut run = 0;
        word.chars().any(|c| {
            run = if c.is_ascii_digit() { run + 1 } else { 0 };
            run >= shapes.code_digits
        })
    };
    let reach = shapes.code_reach;
    let coded = shapes.code_words.iter().any(|code| {
        let code: Vec<&str> = code.split(' ').collect();
        (0..said.len()).any(|at| {
            said[at..].starts_with(&code) && {
                let before = at.saturating_sub(reach)..at;
                let after = at + code.len()..(at + code.len() + reach).min(said.len());
                before.chain(after).any(|i| digits(said[i]))
            }
        })
    });
    coded.then_some("it holds a code that opens something")
}

/// A word shaped like a credential that's ordinary all the same: a path
/// from a folder (`/`, `~/`, `./`, `../`) none of whose names is shaped
/// like one, a UUID, a commit's or a file's hash (40 or 64 hex digits),
/// or a name made of words ([`worded`]).
fn ordinary(word: &str) -> bool {
    let path = ["/", "~/", "./", "../"]
        .iter()
        .any(|from| word.starts_with(from))
        && word.split('/').all(|name| !token(name));
    let hex = |part: &str| part.chars().all(|c| c.is_ascii_hexdigit());
    let parts: Vec<&str> = word.split('-').collect();
    let uuid = parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && parts.iter().all(|p| hex(p));
    let hash = matches!(word.len(), 40 | 64) && hex(word);
    path || uuid || hash || worded(word)
}

/// A name made of words, as Link's names are (`fail-service-killed-c6106d7a`):
/// lowercase letters, digits and dashes, at least two of its parts words
/// of letters alone, and no part longer than a word or a short ID runs. A
/// credential's random letters make no such words.
fn worded(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    let lower = word
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let words = parts
        .iter()
        .filter(|p| p.len() >= 3 && p.chars().all(|c| c.is_ascii_lowercase()))
        .count();
    lower
        && words >= 2
        && parts
            .iter()
            .all(|p| (1..=shapes().name_part_longest).contains(&p.len()))
}

/// An address that signs in with a password, `postgres://link:pw@db/link`:
/// a scheme, then a user and a password before an `@`.
fn signed_in(word: &str) -> bool {
    word.split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next()?.rsplit_once('@'))
        .is_some_and(|(user, _)| user.split_once(':').is_some_and(|(_, pw)| !pw.is_empty()))
}

/// A bot's key, its number and then its secret (`123456789:AAHdq...`), on
/// its own or in an address (`https://.../bot123456789:AAHdq.../getMe`).
fn bot_key(word: &str) -> bool {
    word.split('/').any(|part| {
        part.trim_start_matches("bot")
            .split_once(':')
            .is_some_and(|(number, key)| {
                number.len() >= 8 && number.chars().all(|c| c.is_ascii_digit()) && token(key)
            })
    })
}

/// A United States Social Security number's shape: `123-45-6789`.
fn identity_number(word: &str) -> bool {
    let parts: Vec<&str> = word.split('-').collect();
    parts.iter().map(|p| p.len()).eq([3, 2, 4])
        && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()))
}

/// One issue's scrubbing: what's private on this machine, and each name
/// met so far with the number it stands in as.
pub struct Scrub {
    home: Option<String>,
    user: Option<String>,
    host: Option<String>,
    names: RefCell<Vec<(String, String)>>,
    /// The modules Link publishes, by their IDs.
    modules: Vec<String>,
}

impl Scrub {
    /// For this machine: its home folder, username and hostname.
    pub fn here() -> Self {
        let host = std::fs::read_to_string("/etc/hostname")
            .ok()
            .or_else(|| std::env::var("HOSTNAME").ok());
        Scrub::new(
            std::env::var_os("HOME").map(PathBuf::from),
            std::env::var("USER")
                .or_else(|_| std::env::var("LOGNAME"))
                .ok(),
            host,
        )
    }

    pub fn new(home: Option<PathBuf>, user: Option<String>, host: Option<String>) -> Self {
        let word = |w: Option<String>| w.map(|w| w.trim().to_string()).filter(|w| w.len() >= 2);
        Scrub {
            home: home
                .map(|h| h.display().to_string())
                .filter(|h| h.len() > 1)
                .map(|h| h.trim_end_matches('/').to_string()),
            user: word(user),
            host: word(host),
            names: RefCell::default(),
            modules: Vec::new(),
        }
    }

    /// With the IDs of the modules Link publishes, from whoever lists
    /// them: which harness, tool, connection or memory engine it was is
    /// then said, since its name is Link's, no one's own.
    pub fn publishing(mut self, modules: impl IntoIterator<Item = String>) -> Self {
        self.modules = modules.into_iter().collect();
        self
    }

    /// Whether `name`, a `kind`, is a module Link publishes: by its ID
    /// (`hermes`), or without its kind (`run` for `run-tool`). Link's own
    /// of a kind is `link`.
    pub(crate) fn published(&self, kind: &str, name: &str) -> bool {
        let name = name.to_lowercase();
        let of_kind = format!("{name}-{kind}");
        shapes().module_kinds.iter().any(|k| k == kind)
            && self
                .modules
                .iter()
                .any(|id| *id == name || *id == of_kind || name == "link")
    }

    /// Every name met, by kind and name, with what stands in for it.
    pub fn names(&self) -> Vec<(String, String, String)> {
        let names = self.names.borrow().clone();
        names
            .into_iter()
            .map(|(kind, name)| {
                let shown = self.name(&kind, &name);
                (kind, name, shown)
            })
            .collect()
    }

    /// `<agent 1>`: the first agent met, the same each time. A module Link
    /// publishes is its name.
    fn name(&self, kind: &str, name: &str) -> String {
        let mut names = self.names.borrow_mut();
        if !names.iter().any(|(k, n)| k == kind && n == name) {
            names.push((kind.to_string(), name.to_string()));
        }
        let n = names
            .iter()
            .filter(|(k, _)| k == kind)
            .position(|(_, n)| n == name)
            .map_or(1, |i| i + 1);
        match self.published(kind, name) {
            true => name.to_string(),
            false => format!("<{kind} {n}>"),
        }
    }

    /// The names in `spans`, met in order, so text read later knows them.
    pub(crate) fn meet(&self, spans: &[Span]) {
        for span in spans {
            if let Span::Value(v) = span {
                self.meet_value(v);
            }
        }
    }

    fn meet_value(&self, v: &Value) {
        match v {
            Value::Name(n) => {
                self.name(n.kind, &n.name);
            }
            Value::List(l) => l.iter().for_each(|v| self.meet_value(v)),
            _ => {}
        }
    }

    /// `spans` as plain text, each value by its type and the words by
    /// pattern: a sentence adopted from an error is all words, and may
    /// hold a path, an address or a secret, so words that look like one
    /// are left out as a line of a trace is.
    pub(crate) fn spans(&self, spans: &[Span]) -> String {
        spans
            .iter()
            .map(|s| match s {
                Span::Text(t) => self.line(t).unwrap_or_else(|| "<left out>".into()),
                Span::Value(v) => self.value(v),
            })
            .collect()
    }

    fn value(&self, v: &Value) -> String {
        match v {
            Value::Name(n) => self.name(n.kind, &n.name),
            Value::Path(p) => self.path(&p.0.display().to_string()),
            Value::Address(a) if a.0.starts_with("localhost:") => a.0.clone(),
            Value::Address(_) => "<address>".into(),
            Value::Secret => "<secret>".into(),
            Value::Command(c) => self.command(c),
            Value::Foreign(f) => self.line(&f.0).unwrap_or_else(|| "<left out>".into()),
            Value::Text(t) => self.line(t).unwrap_or_else(|| "<left out>".into()),
            Value::List(l) => l
                .iter()
                .map(|v| self.value(v))
                .collect::<Vec<_>>()
                .join(", "),
            v => crate::render::value(v, &crate::render::Ctx::plain()),
        }
    }

    /// A command as it shows, its own words and its flags kept. A flag's
    /// value is a name of the flag's kind (`--agent otter`), any other
    /// value an argument, and a program's own arguments, after `--`, aren't
    /// shown. A command none of whose words are known to be its own
    /// ([`Command::worded`]) has those not after a flag read as text from
    /// elsewhere.
    pub fn command(&self, c: &Command) -> String {
        let worded = c
            .words()
            .iter()
            .any(|w| matches!(w, Word::Fixed(f) if !f.starts_with('-')));
        let mut shown = Vec::new();
        let mut flag = None;
        for (at, word) in c.words().iter().enumerate() {
            let (text, own) = match word {
                Word::Fixed(text) => (text, true),
                Word::Value(text) => (text, false),
                Word::Placeholder(name) => {
                    flag = None;
                    shown.push(format!("<{name}>"));
                    continue;
                }
            };
            if text == "--" {
                shown.push(text.clone());
                if at + 1 < c.words().len() {
                    shown.push("<arguments>".into());
                }
                break;
            }
            let after = flag.take();
            shown.push(match text.split_once('=') {
                _ if own => {
                    flag = text.strip_prefix('-');
                    text.clone()
                }
                Some((name, given)) if name.starts_with('-') && !joined(name) => {
                    format!("{name}={}", self.given(name, given))
                }
                _ if text.parse::<f64>().is_ok() => text.clone(),
                // A short flag no parser said the rest of: `-a` with a
                // value joined to it, or switches, which look the same.
                _ if joined(text) => {
                    let (name, value) = text.split_at(2);
                    format!("{name}{}", self.given("argument", value))
                }
                _ if text.starts_with('-') => {
                    flag = Some(text);
                    self.shown(text)
                }
                _ => match after {
                    Some(flag) => self.given(flag, text),
                    None if worded => self.given("argument", text),
                    None => self.shown(text),
                },
            });
        }
        shown.join(" ")
    }

    /// [`Scrub::line`], or that it was left out.
    fn shown(&self, text: &str) -> String {
        self.line(text).unwrap_or_else(|| "<left out>".into())
    }

    /// What a person gave a command as `flag` (`--agent`): a number and a
    /// word that's no one's name as it is, else what stands in for it.
    fn given(&self, flag: &str, text: &str) -> String {
        if secret_like(&text.to_lowercase()) {
            return "<left out>".into();
        }
        // `-a`, of a flag no parser said the name of, says no kind.
        let kind_of = match flag.trim_start_matches('-') {
            kind if kind.len() > 1 => kind,
            _ => "argument",
        };
        // A flag that's no kind of name (`--from`) takes one met of any,
        // one a person chose before a module's.
        let shapes = shapes();
        let mut kinds = shapes.name_kinds.iter().chain(&shapes.module_kinds);
        let exact = kinds.any(|kind| kind == kind_of);
        let met = self
            .names
            .borrow()
            .iter()
            .filter(|(kind, name)| name == text && (!exact || kind == kind_of))
            .min_by_key(|(kind, name)| self.published(kind, name))
            .cloned();
        if let Some((kind, name)) = met {
            return self.name(&kind, &name);
        }
        let plain = &shapes.plain_arguments;
        if text.is_empty() || text.parse::<f64>().is_ok() || plain.iter().any(|w| w == text) {
            return text.into();
        }
        match kind(text) {
            Some(kind) => kind,
            None if address(text, false) => "<address>".into(),
            None if text.contains('/') => self.path(text),
            None => self.name(kind_of, text),
        }
    }

    /// `~/...` under home, `<path>` anywhere else.
    fn path(&self, path: &str) -> String {
        let path = &crate::clean(path);
        let own = |rest: &str| format!("~/{}", self.shown(rest));
        match &self.home {
            _ if path == "~" => "~".into(),
            _ if path.starts_with("~/") => own(&path[2..]),
            Some(home) if path == home => "~".into(),
            Some(home) => match path.strip_prefix(&format!("{home}/")) {
                Some(rest) => own(rest),
                None => "<path>".into(),
            },
            None => "<path>".into(),
        }
    }

    /// A line of text from elsewhere, by pattern: none when it still looks
    /// like a secret, to be left out whole.
    pub fn line(&self, line: &str) -> Option<String> {
        if secret_like(&line.to_lowercase()) {
            return None;
        }
        Some(self.patterns(line, false))
    }

    /// `line` with its home, places, names, patterns, username and
    /// hostname each stood in for. `hosts`: a bare host's name too.
    fn patterns(&self, line: &str, hosts: bool) -> String {
        let mut line = line.to_string();
        if let Some(home) = &self.home {
            line = line.replace(&format!("{home}/"), "~/");
            line = replace_word(&line, home, "~");
        }
        line = words(&whole_paths(&queries(&line)), |word| place(word, hosts));
        // The longest first: one may hold another.
        let mut names = self.names.borrow().clone();
        names.sort_by_key(|(_, name)| std::cmp::Reverse(name.len()));
        for (kind, name) in names {
            line = replace_word(&line, &name, &self.name(&kind, &name));
        }
        line = words(&line, pattern);
        if let Some(user) = &self.user {
            line = replace_word(&line, user, "<user>");
        }
        if let Some(host) = &self.host {
            line = replace_word(&line, host, "<host>");
        }
        line
    }

    /// Takes `kind`'s `name` as met, in turn: the names a record's issue
    /// numbered, met again in their order, keep their numbers.
    pub fn know(&self, kind: &str, name: &str) {
        self.name(kind, name);
    }

    /// A diagnosis's `--json` (typed blocks), scrubbed: each value by its
    /// type as its JSON says it (`{"path": ...}`, `{"address": ...}`, a
    /// name of any kind as `{"agent": ...}`), every other string by
    /// pattern, a bare host's name among them, and how many strings were
    /// left out.
    pub fn json(&self, value: &mut serde_json::Value) -> usize {
        self.meet_json(value);
        self.typed_json(value)
    }

    /// The names in `value`, met first, so text before one stands in too.
    fn meet_json(&self, value: &serde_json::Value) {
        use serde_json::Value as Json;
        match value {
            Json::Array(items) => items.iter().for_each(|v| self.meet_json(v)),
            Json::Object(map) => {
                if let Some((kind, name)) = named(map) {
                    self.name(kind, name);
                }
                map.values().for_each(|v| self.meet_json(v));
            }
            _ => {}
        }
    }

    fn typed_json(&self, value: &mut serde_json::Value) -> usize {
        use serde_json::Value as Json;
        match value {
            Json::String(text) if secret_like(&text.to_lowercase()) => {
                *text = "<left out>".into();
                1
            }
            // A value that opens with a route and its query is one, spaces
            // and all.
            Json::String(text)
                if text.starts_with('/')
                    && text.split_once('?').is_some_and(|(at, _)| api_route(at)) =>
            {
                if let Some((at, asked)) = text.split_once('?') {
                    *text = format!("{at}?{}", query(asked));
                }
                0
            }
            // A value that opens with a private path is one, spaces and
            // all: nothing in it says where the path ends.
            Json::String(text)
                if text.starts_with('/')
                    && private(text).is_some()
                    && self.path(text) == "<path>" =>
            {
                *text = "<path>".into();
                0
            }
            Json::String(text) => {
                *text = self.patterns(text, true);
                0
            }
            Json::Array(items) => items.iter_mut().map(|v| self.typed_json(v)).sum(),
            Json::Object(map) if map.len() == 1 => {
                let known = named(map).is_some();
                let (key, inner) = map.iter_mut().next().expect("one entry");
                match (key.as_str(), inner) {
                    ("path", Json::String(p)) => {
                        *p = self.path(p);
                        0
                    }
                    ("address", Json::String(a)) if !a.starts_with("localhost:") => {
                        *a = "<address>".into();
                        0
                    }
                    (_, Json::String(name)) if known => {
                        *name = self.name(key, name);
                        0
                    }
                    (_, inner) => self.typed_json(inner),
                }
            }
            Json::Object(map) => map.values_mut().map(|v| self.typed_json(v)).sum(),
            _ => 0,
        }
    }

    /// Lines from elsewhere (a tail, a log), each scrubbed, and how many
    /// were left out.
    pub fn lines<'a>(&self, lines: impl IntoIterator<Item = &'a str>) -> (Vec<String>, usize) {
        let mut kept = Vec::new();
        let mut left_out = 0;
        for line in lines {
            match self.line(line) {
                Some(l) => kept.push(l),
                None => left_out += 1,
            }
        }
        (kept, left_out)
    }
}

/// The kind and name a typed value's JSON says: an object of one member
/// that's a string, unless the member is a value's own kind. So a kind of
/// name added later is one here.
fn named(map: &serde_json::Map<String, serde_json::Value>) -> Option<(&String, &str)> {
    let (kind, name) = map.iter().next().filter(|_| map.len() == 1)?;
    let known = shapes().value_kinds.contains(kind);
    name.as_str().filter(|_| !known).map(|name| (kind, name))
}

/// Whether `text` is a one-letter flag with more joined to it (`-aotter`).
fn joined(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next() == Some('-')
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.next().is_some()
}

/// What a word that says where something is stands in as: an address by
/// its scheme, after `tcp/` or `udp/` with a port or as an IP address, or
/// with `hosts` by its name alone, `<address>`; a folder or a file
/// outside home and the system's own folders, `<path>`.
fn place(word: &str, hosts: bool) -> Option<String> {
    let bare = word.trim_end_matches(['.', ':']);
    if address(bare, hosts) {
        return Some("<address>".into());
    }
    if let Some((by, at)) = bare.split_once('/')
        && matches!(by.trim_end_matches(['4', '6']), "tcp" | "udp")
    {
        let ported = at
            .rsplit_once(':')
            .filter(|(_, port)| port.parse::<u16>().is_ok());
        if ported.is_some_and(|(host, _)| !on_this_machine(host)) || ipv4(at) || ipv6(at) {
            return Some(format!("{by}/<address>"));
        }
    }
    let (scheme, bare) = match bare.split_once("://") {
        // A file's or a socket's, on this machine.
        Some((scheme, rest)) => match rest.strip_prefix("localhost").unwrap_or(rest) {
            path if path.starts_with('/')
                && (path == rest || matches!(scheme, "file" | "unix")) =>
            {
                (format!("{scheme}://"), path)
            }
            // A link to this machine alone (`http://localhost:3000/`).
            _ => return None,
        },
        None => (String::new(), bare),
    };
    // A place in a file (`:97`) and a list of folders keep their parts.
    let parts: Vec<&str> = bare.split(':').collect();
    let replaced = |part: &&str| match private(part) {
        Some(before) => format!("{before}<path>"),
        None => part.to_string(),
    };
    parts
        .iter()
        .any(|part| private(part).is_some())
        .then(|| scheme + &parts.iter().map(replaced).collect::<Vec<_>>().join(":"))
}

/// What's before the private path `part` holds, when it holds one: nothing,
/// a flag it's joined to (`-C/srv/x`) or a sign (`@/srv/x`). A path in the
/// system's own folders, or a known API's (`/v1/messages`), is alike on
/// every machine.
fn private(part: &str) -> Option<&str> {
    let (before, path) = part.split_at(part.find('/')?);
    let flag = before
        .strip_prefix('-')
        .is_some_and(|name| name.chars().all(|c| c.is_ascii_alphabetic()));
    let whole = flag || before.chars().all(|c| "@+!&#%".contains(c));
    let shapes = shapes();
    let top = path.trim_start_matches('/').split('/').next()?;
    let alike = top.is_empty()
        || api_route(path)
        || shapes.system_folders.iter().any(|f| f == top)
        || shapes.system_files.iter().any(|f| f == path);
    (whole && !alike).then_some(before)
}

/// `text`, each path stood in for whole that a space or a bracket would
/// part: one in quotes (`'/srv/our notes'`), and one that goes on past a
/// space, as a later part of it (`/srv/our notes/a`) or what's said of it
/// (`/srv/our notes: No such file`) shows.
fn whole_paths(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['/', '\'', '"', '`']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let apart = |c: char| c.is_whitespace() || "([{<=,;|".contains(c);
        let alone = out.is_empty() || out.ends_with(apart);
        let quote = from.chars().next().filter(|c| *c != '/');
        let inner = &from[quote.map_or(0, char::len_utf8)..];
        out.extend(quote);
        rest = inner;
        let end = match quote {
            Some(quote) => inner.find(quote),
            None => spaced(inner),
        };
        if (quote.is_some() || alone)
            && inner.starts_with('/')
            && let Some(end) = end
            && let Some(stand_in) = place(&inner[..end], false)
        {
            // The rest of a path is stood in for with it, whatever's in it.
            out.push_str(match quote {
                Some(_) => &stand_in,
                None => "<path>",
            });
            rest = &inner[end..];
        } else if quote.is_none() {
            out.push('/');
            rest = &inner[1..];
        }
    }
    out + rest
}

/// Where the path `text` opens with ends, when it goes on past a space. A
/// file's ending (`/srv/x.py`) ends it, and so does anything but a word.
fn spaced(text: &str) -> Option<usize> {
    let run = text
        .find(|c: char| c != ' ' && (c.is_whitespace() || "\"'`()[]{}<>,;=|".contains(c)))
        .unwrap_or(text.len());
    let mut end = None;
    let mut at = 0;
    for (n, word) in text[..run].split(' ').enumerate() {
        let next = at + word.len();
        let named = word
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains('.'));
        let goes_on = n > 0 && word.contains('/') && !word.contains("//");
        if n > 0 && (word.is_empty() || word.starts_with(['/', '~', '-', '.'])) {
            break;
        }
        if goes_on || n > 0 && word.ends_with(':') {
            end = Some(at + word.trim_end_matches([':', '.']).len());
        }
        if named || word.ends_with(':') {
            break;
        }
        at = next + 1;
    }
    end
}

/// Whether `word` is an address beyond this machine: a link
/// (`https://...`), or with `hosts` a host's name (`*.example.com:443`).
/// A file's name (`notes.md`) reads as a host's, so `hosts` is for text
/// whose loss costs less than a name kept.
fn address(word: &str, hosts: bool) -> bool {
    let (scheme, rest) = match word.split_once("://") {
        Some((_, rest)) => (true, rest),
        None => (false, word),
    };
    if signed_in(word) {
        return true;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.split(':').next().unwrap_or(host);
    if scheme {
        return !host.is_empty() && !on_this_machine(host);
    }
    let labels: Vec<&str> = host.trim_start_matches("*.").split('.').collect();
    let label = |l: &&str| {
        !l.is_empty()
            && !l.starts_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let file = labels.len() == 2
        && shapes()
            .file_endings
            .iter()
            .any(|ending| labels.last() == Some(&ending.as_str()));
    hosts
        && !file
        && labels.len() >= 2
        && labels.iter().all(label)
        && labels
            .last()
            .is_some_and(|l| l.len() >= 2 && l.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Whether `host` names this machine alone.
fn on_this_machine(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]")
}

/// What a word stands in as, when it's one of the patterns: `<ip>`,
/// `<email>`, `<user>@<host>`, `<token>`; or the word, each part of a path in it that's
/// shaped like a token stood in for.
fn pattern(word: &str) -> Option<String> {
    kind(word).or_else(|| {
        let bare = word.trim_end_matches(['.', ':']);
        let secret = |name: &str| name.split(['.', ':', '@']).any(token);
        bare.split('/').any(secret).then(|| {
            bare.split('/')
                .map(|name| if secret(name) { "<token>" } else { name })
                .collect::<Vec<_>>()
                .join("/")
        })
    })
}

fn kind(word: &str) -> Option<String> {
    let bare = word.trim_end_matches(['.', ':']);
    if let Some(ip) = ip(bare) {
        return Some(ip);
    }
    if let Some(login) = login(bare) {
        return Some(login);
    }
    token(bare).then(|| "<token>".into())
}

/// `<ip>` for an IP address, and the size of the network it's of
/// (`10.1.2.0/24`), without its interface (`%eth0`) or a path after it.
fn ip(word: &str) -> Option<String> {
    let (host, rest) = word.split_at(word.find(['/', '%']).unwrap_or(word.len()));
    let size = rest.rsplit_once('/').map(|(_, size)| size);
    (ipv4(host) || ipv6(host)).then(|| match size {
        Some(size) if !size.is_empty() && size.chars().all(|c| c.is_ascii_digit()) => {
            format!("<ip>/{size}")
        }
        _ => "<ip>".into(),
    })
}

/// `<email>` for an email address, or `<user>@<host>` for who's logged in
/// where (`root@acme-box`, `ada@laptop:~$`). A version isn't a host
/// (`openclaw@2026.10.2`).
fn login(word: &str) -> Option<String> {
    let (user, at) = word.split_once('@')?;
    let (host, rest) = at.split_at(at.find([':', '/']).unwrap_or(at.len()));
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    if user.is_empty() || host.is_empty() || host.starts_with('.') {
        return None;
    }
    if ipv4(host) {
        return Some("<user>@<ip>".into());
    }
    let last = host.rsplit('.').next().unwrap_or(host);
    match host.contains('.') {
        true => (!last.chars().all(|c| c.is_ascii_digit())).then(|| "<email>".into()),
        false => (!user.contains('/')
            && host.starts_with(|c: char| c.is_ascii_alphabetic())
            && host.chars().all(plain))
        .then(|| match rest.starts_with(":~") {
            true => format!("<user>@<host>{rest}"),
            false => "<user>@<host>".into(),
        }),
    }
}

fn ipv4(word: &str) -> bool {
    let host = word.split_once(':').map_or(word, |(h, _)| h);
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok())
        && !matches!(host, "127.0.0.1" | "0.0.0.0")
}

fn ipv6(word: &str) -> bool {
    let word = word
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or(word);
    let colons = word.matches(':').count();
    // A port after one of IPv4's (`::ffff:10.0.0.1:443`) is no part of it.
    let word = match word.rsplit_once(':') {
        Some((before, _)) if before.rsplit_once(':').is_some_and(|(_, last)| ipv4(last)) => before,
        _ => word,
    };
    // One of IPv4's in IPv6's form ends as itself (`::ffff:10.0.0.1`).
    let word = match word.rsplit_once(':') {
        Some((before, last)) if ipv4(last) => before,
        _ => word,
    };
    word != "::1"
        && (word.contains("::") || colons >= 5)
        && colons >= 2
        && word.chars().all(|c| c.is_ascii_hexdigit() || c == ':')
}

/// Shaped like a credential: a known opening, or a long run of letters
/// and digits, both, with nothing to read in it.
fn token(word: &str) -> bool {
    let known = shapes()
        .token_openings
        .iter()
        .any(|o| word.starts_with(o.as_str()) && word.len() >= o.len() + 12);
    let long = word.len() >= 24
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_+/=".contains(c))
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_alphabetic())
        && !read(word.strip_prefix('/').unwrap_or(word));
    known || long
}

/// Whether `word` reads as words and numbers, as a model's ID does
/// (`anthropic/claude-haiku-5-5`): lowercase, each part no longer than a
/// name's, letters then digits or digits then letters, and one a word.
fn read(word: &str) -> bool {
    let part = |part: &str| {
        let turns = part
            .as_bytes()
            .windows(2)
            .filter(|two| two[0].is_ascii_digit() != two[1].is_ascii_digit())
            .count();
        (1..=shapes().name_part_longest).contains(&part.len())
            && turns <= 1
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    };
    let says = |part: &str| part.len() >= 3 && part.chars().all(|c| c.is_ascii_lowercase());
    word.split(['-', '/', '_']).all(part) && word.split(['-', '/', '_']).any(says)
}

/// `text` with each word `stand_in` names replaced by what it stands in
/// as: a word is what lies between spaces, quotes and brackets.
fn words(text: &str, stand_in: impl Fn(&str) -> Option<String>) -> String {
    let apart = |c: char| c.is_whitespace() || "\"'`()[]{}<>,;=|".contains(c);
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        match stand_in(word) {
            Some(kind) => {
                let end = word.len() - word.trim_end_matches(['.', ':']).len();
                out.push_str(&kind);
                out.push_str(&word[word.len() - end..]);
            }
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in text.chars() {
        if apart(c) {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `text` with `word` replaced where it stands alone: not inside a longer
/// word.
fn replace_word(text: &str, word: &str, with: &str) -> String {
    if word.is_empty() {
        return text.to_string();
    }
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(word) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + word.len()..].chars().next();
        out.push_str(&rest[..i]);
        if before.is_some_and(part) || after.is_some_and(part) {
            out.push_str(word);
        } else {
            out.push_str(with);
        }
        rest = &rest[i + word.len()..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
