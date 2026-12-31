//! A profile read as macOS reads it, on any system: of the rules that
//! match a path, the last one decides.

use std::path::{Path, PathBuf};

use crate::Rules;

/// One word or list of a profile.
#[derive(Debug)]
enum Term {
    Word(String),
    Text(String),
    Regex(String),
    List(Vec<Term>),
}

/// What a path is, for a rule that asks.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum What {
    File,
    Folder,
    Link,
}

/// A profile's rules for files, in order.
pub(crate) struct Reading(Vec<Vec<Term>>);

impl Reading {
    pub(crate) fn of(rules: &Rules) -> Self {
        let text = crate::macos::seatbelt::profile(&rules.common, &rules.macos);
        let mut left: &[char] = &text.chars().collect::<Vec<_>>();
        let mut found = Vec::new();
        while let Some(term) = next(&mut left) {
            let Term::List(rule) = term else {
                panic!("a profile holds rules: {term:?}")
            };
            found.push(rule);
        }
        Self(found)
    }

    /// Whether the last rule for `asked` (`file-read-data`) that matches
    /// `path` allows it; `(deny default)` where none does.
    pub(crate) fn allows(&self, asked: &str, path: &Path, what: What) -> bool {
        let covers = |term: &Term| match term {
            Term::Word(name) => match name.strip_suffix('*') {
                Some(start) => asked.starts_with(start),
                None => name == asked,
            },
            _ => false,
        };
        let path = path.display().to_string();
        let last = self.0.iter().rev().find(|rule| {
            let mut filters = rule.iter().filter(|term| matches!(term, Term::List(_)));
            rule[1..].iter().any(covers)
                && (!rule.iter().any(|term| matches!(term, Term::List(_)))
                    || filters.any(|filter| matches(filter, &path, what)))
        });
        last.is_some_and(|rule| matches!(&rule[0], Term::Word(word) if word == "allow"))
    }

    /// Of `paths`, those a program may read, then write in, then take away.
    pub(crate) fn open(&self, paths: &[PathBuf]) -> [Vec<PathBuf>; 3] {
        ["file-read-data", "file-write-data", "file-write-unlink"].map(|asked| {
            let open = paths.iter().filter(|p| self.allows(asked, p, What::File));
            open.cloned().collect()
        })
    }
}

/// The next term of `left`, taken from it.
fn next(left: &mut &[char]) -> Option<Term> {
    loop {
        match left {
            [c, rest @ ..] if c.is_whitespace() => *left = rest,
            [';', ..] => {
                let end = left.iter().position(|c| *c == '\n').unwrap_or(left.len());
                *left = &left[end..];
            }
            _ => break,
        }
    }
    match left {
        [] => None,
        ['(', rest @ ..] => {
            *left = rest;
            let mut terms = Vec::new();
            while let Some(term) = next(left) {
                terms.push(term);
            }
            assert_eq!(left.first(), Some(&')'), "a list that never ends");
            *left = &left[1..];
            Some(Term::List(terms))
        }
        [')', ..] => None,
        ['#', '"', rest @ ..] => {
            *left = rest;
            Some(Term::Regex(quoted(left, false)))
        }
        ['"', rest @ ..] => {
            *left = rest;
            Some(Term::Text(quoted(left, true)))
        }
        _ => {
            let ends = |c: &char| c.is_whitespace() || "()".contains(*c);
            let end = left.iter().position(ends).unwrap_or(left.len());
            let word = left[..end].iter().collect();
            *left = &left[end..];
            Some(Term::Word(word))
        }
    }
}

/// The rest of a quoted text, whose escapes are read with `escapes`; a
/// regex keeps its own.
fn quoted(left: &mut &[char], escapes: bool) -> String {
    let mut text = String::new();
    loop {
        match left {
            ['\\', c, rest @ ..] => {
                if !escapes {
                    text.push('\\');
                }
                text.push(*c);
                *left = rest;
            }
            ['"', rest @ ..] => {
                *left = rest;
                return text;
            }
            [c, rest @ ..] => {
                text.push(*c);
                *left = rest;
            }
            [] => panic!("a text that never ends: {text}"),
        }
    }
}

