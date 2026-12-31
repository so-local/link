//! No tracked file is larger than its workspace's limit, so a recording,
//! a log or a dataset isn't checked in where a smaller file or a download
//! at run time would do. A workspace's `sizes.toml` sets the limit and
//! holds the files already over it, each at most the bytes it had when it
//! joined: a held file may shrink, never grow, and no file joins. A
//! generated file a workspace names follows its generator instead, which
//! is where it shrinks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A workspace's `sizes.toml`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sizes {
    /// The most bytes a tracked file may have.
    pub limit: u64,
    /// The files over `limit` when it came in, by their path from the
    /// workspace's root, with their bytes then.
    pub held: BTreeMap<String, u64>,
    /// Generated files over `limit`, whose size their generator sets.
    pub generated: BTreeSet<String>,
}

impl Sizes {
    /// The `sizes.toml` at `path`.
    pub fn read(path: &Path) -> Sizes {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("reading {}: {e}", path.display()));
        toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }
}

/// Each tracked file under `root` larger than `sizes` allows, and each
/// held file that's gone or smaller than held, so the list shrinks with
/// the files it holds.
pub fn problems(root: &Path, sizes: &Sizes) -> Vec<String> {
    let files: Vec<(String, u64)> = crate::tracked::tracked(root)
        .into_iter()
        // A file deleted in the working tree but still tracked has no size.
        .filter_map(|file| {
            let bytes = std::fs::metadata(root.join(&file)).ok()?.len();
            Some((file, bytes))
        })
        .collect();
    judge(&files, sizes)
}

/// [`problems`], for `files` and their bytes.
fn judge(files: &[(String, u64)], sizes: &Sizes) -> Vec<String> {
    let mut problems = Vec::new();
    for (file, bytes) in files {
        let bytes = *bytes;
        if sizes.generated.contains(file) {
            continue;
        }
        match sizes.held.get(file) {
            Some(held) if bytes > *held => problems.push(format!(
                "{file}: {bytes} bytes, more than the {held} it's held at: shrink it"
            )),
            Some(_) if bytes <= sizes.limit => problems.push(format!(
                "{file}: {bytes} bytes, within the {} limit: take it out of sizes.toml",
                sizes.limit
            )),
            Some(held) if bytes < *held => problems.push(format!(
                "{file}: {bytes} bytes: lower its number in sizes.toml from {held}"
            )),
            None if bytes > sizes.limit => problems.push(format!(
                "{file}: {bytes} bytes, over the {} limit: keep it smaller, or make it at \
                 run time and leave it out of git",
                sizes.limit
            )),
            _ => {}
        }
    }
    for held in sizes.held.keys().chain(&sizes.generated) {
        if !files.iter().any(|(file, _)| file == held) {
            problems.push(format!(
                "{held}: no longer tracked: take it out of sizes.toml"
            ));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(limit: u64, held: &[(&str, u64)]) -> Sizes {
        Sizes {
            limit,
            held: held.iter().map(|(f, b)| (f.to_string(), *b)).collect(),
            generated: ["made".to_string()].into(),
        }
    }

    fn files(files: &[(&str, u64)]) -> Vec<(String, u64)> {
        files.iter().map(|(f, b)| (f.to_string(), *b)).collect()
    }

    #[test]
    fn a_new_large_file_is_refused_and_a_held_one_may_only_shrink() {
        // "made" is generated: its size is its generator's, never refused.
        let tracked = files(&[("small", 10), ("large", 100), ("held", 80), ("made", 999)]);
        assert_eq!(
            judge(&tracked, &sizes(50, &[("held", 80), ("large", 100)])),
            Vec::<String>::new()
        );
        let new = judge(&tracked, &sizes(50, &[("held", 80)]));
        assert!(
            new[0].starts_with("large: 100 bytes, over the 50 limit"),
            "{new:?}"
        );
        let grown = judge(&tracked, &sizes(50, &[("held", 70), ("large", 100)]));
        assert!(
            grown[0].starts_with("held: 80 bytes, more than the 70"),
            "{grown:?}"
        );
        let shrunk = judge(&tracked, &sizes(50, &[("held", 90), ("large", 100)]));
        assert!(shrunk[0].contains("lower its number"), "{shrunk:?}");
        let within = judge(
            &tracked,
            &sizes(50, &[("held", 80), ("large", 100), ("small", 10)]),
        );
        assert!(
            within[0].starts_with("small: 10 bytes, within"),
            "{within:?}"
        );
        let gone = judge(
            &tracked,
            &sizes(50, &[("held", 80), ("large", 100), ("old", 90)]),
        );
        assert_eq!(gone, ["old: no longer tracked: take it out of sizes.toml"]);
    }
}
