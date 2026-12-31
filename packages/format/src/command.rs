//! A command, as words, so `lnk agent conect` can't be written without a
//! test finding it and Next's graph can read every one.

use serde::Serialize;

use crate::Value;

/// A command to type: its words, each fixed, a placeholder (`<model>`)
/// or a value filled in when it's made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command(pub(crate) Vec<Word>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
    Fixed(String),
    /// `<model>`: the person fills it in.
    Placeholder(String),
    /// A value filled in, shell-quoted when shown if it needs it.
    Value(String),
}

impl Command {
    /// `template`'s words, split on spaces: `<x>` a placeholder, `{}` the
    /// next of `values`. What [`cmd!`] makes.
    ///
    /// [`cmd!`]: crate::cmd
    #[track_caller]
    pub fn fill(template: &str, values: Vec<Value>) -> Self {
        let mut values = values.into_iter();
        let words = template
            .split_whitespace()
            .map(|w| {
                if w == "{}" {
                    let v = values.next().expect("a {} without its value");
                    Word::Value(crate::words::plain(&[crate::Span::Value(v)]))
                } else if w.starts_with('<') && w.ends_with('>') && w.len() > 2 {
                    Word::Placeholder(w[1..w.len() - 1].to_string())
                } else {
                    crate::words::check_literal(w);
                    Word::Fixed(w.to_string())
                }
            })
            .collect::<Vec<_>>();
        if cfg!(debug_assertions) {
            assert!(values.next().is_none(), "{template:?} has values left over");
            assert!(
                matches!(words.first(), Some(Word::Fixed(_))),
                "{template:?} opens without a program"
            );
        }
        Command(words)
    }

    /// The command a person typed, from its arguments: what a retry is.
    pub fn typed(args: impl IntoIterator<Item = String>) -> Self {
        Command(
            args.into_iter()
                .map(|a| Word::Value(crate::clean(&a)))
                .collect(),
        )
    }

    /// The command with its own words fixed, `words` as the parser matched
    /// them, and every other word a value a person gave it.
    ///
    /// Words before the last matched one are the command's too, an alias
    /// (`mod` for `module`) say, but not what follows a flag.
    pub fn worded(mut self, words: &[String]) -> Self {
        let mut left = words;
        let mut own = vec![0];
        let mut maybe = Vec::new();
        let mut after_flag = false;
        for (at, word) in self.0.iter().enumerate().skip(1) {
            let (Word::Fixed(text) | Word::Value(text)) = word else {
                after_flag = false;
                continue;
            };
            if text == "--" {
                break;
            }
            if text.starts_with('-') {
                after_flag = !text.contains('=');
                continue;
            }
            if let Some(i) = left.iter().position(|w| w == text) {
                left = &left[i + 1..];
                own.append(&mut maybe);
                own.push(at);
            } else if !after_flag {
                maybe.push(at);
            }
            after_flag = false;
        }
        for at in own {
            if let Some(word) = self.0.get_mut(at)
                && let Word::Value(text) = word
            {
                *word = Word::Fixed(std::mem::take(text));
            }
        }
        self
    }

    /// The command with each of the parser's short flags, `shorts`, as the
    /// long flag it's short for, and a value joined to it (`-aotter`)
    /// apart: a value is then its flag's, however it was typed. A flag
    /// `shorts` doesn't have stays as it was typed.
    pub fn spelled(self, shorts: &[Short]) -> Self {
        let mut words = Vec::with_capacity(self.0.len());
        let mut own = true;
        for word in self.0 {
            let Word::Value(text) = &word else {
                words.push(word);
                continue;
            };
            own &= text != "--";
            let mut left = match text.strip_prefix('-') {
                Some(letters) if own && !letters.starts_with('-') => letters,
                _ => {
                    words.push(word);
                    continue;
                }
            };
            while let Some(letter) = left.chars().next() {
                let Some(short) = shorts.iter().find(|s| s.letter == letter) else {
                    words.push(Word::Value(format!("-{left}")));
                    break;
                };
                left = &left[letter.len_utf8()..];
                words.push(Word::Fixed(match &short.long {
                    Some(long) => format!("--{long}"),
                    None => format!("-{letter}"),
                }));
                if short.value && !left.is_empty() {
                    let value = left.strip_prefix('=').unwrap_or(left);
                    words.push(Word::Value(value.into()));
                    break;
                }
            }
            if text == "-" {
                words.push(word);
            }
        }
        Command(words)
    }

