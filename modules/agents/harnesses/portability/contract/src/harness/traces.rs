//! What a harness keeps outside its home when it runs outside Link, as
//! data: each place, and what kind of thing is there. An adapter declares
//! the list (`lnk-<name> traces`); finding an install, migrating it,
//! `lnk agent harness show` and `lnk agent delete` all read the one list,
//! so any adapter, from any repository, is found, migrated and cleaned the
//! same way.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One place a harness writes when it isn't boxed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    pub kind: Kind,
    /// `~/` for the home folder and `{uid}` for the user's ID, else an
    /// absolute path: `~/.openclaw`, `/tmp/openclaw-state-locks-{uid}`.
    pub path: Cow<'static, str>,
    /// Of a [`Kind::Profile`]: what the harness writes there as it runs.
    /// A folder of that name without it, such as a copy a person kept,
    /// is no profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<Cow<'static, str>>,
}

/// What kind of thing is at a [`Trace`]: what a migration does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Its home, holding all its state: copied whole.
    Home,
    /// Its settings file, in its home or not.
    Config,
    /// A file of its secrets (keys, bot tokens), `.env`-style: each goes
    /// into Link's secrets.
    Secrets,
    /// A login of its own that can't move (an OAuth session): said, and
    /// left working.
    Login,
    /// Its own service (a systemd unit, a launchd plist): stopped and
    /// disabled before Link runs it, never deleted until cleaned.
    Service,
    /// A program it installed (a launcher on the `PATH`).
    Program,
    /// What its installer put down beside it (a checkout, a global
    /// package).
    Package,
    /// Caches, made again when needed.
    Cache,
    /// Its logs.
    Log,
    /// Locks and runtime files of a running harness: never copied, in
    /// its home or out of it, since it makes them again where it runs.
    Lock,
    /// A browser profile it drives.
    Browser,
    /// One of several agents sharing its home: `{agent}` in the path is
    /// the agent's name, `{-agent}` a dash and its name; for the install's
    /// own agent, [`OWN`] and nothing. Each becomes an agent of Link's,
    /// its part landing where the install's own agent's is.
    Agent,
    /// Another agent's whole home, `{agent}` its name (a profile): each
    /// becomes an agent of Link's, the folder landing as its home.
    Profile,
    /// A folder or file it reads that other programs use too
    /// (`~/.agents`): copied into Link, and never removed.
    Shared,
}

/// The name of an install's own agent, in a [`Kind::Agent`] path.
pub const OWN: &str = "main";

/// The version that wrote an install's state, as its adapter reads it
/// (`lnk-<name> written <its home>`), said to the person migrating. Link
/// migrates a state whatever version wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Written {
    /// As the harness writes it (`2026.9.6`, `46`); none when its state
    /// holds none.
    pub version: Option<String>,
    /// Folders its settings name outside it, which a move leaves: the
    /// plan names each before anything is copied.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
    /// Of a [`Kind::Profile`] in the install's home: only a service of its
    /// own runs it, never the install's too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
}

/// The variables a store of the harness's own keeps in an install's home,
/// beside its `.env`-style [`Kind::Secrets`] files (`lnk-<name> secrets
/// <its home>`): a store of keys, each by the name the harness's settings
/// refer to it by. Link makes each its own as it would a `.env`'s.
/// The adapter writes it as JSON itself: a secret is never serialized.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub variables: Vec<StoredVariable>,
    /// Each file of its settings the harness's adapter can't read, so what
    /// keys it holds isn't known: copied as it is, and named to the person.
    #[serde(default)]
    pub unread: Vec<PathBuf>,
    /// Where its settings send keys, each by a name a key goes by: in the
    /// settings, the store or a `.env`.
    #[serde(default)]
    pub sent: Vec<Sent>,
}

/// One address the settings send a key to.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sent {
    /// The key's name (`OPENAI_API_KEY`), or `*` for any: what says where
    /// it goes couldn't be read.
    pub name: String,
    /// The address; empty for the key of a tool or a server of the
    /// settings, never the model's.
    pub to: String,
}

/// One variable of a harness's own store.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredVariable {
    /// Its name, as the harness's settings refer to it.
    pub name: String,
    pub value: link_secretive::Secret,
}

/// What of a harness's home stays Link's when it's written as the
/// harness's own install, outside Link (the contract's `native`): an
/// adapter that declares it answers `lnk-<name> native <home>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Native {
    /// Files and folders of its home that are Link's own, relative to the
    /// home, left out of the install (`.hermes/link.env`).
    pub leave: Vec<String>,
    /// Names it gives none of its profiles or agents (`default`): an agent
    /// with one lands as `<agent>-link`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reserved: Vec<String>,
}

impl Native {
    /// An install that leaves out `leave` and takes every name.
    pub fn leaving(leave: &[&str]) -> Self {
        Self {
            leave: leave.iter().map(|l| l.to_string()).collect(),
            reserved: Vec::new(),
        }
    }
}

