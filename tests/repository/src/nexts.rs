//! The next steps a module's source gives. A debug build panics for one
//! the command that gives it doesn't declare in its `actions.toml`
//! (`link_format`'s `nexts`), which only running into it shows. Read here
//! instead: every `lnk` command a source gives as a next step
//! (`.next(cmd!("lnk …"`) is one some command of its module declares.
//! Which command gives it isn't read, so a step declared by another alone
//! passes, and so does one whose command isn't written out.

use std::collections::BTreeSet;
use std::path::Path;

/// Every next step given in `root`'s modules that no command of the module
/// declares.
pub fn problems(root: &Path) -> Vec<String> {
    let files = crate::tracked::tracked(root);
    let mut problems = Vec::new();
    for actions in files.iter().filter(|f| f.ends_with("/actions.toml")) {
        let text = std::fs::read_to_string(root.join(actions)).expect("a tracked file reads");
        let declared = declared(&text);
        if declared.is_empty() {
            continue;
        }
        let within = format!("{}/src/", actions.trim_end_matches("/actions.toml"));
        for file in files.iter().filter(|f| f.starts_with(&within)) {
            if !file.ends_with(".rs") || file.contains("tests") {
                continue;
            }
            let source = std::fs::read_to_string(root.join(file)).expect("a tracked file reads");
            for (line, command) in given(&source) {
                if !declares(&declared, &command) {
                    problems.push(format!(
                        "{file}:{line} gives {command:?} as a next step, which no command in \
                         {actions} declares: add it to the next or fail of each that gives it"
                    ));
                }
            }
        }
    }
    problems
}

/// Every next step `actions` declares, as `lnk model install`, with the
/// module's own help (`lnk model --help`), which a failure may always give.
fn declared(actions: &str) -> BTreeSet<String> {
    let parsed = link_component::actions::parse(actions).expect("actions.toml parses");
    let mut declared: BTreeSet<String> = parsed
        .into_values()
        .flat_map(|action| action.next.into_iter().chain(action.fail))
        .collect();
    // An empty one declares none yet, and isn't checked.
    let table: toml::Table = toml::from_str(actions).expect("actions.toml parses");
    if let (false, Some(ids)) = (declared.is_empty(), table.get("actions")) {
        let ids = ids.as_table().expect("its actions are a table").keys();
        let modules = ids.filter_map(|id| id.split('.').next());
        declared.extend(modules.map(|module| format!("lnk {module}")));
    }
    declared
}

/// Whether `command` is one of `declared`, or one of more than a module's
/// name with values after.
fn declares(declared: &BTreeSet<String>, command: &str) -> bool {
    let words: Vec<&str> = command.split(' ').collect();
    let shorter = |some| declared.contains(&words[..some].join(" "));
    declared.contains(command) || (3..words.len()).any(shorter)
}

/// Each `lnk` command `source` gives as a next step, outside its tests,
/// its words up to the first flag or value, with its line.
fn given(source: &str) -> Vec<(usize, String)> {
    static NEXT: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"\.next\(\s*cmd!\(\s*"(lnk(?: [a-z][a-z-]*)+)"#)
            .expect("a fixed pattern")
    });
    let source = source.split("#[cfg(test)]").next().unwrap_or(source);
    NEXT.captures_iter(source)
        .map(|found| {
            let at = found.get(0).expect("the whole match").start();
            (source[..at].lines().count(), found[1].to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_given_is_read_and_declared_by_its_words() {
        let source = "a\n  .next(cmd!(\"lnk model install {}\", x), \"y\")\n  .next(\n    \
                      cmd!(\"lnk up --yes\"),\n#[cfg(test)]\n.next(cmd!(\"lnk no\"))";
        let steps = given(source);
        assert_eq!(
            steps,
            [
                (2, "lnk model install".to_string()),
                (3, "lnk up".to_string())
            ]
        );
        let declared = BTreeSet::from(["lnk model install".to_string()]);
        assert!(declares(&declared, "lnk model install"));
        assert!(declares(&declared, "lnk model install qwen"));
        assert!(!declares(&declared, "lnk model"));
        assert!(!declares(&declared, "lnk up"));
    }
}
