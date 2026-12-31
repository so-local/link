//! A report: an error, a warning or a refusal, for its two readers, the
//! person now and whoever reads the issue they paste it into.

use serde::{Deserialize, Serialize};

use crate::{Command, Next, Phrase, Product, Prose, Sentence, Tail, Trace};

/// A report, boxed: every command's error is one pointer wide.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Report(Box<Body>);

/// A report's fields, reached through [`Report`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Body {
    pub kind: Kind,
    pub headline: Sentence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<Prose>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tail: Option<Tail>,
    pub next: Next,
    pub exit: Exit,
    /// Where it went wrong: each step up the chain with its place in the
    /// code, the report's own place first.
    pub trace: Trace,
    /// Made from an `anyhow::Error` by `?`, before its command wrote a
    /// report of its own: what the guard counts down.
    #[serde(skip)]
    pub adopted: bool,
    /// Link's own fault, not the person's or another service's: a panic,
    /// or what Link never meant to reach.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bug: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Error,
    Warning,
    /// A no: from whom, so a script and a person tell it from a failure.
    Refusal(Refuser),
}

/// Who refused.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refuser {
    Sandbox,
    /// A spec, by its path.
    Spec(crate::Path),
    /// A policy, by its name.
    Policy(String),
    /// Another service: Telegram, a cloud.
    Service(Product),
    /// The person, at a question.
    Person,
}

impl Serialize for crate::Path {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0.display().to_string())
    }
}

/// How a program exits: one list, each code one meaning, the public page
/// of exit codes checked against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub enum Exit {
    Success,
    Failure,
    /// The command line was wrong, or a question had no one to answer it.
    Usage,
    Refused,
    /// The module a command needs isn't installed.
    NotInstalled,
    /// The sandbox couldn't run the program.
    SandboxCantRun,
    /// The sandbox couldn't find the program.
    SandboxNotFound,
    /// Its terminal closed during a counted flow (SIGHUP).
    HungUp,
    /// The person pressed Ctrl-C.
    Interrupted,
    /// It was told to stop during a counted flow (SIGTERM), as `kill` does.
    Stopped,
    /// A module's own, declared in [`MODULE_CODES`].
    Module(u8),
}

/// Each module's own codes, with their meanings: two modules can't give
/// one number two meanings, since both are here.
pub const MODULE_CODES: &[(u8, &str, &str)] = &[
    (10, "connections", "a connection's harness isn't linked"),
    (
        11,
        "connections",
        "a connection's service refused its token",
    ),
    (12, "connections", "a connection's service refused a reply"),
    (13, "connections", "a webhook was refused"),
];

impl Exit {
    pub fn code(self) -> u8 {
        match self {
            Exit::Success => 0,
            Exit::Failure => 1,
            Exit::Usage => 2,
            Exit::Refused => 3,
            Exit::NotInstalled => 4,
            Exit::SandboxCantRun => 126,
            Exit::SandboxNotFound => 127,
            Exit::HungUp => 129,
            Exit::Interrupted => 130,
            Exit::Stopped => 143,
            Exit::Module(code) => code,
        }
    }

    /// What a code means, for the exit codes' page.
    pub fn meaning(self) -> &'static str {
        match self {
            Exit::Success => "it did what it's for",
            Exit::Failure => "it failed",
            Exit::Usage => "the command line was wrong, or a question had no answer",
            Exit::Refused => "a sandbox, specification, policy, or service refused it",
            Exit::NotInstalled => "the module it needs isn't installed",
            Exit::SandboxCantRun => "the sandbox couldn't run the program",
            Exit::SandboxNotFound => "the sandbox couldn't find the program",
            Exit::HungUp => "its terminal closed while it ran its steps",
            Exit::Interrupted => "it was stopped with Ctrl-C",
            Exit::Stopped => "it was told to stop while it ran its steps",
            Exit::Module(code) => MODULE_CODES
                .iter()
                .find(|(c, ..)| *c == code)
                .map_or("a module's own code", |(_, _, m)| m),
        }
    }

    /// Every code but a module's, then the modules'.
    pub fn all() -> Vec<Exit> {
        let mut all = vec![
            Exit::Success,
            Exit::Failure,
            Exit::Usage,
            Exit::Refused,
            Exit::NotInstalled,
            Exit::SandboxCantRun,
            Exit::SandboxNotFound,
            Exit::HungUp,
            Exit::Interrupted,
            Exit::Stopped,
        ];
        all.extend(MODULE_CODES.iter().map(|(c, ..)| Exit::Module(*c)));
        all
    }
}

