//! Where git's settings send it for what it runs or reads in a folder:
//! the repository, the hooks folder, and settings files, each where it
//! really is and at each link on the way.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use anyhow::ensure;

use crate::constants::{
    HEAD_BYTES, HOMEBREW_SETTINGS, LINKS_FOLLOWED, SETTINGS_BYTES, SETTINGS_FILES, SYSTEM_SETTINGS,
};
use crate::homebrew::Homebrew;

/// Each place, with the folders whose git goes there: opening the dot files
/// of all of those opens it.
pub(crate) type Places = BTreeMap<PathBuf, BTreeSet<PathBuf>>;

/// Where git's settings send it in some folders, wherever that is.
#[derive(Debug, Default)]
pub struct Named {
    /// The folders of the repositories git finds.
    pub(crate) repositories: Places,
    pub(crate) hooks: Places,
    pub(crate) includes: Places,
}

/// What a file of settings names, as written: its hooks folders, and the
/// files it includes.
type Text = Rc<(Vec<OsString>, Vec<OsString>)>;

/// What the machine's settings, yours (`home`'s), those of the repository
/// at each of `folders` or above it, and every file these include name.
/// Each file is read once. An error where there's more than is read,
/// naming the file: what it names couldn't be kept.
pub(crate) fn named(folders: &[PathBuf], home: &Path) -> anyhow::Result<Named> {
    let (mut found, mut texts) = (Named::default(), HashMap::new());
    let own = own(home);
    for folder in folders {
        named_for(folder, home, &own, &mut texts, &mut found)?;
    }
    Ok(found)
}

/// The machine's settings and yours that are there: every file one git or
/// another reads, and those the environment names.
fn own(home: &Path) -> Vec<PathBuf> {
    let set = |value: Option<OsString>| value.filter(|x| !x.is_empty()).map(PathBuf::from);
    let yours = match set(std::env::var_os("XDG_CONFIG_HOME")) {
        Some(xdg) => xdg.join("git/config"),
        None => home.join(".config/git/config"),
    };
    let brewed = Homebrew::here().prefixes.iter();
    SYSTEM_SETTINGS
        .iter()
        .map(PathBuf::from)
        .chain(brewed.map(|prefix| prefix.path.join(HOMEBREW_SETTINGS)))
        .chain(set(std::env::var_os("GIT_CONFIG_SYSTEM")))
        .chain([yours, home.join(".gitconfig")])
        .chain(set(std::env::var_os("GIT_CONFIG_GLOBAL")))
        .filter(|file| file.is_absolute() && file.symlink_metadata().is_ok())
        .collect()
}

/// [`named`], for `folder` alone.
fn named_for(
    folder: &Path,
    home: &Path,
    own: &[PathBuf],
    texts: &mut HashMap<PathBuf, Option<Text>>,
    found: &mut Named,
) -> anyhow::Result<()> {
    let add = |to: &mut Places, at: &Path| {
        for step in steps(at) {
            to.entry(step).or_default().insert(folder.to_path_buf());
        }
    };
    // Each file to read, and the one that names it.
    let mut queue: Vec<(PathBuf, PathBuf)> = own
        .iter()
        .map(|file| (file.clone(), file.clone()))
        .collect();
    let above = tree_above(folder);
    for tree in std::iter::once(folder).chain(above) {
        let repository = repository(tree)?;
        for at in &repository {
            add(&mut found.repositories, at);
        }
        if let (Some(own), Some(main)) = (repository.first(), repository.last()) {
            for file in [main.join("config"), own.join("config.worktree")] {
                queue.push((file.clone(), file));
            }
        }
    }
    let mut hooks = Vec::new();
    let mut seen = HashSet::new();
    while let Some((file, from)) = queue.pop() {
        let Some(file) = located(&file) else {
            continue;
        };
        // Each file once, so files that include each other end.
        if !seen.insert(file.clone()) {
            continue;
        }
        ensure!(
            seen.len() <= SETTINGS_FILES,
            "{} leads git to more than {SETTINGS_FILES} settings files, so what they name in {} \
             can't be kept read only; have it include fewer",
            from.display(),
            folder.display()
        );
        add(&mut found.includes, &file);
        let text = match texts.get(&file) {
            Some(text) => text.clone(),
            None => {
                let text = read(&file)?.map(|text| Rc::new(settings(&text)));
                texts.insert(file.clone(), text.clone());
                text
            }
        };
        let Some(text) = text else {
            continue;
        };
        let (paths, included) = &*text;
        hooks.extend(paths.iter().cloned());
        let base = file.parent().unwrap_or(folder);
        let named = included.iter().filter_map(|to| place(to, base, home));
        queue.extend(named.map(|at| (at, file.clone())));
    }
    // A relative hooks folder is from the top of the working tree, or from
    // the repository's own where it has none.
    for tree in std::iter::once(folder).chain(above) {
        for at in hooks.iter().filter_map(|hook| place(hook, tree, home)) {
            add(&mut found.hooks, &at);
        }
    }
    Ok(())
}

