//! Next's graph, at run time: the Nexts a command declares it can give
//! (its `next` and `fail` in its module's `actions.toml`), and the check
//! that a debug build gives no other. A command with no declarations is
//! never checked: its module hasn't declared them yet.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::{Block, Command, Done, Next, Out, Report};

/// The Nexts one command declares, each as `cmd!` writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Declared {
    /// What it gives when it succeeds.
    #[serde(default)]
    pub next: Vec<String>,
    /// What it gives when it fails; `retry` is itself again.
    #[serde(default)]
    pub fail: Vec<String>,
}

/// The word that declares the same command again.
pub const RETRY: &str = "retry";

impl Declared {
    pub fn new(next: Vec<String>, fail: Vec<String>) -> Self {
        Declared { next, fail }
    }

    pub fn is_empty(&self) -> bool {
        self.next.is_empty() && self.fail.is_empty()
    }
}

/// What the command a process parsed declares, with that command's text.
static DECLARED: OnceLock<(String, Declared)> = OnceLock::new();

/// What `command` (as `lnk box list`) declares: set once per process,
/// where its command line is read. A Next is checked only for that command.
pub fn declare(command: &str, declared: Declared) {
    if !declared.is_empty() {
        let _ = DECLARED.set((command.to_owned(), declared));
    }
}

/// Whether `given` is one of `templates`: the same command, its words up
/// to the first flag, placeholder or value, or `retry` for `typed`.
pub fn declares(templates: &[String], given: &Command, typed: &Command) -> bool {
    if given == typed {
        return templates.iter().any(|t| t == RETRY);
    }
    templates
        .iter()
        .filter(|t| *t != RETRY)
        .any(|t| fits(&Command::fill(t, Vec::new()), given))
}

/// Whether `given` is `template`'s command: the same words up to its
/// first flag, placeholder or value, and where `given` names more, a
/// placeholder in `template` for it.
fn fits(template: &Command, given: &Command) -> bool {
    use crate::Word;
    let path = template.path();
    let words = given.words();
    let same = path.len() <= words.len()
        && path.iter().zip(words).all(|(p, w)| match w {
            Word::Fixed(f) | Word::Value(f) => f == p,
            Word::Placeholder(_) => false,
        });
    let more = match words.get(path.len()) {
        Some(Word::Fixed(f) | Word::Value(f)) => !f.starts_with('-'),
        Some(Word::Placeholder(_)) => true,
        None => false,
    };
    let placeholder = matches!(
        template.words().get(path.len()),
        Some(Word::Placeholder(_) | Word::Value(_))
    );
    same && (!more || placeholder)
}

/// Whether `given` is `typed` with one flag after it for the person to
/// fill in: `lnk agent stop --agent <name>`, for `lnk agent stop`. A flag
/// that says yes (`--yes`) is a choice, which a refusal declares.
fn completes(given: &Command, typed: &Command) -> bool {
    let (given, typed) = (given.words(), typed.words());
    given.starts_with(typed)
        && matches!(
            &given[typed.len()..],
            [crate::Word::Fixed(flag), crate::Word::Placeholder(_)] if flag.starts_with("--")
        )
}

/// In a debug build, a panic for a Next `typed` gives that its command
/// doesn't declare, when it declares any: Next's graph must hold every
/// Next a person can be given.
pub(crate) fn check(next: &Next, failed: bool, typed: &Command) {
    let Some((command, declared)) = DECLARED.get().filter(|_| cfg!(debug_assertions)) else {
        return;
    };
    // Another command in this process (a test parses several) has its own.
    let text = typed.text();
    if text != *command && !text.starts_with(&format!("{command} ")) {
        return;
    }
    let templates = if failed {
        &declared.fail
    } else {
        &declared.next
    };
    for suggestion in &next.0 {
        let given = &suggestion.command;
        // A refusal's own command with the flag it lacked is no other
        // command, so nothing declares it.
        if failed && completes(given, typed) {
            continue;
        }
        if given.is_lnk() && !declares(templates, given, typed) {
            panic!(
                "{} gives {} {}, not declared in its module's actions.toml {}",
                typed.text(),
                if failed { "on failure" } else { "on success" },
                given.text(),
                if failed { "fail" } else { "next" },
            );
        }
    }
}

/// What makes each Next a command gives the one a person is shown.
pub(crate) type As = Box<dyn Fn(&Command) -> Command + Send>;