#[cfg(test)]
mod exit_codes {
    use super::Exit;

    /// The exit codes' page lists every code with its meaning, in order,
    /// and nothing else.
    #[test]
    fn the_page_lists_every_code() {
        let page = include_str!("../docs/more/modules/exit-codes.md");
        let mut codes = Exit::all();
        codes.sort_by_key(|c| c.code());
        let want: Vec<String> = codes
            .iter()
            .map(|c| format!("| {} | {} |", c.code(), c.meaning()))
            .collect();
        let rows: Vec<&str> = page
            .lines()
            .filter(|l| {
                l.starts_with("| ")
                    && l.split('|')
                        .nth(1)
                        .is_some_and(|c| c.trim().parse::<u8>().is_ok())
            })
            .collect();
        assert_eq!(
            rows,
            want,
            "the page's table should be:\n{}",
            want.join("\n")
        );
    }
}

impl Serialize for Exit {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(self.code())
    }
}

impl Report {
    #[track_caller]
    fn new(kind: Kind, headline: Sentence, exit: Exit) -> Self {
        Report(Box::new(Body {
            kind,
            headline,
            why: None,
            tail: None,
            next: Next::default(),
            exit,
            trace: Trace::here(),
            adopted: false,
            bug: false,
        }))
    }

    /// What didn't happen, with its subject: `Couldn't start my-otter.`
    #[track_caller]
    pub fn error(headline: Sentence) -> Self {
        Report::new(Kind::Error, headline, Exit::Failure)
    }

    /// Link's own fault, what it never meant to reach: the one kind of
    /// report that offers `lnk issue create`.
    #[track_caller]
    pub fn bug(headline: Sentence) -> Self {
        let mut r = Report::new(Kind::Error, headline, Exit::Failure);
        r.bug = true;
        r
    }

    /// Whether it's Link's own fault, so worth reporting: one made a
    /// bug, or an error no command wrote a report for, failing as only
    /// an unexpected one does, with nothing named to do next. A refusal,
    /// a usage error, a report a command wrote and an error it named a
    /// next step for end on their Next instead.
    pub fn is_bug(&self) -> bool {
        matches!(self.kind, Kind::Error)
            && (self.bug || (self.adopted && self.exit == Exit::Failure && self.next.is_empty()))
    }

    /// A command line `program` doesn't answer (a flag missing, unknown
    /// or with no value): what it wasn't given, and its `--help` next.
    /// What a [`Usage`] error becomes.
    #[track_caller]
    pub fn usage(program: &str) -> Self {
        let program = crate::Product::new(program);
        Report::error(crate::sentence!(
            "{} wasn't given what it needs.",
            program.clone()
        ))
        .why(crate::prose!("A flag is missing, unknown or has no value."))
        .next(
            Command::typed([program.0.clone(), "--help".into()]),
            crate::phrase!("see what it answers"),
        )
        .exit(Exit::Usage)
    }

    /// A fact and its cost; the command goes on.
    #[track_caller]
    pub fn warning(headline: Sentence) -> Self {
        Report::new(Kind::Warning, headline, Exit::Success)
    }

    /// Who refused, and what: `The sandbox refused my-otter's write to ~/.ssh.`
    #[track_caller]
    pub fn refusal(by: Refuser, headline: Sentence) -> Self {
        Report::new(Kind::Refusal(by), headline, Exit::Refused)
    }

    pub fn why(mut self, why: impl Into<Prose>) -> Self {
        self.why = Some(why.into());
        self
    }

    pub fn tail(mut self, tail: Tail) -> Self {
        self.tail = Some(tail);
        self
    }

    #[track_caller]
    pub fn next(mut self, command: Command, why: impl Into<Phrase>) -> Self {
        self.next.push(command, why);
        self
    }

    /// Drops each next step that types `typed` again, with more after it:
    /// for a command that did enough that it's refused a second time.
    pub fn never_again(mut self, typed: &Command) -> Self {
        self.next
            .0
            .retain(|step| !step.command.words().starts_with(typed.words()));
        self
    }

    pub fn exit(mut self, exit: Exit) -> Self {
        self.exit = exit;
        self
    }

    /// The error that caused it: its chain joins the trace.
    pub fn cause(mut self, err: anyhow::Error) -> Self {
        self.trace.extend(Trace::of(&err));
        self
    }

