//! What each of the sandbox's toolchains lets run, declared in
//! `toolchains.toml`. A toolchain is a name a spec's `[commands]
//! toolchains` gives in place of programs it would otherwise list one by
//! one, standing for the programs it names, so a grant always says what it
//! lets run. Its names and what each means are the spec's own type,
//! [`Toolchain`], declared once in the module's `types.toml`; this file
//! holds only what each runs.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::Deserialize;

use crate::constants::{FRAMEWORK, FRAMEWORK_VERSIONS};

mod developer;

pub use developer::{DeveloperTools, without_given_tools};

pub use crate::spec::Toolchain;

/// What the toolchains run, as declared.
const TOOLCHAINS: &str = include_str!("toolchains.toml");

/// What one toolchain runs, as `toolchains.toml` declares it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Declared {
    /// The folders its standard install puts its programs in, which a
    /// `PATH` may not name (Go's `/usr/local/go/bin/`): looked in after
    /// `PATH`, and added to a sandbox's.
    pub installs: Vec<String>,
    /// Its programs, by their names on `PATH`.
    pub programs: Vec<String>,
    /// Where its programs keep those they run themselves, each a folder
    /// (`~` for the home folder).
    pub folders: Vec<String>,
    /// Folders a build writes its own programs to, each beside the
    /// project file that makes it, in a folder the sandbox writes.
    pub builds: Vec<Build>,
    /// Whether it compiles to programs of the machine's own, so what's made
    /// in the folders the sandbox writes runs ([`Here::builds`]).
    #[serde(default)]
    pub runs_written: bool,
    /// What it carries of the owner's own settings, by name: git's
    /// identity, which their commits carry.
    #[serde(default)]
    pub identity: Option<Identity>,
    /// Whether, on macOS, its programs are the developer tools' (Xcode's
    /// or the Command Line Tools'), which `/usr/bin/git` and its like run
    /// through xcrun: the sandbox reads and runs them, as `[commands]
    /// developer_tools` grants.
    #[serde(default)]
    pub developer_tools: bool,
    /// Variables its programs find their own homes by, each with its
    /// folder in a home (`~/.rustup/`): set to that folder in the home its
    /// programs were found in, where it's there, and what of it they read
    /// granted, so a proxy found in the account's home (rustup's) runs from
    /// the account's settings and toolchains, not the run's own home. Its
    /// programs found outside every home (a Rust in `/usr/local`) find
    /// theirs in `HOME`, as they do outside a sandbox: crates `cargo fetch`
    /// downloaded there build in the sandbox.
    #[serde(default)]
    pub homes: BTreeMap<String, Home>,
    /// Variables that point its programs at none of the owner's own
    /// settings files, each with its value (`GIT_CONFIG_GLOBAL =
    /// "/dev/null"`): a sandbox keeps those files out, and a program told
    /// nothing fails on one it can't read where a Mac's Seatbelt refuses it.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

/// A folder a toolchain's programs find their own home by, and what of
/// it a sandbox reads.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Home {
    /// The folder, in a home (`~/.cargo/`).
    pub folder: String,
    /// What in it is read, each relative (`bin/`, `config.toml`), those
    /// there: never what holds a secret, such as the token `cargo login`
    /// saves beside Cargo's settings. Left out, the folder whole.
    #[serde(default)]
    pub read: Option<Vec<String>>,
}

/// Settings of the owner's that a toolchain carries into its program's
/// environment, each by its name, read from the owner's own files, and
/// nothing else of those files.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// The files, in the order their program reads them, a later one's
    /// value winning: `~/` the home folder, `$XDG_CONFIG_HOME/` that
    /// variable's folder, else `~/.config/`.
    pub files: Vec<String>,
    /// Each setting read (`user.name`, a section's key), with the
    /// variables of the program's environment set to its value.
    pub keys: BTreeMap<String, Vec<String>>,
}