    /// This invocation's command, its own words and short flags as
    /// [`set_words`] has them.
    pub(crate) fn told(self) -> Self {
        match WORDS.get() {
            Some((words, shorts)) => self.spelled(shorts).worded(words),
            None => self,
        }
    }

    /// A command another program wrote, its words split on spaces: `<x>`
    /// a placeholder, any other a value.
    pub fn written(text: &str) -> Self {
        Command(
            text.split_whitespace()
                .map(
                    |w| match w.strip_prefix('<').and_then(|w| w.strip_suffix('>')) {
                        Some(name) if !name.is_empty() => Word::Placeholder(crate::clean(name)),
                        _ => Word::Value(crate::clean(w)),
                    },
                )
                .collect(),
        )
    }

    pub fn words(&self) -> &[Word] {
        &self.0
    }

    /// The command with `more` after it: `--model <model>` on a retry.
    /// Before a `--`, past which no word is a flag: `lnk sandbox run --yes --
    /// true`.
    #[track_caller]
    pub fn and(self, more: &str) -> Self {
        self.and_with(more, Vec::new())
    }

    /// [`Command::and`], each `{}` in `more` the next of `values`.
    #[track_caller]
    pub fn and_with(mut self, more: &str, values: Vec<Value>) -> Self {
        let at = self
            .0
            .iter()
            .position(|w| matches!(w, Word::Fixed(w) | Word::Value(w) if w == "--"))
            .unwrap_or(self.0.len());
        let more = Command::fill(&format!("x {more}"), values).0;
        self.0.splice(at..at, more.into_iter().skip(1));
        self
    }

    /// The command run on box `name`, from the computer it's a box of. One
    /// that runs on a box already, or isn't Link's, stays as it is.
    pub fn on_box(&self, name: Value) -> Command {
        let on_one = matches!(self.0.get(1), Some(Word::Fixed(w) | Word::Value(w)) if w == "box");
        if !self.is_lnk() || on_one {
            return self.clone();
        }
        let mut run = Command::fill("lnk box run {} --", vec![name]);
        run.0.extend(self.0[1..].iter().cloned());
        run
    }

    /// What was typed, as `path` with what followed its word `own`: the
    /// command a person types for one it runs (`lnk cloud connect aws`
    /// for `lnk aws connect`), with the same arguments.
    pub fn standing_for(&self, own: &str, path: &[&str]) -> Command {
        let at = |w: &Word| matches!(w, Word::Fixed(w) | Word::Value(w) if w == own);
        let after = self.0.iter().position(at).map_or(self.0.len(), |at| at + 1);
        let path = path.iter().map(|word| Word::Fixed((*word).to_string()));
        Command(path.chain(self.0[after..].iter().cloned()).collect())
    }

    /// The command with the value of each flag in `secret` (`--token`)
    /// shown as `<secret>`, whether it follows the flag or is joined to it
    /// by `=`: nothing else of what was typed leaves a record or a retry.
    pub fn hiding(&self, secret: &[&str]) -> Command {
        let mut words = Vec::with_capacity(self.0.len());
        let mut hidden = false;
        for word in &self.0 {
            let (Word::Fixed(text) | Word::Value(text)) = word else {
                words.push(word.clone());
                continue;
            };
            if std::mem::take(&mut hidden) {
                words.push(Word::Placeholder("secret".into()));
            } else if let Some(flag) = secret.iter().find(|flag| text == *flag) {
                hidden = true;
                words.push(Word::Fixed((*flag).to_string()));
            } else if let Some(flag) = secret.iter().find(|flag| {
                text.strip_prefix(**flag)
                    .is_some_and(|r| r.starts_with('='))
            }) {
                words.push(Word::Fixed(format!("{flag}=<secret>")));
            } else {
                words.push(word.clone());
            }
        }
        Command(words)
    }

