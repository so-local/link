//! Paid calls only by name: a test's file that reads a model provider's
//! key holds a test ignored as paid, `#[ignore = "a paid <provider> call:
//! run by name with --ignored"]`, so a plain `cargo test` never pays a
//! provider, whatever the environment holds. A file that only removes a
//! key from a child's environment, or sets a made-up one, reads none. A
//! file that reads a key for tests in other files, such as a fixture's
//! settings, names in its workspace's list the files whose paid, ignored
//! tests reach it. The rule's settings are `paid-tests.toml` beside this
//! check; each workspace's list adds its own variables.

use std::collections::BTreeMap;
use std::path::Path;

/// The rule, as `paid-tests.toml` declares it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    variables: Vec<String>,
    reads: Vec<String>,
    folder: String,
    ending: String,
    marker: String,
}

/// A workspace's list: the variables it adds, and each file that reads one
/// for tests elsewhere, with the files whose ignored tests reach it.
#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    #[serde(default)]
    pub variables: Vec<String>,
    #[serde(default)]
    pub reached_from: BTreeMap<String, Vec<String>>,
}

impl Listed {
    /// The list `text` declares.
    pub fn parse(text: &str) -> Self {
        toml::from_str(text).unwrap_or_else(|e| panic!("a paid tests list: {e}"))
    }
}

/// The rule and a workspace's variables, read once.
pub struct Paid {
    rule: Rule,
    rust: regex::Regex,
    toml: regex::Regex,
}

impl Paid {
    /// The rule, with `listed`'s variables added to its own.
    pub fn new(listed: &Listed) -> Self {
        let rule: Rule = toml::from_str(include_str!("../paid-tests.toml"))
            .unwrap_or_else(|e| panic!("paid-tests.toml: {e}"));
        let names = rule
            .variables
            .iter()
            .chain(&listed.variables)
            .map(|name| regex::escape(name))
            .collect::<Vec<_>>()
            .join("|");
        let calls = rule.reads.join("|");
        let rust = regex::Regex::new(&format!(r#"\b(?:{calls})\(\s*"({names})""#)).unwrap();
        let toml = regex::Regex::new(&format!(r#"=\s*"({names})"\s*(?:#.*)?$"#)).unwrap();
        Self { rule, rust, toml }
    }

    /// Whether `path` is a test's file.
    pub fn is_test(&self, path: &str) -> bool {
        path.split('/').any(|part| part == self.rule.folder) || path.ends_with(&self.rule.ending)
    }

    /// Each line of `text`, the file at `path`, that reads a paid
    /// variable, with its name.
    pub fn reads(&self, path: &str, text: &str) -> Vec<(usize, String)> {
        let pattern = match Path::new(path).extension().and_then(|e| e.to_str()) {
            Some("rs") => &self.rust,
            Some("toml") => &self.toml,
            _ => return Vec::new(),
        };
        text.lines()
            .enumerate()
            .filter(|(_, line)| {
                let line = line.trim_start();
                !line.starts_with("//") && !line.starts_with('#')
            })
            .filter_map(|(number, line)| {
                pattern
                    .captures(line)
                    .map(|found| (number + 1, found[1].to_string()))
            })
            .collect()
    }

    /// Whether `text` holds a test ignored as paid.
    pub fn ignores(&self, text: &str) -> bool {
        text.contains(&self.rule.marker)
    }

    /// Why `text`, the test's file at `path`, breaks the rule, each line
    /// that reads a paid variable with no test ignored as paid; none when
    /// it keeps it.
    pub fn refused(&self, path: &str, text: &str) -> Vec<String> {
        if !self.is_test(path) || self.ignores(text) {
            return Vec::new();
        }
        self.reads(path, text)
            .into_iter()
            .map(|(line, name)| {
                format!(
                    "{path}:{line}: reads {name}, which pays for a call, with no test ignored as \
                     paid: ignore each test that reaches it with {}<provider> call: run by name \
                     with --ignored\"]",
                    self.rule.marker
                )
            })
            .collect()
    }
}

/// The problems of the tracked test files under `root`'s `dirs`, or all
/// of `root`'s with none, against `listed`.
pub fn check(root: &Path, dirs: &[&str], listed: &Listed) -> Vec<String> {
    let paid = Paid::new(listed);
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
    let mut problems = Vec::new();
    let mut reading = Vec::new();
    for file in crate::tracked::tracked(root) {
        if !dirs.is_empty() && !dirs.iter().any(|dir| file.starts_with(&format!("{dir}/"))) {
            continue;
        }
        let text = read(&file);
        let refused = paid.refused(&file, &text);
        if refused.is_empty() {
            continue;
        }
        reading.push(file.clone());
        match listed.reached_from.get(&file) {
            None => problems.extend(refused),
            Some(from) => {
                for test in from {
                    if !paid.ignores(&read(test)) {
                        problems.push(format!(
                            "{test} holds no test ignored as paid, though the list says its \
                             tests reach {file}, which reads a paid variable"
                        ));
                    }
                }
            }
        }
    }
    for file in listed.reached_from.keys() {
        if !reading.contains(file) {
            problems.push(format!(
                "{file} reads no paid variable now, or ignores its own paid tests: take it out \
                 of the list's [reached_from]"
            ));
        }
    }
    problems
}