impl Out {
    /// Each Next from here on is what `shown` makes of it, a warning's as
    /// much as the end's: one naming whom the command acts on, or run
    /// where that is. The last call stands.
    pub fn nexts_as(&mut self, shown: impl Fn(&Command) -> Command + Send + 'static) {
        self.nexts_as = Some(Box::new(shown));
    }

    fn shown_as(&self, next: &mut Next) {
        if let Some(shown) = &self.nexts_as {
            for suggestion in &mut next.0 {
                suggestion.command = shown(&suggestion.command);
            }
        }
    }

    pub(crate) fn with_nexts_as(&self, mut block: Block) -> Block {
        match &mut block {
            Block::Report(report) => self.shown_as(&mut report.next),
            Block::Next(next) => self.shown_as(next),
            _ => {}
        }
        block
    }

    pub(crate) fn ended_as(&self, mut result: Result<Done, Report>) -> Result<Done, Report> {
        match &mut result {
            Ok(done) => self.shown_as(&mut done.next),
            Err(report) => self.shown_as(&mut report.next),
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd;

    #[test]
    fn a_next_is_declared_by_its_command_or_retry() {
        let typed = Command::typed(["lnk".into(), "agent".into(), "start".into()]);
        let declared = vec!["lnk agent connect <connection>".to_string(), RETRY.into()];
        assert!(declares(
            &declared,
            &cmd!("lnk agent connect <connection>"),
            &typed
        ));
        assert!(declares(
            &declared,
            &cmd!("lnk agent connect telegram"),
            &typed
        ));
        assert!(declares(&declared, &typed, &typed));
        assert!(!declares(&declared, &cmd!("lnk agent show"), &typed));
        assert!(!declares(&declared[..1], &typed, &typed));
    }

    #[test]
    fn a_refused_command_with_its_missing_flag_is_the_same_command() {
        let typed = Command::typed(["lnk", "agent", "stop"].map(str::to_owned));
        assert!(completes(&typed.clone().and("--agent <name>"), &typed));
        assert!(!completes(&typed, &typed));
        assert!(!completes(&typed.clone().and("--yes"), &typed));
        assert!(!completes(&cmd!("lnk agent stop work"), &typed));
        assert!(!completes(&cmd!("lnk agent start --agent <name>"), &typed));
    }

    #[test]
    fn a_next_is_checked_only_against_the_command_this_process_declared() {
        declare(
            "lnk box list",
            Declared::new(vec!["lnk box show".to_owned()], Vec::new()),
        );
        let mut next = Next::default();
        next.push(cmd!("lnk agent show"), "look at it");
        // Another command in the process (a test parses several): not checked.
        let other = Command::typed(["lnk", "agent", "start"].map(str::to_owned));
        check(&next, false, &other);
        // The declared command still refuses what it doesn't declare.
        let declared = Command::typed(["lnk", "box", "list", "--refresh"].map(str::to_owned));
        let refused = std::panic::catch_unwind(|| check(&next, false, &declared));
        assert_eq!(refused.is_err(), cfg!(debug_assertions));
    }

    #[test]
    fn typed_flags_keep_the_same_command_path_as_rendered_flags() {
        let declared = vec!["lnk box list".to_owned()];
        let typed = Command::typed(
            ["lnk", "box", "list", "--cloud", "aws", "--refresh"].map(str::to_owned),
        );
        assert!(declares(
            &declared,
            &typed.clone().and("--tag <tag>"),
            &typed
        ));
        assert!(declares(
            &declared,
            &cmd!("lnk box list --tag <tag>"),
            &typed
        ));
        assert!(!declares(&declared, &cmd!("lnk box list other"), &typed));
        assert!(!declares(&declared, &cmd!("lnk box delete other"), &typed));
        assert!(
            !declares(&declared, &typed, &typed),
            "an exact retry still needs retry"
        );
    }

    /// A warning's Next is shown as the end's is, and what's declared is
    /// what the command gave.
    #[test]
    fn each_next_is_shown_as_asked() {
        for json in [false, true] {
            let (mut out, said) = Out::capture(json, &["agent", "start"]);
            out.nexts_as(|next| next.clone().and("--agent beta"));
            let warned = Report::warning(crate::sentence!("Left out."));
            out.block(warned.next(cmd!("lnk agent connect"), "connect it"));
            out.finish(Ok(Done::shown().next(cmd!("lnk agent chat"), "talk")));
            let said = format!("{}{}", said.stdout(), said.stderr()).replace("\",\"", " ");
            for next in ["agent connect --agent beta", "agent chat --agent beta"] {
                assert!(said.contains(next), "{said}");
            }
        }
    }
}
