//! The guard on errors thrown away: outside tests, no `let _ =` or
//! `.ok();` on a result, no child's stderr sent to null, and no shell
//! sending a command's stderr to `/dev/null`. A scan of text can't see
//! a type, so it counts each file's sites, and `thrown-away.toml`,
//! beside the workspace's `large-files.toml`, lists the files that had
//! sites when the rule came in, with how many. A file's count matches
//! its entry: one that grows fails, and one that drops fails until its
//! entry is lowered or removed, so the list only shrinks.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use crate::output::{code_lines, crate_dir, never_run};
use crate::{Check, Finding, Rule, Scope, Tree, fail};

pub const RULES: &[Rule] = &[Rule {
    id: "thrown-away",
    scope: Scope::Every,
    fix: "no error is thrown away: handle a failure, return it with what failed or log it, \
          never `let _ =` or `.ok();` on a result, `.stderr(Stdio::null())` or a shell's \
          `2>/dev/null`; keep a child's stderr, bounded, in its failure; a deliberate \
          non-result is written so the scan sees it isn't one: `drop(x)` for a value, \
          `_name` for an unused binding, `out.push_str(&format!(..))` into a String, \
          `get_or_init` for a OnceLock, a probe's `.ok()` used as a value, and \
          `command -v x >/dev/null 2>&1` for a program's presence; thrown-away.toml \
          lists today's files, each count lowered as it drops, never raised",
    check: Check::Whole(thrown_away),
}];

/// The folders only tests, benches, examples and fixtures run from.
const TEST_FOLDERS: &[&str] = &["tests", "benches", "examples", "fixtures"];

/// How a file is scanned: as Rust, as shell, or not at all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Rust,
    Shell,
}

/// What `shown` is scanned as: Rust outside tests (a test folder, a
/// `tests.rs` or `*_tests.rs` module, or a crate only tests link), a
/// shell script, or a GitHub workflow, whose steps are shell. None for
/// anything else.
fn kind(tree: &Tree, never: &BTreeSet<PathBuf>, shown: &str) -> Option<Kind> {
    let path = Path::new(shown);
    let tested = path
        .components()
        .any(|c| matches!(c, Component::Normal(n) if TEST_FOLDERS.iter().any(|t| n == *t)));
    if tested {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let workflow = path
        .parent()
        .is_some_and(|p| p.ends_with(".github/workflows"));
    if name.ends_with(".sh") || (workflow && (name.ends_with(".yml") || name.ends_with(".yaml"))) {
        return Some(Kind::Shell);
    }
    let rust = name.ends_with(".rs")
        && name != "tests.rs"
        && !name.ends_with("_tests.rs")
        && !crate_dir(tree, path).is_some_and(|dir| never.contains(&dir));
    rust.then_some(Kind::Rust)
}

fn thrown_away(tree: &Tree) -> Vec<Finding> {
    compare(
        tree,
        &tree.large.thrown_away,
        "thrown-away.toml",
        "throwing errors away",
        |kind, text| match kind {
            Kind::Rust => rust_sites(text),
            Kind::Shell => shell_sites(text),
        },
    )
}

/// Each scanned file's sites against its entry in `listed`, the list
/// `toml` holds: a file whose count grows fails, and so does one the list
/// doesn't name; one whose count drops fails until its entry is lowered,
/// so the list only shrinks. `what` says the sites, `sites` counts them.
pub(crate) fn compare(
    tree: &Tree,
    listed: &std::collections::BTreeMap<String, usize>,
    toml: &str,
    what: &str,
    sites: impl Fn(Kind, &str) -> usize,
) -> Vec<Finding> {
    let never = never_run(tree);
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, text) in &tree.files {
        let shown = tree.shown(path);
        let n = match kind(tree, &never, &shown) {
            Some(kind) => sites(kind, text),
            None => continue,
        };
        let was = listed.get(&shown).copied();
        if was.is_some() {
            seen.insert(shown.clone());
        }
        match was {
            None if n > 0 => found.push(fail(format!(
                "{shown}: {n} sites {what}, and {toml} lists none"
            ))),
            Some(was) if n > was => found.push(fail(format!(
                "{shown}: {n} sites {what}, up from {was} in {toml}"
            ))),
            Some(was) if n < was => found.push(fail(format!(
                "{shown}: {n} sites {what}, down from {was}: lower its entry \
                 in {toml}{}",
                if n == 0 { " by removing it" } else { "" }
            ))),
            _ => {}
        }
    }
    for (shown, was) in listed {
        if *was == 0 {
            found.push(fail(format!("{shown}: listed at 0 in {toml}: remove it")));
        } else if !seen.contains(shown) {
            found.push(fail(format!(
                "{shown}: listed in {toml}, but no file there is scanned: remove it"
            )));
        }
    }
    found
}