/// Whether `filter` matches `path`, which is `what`.
fn matches(filter: &Term, path: &str, what: What) -> bool {
    let Term::List(words) = filter else {
        return false;
    };
    let Term::Word(kind) = &words[0] else {
        panic!("a filter starts with its name: {words:?}")
    };
    match (kind.as_str(), &words[1..]) {
        ("literal", [Term::Text(at)]) => path == at,
        // One that ends in a slash matches nothing below it.
        ("subpath", [Term::Text(at)]) => {
            at == "/"
                || path == at
                || path
                    .strip_prefix(at.as_str())
                    .is_some_and(|in_it| in_it.starts_with('/'))
        }
        ("regex", [Term::Regex(pattern)]) => {
            let pattern: Vec<char> = pattern.chars().collect();
            let path: Vec<char> = path.chars().collect();
            (0..=path.len()).any(|from| regex(&pattern, &path, from, &|_| true))
        }
        ("vnode-type", [Term::Word(named)]) => {
            named
                == match what {
                    What::File => "REGULAR-FILE",
                    What::Folder => "DIRECTORY",
                    What::Link => "SYMLINK",
                }
        }
        ("require-all", all) => all.iter().all(|filter| matches(filter, path, what)),
        _ => panic!("a filter this doesn't read: {words:?}"),
    }
}

/// Whether `pattern` matches `text` from `at`, and `then` what follows:
/// the few forms these profiles use.
fn regex(pattern: &[char], text: &[char], at: usize, then: &dyn Fn(usize) -> bool) -> bool {
    let Some(first) = pattern.first() else {
        return then(at);
    };
    // One part, which may be repeated.
    let (part, rest) = match first {
        '\\' => pattern.split_at(2),
        '[' => pattern.split_at(pattern.iter().position(|c| *c == ']').unwrap() + 1),
        '(' => pattern.split_at(closing(pattern) + 1),
        _ => pattern.split_at(1),
    };
    let one = |at: usize, then: &dyn Fn(usize) -> bool| match part {
        ['^'] => at == 0 && then(at),
        ['$'] => at == text.len() && then(at),
        ['(', inner @ .., ')'] => alternatives(inner)
            .into_iter()
            .any(|way| regex(way, text, at, then)),
        _ => text.get(at).is_some_and(|c| character(part, *c)) && then(at + 1),
    };
    match rest.first() {
        Some('?') => {
            one(at, &|at| regex(&rest[1..], text, at, then)) || regex(&rest[1..], text, at, then)
        }
        Some('*') => {
            regex(&rest[1..], text, at, then)
                || one(at, &|next| next > at && regex(pattern, text, next, then))
        }
        _ => one(at, &|at| regex(rest, text, at, then)),
    }
}

/// Whether `part` (a character, an escaped one, `.` or a set) is `c`.
fn character(part: &[char], c: char) -> bool {
    match part {
        ['.'] => true,
        ['\\', named] => *named == c,
        ['[', '^', set @ .., ']'] => !set.contains(&c),
        ['[', set @ .., ']'] => set.contains(&c),
        _ => part == [c],
    }
}

