//! The dot files a person's tools run from the top of a folder, outside
//! any sandbox (`dot_files.toml`), and Link's own data folders, where one
//! that wasn't there is kept out rather than covered: the one list the
//! sandbox and the file tool share.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

/// How a sandbox says, as its run ends, that one a program made isn't where
/// it was: what the `run` tool finds it by.
pub const PUT_ASIDE: &str = "so it was put aside";

/// `dot_files.toml`, as read.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DotFiles {
    /// The names at the top of a folder that run outside the sandbox.
    pub names: Vec<String>,
    /// What hook managers read from the top of a folder.
    pub hook_managers: Vec<String>,
    /// Link's own data folders, where none of [`DotFiles::names`] is
    /// made: refused and swept instead.
    pub swept: Vec<link_files::layout::Home>,
    /// lefthook's second settings file.
    pub local_settings: LocalSettings,
    /// What makes a folder a repository itself.
    pub repository: Repository,
}

/// A hook manager's settings that another file of it is read over.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalSettings {
    /// The name of the first, without its ending.
    pub main: String,
    /// The name of the second that's read before any other of it.
    pub local: String,
}

/// The names git finds a repository by, and what it reads and runs there.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    /// The file every repository has.
    pub head: String,
    /// The folders beside it.
    pub marks: Vec<String>,
    pub files: Vec<String>,
    pub folders: Vec<String>,
    /// The file that says where the rest of a repository is.
    pub commondir: String,
    /// What that file holds where the rest is beside it.
    pub here: String,
    /// What's kept only where it's there.
    pub where_there: Vec<String>,
}

/// `dot_files.toml`, read once.
pub fn get() -> &'static DotFiles {
    static READ: OnceLock<DotFiles> = OnceLock::new();
    READ.get_or_init(|| {
        toml::from_str(include_str!("dot_files.toml")).expect("dot_files.toml reads")
    })
}

/// Whether `name` (one part of a path) is one of the names, whatever its
/// case, as a Mac's disk finds it.
pub fn named(name: &str) -> bool {
    get().names.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// The fewest digits of a commit's number (SHA-1's; SHA-256's are more).
const COMMIT_DIGITS: usize = 40;

/// Whether a file named `name` that holds `text` makes its folder a
/// repository to git, beside a few plain folders, whatever its case. A
/// folder of that name doesn't.
pub fn makes_a_repository(name: &str, text: &[u8]) -> bool {
    get().repository.head.eq_ignore_ascii_case(name) && is_head(text)
}

/// Whether git reads `text` as a repository's HEAD: it names a branch, or a
/// commit by its number. With any other, an empty one among them, git finds
/// no repository there.
pub fn is_head(text: &[u8]) -> bool {
    match text.strip_prefix(b"ref:") {
        Some(branch) => branch.trim_ascii_start().starts_with(b"refs/"),
        None => text.iter().take_while(|c| c.is_ascii_hexdigit()).count() >= COMMIT_DIGITS,
    }
}

/// Whether a person's own tools run `name`, at the top of a folder,
/// outside any sandbox: one of the names or what a hook manager reads,
/// whatever its case.
pub fn run_outside(name: &str) -> bool {
    named(name)
        || get()
            .hook_managers
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
}

/// Link's data folders on this machine, as the file layout places them;
/// none where the home folder can't be found.
pub fn swept_folders() -> Vec<PathBuf> {
    get()
        .swept
        .iter()
        .filter_map(|home| home.try_path().ok())
        .collect()
}

/// Whether `folder` (resolved) is in one of `swept` (resolved), or is one.
pub fn in_swept(folder: &Path, swept: &[PathBuf]) -> bool {
    swept.iter().any(|data| folder.starts_with(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_reads_and_names_match_whatever_their_case() {
        let read = get();
        assert_eq!(read.names, [".git", ".envrc", ".vscode", ".idea"]);
        assert!(read.hook_managers.iter().any(|h| h == ".husky"));
        assert_eq!(
            read.swept,
            [
                link_files::layout::Home::Agents,
                link_files::layout::Home::Teams
            ]
        );
        assert!(named(".GIT") && named(".Vscode") && !named(".github"));
        let main = b"ref: refs/heads/main\n";
        assert!(makes_a_repository("head", main) && !makes_a_repository("HEAD.md", main));
        assert!(
            makes_a_repository("HEAD", &[b'a'; 40]) && !makes_a_repository("HEAD", &[b'a'; 39])
        );
        assert!(!makes_a_repository("HEAD", b"") && !makes_a_repository("HEAD", b"ref: main"));
        assert!(run_outside(".GIT") && run_outside("LeftHook.yml") && !run_outside(".github"));
    }

    #[test]
    fn a_folder_is_swept_only_below_a_data_folder() {
        let swept = [
            PathBuf::from("/h/Link/Agents"),
            PathBuf::from("/h/Link/Teams"),
        ];
        assert!(in_swept(Path::new("/h/Link/Agents/main/home"), &swept));
        assert!(in_swept(Path::new("/h/Link/Teams"), &swept));
        assert!(!in_swept(Path::new("/h/Link/AgentsX"), &swept));
        assert!(!in_swept(Path::new("/h/code/app"), &swept));
    }
}