/// How many sites throw an error away in Rust `text`, outside its tests
/// and comments: each `let _ =`, each `.ok();`, each child's stderr sent
/// to null, and each shell redirect of stderr to `/dev/null` in a string
/// it runs, raw or not.
pub fn rust_sites(text: &str) -> usize {
    let mut n = 0;
    // The statement so far, from the line before: a chain ending in
    // `.ok();` a line below its `let`.
    let mut statement = String::new();
    code_lines(text, |line| {
        let code = &line.code;
        n += dropped_ok(&mut statement, code);
        n += ["let _ =", "let _:"]
            .iter()
            .map(|m| {
                code.match_indices(m)
                    .filter(|(i, _)| {
                        !code[..*i].ends_with(|c: char| c.is_alphanumeric() || c == '_')
                    })
                    .count()
            })
            .sum::<usize>();
        n += stderr_to_null(code);
        n += redirects(code) + redirects(&line.raw);
    });
    n
}

/// How many `.ok();` in `code` end a statement whose value is dropped,
/// not one that keeps it (`let found = which(x).ok();`, an assignment, a
/// `return` or a `break`), with `statement` the code before it since the
/// last `;`, `{` or `}`, which it leaves holding what `code` doesn't end.
fn dropped_ok(statement: &mut String, code: &str) -> usize {
    statement.push(' ');
    statement.push_str(code);
    let mut n = 0;
    let mut start = 0;
    for (i, c) in statement.char_indices() {
        if !matches!(c, ';' | '{' | '}') {
            continue;
        }
        let before = &statement[start..i];
        if c == ';' && before.ends_with(".ok()") && !keeps(before) {
            n += 1;
        }
        start = i + 1;
    }
    *statement = statement[start..].to_owned();
    n
}

/// Whether a statement keeps its value: a `let`, an assignment, a
/// `return` or a `break`.
fn keeps(statement: &str) -> bool {
    let statement = statement.trim_start();
    ["let ", "return ", "break "]
        .iter()
        .any(|k| statement.starts_with(k))
        || statement.match_indices('=').any(|(i, _)| {
            let next = statement[i + 1..].chars().next();
            let prev = statement[..i].chars().last();
            !matches!(next, Some('=' | '>')) && !matches!(prev, Some('=' | '!' | '<' | '>'))
        })
}