/// Where the group `pattern` opens with ends.
fn closing(pattern: &[char]) -> usize {
    let mut depth = 0;
    let mut at = 0;
    loop {
        match pattern[at] {
            '\\' => at += 1,
            '(' => depth += 1,
            ')' if depth == 1 => return at,
            ')' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
}

/// A group's ways, between its own bars.
fn alternatives(inner: &[char]) -> Vec<&[char]> {
    let (mut ways, mut from, mut depth, mut at) = (Vec::new(), 0, 0, 0);
    while at < inner.len() {
        match inner[at] {
            '\\' => at += 1,
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => {
                ways.push(&inner[from..at]);
                from = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    ways.push(&inner[from..]);
    ways
}

/// The rules for what a sandbox writes and hides, in made folders.
fn rules(write: &[&Path], hide: &[&Path]) -> Rules {
    let own = |paths: &[&Path]| paths.iter().map(|path| path.to_path_buf()).collect();
    let policy = crate::tests::confinement(own(write), Vec::new(), own(hide), Vec::new());
    Rules::of(&policy).unwrap()
}

/// A made folder's real path, and those of `folders` in it, made.
fn made<const N: usize>(name: &str, folders: [&str; N]) -> (link_test_kit::TempDir, [PathBuf; N]) {
    let temp = link_test_kit::TempDir::new(name);
    let root = crate::resolve(&temp);
    let folders = folders.map(|folder| root.join(folder));
    for folder in &folders {
        std::fs::create_dir_all(folder).unwrap();
    }
    (temp, folders)
}

/// The reader itself: the last rule that matches decides.
#[test]
fn a_profile_is_read_as_macos_reads_it() {
    let (_kept, [app, beside]) = made("read-profile", ["app", "beside"]);
    let read = Reading::of(&rules(&[&app], &[&app.join("held")]));
    let paths = [app.join("file"), app.join("held/file"), beside.join("file")];
    let only = vec![paths[0].clone()];
    assert_eq!(read.open(&paths), [only.clone(), only.clone(), only]);
    assert!(read.allows("file-read-data", Path::new("/usr/bin/true"), What::File));
    assert!(read.allows(
        "file-read-data",
        Path::new("/private/etc/hosts"),
        What::File
    ));
    assert!(!read.allows(
        "file-read-data",
        Path::new("/private/etc/ssl/private/a"),
        What::File
    ));
    assert!(read.allows("file-read-metadata", &beside, What::Folder));
    assert!(!read.allows("file-read-metadata", &beside, What::File));
}

/// A folder it writes inside another keeps its own dot files, and the
/// folders above it stay where they are.
#[test]
fn a_folder_written_inside_another_keeps_its_own() {
    let folders = ["app/.git", "app/packages/web/.git"];
    let (_kept, [git, inner]) = made("profile-nested", folders);
    let (app, web) = (git.parent().unwrap(), inner.parent().unwrap());
    let read = Reading::of(&rules(&[app, web], &[]));
    let names = [
        ".git/config",
        ".vscode/tasks.json",
        ".envrc",
        "HEAD",
        ".GIT/config",
    ];
    for folder in [app, web] {
        let kept = names.map(|name| folder.join(name));
        assert_eq!(read.open(&kept)[1], Vec::<PathBuf>::new());
        assert_eq!(read.open(&[folder.join("file")])[1].len(), 1);
    }
    let packages = app.join("packages");
    for stays in [app, &packages, web] {
        assert!(!read.allows("file-write-unlink", stays, What::Folder));
        assert!(!read.allows("file-write-create", stays, What::Link));
    }
    assert!(read.allows("file-write-data", &packages.join("file"), What::File));
}

/// What's hidden inside a folder it writes inside a hidden one is hidden,
/// however they're given.
#[test]
fn what_is_hidden_inside_a_grant_inside_what_is_hidden_is_closed() {
    let (_kept, [more]) = made("profile-hidden", ["h/g/more"]);
    let given = more.parent().unwrap();
    let hidden = given.parent().unwrap();
    for hide in [[hidden, &more], [&more, hidden]] {
        let read = Reading::of(&rules(&[given], &hide));
        let paths = [hidden, given, &more].map(|folder| folder.join("file"));
        let only = vec![given.join("file")];
        assert_eq!(read.open(&paths), [only.clone(), only.clone(), only]);
    }
}

/// A socket in what's hidden is closed as the rest of it is, though the
/// folder it's in is written.
#[test]
fn a_socket_in_what_is_hidden_is_closed() {
    let (_kept, [given]) = made("profile-sockets", ["app/data/given"]);
    let data = given.parent().unwrap();
    let app = data.parent().unwrap();
    let rules = rules(&[&given, app], &[data]);
    let sockets = crate::macos::grants::sockets(&rules.common, &[]);
    let reached: Vec<_> = sockets
        .lines()
        .filter(|line| line.contains("network-outbound"))
        .collect();
    let expected = [("allow", app), ("deny", data), ("allow", given.as_path())];
    assert_eq!(reached.len(), expected.len(), "{sockets}");
    for (line, (rule, at)) in reached.iter().zip(expected) {
        let at = format!(
            "(subpath {})",
            crate::macos::seatbelt::literal(&at.display().to_string())
        );
        assert!(
            line.starts_with(&format!("({rule}")) && line.contains(&at),
            "{sockets}"
        );
    }
}

/// What a dot file's link leads to is kept where it is, and the folders
/// above it held. One that leads where nothing is written adds nothing:
/// left at the disk's top, it would close every later run's own files.
#[test]
fn what_a_dot_files_link_leads_to_is_kept() {
    let (_kept, [app, inside, outside]) = made("profile-links", ["app", "app/in/it", "out"]);
    std::os::unix::fs::symlink(&inside, app.join(".vscode")).unwrap();
    std::os::unix::fs::symlink(&outside, app.join(".idea")).unwrap();
    std::os::unix::fs::symlink("/", app.join("lefthook.yml")).unwrap();
    let read = Reading::of(&rules(&[&app], &[]));
    let tries = [".vscode", "in/it/a", ".idea", "lefthook.yml"].map(|at| app.join(at));
    assert_eq!(read.open(&tries)[1], Vec::<PathBuf>::new());
    assert!(!read.allows("file-write-unlink", &app.join("in"), What::Folder));
    assert!(read.allows("file-write-data", &app.join("in/beside"), What::File));
    assert!(read.allows("file-write-data", Path::new("/dev/null"), What::File));
}

/// A program's own names in `/tmp` are written as any folder of its is, so
/// what's hidden, given or kept in one is held in place there, and a socket
/// in what's hidden is closed. The names beside stay as they were.
#[test]
fn what_is_hidden_in_a_programs_temporary_names_is_closed_there() {
    let at = |rest: &str| Path::new("/private/tmp").join(rest);
    let given = at("otter-b/a/given");
    let mut rules = rules(&[&given], &[&at("otter-a/deep/private"), &at("otter-c")]);
    rules.macos.tmp_prefix = Some("otter".into());
    let read = Reading::of(&rules);
    let tries = [
        "otter-a/file",
        "otter-a/deep/file",
        "otter-a/deep/private/held",
        "otter-b/a/given/file",
        "otter-c/held",
        "otter-d/file",
        "otters/file",
    ]
    .map(at);
    let open: Vec<PathBuf> = [0, 1, 3, 5].map(|nth: usize| tries[nth].clone()).into();
    assert_eq!(read.open(&tries), [open.clone(), open.clone(), open]);
    // None is there, so each is its to make, never as a link.
    for held in ["otter-a", "otter-a/deep", "otter-b/a"].map(at) {
        assert!(!read.allows("file-write-create", &held, What::Link));
        assert!(read.allows("file-write-create", &held, What::Folder));
    }
    let profile = crate::macos::seatbelt::profile(&rules.common, &rules.macos);
    for hidden in ["otter-a/deep/private", "otter-c"].map(at) {
        let hidden = crate::macos::seatbelt::literal(&hidden.display().to_string());
        let closes = format!("(deny network-outbound (remote unix-socket (subpath {hidden})))");
        let reached = profile.find("(allow network-outbound (remote unix-socket (path-regex");
        assert!(
            reached.unwrap() < profile.find(&closes).unwrap(),
            "{profile}"
        );
    }
}

/// A path that ends in a slash matches nothing in a rule for a folder, so
/// no folder is named with one.
#[test]
fn a_folder_given_with_a_slash_is_the_folder() {
    let (_kept, [app]) = made("profile-slash", ["app"]);
    let slashed = PathBuf::from(format!("{}/", app.display()));
    let text = format!("(subpath \"{}\")", slashed.display());
    let filter = next(&mut &text.chars().collect::<Vec<_>>()[..]).unwrap();
    let inside = app.join("file");
    assert!(!matches(&filter, &inside.display().to_string(), What::File));
    let mut rules = rules(&[], &[]);
    rules.common.write = vec![slashed];
    let read = Reading::of(&rules);
    assert_eq!(read.open(std::slice::from_ref(&inside))[1], [inside]);
}

/// A file given to read in a folder it writes may still be replaced, as an
/// editor and a build do: it's no wall, only a grant it has anyway.
#[test]
fn a_file_given_to_read_in_a_folder_it_writes_can_be_replaced() {
    let (_kept, [app, docs]) = made("profile-read", ["app", "app/docs"]);
    let file = app.join("notes.md");
    std::fs::write(&file, "").unwrap();
    let mut rules = rules(&[&app], &[]);
    rules.common.read = vec![file.clone(), docs.clone()];
    let read = Reading::of(&rules);
    assert!(read.allows("file-write-unlink", &file, What::File));
    assert!(read.allows("file-write-create", &file, What::File));
    assert!(!read.allows("file-write-unlink", &docs, What::Folder));
}

/// What one folder's settings name in another, and a folder that is a
/// repository itself, are kept by path as Linux keeps them.
#[test]
fn what_git_runs_elsewhere_is_kept_by_path() {
    let (_kept, [git, hooks, objects, _refs]) = made(
        "profile-git",
        ["app/.git", "tools/hooks", "bare/objects", "bare/refs"],
    );
    let (app, tools) = (git.parent().unwrap(), hooks.parent().unwrap());
    let bare = objects.parent().unwrap();
    let names = "[core]\n\thooksPath = ../tools/hooks\n";
    std::fs::write(git.join("config"), names).unwrap();
    std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let read = Reading::of(&rules(&[app, tools, bare], &[]));
    let kept = [
        hooks.join("pre-commit"),
        tools.join("HEAD"),
        bare.join("HEAD"),
        bare.join("config"),
        bare.join("commondir"),
        bare.join("hooks/update"),
    ];
    assert_eq!(read.open(&kept)[1..], [Vec::<PathBuf>::new(), Vec::new()]);
    let open = [tools.join("file"), objects.join("one")];
    assert_eq!(read.open(&open)[1], open);
}