    /// The trace of another program's report, read from its `--json`,
    /// under this one.
    pub fn under(mut self, inner: Trace) -> Self {
        self.trace.extend(inner);
        self
    }

    /// What a child `lnk` program that failed said, under this report:
    /// its words this report's tail, after any of its own, and its steps
    /// under this report's, so the record and `lnk issue create` hold why
    /// it failed, not only that it did.
    pub fn with_inner(mut self, inner: crate::inner::Inner) -> Self {
        if !inner.said.is_empty() {
            let tail = self.tail.get_or_insert(Tail {
                lines: Vec::new(),
                log: None,
                empty: None,
            });
            tail.lines
                .extend(inner.said.iter().map(|l| crate::Foreign::new(l)));
        }
        self.under(inner.trace)
    }
}

impl std::ops::Deref for Report {
    type Target = Body;
    fn deref(&self) -> &Body {
        &self.0
    }
}

impl std::ops::DerefMut for Report {
    fn deref_mut(&mut self) -> &mut Body {
        &mut self.0
    }
}

/// An error a command didn't write a report for: its first cause, as a
/// sentence, for a headline, and the whole chain as the trace. `?` makes
/// one, so a module moves without rewriting every `bail!` at once.
impl From<anyhow::Error> for Report {
    #[track_caller]
    fn from(err: anyhow::Error) -> Self {
        // Its first line the headline, any more its tail, as it read.
        let message = err.to_string();
        let mut lines = message.lines();
        let mut report = Report::error(Sentence::adopt(lines.next().unwrap_or_default()));
        let more: Vec<crate::Foreign> = lines
            .filter(|l| !l.trim().is_empty())
            .map(crate::Foreign::new)
            .collect();
        if !more.is_empty() {
            report.tail = Some(Tail {
                lines: more,
                log: None,
                empty: None,
            });
        }
        // The causes under it, so nothing a person read before is lost: a
        // line each the why, and one of several lines (a parser's, with
        // its pointer) the tail, as it was written.
        let (long, short): (Vec<String>, Vec<String>) = err
            .chain()
            .skip(1)
            .filter(|c| !c.is::<crate::inner::Inner>())
            .map(|c| c.to_string())
            .partition(|c| c.trim().contains('\n'));
        if !short.is_empty() {
            report.why = Some(Prose::from(Sentence::adopt(&short.join(": "))));
        }
        let lines = long
            .iter()
            .flat_map(|c| c.lines())
            .filter(|l| !l.trim().is_empty())
            .map(crate::Foreign::new);
        let tail = report.tail.get_or_insert(Tail {
            lines: Vec::new(),
            log: None,
            empty: None,
        });
        tail.lines.extend(lines);
        if tail.lines.is_empty() {
            report.tail = None;
        }
        report.trace = Trace::here();
        report.trace.extend(Trace::of(&err));
        if let Some(inner) = err
            .chain()
            .find_map(|c| c.downcast_ref::<crate::inner::Inner>())
        {
            report = report.with_inner(inner.clone());
        }
        if err.is::<crate::NotInstalled>() {
            report.exit = Exit::NotInstalled;
        }
        if err.chain().any(|c| c.is::<Refused>()) {
            report.exit = Exit::Usage;
        }
        if err.is::<Stopped>() {
            report.exit = Exit::Interrupted;
        }
        // A full disk is the machine's to free, not Link's fault: said
        // first, with what to do, and what couldn't be written after.
        if disk_full(&err) {
            report.headline = crate::sentence!("This machine's disk is full.");
            report.why = Some(Prose::from(Sentence::adopt(&format!(
                "{err:#}. Free some space on it, then try again."
            ))));
            report.exit = Exit::Usage;
        }
        report.adopted = true;
        report
    }
}

/// Whether a cause of `err` is a write a full disk refused: the system's
/// error, or its words where another process said it (a daemon's reply
/// carries only text).
pub fn disk_full(err: &anyhow::Error) -> bool {
    let full = std::io::Error::from_raw_os_error(libc::ENOSPC);
    err.chain()
        .any(|c| match c.downcast_ref::<std::io::Error>() {
            Some(io) => {
                io.kind() == std::io::ErrorKind::StorageFull
                    || io.raw_os_error() == Some(libc::ENOSPC)
            }
            None => c.to_string().contains(&full.to_string()),
        })
}

