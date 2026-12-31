//! The sandbox's policy contract. It resolves authored permissions and
//! network predicates without the CLI, confinement backends or proxy.

pub mod box_users;
pub mod box_workers;
pub mod bubblewrap;
mod checks;
pub mod constants;
pub mod dot_files;
pub mod isolation;
pub mod nat64;
pub mod net;
pub mod opens;
pub mod owner_network;
pub mod spec;
pub mod system;
pub mod toolchains;
use serde::{Deserialize, Serialize};
pub use spec::Spec;
use std::path::{Path, PathBuf};

/// Whether a tool's calls ask you.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ask {
    #[default]
    All,
    None,
    /// Each once someone but the owner may have told the agent to make it:
    /// one has talked to it since it started, or writes in the conversation
    /// it's answering. A harness that vouches for its calls
    /// (`Asking::vouches`) asks only for the
    /// conversation's.
    Others,
    /// As [`Ask::Others`], for a tool that refuses everyone else's calls
    /// itself: the owner's own alone.
    Owners,
}

/// The programs a sandbox may run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Programs {
    /// Any (`[commands] allow = ["*"]`).
    Any,
    /// Only these, by path: a file, or a folder of them; none, nothing.
    Only(Vec<PathBuf>),
}

impl Programs {
    /// The effective command policy used by operation requirements.
    pub fn requirement_policy(&self) -> &'static str {
        match self {
            Self::Any => "unrestricted",
            Self::Only(_) => "restricted",
        }
    }

    /// Its list, None for any.
    pub fn listed(self) -> Option<Vec<PathBuf>> {
        match self {
            Programs::Any => None,
            Programs::Only(programs) => Some(programs),
        }
    }
}

/// An error if an adapter's `Launch` may not set `name` for its harness:
/// what Link's own programs around the sandbox read too (the home, the
/// runtime folders, the dynamic loader's, Link's, and the owner's
/// network), or what isn't a variable's name.
pub fn check_launch_variable(name: &str) -> anyhow::Result<()> {
    let own = ["HOME", "TMPDIR"].contains(&name)
        || ["DYLD_", "LD_", "LNK_", "XDG_"]
            .iter()
            .any(|own| name.starts_with(own))
        || owner_network::OwnerNetwork::names(name);
    anyhow::ensure!(
        !own && plain_variable(name),
        "it may not set {name:?} in the environment"
    );
    Ok(())
}

/// Whether `name` is one a shell takes for a variable.
fn plain_variable(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Variables a caller can't give a sandboxed program: those `lnk sandbox
/// run` keeps or sets itself, the dynamic loader's (`LD_*`, `DYLD_*`)
/// and a proxy's. Startup hooks and interpreter search paths are refused
/// too: an environment grant must not install code before the requested
/// command starts.
pub fn check_given_variable(name: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        plain_variable(name),
        "{:?} can't be a variable's name",
        name.chars().filter(|c| !c.is_control()).collect::<String>()
    );
    let upper = name.to_ascii_uppercase();
    let own = [
        "PATH",
        "HOME",
        "TERM",
        "COLORTERM",
        "LANG",
        "TZ",
        "USER",
        "LOGNAME",
        "SHELL",
        "TMPDIR",
        "BASH_ENV",
        "ENV",
        "BASHOPTS",
        "SHELLOPTS",
        "NODE_OPTIONS",
        "NODE_PATH",
        "PYTHONPATH",
        "PYTHONHOME",
        "PYTHONSTARTUP",
        "PERL5OPT",
        "PERL5LIB",
        "RUBYOPT",
        "RUBYLIB",
        "JAVA_TOOL_OPTIONS",
        "_JAVA_OPTIONS",
        "JDK_JAVA_OPTIONS",
        "GCONV_PATH",
        "LOCPATH",
    ];
    anyhow::ensure!(
        !own.contains(&upper.as_str())
            && !upper.starts_with("LC_")
            && !upper.starts_with("LD_")
            && !upper.starts_with("DYLD_")
            && !upper.ends_with("_PROXY")
            && !upper.starts_with("LNK_SANDBOX"),
        "{name} is a variable the sandbox sets or keeps"
    );
    Ok(())
}

