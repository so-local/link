//! Which sandbox is around the agent, as Link says it to the harness's
//! programs: an adapter that turns its harness's own sandbox on when
//! Link's is off asks here, never a file in the home, which the agent
//! may write.

use link_format::{Report, cmd, phrase, prose, sentence};

/// The variable that says [`SandboxedBy`], set by `lnk agent` for each of
/// an adapter's commands.
pub const SANDBOXED_BY_ENV: &str = "LNK_SANDBOXED_BY";

/// Which sandbox is around the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxedBy {
    /// Link's, the default.
    Link,
    /// None of Link's (`lnk agent start --no-sandbox`): the harness's own,
    /// where it has one.
    Harness,
}

impl SandboxedBy {
    /// Link's when `sandbox`.
    pub fn of(sandbox: bool) -> Self {
        if sandbox { Self::Link } else { Self::Harness }
    }

    /// As the variable spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Link => "link",
            Self::Harness => "harness",
        }
    }

    /// Whether Link's sandbox is off.
    pub fn unsandboxed(self) -> bool {
        self == Self::Harness
    }

    /// What Link said, in this program's environment: refused when it
    /// said nothing, since either answer may be wrong.
    pub fn said() -> Result<Self, Report> {
        Self::named(std::env::var(SANDBOXED_BY_ENV).ok().as_deref())
    }

    /// [`SandboxedBy::said`] of the variable's value.
    fn named(value: Option<&str>) -> Result<Self, Report> {
        [Self::Link, Self::Harness]
            .into_iter()
            .find(|by| value == Some(by.as_str()))
            .ok_or_else(|| {
                Report::error(sentence!(
                    "The variable LNK_SANDBOXED_BY doesn't say which sandbox is around the agent."
                ))
                .why(prose!("{} sets it.", cmd!("lnk agent start")))
                .next(
                    cmd!("lnk agent start --agent <name>"),
                    phrase!("start the agent"),
                )
                .exit(link_format::Exit::Usage)
            })
    }
}

/// The agent's files folder (`LNK_FILES`), where an adapter's `serve` has
/// its harness work: refused when Link said none.
pub fn served_files() -> Result<String, Report> {
    std::env::var("LNK_FILES").map_err(|_| {
        // Unset, or not text, which no folder Link serves is.
        Report::error(sentence!("The variable LNK_FILES isn't set."))
            .why(prose!(
                "{} runs it with the agent's files.",
                cmd!("lnk agent start")
            ))
            .next(
                cmd!("lnk agent start --agent <name>"),
                phrase!("start the agent"),
            )
            .exit(link_format::Exit::Usage)
    })
}

#[cfg(test)]
mod tests {
    use super::SandboxedBy;

    /// Only its two spellings are taken: nothing said is refused, never
    /// taken as either.
    #[test]
    fn only_what_link_said_is_taken() {
        for by in [SandboxedBy::Link, SandboxedBy::Harness] {
            assert_eq!(SandboxedBy::named(Some(by.as_str())).unwrap(), by);
        }
        for other in [None, Some(""), Some("Link"), Some("none")] {
            assert!(SandboxedBy::named(other).is_err(), "{other:?}");
        }
    }
}