    /// The command without any of `flags`, each a flag and whether it takes
    /// a value, which goes with it: a retry leaving out what was refused.
    /// One ending with a dot (`--machine.`) is every flag it begins.
    pub fn without(&self, flags: &[(&str, bool)]) -> Command {
        let mut words = Vec::with_capacity(self.0.len());
        let mut left = self.0.iter().peekable();
        while let Some(word) = left.next() {
            let (Word::Fixed(text) | Word::Value(text)) = word else {
                words.push(word.clone());
                continue;
            };
            if text == "--" {
                words.push(word.clone());
                words.extend(left.cloned());
                break;
            }
            let (name, joined) = match text.split_once('=') {
                Some((name, _)) => (name, true),
                None => (text.as_str(), false),
            };
            let dropped = flags
                .iter()
                .find(|(flag, _)| name == *flag || (flag.ends_with('.') && name.starts_with(flag)));
            let Some((_, valued)) = dropped else {
                words.push(word.clone());
                continue;
            };
            // A switch takes a word only where it says so itself.
            if !joined {
                left.next_if(|next| match next {
                    Word::Placeholder(_) => *valued,
                    Word::Fixed(next) | Word::Value(next) => match valued {
                        true => next != "--",
                        false => next == "true" || next == "false",
                    },
                });
            }
        }
        Command(words)
    }

    /// Whether it's `lnk`'s, as opposed to another program's.
    pub fn is_lnk(&self) -> bool {
        matches!(self.0.first(), Some(Word::Fixed(w) | Word::Value(w)) if w == "lnk")
    }

    /// The words up to its first flag, placeholder or value: what names
    /// the command itself (`lnk agent start`), its arguments left out.
    pub fn path(&self) -> Vec<&str> {
        self.0
            .iter()
            .map_while(|w| match w {
                Word::Fixed(f) if !f.starts_with('-') => Some(f.as_str()),
                _ => None,
            })
            .collect()
    }