/// Whether git takes `at` for a repository's own folder, as `.git` is, or
/// a bare one: a HEAD it can read, and the folders beside it or a file that
/// says where they are.
pub(crate) fn is_repository(at: &Path) -> bool {
    let names = &link_sandbox_contract::dot_files::get().repository;
    is_head(&at.join(&names.head))
        && (names.marks.iter().all(|mark| at.join(mark).is_dir())
            || at.join(&names.commondir).is_file())
}

/// Whether git reads `at` as a repository's HEAD: by what it holds, or as a
/// link to a branch's own file.
fn is_head(at: &Path) -> bool {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    if std::fs::read_link(at).is_ok_and(|to| to.starts_with("refs")) {
        return true;
    }
    let mut text = Vec::new();
    // Never waited on, whatever is there.
    let read = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC)
        .open(at)
        .and_then(|file| file.take(HEAD_BYTES).read_to_end(&mut text));
    // One that can't be read, git can't read either.
    read.is_ok() && link_sandbox_contract::dot_files::is_head(&text)
}

/// The working tree `folder` is inside, where it's no repository of its
/// own: the nearest folder above it git finds one in, or that is one. What
/// that one's settings name in `folder` runs outside too. A few lookups for
/// each folder above.
fn tree_above(folder: &Path) -> Option<&Path> {
    // A folder named `.git` with no HEAD is no repository, to git either.
    let repository = |at: &&Path| {
        let git = at.join(".git");
        git.is_file() || is_head(&git.join("HEAD")) || is_repository(at)
    };
    folder
        .ancestors()
        .find(repository)
        .filter(|at| *at != folder)
}

/// The folders of the repository whose working tree is `folder`: its own,
/// then its main one's, the same but in a worktree. Where `.git` is a file
/// (a worktree's or a submodule's), it names the first, which names the
/// second. Where there's none, `folder` may be one itself. None where
/// there's no repository.
fn repository(folder: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let git = folder.join(".git");
    // A path git keeps in a file, relative to `base`.
    let named = |file: &Path, base: &Path| -> anyhow::Result<Option<PathBuf>> {
        let text = read(file)?.unwrap_or_default();
        let path = text.strip_prefix(b"gitdir:").unwrap_or(&text).trim_ascii();
        Ok((!path.is_empty()).then(|| base.join(OsStr::from_bytes(path))))
    };
    let own = match git.is_dir() {
        // Git goes on past one that's no repository.
        true if is_repository(folder) && !is_repository(&git) => folder.to_path_buf(),
        true => git,
        false => match named(&git, folder)? {
            Some(own) => own,
            None if is_repository(folder) => folder.to_path_buf(),
            None => return Ok(Vec::new()),
        },
    };
    let main = named(&own.join("commondir"), &own)?.unwrap_or_else(|| own.clone());
    Ok(vec![own, main])
}

/// What a file of git's settings holds: None where there's none. Opened
/// without waiting, and only a plain file is read, so a pipe or a device
/// there holds nothing up. One that can't be read stops git too, so
/// nothing it names runs, and is said; one past [`SETTINGS_BYTES`] git
/// reads, so it's refused.
fn read(file: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    use std::io::ErrorKind::{InvalidData, NotADirectory, NotFound};
    use std::io::Read;
    let read = || {
        use std::os::unix::fs::OpenOptionsExt;
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC)
            .open(file)?;
        if !opened.metadata()?.is_file() {
            return Err(std::io::Error::new(InvalidData, "it isn't a file"));
        }
        let mut text = Vec::new();
        opened.take(SETTINGS_BYTES + 1).read_to_end(&mut text)?;
        Ok(text)
    };
    match read() {
        Ok(text) => {
            ensure!(
                text.len() as u64 <= SETTINGS_BYTES,
                "{} is past the {} MiB read of a file of git's settings, so what it names can't \
                 be kept read only; split it, or make it smaller",
                file.display(),
                SETTINGS_BYTES >> 20
            );
            Ok(Some(text))
        }
        Err(err) if matches!(err.kind(), NotFound | NotADirectory) => Ok(None),
        // Settings turned off by a link to it are empty.
        Err(_) if crate::resolve(file) == Path::new("/dev/null") => Ok(None),
        Err(err) => {
            link_format::aside_failed(&format!("read git's settings in {}", file.display()), &err);
            Ok(None)
        }
    }
}