/// How many times `code` hands a child's stderr to null: a `stderr(..)`
/// whose argument is `Stdio::null()` however spelled, or `/dev/null`.
fn stderr_to_null(code: &str) -> usize {
    code.match_indices("stderr(")
        .filter(|(i, m)| {
            let rest = &code[i + m.len()..];
            let mut depth = 1;
            let end = rest
                .char_indices()
                .find(|(_, c)| {
                    match c {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .map_or(rest.len(), |(at, _)| at);
            let argument = &rest[..end];
            argument.contains("null()") || argument.contains("/dev/null")
        })
        .count()
}

/// How many sites throw an error away in shell `text`: each redirect of
/// stderr to `/dev/null` outside a comment and a presence probe.
pub fn shell_sites(text: &str) -> usize {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .map(redirects)
        .sum()
}

/// The ways a shell sends stderr to `/dev/null`.
const REDIRECTS: &[&str] = &[
    "2>/dev/null",
    "2> /dev/null",
    "&>/dev/null",
    "&> /dev/null",
    ">/dev/null 2>&1",
    "> /dev/null 2>&1",
];

/// How many of `REDIRECTS` `line` holds, none of them a presence probe.
fn redirects(line: &str) -> usize {
    let mut at: Vec<usize> = REDIRECTS
        .iter()
        .flat_map(|r| line.match_indices(r).map(|(i, _)| i))
        .collect();
    // `> /dev/null 2>&1` holds `>/dev/null 2>&1`'s start only when
    // written alike, so one position is one site.
    at.sort_unstable();
    at.dedup();
    at.into_iter().filter(|i| !probe(&line[..*i])).count()
}

/// Whether a redirect after `before` ends the presence probe the rule
/// allows: `command -v <program>`, its output sent to `/dev/null` or
/// kept, which fails only when the program isn't there.
fn probe(before: &str) -> bool {
    let before = before.trim_end();
    let before = before
        .strip_suffix(">/dev/null")
        .or_else(|| before.strip_suffix("> /dev/null"))
        .unwrap_or(before)
        .trim_end();
    before
        .rsplit_once(char::is_whitespace)
        .is_some_and(|(rest, program)| {
            !program.is_empty() && rest.trim_end().ends_with("command -v")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rust_pattern_is_a_site() {
        let text = concat!(
            "fn main() {\n",
            "    let _ = std::fs::remove_file(path);\n",
            "    let _: Result<(), _> = send();\n",
            "    child.kill().ok();\n",
            "    Command::new(\"x\").stderr(Stdio::null()).spawn();\n",
            "    command.stderr(std::process::Stdio::null());\n",
            "    run(\"rm -f x 2>/dev/null\");\n",
            "    let found = which(\"x\").ok();\n",
            "    let chained = which(\"y\")\n",
            "        .ok();\n",
            "    std::fs::remove_file(path)\n",
            "        .ok();\n",
            "    if a == b { x.ok(); }\n",
            "    let _guard = lock();\n",
            "    let is_ = 1; let mylet _ = 2;\n",
            "    command.stdout(Stdio::null()).stderr(Stdio::piped());\n",
            "    drop(guard);\n",
            "}\n",
        );
        assert_eq!(rust_sites(text), 8);
    }

    #[test]
    fn tests_comments_and_test_modules_are_not_sites() {
        let text = concat!(
            "//! let _ = this in a doc comment\n",
            "fn main() {\n",
            "    // let _ = x; and .ok(); in a comment\n",
            "    work(); // .stderr(Stdio::null())\n",
            "}\n",
            "#[cfg(test)]\n",
            "mod tests {\n",
            "    fn t() { let _ = std::fs::remove_file(p); x.ok(); }\n",
            "}\n",
            "fn after() { let _ = again(); }\n",
        );
        assert_eq!(rust_sites(text), 1);
    }

    #[test]
    fn a_raw_strings_shell_counts_only_its_redirects() {
        let text = concat!(
            "const SCRIPT: &str = r#\"\n",
            "let _ = in a script is text\n",
            "rm -f \"$x\" 2>/dev/null\n",
            "command -v git >/dev/null 2>&1 || exit 1\n",
            "\"#;\n",
        );
        assert_eq!(rust_sites(text), 1);
    }

    #[test]
    fn each_shell_redirect_is_a_site_but_a_presence_probe() {
        let text = concat!(
            "#!/bin/sh\n",
            "# rm x 2>/dev/null in a comment\n",
            "rm -f x 2>/dev/null\n",
            "ls y 2> /dev/null\n",
            "make &>/dev/null\n",
            "make >/dev/null 2>&1\n",
            "make > /dev/null 2>&1\n",
            "command -v git >/dev/null 2>&1 || exit 1\n",
            "other=$(command -v lnk 2>/dev/null || true)\n",
            "make >/dev/null\n",
        );
        assert_eq!(shell_sites(text), 5);
    }

    /// The fixture's files, and its list: each count matching its entry
    /// passes, one above fails, one below fails until it's lowered, and a
    /// file the list doesn't name fails with any site.
    fn findings(files: &[(&str, &str)], list: &str) -> Vec<String> {
        let temp = link_test_kit::TempDir::new("thrown-away");
        let root = temp.join("root");
        for (file, text) in files
            .iter()
            .chain(&[("large.toml", "[lines]\n"), ("thrown-away.toml", list)])
        {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let tree = Tree::read(&root, false, &root.join("large.toml"));
        let mut found: Vec<String> = thrown_away(&tree).into_iter().map(|f| f.text).collect();
        found.sort();
        found
    }

    const ONE: &str = "fn main() { let _ = std::fs::remove_file(\"x\"); }\n";
    const TWO: &str = "fn main() {\n    let _ = std::fs::remove_file(\"x\");\n    let _ = std::fs::remove_file(\"y\");\n}\n";

    #[test]
    fn a_count_matching_its_entry_passes() {
        let found = findings(
            &[
                ("modules/x/src/main.rs", ONE),
                ("modules/x/tests/main.rs", TWO),
                ("modules/x/src/main_tests.rs", TWO),
                ("install.sh", "command -v curl >/dev/null 2>&1\n"),
            ],
            "[files]\n\"modules/x/src/main.rs\" = 1\n",
        );
        assert_eq!(found, Vec::<String>::new());
    }

    /// Red then green: a scratch copy that throws one more error away is
    /// named, with its count and its entry's.
    #[test]
    fn a_file_whose_count_grows_fails() {
        let found = findings(
            &[("modules/x/src/main.rs", TWO)],
            "[files]\n\"modules/x/src/main.rs\" = 1\n",
        );
        assert_eq!(
            found,
            ["modules/x/src/main.rs: 2 sites throwing errors away, up from 1 in thrown-away.toml"]
        );
    }

    #[test]
    fn a_file_the_list_doesnt_name_fails() {
        let found = findings(
            &[
                ("modules/x/src/main.rs", ONE),
                ("scripts/run.sh", "rm x 2>/dev/null\n"),
            ],
            "[files]\n",
        );
        assert_eq!(
            found,
            [
                "modules/x/src/main.rs: 1 sites throwing errors away, and thrown-away.toml lists none",
                "scripts/run.sh: 1 sites throwing errors away, and thrown-away.toml lists none",
            ]
        );
    }

    #[test]
    fn a_file_whose_count_drops_fails_until_its_entry_is_lowered() {
        let found = findings(
            &[
                ("modules/x/src/main.rs", ONE),
                ("modules/y/src/main.rs", "fn main() {}\n"),
            ],
            "[files]\n\"modules/x/src/main.rs\" = 2\n\"modules/y/src/main.rs\" = 1\n\
             \"modules/gone/src/main.rs\" = 1\n\"modules/x/src/zero.rs\" = 0\n",
        );
        assert_eq!(
            found,
            [
                "modules/gone/src/main.rs: listed in thrown-away.toml, but no file there is scanned: remove it",
                "modules/x/src/main.rs: 1 sites throwing errors away, down from 2: lower its entry in thrown-away.toml",
                "modules/x/src/zero.rs: listed at 0 in thrown-away.toml: remove it",
                "modules/y/src/main.rs: 0 sites throwing errors away, down from 1: lower its entry in thrown-away.toml by removing it",
            ]
        );
    }
}