/// A command line a program doesn't answer: `bail!(Usage)` or
/// `.context(Usage)` where it reads its arguments, and
/// [`Report::usage`] says so where it ends.
#[derive(Debug)]
pub struct Usage;

impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the command line isn't one it answers")
    }
}

impl std::error::Error for Usage {}

/// `lnk <group>` refused: its module isn't installed. Its text says how
/// to install it; a report made from it exits 4.
#[derive(Debug)]
pub struct NotInstalled(pub String);

impl std::fmt::Display for NotInstalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotInstalled {}

/// Work that a Ctrl-C stopped, once it undid itself
/// ([`crate::on_stop`]). Its text says what stopped; a report made from
/// it exits 130.
#[derive(Debug)]
pub struct Stopped(pub String);

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Stopped {}

/// What a person gave, refused, and the mark that says so: in
/// `link-files`, so a package below this one marks its own refusals too.
/// A report made from one is a usage error, never a fault of Link's.
pub use link_files::{Refused, refused};

/// What a parent says when an `lnk` program it ran failed with `status`:
/// `err`, carrying what the child said ([`child_said`]), and made a
/// refusal when the child's own exit says it refused (a usage error, a
/// refusal, or a module not installed), so the parent ends as the child
/// did and never offers an issue for the child's expected error. Any
/// other failure stays the parent's to report.
pub fn child_failed(status: std::process::ExitStatus, err: anyhow::Error) -> anyhow::Error {
    let err = child_said(err);
    let refusals = [Exit::Usage, Exit::Refused, Exit::NotInstalled].map(Exit::code);
    match status.code().and_then(|code| u8::try_from(code).ok()) {
        Some(code) if refusals.contains(&code) => refused(err),
        _ => err,
    }
}

/// `err`, the parent's words for an `lnk` program it ran that just
/// failed, over what that child said, as it left it ([`crate::inner`]):
/// its report a [`Report`] made of `err` holds as its tail and trace.
/// `err` as it was when the child left nothing. [`child_failed`] does
/// this too; a parent whose failure is its own to report whatever the
/// child's exit calls this alone.
pub fn child_said(err: anyhow::Error) -> anyhow::Error {
    said_over(err, crate::inner::take_here())
}

