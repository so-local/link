//! An expected error is a refusal, never a bug: an error whose message
//! names the `lnk` command to run next is one a person can act on, so it
//! is marked `link_format::refused` or written as a report of its own. An
//! error left unmarked reaches the command line as Link's own fault, which
//! offers `lnk issue create` for what was never a bug.
//!
//! The rule reads each source file outside tests for `bail!`, `ensure!`,
//! `anyhow!`, `.within(`, `.context(` and `.with_context(` whose text names
//! a next step (`lnk cloud connect`), and refuses one unless its
//! `anyhow!` is the argument of `refused(`. A command's first word is one
//! an `actions.toml` declares, as a module or a resource. A real fault that
//! names a command anyway says so on the line above it, with
//! `// Not a refusal: <why>`. Which files still break it, and
//! how often, is `refusals.toml` beside this check: each count may only go
//! down.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// The calls whose message becomes an error's headline.
const OPENERS: [&str; 6] = [
    "bail!(",
    "ensure!(",
    "anyhow!(",
    ".within(",
    ".context(",
    ".with_context(",
];

/// `lnk` and a word after it, with what comes before: `running lnk box
/// create` is the failure of running one, a fault worth reporting.
static NEXT_STEP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^A-Za-z-])(running |starting |run by |what )?lnk ([a-z][a-z-]*)")
        .expect("checked pattern")
});

/// The end of a `child_failed(<status>, ` call, its `anyhow!(` next.
static CHILD_FAILED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"child_failed\(\s*[A-Za-z_][A-Za-z0-9_.]*,\s*$").expect("checked pattern")
});

/// What says a fault names a command on purpose, on the line above it.
const NOT_A_REFUSAL: &str = "// Not a refusal:";

/// The words a command can start with: each module and resource an
/// `actions.toml` under `dirs` of `root` declares (`cloud` and `connect`
/// from `cloud.cloud.connect`, `up` from `core.core.up`).
pub fn command_words(root: &Path, dirs: &[&str]) -> BTreeSet<String> {
    static ACTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?m)^\[actions\."([a-z-]+)\.([a-z-]+)\.([a-z-]+)""#).expect("checked pattern")
    });
    let mut found = Vec::new();
    for dir in dirs {
        walk_named(&root.join(dir), "actions.toml", &mut found);
    }
    let mut words = BTreeSet::new();
    for file in found {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        for action in ACTION.captures_iter(&text) {
            for i in 1..=3 {
                let word = &action[i];
                // A verb starts a command only under core (`lnk up`).
                if i < 3 || &action[1] == "core" {
                    words.insert(word.to_string());
                }
            }
        }
    }
    words
}

fn walk_named(dir: &Path, name: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                walk_named(&path, name, found);
            }
        } else if path.file_name().is_some_and(|n| n == name) {
            found.push(path);
        }
    }
}

/// `refusals.toml`: each file that still breaks the rule, and how many
/// times.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    #[serde(default)]
    pub files: BTreeMap<String, usize>,
}

impl Listed {
    pub fn parse(text: &str) -> Listed {
        toml::from_str(text).expect("refusals.toml reads")
    }
}

/// The lines of `text`'s unmarked expected errors, before any
/// `#[cfg(test)]` (a file's tests are at its end).
pub fn sites(text: &str, words: &BTreeSet<String>) -> Vec<usize> {
    let code = match text.find("#[cfg(test)]") {
        Some(end) => &text[..end],
        None => text,
    };
    let mut found = Vec::new();
    for opener in OPENERS {
        let mut from = 0;
        while let Some(at) = code[from..].find(opener) {
            let start = from + at;
            from = start + opener.len();
            // A macro's own name, not the end of a longer one.
            if opener.ends_with("!(")
                && code[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                continue;
            }
            let Some(args) = arguments(&code[from..]) else {
                continue;
            };
            if !strings(args).iter().any(|s| names_next_step(s, words)) {
                continue;
            }
            if opener == "anyhow!(" && marked(&code[..start]) {
                continue;
            }
            let line = code[..start].lines().count().max(1);
            let before: Vec<&str> = code.lines().take(line - 1).collect();
            let above = before
                .iter()
                .rev()
                .map(|l| l.trim())
                .find(|l| !l.is_empty());
            if above.is_some_and(|l| l.starts_with(NOT_A_REFUSAL)) {
                continue;
            }
            found.push(line);
        }
    }
    found.sort_unstable();
    found
}