impl Identity {
    /// Each variable's value, from the files as `home` and `config` (the
    /// value of `XDG_CONFIG_HOME`) place them: a setting no file holds,
    /// or one holding a control character, sets nothing.
    pub fn values(&self, home: &Path, config: Option<&OsStr>) -> BTreeMap<String, String> {
        let mut found: BTreeMap<&str, String> = BTreeMap::new();
        for file in &self.files {
            let path = if let Some(rest) = file.strip_prefix("$XDG_CONFIG_HOME/") {
                match config.map(Path::new).filter(|c| c.is_absolute()) {
                    Some(config) => config.join(rest),
                    None => home.join(".config").join(rest),
                }
            } else if let Some(rest) = file.strip_prefix("~/") {
                home.join(rest)
            } else {
                PathBuf::from(file)
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for (key, value) in settings_in(&text, self.keys.keys().map(String::as_str)) {
                found.insert(key, value);
            }
        }
        let mut values = BTreeMap::new();
        for (key, value) in found {
            if value.is_empty() || value.chars().any(char::is_control) {
                continue;
            }
            for variable in &self.keys[key] {
                values.insert(variable.clone(), value.clone());
            }
        }
        values
    }
}

/// The values `text`, a git-style settings file (`[section]`, then `key =
/// value` lines), gives each of `keys` (`section.key`), the last one
/// winning; a key in a subsection (`[section "name"]`) is another's.
fn settings_in<'k>(text: &str, keys: impl Iterator<Item = &'k str>) -> Vec<(&'k str, String)> {
    let keys: Vec<(&str, &str, &str)> = keys
        .filter_map(|whole| {
            let (section, key) = whole.rsplit_once('.')?;
            Some((whole, section, key))
        })
        .collect();
    let mut found = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(header) = line.strip_prefix('[') {
            section = match header.split_once(']') {
                Some((name, _)) if !name.contains('"') => name.trim().to_ascii_lowercase(),
                _ => String::new(),
            };
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        for (whole, wanted_section, wanted_key) in &keys {
            if section.eq_ignore_ascii_case(wanted_section) && key.eq_ignore_ascii_case(wanted_key)
            {
                found.push((*whole, setting_value(value)));
            }
        }
    }
    found
}

/// A git-style setting's value: quotes taken away, a comment (`#` or `;`
/// outside quotes) left out, `\"`, `\\`, `\n` and `\t` read.
fn setting_value(raw: &str) -> String {
    let mut value = String::new();
    let mut quoted = false;
    let mut chars = raw.trim().chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '#' | ';' if !quoted => break,
            '\\' => match chars.next() {
                Some('n') => value.push('\n'),
                Some('t') => value.push('\t'),
                Some(other) => value.push(other),
                None => {}
            },
            c => value.push(c),
        }
    }
    value.trim().to_string()
}

/// A folder a build writes its own programs to, and the project file
/// beside it that says the build is there.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Build {
    /// The folder, relative, ending `/`.
    pub folder: String,
    /// The file beside it in a project of its kind (`Cargo.toml`).
    pub beside: String,
    /// Variables of the sandboxed program's environment, each naming a
    /// folder inside the build folder (relative, ending `/`), made with
    /// it: where a toolchain that keeps no build folder of its own writes
    /// what it runs (Go's `GOTMPDIR`), which would otherwise be in a
    /// folder that runs nothing.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

/// What every toolchain runs, by the toolchain, in declared order.
pub fn all() -> &'static BTreeMap<Toolchain, Declared> {
    static ALL: LazyLock<BTreeMap<Toolchain, Declared>> =
        LazyLock::new(|| toml::from_str(TOOLCHAINS).expect("the sandbox's toolchains.toml"));
    &ALL
}

/// What `toolchain` runs: `toolchains.toml` has a table for each one, as
/// a test here proves.
/// The toolchain whose programs include `program`, by its name on
/// `PATH` (`python3`), and that toolchain's word (`python`): `shell` for
/// its everyday programs, though another needs one too, else the first in
/// the order they're declared.
pub fn providing(program: &str) -> Option<(Toolchain, &'static str)> {
    use link_actions::value::Words;
    let mut found: Vec<(Toolchain, &'static str)> = Toolchain::WORDS
        .iter()
        .filter(|(toolchain, _)| named(*toolchain).programs.iter().any(|p| p == program))
        .copied()
        .collect();
    found.sort_by_key(|(toolchain, _)| *toolchain != Toolchain::Shell);
    found.into_iter().next()
}

pub fn named(toolchain: Toolchain) -> &'static Declared {
    all()
        .get(&toolchain)
        .expect("toolchains.toml declares what every toolchain runs")
}

/// Whether `commands` runs the developer tools here: its own
/// `developer_tools`, or on macOS a toolchain whose programs there are
/// theirs (`/usr/bin/git`, `python3` and `cc` run them). Every sandbox
/// that grants `[commands]` asks this one question, so a toolchain's grant
/// means the same wherever it's given.
pub fn developer_tools(commands: Option<&crate::spec::Commands>) -> bool {
    developer_tools_on(commands, cfg!(target_os = "macos"))
}

/// [`developer_tools`], on macOS when `macos`.
fn developer_tools_on(commands: Option<&crate::spec::Commands>, macos: bool) -> bool {
    let Some(commands) = commands else {
        return false;
    };
    commands.developer_tools == Some(true)
        || macos
            && commands
                .toolchains
                .as_deref()
                .unwrap_or_default()
                .iter()
                .any(|name| named(*name).developer_tools)
}

