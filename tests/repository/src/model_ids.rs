//! No retired or misspelled model in what Link writes, every model flag
//! or field set by an ID that names who serves it or a role, and Link's
//! own model choices name a role: the models lint
//! (`link_model_contract::lint`) over every tracked text file. Link's
//! own specifications (Link's agent specification and the readymade
//! agents) set each model by a role of `models.toml`. A file whose
//! subject is a retired, misspelled or misplaced model, a test of the
//! lint, of the readers or of a refresh, is listed in its workspace's `model-ids.toml` with how many
//! such lines it has, and the list may shrink, never grow.

use std::collections::BTreeMap;
use std::path::Path;

use link_model_contract::lint;

/// Where Link's own specifications are: a choice there names a role.
const OWN_SPECS: [&str; 2] = ["agents/readymade/", "agent_spec/link.toml"];

/// The listed files and how many refused lines each may have.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Listed {
    lines: BTreeMap<String, usize>,
}

/// Each refused line of `text`, the file at `path`, with why.
pub fn refused(path: &str, text: &str) -> Vec<(usize, String)> {
    let own = OWN_SPECS.iter().any(|own| path.contains(own)) && path.ends_with(".toml");
    let mut found = Vec::new();
    let mut lines = lint::Lines::default();
    for (number, line) in text.lines().enumerate() {
        let mut why: Vec<String> = lines
            .refused(line)
            .into_iter()
            .map(|refusal| refusal.why)
            .collect();
        if own {
            why.extend(lint::typed(line));
        }
        if !why.is_empty() {
            found.push((number + 1, why.join("; ")));
        }
    }
    found
}

/// The problems of the tracked files under `root`, against the list at
/// `listed`.
pub fn check(root: &Path, listed: &Path) -> Vec<String> {
    let listed: Listed = toml::from_str(&std::fs::read_to_string(listed).unwrap_or_default())
        .unwrap_or_else(|e| panic!("{}: {e}", listed.display()));
    let mut problems = Vec::new();
    let mut counts = BTreeMap::new();
    for file in crate::tracked::tracked(root) {
        let Ok(text) = std::fs::read_to_string(root.join(&file)) else {
            continue;
        };
        let found = refused(&file, &text);
        if found.is_empty() {
            continue;
        }
        let allowed = listed.lines.get(&file).copied().unwrap_or(0);
        counts.insert(file.clone(), found.len());
        if found.len() > allowed {
            for (line, why) in found {
                problems.push(format!("{file}:{line}: {why}"));
            }
        }
    }
    for (file, allowed) in &listed.lines {
        let now = counts.get(file).copied().unwrap_or(0);
        if now < *allowed {
            problems.push(format!(
                "{file} now has {now} such lines: lower model-ids.toml's {allowed} to {now}, or take it out at 0"
            ));
        }
    }
    problems
}