/// Whether `text` names a next step, not a command that failed to run.
fn names_next_step(text: &str, words: &BTreeSet<String>) -> bool {
    NEXT_STEP
        .captures_iter(text)
        .any(|c| c.get(1).is_none() && words.contains(&c[2]))
}

/// Whether what's before an `anyhow!(` ends in `refused(`, with or
/// without the macro's path (`refused(anyhow::anyhow!(`), or in a
/// `child_failed(status, `, which refuses when the child did.
fn marked(before: &str) -> bool {
    let before = before.trim_end();
    let before = before.strip_suffix("anyhow::").unwrap_or(before).trim_end();
    if CHILD_FAILED.is_match(before) {
        return true;
    }
    before.strip_suffix("refused(").is_some_and(|rest| {
        rest.chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
            || rest.ends_with("::")
    })
}

/// What's inside a call's parentheses, from just after its `(`: none when
/// they never close.
fn arguments(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut depth = 1usize;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => i = string_end(bytes, i)?,
            b'r' if raw_start(bytes, i).is_some() => {
                let (hashes, open) = raw_start(bytes, i)?;
                i = raw_end(bytes, open, hashes)?;
            }
            b'\'' => {
                // A char literal ('"', '\''), not a lifetime.
                if let Some(end) = char_end(bytes, i) {
                    i = end;
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[..i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The string literals in `args`, raw ones too.
fn strings(args: &str) -> Vec<String> {
    let bytes = args.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let Some(end) = string_end(bytes, i) else {
                    break;
                };
                found.push(args[i + 1..end].replace("\\\n", " "));
                i = end;
            }
            b'r' if raw_start(bytes, i).is_some() => {
                let Some((hashes, open)) = raw_start(bytes, i) else {
                    break;
                };
                let Some(end) = raw_end(bytes, open, hashes) else {
                    break;
                };
                found.push(args[open + 1..end - hashes].to_string());
                i = end;
            }
            b'\'' => {
                if let Some(end) = char_end(bytes, i) {
                    i = end;
                }
            }
            _ => {}
        }
        i += 1;
    }
    found
}

/// The index of the `"` closing the string opened at `open`.
fn string_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut i = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// A raw string starting at `at` (`r"`, `r#"`): its `#`s and its `"`.
fn raw_start(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    if at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_') {
        return None;
    }
    let hashes = bytes[at + 1..].iter().take_while(|b| **b == b'#').count();
    (bytes.get(at + 1 + hashes) == Some(&b'"')).then_some((hashes, at + 1 + hashes))
}

/// The index of the last `#` (or the `"`) closing a raw string.
fn raw_end(bytes: &[u8], open: usize, hashes: usize) -> Option<usize> {
    let mut i = open + 1;
    while i < bytes.len() {
        if bytes[i] == b'"'
            && bytes[i + 1..].iter().take(hashes).all(|b| *b == b'#')
            && bytes.len() >= i + 1 + hashes
        {
            return Some(i + hashes);
        }
        i += 1;
    }
    None
}

/// The index of the `'` closing a char literal at `open`, none for a
/// lifetime.
fn char_end(bytes: &[u8], open: usize) -> Option<usize> {
    match bytes.get(open + 1)? {
        b'\\' => (open + 3..open + 12).find(|&i| bytes.get(i) == Some(&b'\'')),
        _ => (bytes.get(open + 2) == Some(&b'\'')).then_some(open + 2),
    }
}