/// What a toolchain lets run on this machine: each of its programs found
/// on `path` and each of its folders that's here (a program or folder
/// this machine lacks left out), and its build folders in each of
/// `writes` that holds the project file beside them, and what in the
/// home folder it reads to run them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub programs: Vec<PathBuf>,
    /// Its build folders, and where it [`Declared::runs_written`] each folder
    /// of `writes`, there or still to be made, that [`runs_whole`].
    pub builds: Vec<PathBuf>,
    /// Its builds' [`Build::variables`], each the folder inside the first
    /// project's build folder that it names.
    pub variables: BTreeMap<String, PathBuf>,
    /// Where in `home` its programs are found and its folders are, read
    /// only, since a sandbox's home folder holds only what it's granted:
    /// rustup's proxies in `~/.cargo/bin`, each a link `PATH` finds by its
    /// own name, and its toolchains in `~/.rustup/toolchains`.
    pub read: Vec<PathBuf>,
    /// Its [`Declared::identity`]'s variables, each set to the owner's
    /// setting it names, its [`Declared::homes`]' variables, each set to
    /// its folder in the home its programs were found in, and its
    /// [`Declared::settings`].
    pub values: BTreeMap<String, String>,
}

/// The folders of `toolchains`' standard installs this machine has
/// ([`Declared::installs`]), in order, once each: what a sandbox running
/// them puts on its `PATH` after the one it was given, so `go` is found
/// where Go installs it though no `PATH` names `/usr/local/go/bin`.
pub fn installs(toolchains: &[Toolchain]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for toolchain in toolchains {
        for folder in &named(*toolchain).installs {
            let folder = PathBuf::from(folder);
            if folder.is_dir() && !found.contains(&folder) {
                found.push(folder);
            }
        }
    }
    found
}

/// The folders every program shares for temporary files, by the names
/// programs know them by.
pub fn temporary() -> Vec<PathBuf> {
    let shared = crate::constants::TEMPORARY.iter().map(PathBuf::from);
    shared.chain([std::env::temp_dir()]).collect()
}

/// Whether a compiler's programs may run from all of `write`, a path a
/// sandbox writes: never one that's a file, or is or holds a temporary
/// folder other programs share.
pub fn runs_whole(write: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf()); // not there: as named
    let shared = |temp: &PathBuf| temp.starts_with(write) || real(temp).starts_with(real(write));
    !write.is_file() && !temporary().iter().any(shared)
}

/// Whether one of `toolchains` compiles to programs the sandbox runs from
/// the folders it writes ([`Declared::runs_written`]).
pub fn runs_written(toolchains: &[Toolchain]) -> bool {
    toolchains.iter().any(|name| named(*name).runs_written)
}

/// The folders under `write` (it among them) that hold `beside`, as deep
/// as [`crate::constants::PROJECT_DEPTH`] below it: each the outermost
/// project of its kind (a workspace's members are its own), none in a
/// hidden folder or a build folder of any toolchain's, and no more than
/// [`crate::constants::PROJECT_FOLDERS`] folders looked in, nearest
/// first, so a large folder costs a sandbox's start little.
fn projects(write: &Path, beside: &str) -> Vec<PathBuf> {
    let skipped: Vec<&str> = all()
        .values()
        .flat_map(|declared| &declared.builds)
        .map(|build| build.folder.trim_end_matches('/'))
        .collect();
    let mut found = Vec::new();
    let mut looked = 0;
    let mut level = vec![write.to_path_buf()];
    for depth in 0..=crate::constants::PROJECT_DEPTH {
        let mut next = Vec::new();
        for folder in level {
            looked += 1;
            if looked > crate::constants::PROJECT_FOLDERS {
                return found;
            }
            if folder.join(beside).is_file() {
                found.push(folder);
                continue;
            }
            if depth == crate::constants::PROJECT_DEPTH {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut below: Vec<PathBuf> = entries
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .filter(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    !name.starts_with('.') && !skipped.contains(&name.as_ref())
                })
                .map(|entry| entry.path())
                .collect();
            below.sort();
            next.extend(below);
        }
        level = next;
    }
    found
}

/// The version of the macOS framework bundle `program` is in
/// (`<name>.framework/Versions/<version>/`), if it's in one.
pub fn framework_version(program: &Path) -> Option<PathBuf> {
    program
        .ancestors()
        .find(|at| {
            let versions = at.parent();
            versions.and_then(Path::file_name) == Some(OsStr::new(FRAMEWORK_VERSIONS))
                && versions.and_then(Path::parent).and_then(Path::extension)
                    == Some(OsStr::new(FRAMEWORK))
        })
        .map(Path::to_path_buf)
}

