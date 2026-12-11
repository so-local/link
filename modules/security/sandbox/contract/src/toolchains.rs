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
    /// What it carries of the owner's own settings, by name: git's
    /// identity, which their commits carry.
    #[serde(default)]
    pub identity: Option<Identity>,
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
pub fn named(toolchain: Toolchain) -> &'static Declared {
    all()
        .get(&toolchain)
        .expect("toolchains.toml declares what every toolchain runs")
}

/// What a toolchain lets run on this machine: each of its programs found
/// on `path` and each of its folders that's here (a program or folder
/// this machine lacks left out), and its build folders in each of
/// `writes` that holds the project file beside them, and what in the
/// home folder it reads to run them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub programs: Vec<PathBuf>,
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
    /// setting it names.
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

impl Declared {
    /// What it lets run here, its folders' `~` being `home`.
    pub fn here(&self, home: &Path, path: Option<&OsStr>, writes: &[PathBuf]) -> Here {
        let mut read: Vec<PathBuf> = Vec::new();
        let mut in_home = |dir: PathBuf| {
            if dir.starts_with(home) && dir != home && !read.contains(&dir) {
                read.push(dir);
            }
        };
        let mut programs: Vec<PathBuf> = Vec::new();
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
                in_home(dir.to_path_buf());
            }
            match path {
                Some(_) => programs.extend(found.canonicalize().ok()),
                None => programs.push(found),
            }
        }
        for folder in &self.folders {
            let folder = match folder.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(folder),
            };
            if folder.is_dir() {
                in_home(folder.clone());
                programs.push(folder);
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
        let values = self
            .identity
            .as_ref()
            .map_or_else(BTreeMap::new, |identity| {
                identity.values(home, std::env::var_os("XDG_CONFIG_HOME").as_deref())
            });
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
mod tests {
    use link_actions::value::Words;

    /// The shell toolchain holds what an installer script runs for its
    /// scratch folder (`mktemp`), a random name (`od` on `/dev/urandom`)
    /// a download's checksum (`sha256sum`) and a folder it emptied
    /// (`rmdir`).
    #[test]
    fn the_shell_runs_what_an_installer_script_runs() {
        let shell = super::named(super::Toolchain::Shell);
        for program in ["mktemp", "od", "sha256sum", "rmdir"] {
            assert!(shell.programs.iter().any(|p| p == program), "{program}");
        }
    }

    /// A toolchain that compiles to machine code, one that runs `ar`, runs
    /// binutils whole, as its builds do: `ranlib` after `ar`, as make and
    /// CMake run it, and the programs that read or trim what a build made.
    #[test]
    fn a_native_toolchain_runs_binutils_whole() {
        let binutils = [
            "as",
            "ld",
            "ar",
            "ranlib",
            "gcc-ar",
            "gcc-nm",
            "gcc-ranlib",
            "nm",
            "strip",
            "objcopy",
            "objdump",
            "readelf",
            "size",
        ];
        let native: Vec<_> = super::all()
            .iter()
            .filter(|(_, declared)| declared.programs.iter().any(|p| p == "ar"))
            .collect();
        assert!(native.len() >= 2, "rust and c run ar");
        for (toolchain, declared) in native {
            for program in binutils {
                assert!(
                    declared.programs.iter().any(|p| p == program),
                    "{}: {program}",
                    toolchain.word()
                );
            }
        }
    }

    /// `toolchains.toml` has a table for each toolchain `types.toml`
    /// declares, and none for a name it doesn't, so the two never drift;
    /// and each declared toolchain says what it is.
    #[test]
    fn every_toolchain_has_one_table() {
        let tables: toml::Table = toml::from_str(super::TOOLCHAINS).unwrap();
        let declared: Vec<&str> = super::Toolchain::WORDS.iter().map(|(_, w)| *w).collect();
        for key in tables.keys() {
            assert!(declared.contains(&key.as_str()), "{key}: not in types.toml");
        }
        for word in &declared {
            assert!(
                tables.contains_key(*word),
                "{word}: no table in toolchains.toml"
            );
        }
        for toolchain in super::Toolchain::all() {
            assert!(
                toolchain.meaning().is_some_and(|m| !m.is_empty()),
                "{}: what it is",
                toolchain.word()
            );
        }
        assert_eq!(super::all().len(), declared.len());
    }

    /// Each toolchain names programs by their plain names, folders as
    /// absolute or home paths ending `/`, and builds as relative folders.
    #[test]
    fn every_toolchain_is_well_formed() {
        assert!(!super::all().is_empty());
        for (toolchain, declared) in super::all() {
            let name = toolchain.word();
            let toolchain = declared;
            assert!(!toolchain.programs.is_empty(), "{name} names programs");
            for program in &toolchain.programs {
                assert!(
                    !program.contains('/') && program != "*",
                    "{name}: {program} is a name on PATH"
                );
            }
            for folder in &toolchain.folders {
                assert!(
                    (folder.starts_with('/') || folder.starts_with("~/")) && folder.ends_with('/'),
                    "{name}: {folder} is an absolute or home folder ending /"
                );
            }
            for folder in &toolchain.installs {
                assert!(
                    folder.starts_with('/') && folder.ends_with('/'),
                    "{name}: {folder} is an absolute folder ending /"
                );
            }
            for build in &toolchain.builds {
                let (folder, beside) = (&build.folder, &build.beside);
                assert!(
                    !folder.starts_with('/') && !folder.contains("..") && folder.ends_with('/'),
                    "{name}: {folder} is a relative folder ending /"
                );
                assert!(
                    !beside.is_empty() && !beside.contains('/'),
                    "{name}: {beside} is a file's name"
                );
                for (variable, inside) in &build.variables {
                    assert!(
                        !variable.is_empty()
                            && variable
                                .chars()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'),
                        "{name}: {variable} is a variable's name"
                    );
                    assert!(
                        !inside.starts_with('/') && !inside.contains("..") && inside.ends_with('/'),
                        "{name}: {inside} is a relative folder ending /"
                    );
                }
            }
        }
    }

    /// Git's identity, and only it, comes from the owner's own files: the
    /// home folder's winning over `$XDG_CONFIG_HOME`'s, as git reads
    /// them, and a credential helper beside it never read.
    #[test]
    fn git_carries_the_owners_identity_and_nothing_else() {
        let home = link_test_kit::TempDir::new("git-identity");
        let config = home.join("elsewhere");
        std::fs::create_dir_all(config.join("git")).unwrap();
        std::fs::write(
            config.join("git/config"),
            "[user]\n\tname = Old Name\n\temail = old@example.com\n",
        )
        .unwrap();
        std::fs::write(
            home.join(".gitconfig"),
            "[credential]\n\thelper = store\n[user \"x\"]\n\tname = Other\n\
             [User]\n\tName = \"Sam Owner\" # who\n[core]\n\teditor = vi\n",
        )
        .unwrap();
        let git = super::named(super::Toolchain::Git)
            .identity
            .as_ref()
            .unwrap();
        let mut keys: Vec<&str> = git.keys.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, ["user.email", "user.name"]);
        let values = git.values(&home, Some(config.as_os_str()));
        assert_eq!(values["GIT_AUTHOR_NAME"], "Sam Owner");
        assert_eq!(values["GIT_COMMITTER_NAME"], "Sam Owner");
        assert_eq!(values["GIT_AUTHOR_EMAIL"], "old@example.com");
        assert_eq!(values.len(), 4, "{values:?}");
        assert!(git.values(&home.join("none"), None).is_empty());
    }

    /// A toolchain the sandbox doesn't declare is refused as the spec is
    /// read, by its name, with those there are.
    #[test]
    fn an_unknown_toolchain_names_those_there_are() {
        let error = toml::from_str::<crate::spec::Commands>("toolchains = [\"cobol\"]")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("cobol") && error.contains("rust") && error.contains("node"),
            "{error}"
        );
    }

    /// A build folder is in each folder written that holds its project
    /// file, and nowhere else; a program this machine lacks is left out.
    #[test]
    fn a_toolchain_here_is_what_this_machine_has() {
        let root = link_test_kit::TempDir::new("toolchain");
        let (project, other) = (root.join("project"), root.join("other"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(project.join("Cargo.toml"), "").unwrap();
        let toolchain = super::Declared {
            identity: None,
            installs: vec![],
            programs: vec!["sh".into(), "no-such-program-here".into()],
            folders: vec!["/".into(), "/no/such/folder/".into()],
            builds: vec![super::Build {
                folder: "target/".into(),
                beside: "Cargo.toml".into(),
                variables: Default::default(),
            }],
        };
        let here = toolchain.here(
            std::path::Path::new("/home/x"),
            Some(std::ffi::OsStr::new("/usr/bin:/bin")),
            &[project.clone(), other],
        );
        assert_eq!(here.programs.len(), 2, "{here:?}");
        assert_eq!(here.programs[1], std::path::PathBuf::from("/"));
        assert_eq!(here.builds, [project.join("target/")]);
        assert!(here.read.is_empty(), "nothing here is in /home/x: {here:?}");
    }

    /// A toolchain installed in the home folder, as rustup installs Rust,
    /// is read where it is: the folder `PATH` finds its proxy in, which
    /// runs the toolchain by the name it's linked as, and its toolchains'
    /// folder. Only the resolved program runs.
    #[cfg(unix)]
    #[test]
    fn a_toolchain_in_the_home_folder_is_read_where_it_is() {
        let home = link_test_kit::TempDir::new("toolchain-home");
        let bin = home.join(".cargo/bin");
        let toolchains = home.join(".rustup/toolchains");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&toolchains).unwrap();
        link_test_kit::write_program(&bin.join("rustup"), "#!/bin/sh\n").unwrap();
        std::os::unix::fs::symlink("rustup", bin.join("cargo")).unwrap();
        let toolchain = super::Declared {
            identity: None,
            installs: vec![],
            programs: vec!["cargo".into(), "sh".into()],
            folders: vec!["~/.rustup/toolchains/".into()],
            builds: vec![],
        };
        let path = std::env::join_paths([bin.clone(), "/usr/bin".into(), "/bin".into()]).unwrap();
        let here = toolchain.here(&home, Some(&path), &[]);
        assert_eq!(here.read, [bin.clone(), toolchains.clone()], "{here:?}");
        assert_eq!(
            here.programs[0],
            bin.join("rustup").canonicalize().unwrap(),
            "{here:?}"
        );
        assert!(here.programs.contains(&toolchains), "{here:?}");
    }

    /// A project in a folder of the folder written, as an agent writing
    /// its whole Home keeps one (`ledger/Cargo.toml`), has its build
    /// folder, so the tests it builds run; a workspace's members are its
    /// own, and a hidden folder's or a build folder's project is no
    /// project, nor one deeper than the depth looked to.
    #[test]
    fn a_project_below_the_folder_written_has_its_build() {
        let home = link_test_kit::TempDir::new("toolchain-nested");
        for folder in [
            "ledger/src",
            "work/books/members/one",
            ".hidden/app",
            "ledger/target/debug/other",
            "a/b/c/d/deep",
        ] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        for file in [
            "ledger/Cargo.toml",
            "work/books/Cargo.toml",
            "work/books/members/one/Cargo.toml",
            ".hidden/app/Cargo.toml",
            "ledger/target/debug/other/Cargo.toml",
            "a/b/c/d/deep/Cargo.toml",
        ] {
            std::fs::write(home.join(file), "").unwrap();
        }
        let rust = super::named(super::Toolchain::Rust);
        let here = rust.here(std::path::Path::new("/home/x"), None, &[home.to_path_buf()]);
        assert_eq!(
            here.builds,
            [home.join("ledger/target/"), home.join("work/books/target/")]
        );
    }

    /// A program a `PATH` lacks is found where its toolchain's standard
    /// install puts it, and that folder is what a sandbox adds to its
    /// `PATH`; an install this machine lacks adds nothing.
    #[cfg(unix)]
    #[test]
    fn a_program_is_found_where_its_toolchain_installs_it() {
        let root = link_test_kit::TempDir::new("toolchain-installs");
        let bin = root.join("go/bin");
        std::fs::create_dir_all(&bin).unwrap();
        link_test_kit::write_program(&bin.join("go"), "#!/bin/sh\n").unwrap();
        let toolchain = super::Declared {
            identity: None,
            installs: vec![format!("{}/", bin.display()), "/no/such/install/".into()],
            programs: vec!["go".into()],
            folders: vec![],
            builds: vec![],
        };
        // A `PATH` of an empty folder of its own: a machine's `/usr/bin`
        // may hold the program (a CI runner links its Go there).
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let here = toolchain.here(
            std::path::Path::new("/home/x"),
            Some(empty.as_os_str()),
            &[],
        );
        assert_eq!(here.programs, [bin.join("go").canonicalize().unwrap()]);
        let go = super::named(super::Toolchain::Go);
        assert!(go.installs.iter().any(|i| i == "/usr/local/go/bin/"));
        let found = super::installs(&[super::Toolchain::Go, super::Toolchain::Go]);
        let mut unique = found.clone();
        unique.dedup();
        assert_eq!(found, unique);
        assert!(found.iter().all(|f| f.is_dir()));
    }

    /// Go keeps no build folder: a Go project's scratch, where `go test`
    /// links the test it runs, is pointed into a build folder beside its
    /// `go.mod` (`GOTMPDIR`), which the sandbox runs programs from, never
    /// `/tmp`; the first project found sets it, and a folder holding no Go
    /// project sets nothing.
    #[test]
    fn a_go_project_keeps_its_scratch_in_its_build_folder() {
        let root = link_test_kit::TempDir::new("toolchain-go");
        let (first, second, other) = (root.join("a/words"), root.join("b/count"), root.join("c"));
        for folder in [&first, &second, &other] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(first.join("go.mod"), "module words\n").unwrap();
        std::fs::write(second.join("go.mod"), "module count\n").unwrap();
        let go = super::named(super::Toolchain::Go);
        let here = go.here(std::path::Path::new("/home/x"), None, &[root.to_path_buf()]);
        assert_eq!(
            here.builds,
            [first.join(".go-build/"), second.join(".go-build/")]
        );
        let scratch = here.variables.get("GOTMPDIR").expect("GOTMPDIR is set");
        assert!(scratch.starts_with(&here.builds[0]), "{scratch:?}");
        let none = go.here(std::path::Path::new("/home/x"), None, &[other]);
        assert!(
            none.builds.is_empty() && none.variables.is_empty(),
            "{none:?}"
        );
    }
}