/// `~/Link/Agents`: a folder per agent, which
/// every sandbox but an agent's own hides.
pub fn agents_dir() -> PathBuf {
    link_files::layout::Home::Agents.path()
}

/// `~/.lnk/data/agents/<name>`: what agent `name`'s programs derive, add
/// to or lease, which no person reads (its conversations' events, its
/// memory's index, its schedule), closed to every sandbox but for what
/// a grant names in it.
pub fn agent_data_dir(name: &str) -> PathBuf {
    link_files::layout::Hidden::AgentData.path().join(name)
}

/// `~/Link/Teams`: a folder per team, its shared
/// folder and what its tools keep, which every sandbox hides but for what
/// a member is granted of it.
pub fn teams_dir() -> PathBuf {
    link_files::layout::Home::Teams.path()
}

/// `~/Link/Archive`: the archives you export and those of deleted
/// things (`<name>-<date>.tar.gz`), which every sandbox hides.
pub fn archive_dir() -> PathBuf {
    link_files::layout::Home::Archive.path()
}

/// The folders every sandbox hides, whatever it's allowed, but for what
/// it names in them: [`agents_dir`], [`archive_dir`] and [`teams_dir`],
/// other agents' and teams' files and keys.
pub fn hidden_dirs() -> Vec<PathBuf> {
    vec![
        agents_dir(),
        archive_dir(),
        teams_dir(),
        link_files::layout::Home::Safe.path(),
    ]
}

/// Whether an agent's tool is running this program: nothing it says is the
/// owner's answer, `--yes` among it.
pub fn run_by_an_agents_tool() -> bool {
    std::env::var_os("LNK_SANDBOX_CALLER_ID").is_some()
}

/// The folder of programs you run, on your `PATH` or `~/bin`, that `files`
/// is in or holds: what's written there runs as you.
pub fn runs_from(files: &Path) -> Option<PathBuf> {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let files = [files.to_path_buf(), real(files)];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .chain([link_files::home_dir().join("bin")])
        .flat_map(|dir| [real(&dir), dir])
        .find(|dir| {
            let meets = |files: &PathBuf| files.starts_with(dir) || dir.starts_with(files);
            files.iter().any(meets)
        })
}

/// Why no sandbox may write `files`, if it mustn't: where writing is
/// a way out of a sandbox (programs and settings that run or are read
/// outside it) or holds the user's keys.
pub fn unsafe_files(files: &Path) -> Option<String> {
    let home = link_files::home_dir();
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let files = [files.to_path_buf(), real(files)];
    // Never holding these: the home folder itself, where lnk and its
    // modules are, and the system.
    let mut containing = vec![
        (home.clone(), "it holds your whole home folder"),
        (PathBuf::from("/"), "it holds the whole system"),
    ];
    if let Some(dir) = link_secretive::process::program()
        .ok()
        .and_then(|exe| real(&exe).parent().map(Path::to_path_buf))
    {
        containing.push((dir, "lnk runs its modules from there"));
    }
    // Neither holding nor inside these.
    let guarded = [
        (
            link_files::installation_dir(),
            "Link's settings and sandbox rules are there",
        ),
        (
            home.join("Library/LaunchAgents"),
            "programs there start at login",
        ),
        (home.join(".ssh"), "your SSH keys are there"),
        (
            link_files::layout::Home::Safe.path(),
            "Link's editable configuration is there",
        ),
    ];
    for files in &files {
        for (dir, why) in &containing {
            if dir.starts_with(files) {
                return Some(why.to_string());
            }
        }
        for (dir, why) in &guarded {
            let dir = real(dir);
            if files.starts_with(&dir) || dir.starts_with(files) {
                return Some(why.to_string());
            }
        }
        // Dot folders in the home folder: settings other programs run
        // (~/.config, ~/.local/bin, shells' startup files' folders).
        if let Ok(rest) = files
            .strip_prefix(real(&home))
            .or(files.strip_prefix(&home))
            && rest
                .components()
                .next()
                .is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        {
            return Some("other programs' settings are in the home folder's dot folders".into());
        }
    }
    None
}

#[cfg(test)]
link_test_kit::program!(unit);