/// A path from git's settings, as git reads it: `~/` from `home`, a
/// relative one from `base`. None for one git would read from elsewhere
/// (`~user/`, an empty one).
fn place(text: &OsStr, base: &Path, home: &Path) -> Option<PathBuf> {
    match text.as_bytes() {
        [] => None,
        b"~" => Some(home.to_path_buf()),
        [b'~', b'/', rest @ ..] => Some(home.join(OsStr::from_bytes(rest))),
        [b'~', ..] => None,
        _ => Some(base.join(text)),
    }
}

/// Where `path` leads, as the kernel follows it: each link met on the way,
/// where it really is, and last the place itself. What isn't there is
/// taken as named.
fn steps(path: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut real = PathBuf::from("/");
    let mut rest = path.to_path_buf();
    'walk: loop {
        let mut parts = rest.components();
        while let Some(part) = parts.next() {
            match part {
                Component::RootDir => real = PathBuf::from("/"),
                Component::ParentDir => {
                    real.pop();
                }
                Component::Normal(name) => {
                    real.push(name);
                    // Not a link, or not there: as named.
                    let Ok(to) = std::fs::read_link(&real) else {
                        continue;
                    };
                    found.push(real.clone());
                    // As many as the kernel follows.
                    if found.len() > LINKS_FOLLOWED {
                        return found;
                    }
                    real.pop();
                    rest = to.join(parts.as_path());
                    continue 'walk;
                }
                Component::CurDir | Component::Prefix(_) => {}
            }
        }
        found.push(real);
        return found;
    }
}

/// `file` in the folder it's really in, its own name as it is: one name
/// for each file, however it's reached, and where what it includes is
/// found from. None for what has no name of its own.
fn located(file: &Path) -> Option<PathBuf> {
    let (folder, name) = (file.parent()?, file.file_name()?);
    steps(folder).pop().map(|folder| folder.join(name))
}

/// What a git settings file (`text`) says of where git finds what it
/// runs: each `core.hooksPath`, and each settings file it includes
/// (`include.path`, `includeIf.<condition>.path`), as written. Read as
/// bytes, as git reads it: a name in another encoding hides nothing.
fn settings(text: &[u8]) -> (Vec<OsString>, Vec<OsString>) {
    let (mut hooks, mut includes) = (Vec::new(), Vec::new());
    let mut section = Vec::new();
    // A byte order mark an editor left is no part of it.
    let mut rest = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    loop {
        rest = rest.trim_ascii_start();
        match rest.first() {
            None => break,
            Some(b'#' | b';') => {
                rest = after(rest, |c| c == b'\n').1;
                continue;
            }
            Some(b'[') => {
                let (header, left) = header(&rest[1..]);
                // `[core]`, `[includeIf "gitdir:~/x/"]`, the old
                // `[core.sub]`: only the section's name matters here.
                section = header
                    .split(|c| c.is_ascii_whitespace() || matches!(c, b'.' | b'"'))
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                rest = left;
                continue;
            }
            Some(_) => {}
        }
        let end = rest
            .iter()
            .position(|c| matches!(c, b'=' | b'\n'))
            .unwrap_or(rest.len());
        let key = rest[..end].trim_ascii().to_ascii_lowercase();
        if rest.get(end) != Some(&b'=') {
            rest = &rest[end..];
            continue;
        }
        let (value, left) = value(&rest[end + 1..]);
        rest = left;
        match (&section[..], &key[..]) {
            (b"core", b"hookspath") => hooks.push(value),
            (b"include" | b"includeif", b"path") => includes.push(value),
            _ => {}
        }
    }
    (hooks, includes)
}

/// `text` up to the first byte `ends`, and what's after it.
fn after(text: &[u8], ends: impl Fn(u8) -> bool) -> (&[u8], &[u8]) {
    match text.iter().position(|c| ends(*c)) {
        Some(at) => (&text[..at], &text[at + 1..]),
        None => (text, &[]),
    }
}