/// A path a harness's database holds as part of an identity, not as a
/// place: field `field` of the JSON in column `column` of table `table`.
/// What was derived from it names it still, so it stays as it was
/// written when a home lands elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub table: Cow<'static, str>,
    pub column: Cow<'static, str>,
    pub field: Cow<'static, str>,
}

/// Where a harness works inside its home, where it doesn't work in the
/// agent's files folder as other harnesses do (the contract's
/// `workspace`): a switch away from it brings the owner's files there,
/// what isn't [`Workspace::own`], into the agent's files folder, where the
/// next harness works.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    /// The folder, relative to its home (`.openclaw/workspace`).
    pub folder: String,
    /// What in it is the harness's own, by name: carried over ASP, as its
    /// persona and memory are, or made again.
    pub own: Vec<String>,
}

/// The harness's own program and service for a home outside Link, as
/// `lnk-<name> native <home>` installed them or, with `--check`, would.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeInstall {
    /// The harness's own program, absolute.
    pub program: String,
    /// Whether the program was installed already, and used as it is.
    pub reused: bool,
    /// The service file it runs from, absolute; none when it runs none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Why it can't install for that home, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// How a person starts it by hand, where no service runs it (a
    /// harness that runs none, or a machine with no service manager of
    /// the user's): a command line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
}

impl Kind {
    /// How `lnk agent harness show` labels it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Home => "home",
            Kind::Config => "settings",
            Kind::Secrets => "secrets",
            Kind::Login => "login",
            Kind::Service => "service",
            Kind::Program => "program",
            Kind::Package => "install",
            Kind::Cache => "cache",
            Kind::Log => "logs",
            Kind::Lock => "locks",
            Kind::Browser => "browser",
            Kind::Agent => "agent",
            Kind::Profile => "profile",
            Kind::Shared => "shared",
        }
    }
}

impl Trace {
    /// A trace an adapter declares, in a `const`.
    pub const fn new(kind: Kind, path: &'static str) -> Self {
        Self {
            kind,
            path: Cow::Borrowed(path),
            ran: None,
        }
    }

    /// A profile's trace, one only where the harness has run: `ran` is
    /// in each it has.
    pub const fn profile(path: &'static str, ran: &'static str) -> Self {
        Self {
            kind: Kind::Profile,
            path: Cow::Borrowed(path),
            ran: Some(Cow::Borrowed(ran)),
        }
    }

    /// Where it is for the user whose home folder is `home` and whose ID
    /// is `uid`.
    pub fn at(&self, home: &Path, uid: &str) -> PathBuf {
        self.of(home, uid, None)
    }

    /// Where it is for agent `agent` of the install ([`Kind::Agent`],
    /// [`Kind::Profile`]); none: the install's own.
    pub fn of(&self, home: &Path, uid: &str, agent: Option<&str>) -> PathBuf {
        let path = self
            .path
            .replace("{uid}", uid)
            .replace(
                "{-agent}",
                &agent.map(|a| format!("-{a}")).unwrap_or_default(),
            )
            .replace("{agent}", agent.unwrap_or(OWN));
        match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_is_typed_on_the_wire_and_the_unexpected_refused() {
        let traces = [
            Trace::new(Kind::Home, "~/.otter"),
            Trace::new(Kind::Lock, "/tmp/otter-{uid}"),
        ];
        let json = serde_json::to_string(&traces).unwrap();
        assert_eq!(
            json,
            r#"[{"kind":"home","path":"~/.otter"},{"kind":"lock","path":"/tmp/otter-{uid}"}]"#
        );
        assert_eq!(serde_json::from_str::<Vec<Trace>>(&json).unwrap(), traces);
        assert!(serde_json::from_str::<Vec<Trace>>(r#"["~/.otter"]"#).is_err());
        assert!(serde_json::from_str::<Vec<Trace>>(r#"[{"kind":"other","path":"~/x"}]"#).is_err());
        let home = Path::new("/home/me");
        assert_eq!(traces[0].at(home, "501"), Path::new("/home/me/.otter"));
        assert_eq!(traces[1].at(home, "501"), Path::new("/tmp/otter-501"));
    }

    /// An agent's place is its name in the path, the install's own
    /// agent's `main` and no dash.
    #[test]
    fn an_agents_place_names_it() {
        let home = Path::new("/home/me");
        let part = Trace::new(Kind::Agent, "~/.otter/agents/{agent}");
        let work = Trace::new(Kind::Agent, "~/.otter/work{-agent}");
        assert_eq!(
            part.of(home, "1", Some("kit")),
            Path::new("/home/me/.otter/agents/kit")
        );
        assert_eq!(
            part.of(home, "1", None),
            Path::new("/home/me/.otter/agents/main")
        );
        assert_eq!(
            work.of(home, "1", Some("kit")),
            Path::new("/home/me/.otter/work-kit")
        );
        assert_eq!(work.of(home, "1", None), Path::new("/home/me/.otter/work"));
    }
}