/// The Rust files under `dirs` of `root` that aren't tests, nor in `skip`.
fn files(root: &Path, dirs: &[&str], skip: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in dirs {
        walk(&root.join(dir), &mut found);
    }
    found.retain(|file| {
        let relative = file.strip_prefix(root).unwrap_or(file);
        let text = relative.to_string_lossy();
        !skip.iter().any(|s| text.starts_with(s))
            && !relative
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some("tests" | "benches" | "target")))
            && !matches!(
                relative.file_name().and_then(|n| n.to_str()),
                Some("tests.rs" | "test.rs")
            )
    });
    found.sort();
    found
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// What breaks the rule under `dirs` of `root` beyond `listed`, and each
/// listed count that's now too high, so the list shrinks with the code.
pub fn check(root: &Path, dirs: &[&str], skip: &[&str], listed: &Listed) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen = BTreeMap::new();
    let words = command_words(root, dirs);
    for file in files(root, dirs, skip) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let lines = sites(&text, &words);
        if lines.is_empty() {
            continue;
        }
        let relative = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let allowed = listed.files.get(&relative).copied().unwrap_or(0);
        if lines.len() > allowed {
            let at: Vec<String> = lines.iter().map(usize::to_string).collect();
            problems.push(format!(
                "refusals: {relative}:{} names an lnk command to run next in an error that \
                 isn't marked: wrap it in link_format::refused(anyhow!(...)) or write it as a \
                 Report with .exit(Exit::Usage) ({} found, {allowed} listed in refusals.toml)",
                at.join(","),
                lines.len()
            ));
        }
        seen.insert(relative, lines.len());
    }
    for (file, allowed) in &listed.files {
        let now = seen.get(file).copied().unwrap_or(0);
        if now < *allowed {
            problems.push(format!(
                "refusals: {file} is listed for {allowed} in refusals.toml but has {now}: \
                 lower its count{}",
                match now {
                    0 => " by taking it off the list",
                    _ => "",
                }
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> BTreeSet<String> {
        ["agent", "box", "cloud", "storage", "module"]
            .map(String::from)
            .into()
    }

    #[test]
    fn an_error_naming_a_next_step_is_found() {
        let code = r#"
fn a() -> anyhow::Result<()> {
    bail!("no cloud account named {to:?}: lnk cloud connect {to} connects one");
}
fn b(x: bool) -> anyhow::Result<()> {
    ensure!(
        x,
        "no box made, so the agent stayed (lnk agent move --yes \
         makes one without asking)"
    );
    let v = found.within(format!("no box named {name}: lnk box list lists yours"))?;
    Err(anyhow!("see lnk module list"))
}
"#;
        assert_eq!(sites(code, &words()), [3, 6, 11, 12]);
    }

    #[test]
    fn a_marked_refusal_and_a_failure_to_run_are_not() {
        let code = r#"
fn a() -> anyhow::Result<()> {
    return Err(refused(anyhow!("no box named {name:?}: lnk box list lists your boxes")));
    return Err(link_format::refused(anyhow::anyhow!("lnk box list lists yours")));
    return Err(link_format::child_failed(
        output.status,
        anyhow!("lnk box run failed (above)"),
    ));
    return Err(link_format::refused(anyhow!(
        "you have boxes: lnk agent move --on {}", n
    )));
    let s = cmd.status().within("running lnk box create")?;
    let exe = current_exe().within("finding the lnk binary")?;
    // Not a refusal: the account was checked a moment before.
    bail!("lost the account: lnk cloud list");
    bail!("the file {} is not readable", path.display());
    some_bail!("lnk box list");
}
#[cfg(test)]
mod tests {
    fn t() { bail!("lnk box list lists yours") }
}
"#;
        assert_eq!(sites(code, &words()), Vec::<usize>::new());
    }

    #[test]
    fn strings_and_parentheses_inside_an_error_are_read_whole() {
        let code = r##"
fn a() {
    bail!(r#"a ")" then (lnk storage create)"#);
    bail!("{}", f(')', "x)"), "lnk cloud list");
}
"##;
        assert_eq!(sites(code, &words()), [3, 4]);
    }

    #[test]
    fn the_list_only_shrinks() {
        let dir = link_test_kit::TempDir::new("refusals");
        let file = dir.path().join("modules/a/src/lib.rs");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "fn a() { bail!(\"lnk box list\"); }\n").unwrap();
        std::fs::write(
            dir.path().join("modules/a/actions.toml"),
            "[actions.\"box.box.list\"]\n",
        )
        .unwrap();
        let listed = |n: usize| Listed {
            files: BTreeMap::from([("modules/a/src/lib.rs".to_string(), n)]),
        };
        assert_eq!(
            check(dir.path(), &["modules"], &[], &listed(1)),
            Vec::<String>::new()
        );
        let unlisted = check(dir.path(), &["modules"], &[], &Listed::default());
        assert!(
            unlisted[0].contains("modules/a/src/lib.rs:1"),
            "{unlisted:?}"
        );
        let stale = check(dir.path(), &["modules"], &[], &listed(2));
        assert!(stale[0].contains("lower its count"), "{stale:?}");
    }
}