/// `err` over `inner`: its headline, with `inner` its cause.
fn said_over(err: anyhow::Error, inner: Option<crate::inner::Inner>) -> anyhow::Error {
    match inner {
        Some(inner) => anyhow::Error::new(inner).context(err.to_string()),
        None => err,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A write that a full disk refused says so first, with what to do,
    /// and the file it couldn't write after: a person's fact to act on,
    /// never a bug of Link's (`move-out-of-room`).
    #[test]
    fn a_full_disk_says_so_and_what_to_do() {
        let full = anyhow::Error::new(std::io::Error::from_raw_os_error(libc::ENOSPC))
            .context("writing /var/lib/lnk/secret/1000/secrets.toml");
        let report = Report::from(full);
        assert_eq!(report.headline.to_string(), "This machine's disk is full.");
        let why = report
            .why
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        assert!(why.contains("secrets.toml"), "{why}");
        assert!(
            why.contains("Free some space on it, then try again"),
            "{why}"
        );
        assert!(!report.is_bug());
        assert_eq!(report.exit, Exit::Usage);
        // Said by another process, in words alone.
        let words = std::io::Error::from_raw_os_error(libc::ENOSPC).to_string();
        let relayed = Report::from(anyhow::anyhow!("writing secrets.toml: {words}"));
        assert_eq!(relayed.headline.to_string(), "This machine's disk is full.");
    }

    /// A child that refused makes the parent's error a refusal; one that
    /// failed otherwise, or was killed, leaves it the parent's.
    #[cfg(unix)]
    #[test]
    fn a_childs_refusal_is_the_parents() {
        use std::os::unix::process::ExitStatusExt;
        let ended = |code: i32| std::process::ExitStatus::from_raw(code << 8);
        let made = |status| {
            Report::from(child_failed(
                status,
                anyhow::anyhow!("lnk box run failed (above)"),
            ))
        };
        for code in [2, 3, 4] {
            let report = made(ended(code));
            assert!(!report.is_bug(), "{code}");
            assert_eq!(report.exit, Exit::Usage, "{code}");
        }
        assert!(made(ended(1)).is_bug());
        // Killed by a signal: no code at all.
        assert!(made(std::process::ExitStatus::from_raw(9)).is_bug());
    }

    /// A child that failed and left its report: the parent's report keeps
    /// its own headline, holds the child's words as its tail and the
    /// child's steps under its own, so its record and `lnk issue create`
    /// say why, not only that, it failed (`start-fails-there-comes-back-whole`).
    #[test]
    fn a_childs_words_reach_the_parents_report() {
        let temp = link_test_kit::TempDir::new("child-said");
        let dir = temp.join("inner");
        let mut child = Report::error(crate::sentence!("Couldn't read your agent's sandbox file."))
            .tail(Tail::last("in sandbox.toml\nexpected `]`\n", 5));
        child.trace = Trace {
            steps: vec![crate::Step {
                what: "reading the sandbox file".into(),
                at: Some("modules/agents/agent/src/launching.rs:355".into()),
                program: None,
            }],
        };
        crate::inner::write(&dir, &crate::inner::Inner::of("lnk agent start", &child)).unwrap();
        let err = said_over(
            anyhow::anyhow!("main didn't start on gcp-1, coming from here"),
            crate::inner::take(&dir),
        );
        let report = Report::from(err);
        assert_eq!(
            report.headline.to_string(),
            "main didn't start on gcp-1, coming from here."
        );
        assert!(report.why.is_none(), "{:?}", report.why);
        let tail: Vec<&str> = report
            .tail
            .as_ref()
            .map(|t| t.lines.iter().map(|l| l.as_str()).collect())
            .unwrap_or_default();
        assert_eq!(
            tail,
            [
                "Couldn't read your agent's sandbox file.",
                "in sandbox.toml",
                "expected `]`"
            ]
        );
        let last = report.trace.steps.last().unwrap();
        assert_eq!(last.what, "reading the sandbox file");
        assert_eq!(last.program.as_deref(), Some("lnk agent start"));
        assert!(report.is_bug());
        // Nothing left: the parent's error as it was.
        let alone = Report::from(said_over(anyhow::anyhow!("a socket closed"), None));
        assert!(alone.tail.is_none());
    }

    /// A refusal of what a person gave ends as a usage error, its words
    /// and causes as they were, with no `lnk issue create` to report it.
    #[test]
    fn a_refused_input_is_a_usage_error_with_its_causes() {
        let err = anyhow::anyhow!("unknown field `cpu`").context("in box.toml");
        let report = Report::from(refused(err));
        assert_eq!(report.exit, Exit::Usage);
        assert!(!report.is_bug());
        let said = format!("{report:?}");
        assert!(
            said.contains("in box.toml") && said.contains("unknown field"),
            "{said}"
        );
        // The loosening: an error of Link's own stays one to report.
        assert!(Report::from(anyhow::anyhow!("a socket closed")).is_bug());
    }

    #[test]
    fn each_code_has_one_meaning() {
        let all = Exit::all();
        let mut codes: Vec<u8> = all.iter().map(|e| e.code()).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert!(all.iter().all(|e| !e.meaning().is_empty()));
    }

    #[test]
    fn a_usage_error_names_its_help_and_exits_2() {
        let err = anyhow::Error::from(Usage);
        assert!(err.is::<Usage>());
        let r = Report::usage("lnk-memory-tool");
        assert_eq!(
            r.headline.to_string(),
            "lnk-memory-tool wasn't given what it needs."
        );
        assert_eq!(r.next.0[0].command.text(), "lnk-memory-tool --help");
        assert_eq!(r.exit, Exit::Usage);
        assert!(!r.is_bug());
    }

    #[test]
    fn question_mark_adopts_an_error() {
        fn fails() -> anyhow::Result<()> {
            anyhow::bail!("no box named \"test\"")
        }
        fn command() -> Result<(), Report> {
            fails()?;
            Ok(())
        }
        let report = command().unwrap_err();
        let parsed =
            anyhow::anyhow!("unknown field `host`\n  |\n2 | host = 1").context("in spec.toml");
        let parsed = Report::from(parsed);
        assert_eq!(parsed.headline.to_string(), "in spec.toml.");
        assert_eq!(
            parsed.tail.as_ref().unwrap().lines[0].as_str(),
            "unknown field `host`"
        );
        assert!(parsed.why.is_none());
        assert!(report.adopted);
        assert_eq!(report.headline.to_string(), "no box named \"test\".");
        assert_eq!(report.exit, Exit::Failure);
        assert!(
            report.trace.steps[0]
                .at
                .as_deref()
                .unwrap()
                .contains("report.rs:")
        );
    }
}