/// A section's header, after its `[`, and what's after its `]`: one in
/// quotes is the condition's own.
fn header(text: &[u8]) -> (&[u8], &[u8]) {
    let (mut quoted, mut escaped) = (false, false);
    for (at, c) in text.iter().enumerate() {
        match c {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b']' if !quoted => return (&text[..at], &text[at + 1..]),
            b'\n' => return (&text[..at], &text[at..]),
            _ => {}
        }
    }
    (text, &[])
}

/// A git setting's value as git reads it, after its `=`, and what's after
/// its line: comments (`#`, `;`) outside quotes dropped, quotes taken off,
/// `\"`, `\\`, `\t` and `\n` read, and a line ended by `\` gone on with.
fn value(text: &[u8]) -> (OsString, &[u8]) {
    let mut out = Vec::new();
    let mut quoted = false;
    // How much of `out` stays when spaces outside quotes are trimmed.
    let mut kept = 0;
    let mut at = 0;
    while let Some(c) = text.get(at) {
        at += 1;
        match c {
            b'\n' => {
                at -= 1;
                break;
            }
            b'"' => {
                quoted = !quoted;
                kept = out.len();
            }
            b'#' | b';' if !quoted => {
                at += text[at..].iter().take_while(|c| **c != b'\n').count();
                break;
            }
            b'\\' => {
                let ends = text[at..].starts_with(b"\r\n");
                let escaped = text.get(at + usize::from(ends)).copied();
                at += 1 + usize::from(ends);
                match escaped {
                    None | Some(b'\n') => continue,
                    Some(b't') => out.push(b'\t'),
                    Some(b'n') => out.push(b'\n'),
                    Some(other) => out.push(other),
                }
                kept = out.len();
            }
            c if c.is_ascii_whitespace() && !quoted => {
                // None before it starts.
                if !out.is_empty() {
                    out.push(*c);
                }
            }
            c => {
                out.push(*c);
                kept = out.len();
            }
        }
    }
    out.truncate(kept);
    (OsString::from_vec(out), &text[at.min(text.len())..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_settings_say_where_hooks_and_included_settings_are() {
        let text = r#"
[core]
	repositoryformatversion = 0
	hooksPath = .husky/_ # husky's
[include]
	path = "../.gitconfig.project"
[includeIf "gitdir:~/work/"]
	path = ~/work.gitconfig
[CORE] HOOKSPATH = "with \"quotes\""
[alias]
	path = not-a-path
"#;
        let (hooks, includes) = settings(text.as_bytes());
        assert_eq!(hooks, [".husky/_", "with \"quotes\""]);
        assert_eq!(includes, ["../.gitconfig.project", "~/work.gitconfig"]);
    }

    /// Settings are read as git reads them: in any encoding, a value over
    /// two lines, a `]` in a condition, a byte order mark, Windows' line
    /// ends, and spaces kept only in quotes.
    #[test]
    fn settings_are_read_as_git_reads_them() {
        for (text, hooks, includes) in [
            (
                &b"[user]\n\tname = Jos\xe9\n[core]\n\thooksPath = .h\xe9oks\n"[..],
                &[&b".h\xe9oks"[..]][..],
                &[][..],
            ),
            (b"[core]\n\thooksPath = .git\\\nhooks\n", &[&b".githooks"[..]], &[]),
            (
                b"\xef\xbb\xbf[core]\r\n\thooksPath = .git\\\r\nhooks\r\n",
                &[&b".githooks"[..]],
                &[],
            ),
            (
                b"[includeIf \"gitdir:~/a]b/\"] path = one\n[include]\npath = \"two \" ; a note\n",
                &[],
                &[&b"one"[..], &b"two "[..]],
            ),
            (
                b"# [core] hooksPath = no\n[core]\n\tbare\n\thooksPath = a b  # c\n[core] hooksPath = last",
                &[&b"a b"[..], &b"last"[..]],
                &[],
            ),
        ] {
            let found = settings(text);
            let written = |all: &[&[u8]]| -> Vec<OsString> {
                all.iter().map(|one| OsString::from_vec(one.to_vec())).collect()
            };
            assert_eq!(
                found,
                (written(hooks), written(includes)),
                "{}",
                String::from_utf8_lossy(text)
            );
        }
    }
}