    /// As it shows: words joined by spaces, a value quoted if it must be.
    pub fn text(&self) -> String {
        self.0
            .iter()
            .map(|w| match w {
                Word::Fixed(f) => f.clone(),
                Word::Placeholder(p) => format!("<{p}>"),
                Word::Value(v) => quoted(v),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn quoted(v: &str) -> String {
    let safe = !v.is_empty()
        && v.chars()
            .all(|c| c.is_alphanumeric() || "-_./:=@,+~".contains(c));
    match safe {
        true => v.to_string(),
        false => format!("'{}'", v.replace('\'', r"'\''")),
    }
}

/// A short flag as the parser knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Short {
    /// `a`, of `-a`.
    pub letter: char,
    /// `agent`, where `-a` is short for `--agent`.
    pub long: Option<String>,
    /// Whether it takes a value: a switch doesn't.
    pub value: bool,
}

static WORDS: std::sync::OnceLock<(Vec<String>, Vec<Short>)> = std::sync::OnceLock::new();

/// Record which of the invocation's words are the command's own, as the
/// parser matched them, and the short flags it takes: the rest are the
/// person's, which a failure's issue shows as what they are. The first
/// call stands.
pub fn set_words(words: Vec<String>, shorts: Vec<Short>) {
    WORDS.get_or_init(|| (words, shorts));
}

impl Serialize for Command {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let words: Vec<String> = self
            .0
            .iter()
            .map(|w| match w {
                Word::Fixed(f) | Word::Value(f) => f.clone(),
                Word::Placeholder(p) => format!("<{p}>"),
            })
            .collect();
        words.serialize(s)
    }
}

/// A [`Command`]: `cmd!("lnk agent start --model.default <model>")`,
/// `cmd!("lnk box ssh {}", name)`.
#[macro_export]
macro_rules! cmd {
    ($t:literal $(, $v:expr)* $(,)?) => {
        $crate::Command::fill($t, vec![$($crate::Value::from($v)),*])
    };
}

#[cfg(test)]
mod tests {
    use crate::{Command, Name};

    #[test]
    fn a_command_has_its_words() {
        let c = cmd!("lnk box ssh {} --port <port>", Name::new("box", "test 1"));
        assert_eq!(c.text(), "lnk box ssh 'test 1' --port <port>");
        assert_eq!(c.path(), ["lnk", "box", "ssh"]);
        assert!(c.is_lnk());
        assert_eq!(
            serde_json::to_string(&c).unwrap(),
            r#"["lnk","box","ssh","test 1","--port","<port>"]"#
        );
    }

    /// Another program's command keeps its placeholders as placeholders,
    /// never quoted as values, wherever they are.
    #[test]
    fn a_written_command_keeps_its_placeholders() {
        let c = Command::written("lnk agent move <cloud> --agent work");
        assert_eq!(c.text(), "lnk agent move <cloud> --agent work");
        assert_eq!(Command::written("lnk x <>").text(), "lnk x '<>'");
    }

    #[test]
    fn a_secret_flags_value_is_hidden_either_way_it_is_typed() {
        let typed = Command::typed(
            [
                "lnk",
                "agent",
                "connect",
                "--token",
                "s3cret",
                "--agent=x",
                "--token=also",
                "--json",
            ]
            .map(String::from),
        );
        let hidden = typed.hiding(&["--token"]);
        assert_eq!(
            hidden.text(),
            "lnk agent connect --token <secret> --agent=x --token=<secret> --json"
        );
        assert!(!serde_json::to_string(&hidden).unwrap().contains("s3cret"));
        assert_eq!(typed.hiding(&[]), typed);
    }

    /// A retry leaves out a refused flag with its value, however it was
    /// typed, and nothing else: what follows a switch or `--` stays.
    #[test]
    fn a_retry_can_leave_a_flag_out() {
        let typed = |words: &str| Command::typed(words.split(' ').map(String::from));
        let flags = [("--dry", false), ("--deadline", true), ("--machine.", true)];
        for (given, left) in [
            ("lnk x --dry photos", "lnk x photos"),
            ("lnk x --dry=true photos", "lnk x photos"),
            ("lnk x --dry false photos", "lnk x photos"),
            ("lnk x --deadline 2h here", "lnk x here"),
            (
                "lnk x --machine.cpus.min=4 here --name a",
                "lnk x here --name a",
            ),
            (
                "lnk x --machine.os macos --machined b",
                "lnk x --machined b",
            ),
            ("lnk x a -- --dry", "lnk x a -- --dry"),
        ] {
            assert_eq!(typed(given).without(&flags).text(), left, "{given}");
        }
    }

    #[test]
    fn a_retry_can_take_more() {
        let c = cmd!("lnk agent start").and("--model.default <model>");
        assert_eq!(c.text(), "lnk agent start --model.default <model>");
    }

    #[test]
    fn more_goes_before_a_double_dash() {
        let typed = Command::typed(["lnk", "sandbox", "run", "--", "true"].map(String::from));
        assert_eq!(typed.and("--yes").text(), "lnk sandbox run --yes -- true");
    }

    /// Run on a box, once, however many times it's asked, its own words
    /// after the `--`; another program's stays as it is.
    #[test]
    fn a_command_runs_on_a_box() {
        let on = |c: &Command| c.on_box(Name::new("box", "b2").into());
        let given = Command::written("lnk agent start --agent main");
        let there = on(&given);
        assert_eq!(there.text(), "lnk box run b2 -- agent start --agent main");
        assert_eq!(on(&there), there);
        let other = cmd!("ssh here");
        assert_eq!(on(&other), other);
    }
}