impl Declared {
    /// What it lets run here, its folders' `~` being each of `homes`:
    /// `HOME`, the sandbox's own, and the account's, where the owner's
    /// own tools are installed when an agent or a case runs with a home
    /// of its own. A folder it finds in either is read, as the sandbox
    /// reads nothing in a home it isn't given. Identity values are read
    /// from the first.
    pub fn here(&self, homes: &[&Path], path: Option<&OsStr>, writes: &[PathBuf]) -> Here {
        let home = homes.first().copied().unwrap_or(Path::new("/"));
        let mut read: Vec<PathBuf> = Vec::new();
        let mut in_home = |dir: PathBuf| {
            if homes
                .iter()
                .any(|home| dir.starts_with(home) && dir != *home)
                && !read.contains(&dir)
            {
                read.push(dir);
            }
        };
        let mut programs: Vec<PathBuf> = Vec::new();
        // The first of `homes` a program is found in, by its place there.
        let mut found_in: Option<usize> = None;
        // Whether a program is found anywhere, a home or not.
        let mut found_any = false;
        let mut frameworks: Vec<PathBuf> = Vec::new();
        for name in &self.programs {
            let found = match path {
                Some(path) => link_files::find_program(name, path).or_else(|| {
                    let installs = std::env::join_paths(&self.installs).ok()?;
                    link_files::find_program(name, &installs)
                }),
                None => Some(PathBuf::from(name)),
            };
            let Some(found) = found else { continue };
            if let Some(dir) = found.parent().filter(|_| path.is_some()) {
                found_any = true;
                in_home(dir.to_path_buf());
                if let Some(at) = homes.iter().position(|home| dir.starts_with(home)) {
                    found_in = Some(found_in.map_or(at, |was| was.min(at)));
                }
            }
            match path {
                Some(_) => {
                    let real = found.canonicalize().ok();
                    // A program in a macOS framework (Homebrew's or
                    // python.org's Python) runs the rest of its version,
                    // as `python3` runs its `Python.app`: that version
                    // whole, read and run.
                    if let Some(version) = real.as_deref().and_then(framework_version) {
                        frameworks.push(version.clone());
                        programs.push(version);
                    }
                    programs.extend(real);
                    let behind = path.map(|path| link_files::programs_behind(name, path));
                    programs.extend(behind.into_iter().flatten());
                }
                None => programs.push(found),
            }
        }
        for folder in &self.folders {
            let folders: Vec<PathBuf> = match folder.strip_prefix("~/") {
                Some(rest) => homes.iter().map(|home| home.join(rest)).collect(),
                None => vec![PathBuf::from(folder)],
            };
            for folder in folders {
                if folder.is_dir() && !programs.contains(&folder) {
                    in_home(folder.clone());
                    programs.push(folder);
                }
            }
        }
        for version in frameworks {
            if !read.contains(&version) {
                read.push(version);
            }
        }
        let mut builds: Vec<PathBuf> = Vec::new();
        let mut variables: BTreeMap<String, PathBuf> = BTreeMap::new();
        for write in writes {
            for build in &self.builds {
                for project in projects(write, &build.beside) {
                    let folder = project.join(&build.folder);
                    for (name, inside) in &build.variables {
                        variables
                            .entry(name.clone())
                            .or_insert_with(|| folder.join(inside));
                    }
                    if !builds.contains(&folder) {
                        builds.push(folder);
                    }
                }
            }
        }
        if self.runs_written {
            builds.extend(writes.iter().filter(|write| runs_whole(write)).cloned());
        }
        let mut values = self
            .identity
            .as_ref()
            .map_or_else(BTreeMap::new, |identity| {
                identity.values(home, std::env::var_os("XDG_CONFIG_HOME").as_deref())
            });
        values.extend(self.settings.clone());
        for (name, declared) in &self.homes {
            let Some(rest) = declared.folder.strip_prefix("~/") else {
                continue;
            };
            // Programs found outside every home (a Rust in /usr/local) find
            // their homes in `HOME`, the first, as they do outside a sandbox.
            let at = found_in
                .or(found_any.then_some(0))
                .filter(|at| *at < homes.len());
            let Some(folder) = at.map(|at| homes[at].join(rest.trim_end_matches('/'))) else {
                continue;
            };
            if !folder.is_dir() {
                continue;
            }
            let parts: Vec<PathBuf> = match &declared.read {
                None => vec![folder.clone()],
                Some(parts) => parts
                    .iter()
                    .map(|part| folder.join(part.trim_end_matches('/')))
                    .filter(|part| part.exists())
                    .collect(),
            };
            for part in parts {
                if !read.contains(&part) {
                    read.push(part);
                }
            }
            values.insert(name.clone(), folder.display().to_string());
        }
        Here {
            programs,
            builds,
            variables,
            read,
            values,
        }
    }
}

#[cfg(test)]
mod tests;
