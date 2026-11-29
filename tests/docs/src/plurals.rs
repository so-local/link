//! A plural page, one that describes the kinds of a thing, such as Tools
//! or Harnesses, links the page of each of its kinds in a list right
//! under its opening paragraph, so a reader sees every kind before
//! reading about any. `plurals.toml` names each plural page and the
//! patterns its kinds' pages match, so a new kind's page fails the check
//! until its plural page lists it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::{Check, Finding, Rule, Scope, Tree, fail};

pub const RULES: &[Rule] = &[Rule {
    id: "plural-lists",
    scope: Scope::Site,
    fix: "a plural page links each of its kinds' pages in a list right under its opening \
          paragraph: add the missing links there, drop the ones `plurals.toml` doesn't match, \
          and name a new plural page and its kinds' patterns in `plurals.toml`",
    check: Check::Whole(check),
}];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plurals {
    plural: Vec<Plural>,
}

/// One plural page and the patterns its kinds' pages match.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plural {
    /// The plural page, from the workspace's root.
    page: String,
    /// The patterns of its kinds' pages, from the workspace's root.
    kinds: Vec<String>,
}

fn plurals() -> &'static [Plural] {
    static PLURALS: OnceLock<Vec<Plural>> = OnceLock::new();
    PLURALS.get_or_init(|| {
        let plurals: Plurals =
            toml::from_str(include_str!("../plurals.toml")).expect("plurals.toml");
        plurals.plural
    })
}

fn check(tree: &Tree) -> Vec<Finding> {
    let mut found = Vec::new();
    for plural in plurals() {
        let page = tree.root.join(&plural.page);
        let Some(text) = tree.text(&page) else {
            found.push(fail(format!(
                "plurals.toml: {} is no page here",
                plural.page
            )));
            continue;
        };
        let mut kinds = BTreeSet::new();
        for pattern in &plural.kinds {
            let matched: Vec<&PathBuf> = tree
                .files
                .keys()
                .filter(|path| **path != page && matches(&tree.root, path, pattern))
                .collect();
            if matched.is_empty() {
                found.push(fail(format!(
                    "plurals.toml: {pattern}, a kind of {}, matches no page",
                    plural.page
                )));
            }
            kinds.extend(matched.into_iter().cloned());
        }
        let listed = opening_list(&page, text);
        if listed.is_empty() {
            found.push(fail(format!(
                "{}: no list of its kinds right under its opening paragraph",
                plural.page
            )));
            continue;
        }
        for missing in kinds.difference(&listed) {
            found.push(fail(format!(
                "{}: its opening list doesn't link {}",
                plural.page,
                tree.shown(missing)
            )));
        }
        for extra in listed.difference(&kinds) {
            found.push(fail(format!(
                "{}: its opening list links {}, which no kind's pattern matches",
                plural.page,
                tree.shown(extra)
            )));
        }
    }
    found
}

/// The pages the list right under a page's opening paragraph links: past
/// the title, the hook and the paragraph, the run of list items that
/// each open with a link.
fn opening_list(page: &Path, text: &str) -> BTreeSet<PathBuf> {
    let (prose, _) = crate::md::split(text);
    let mut lines = prose
        .into_iter()
        .skip_while(|line| !line.starts_with("# "))
        .skip(1)
        .skip_while(|line| line.trim().is_empty() || line.starts_with('>'))
        .skip_while(|line| !line.trim().is_empty())
        .skip_while(|line| line.trim().is_empty());
    let mut listed = BTreeSet::new();
    while let Some((_, target)) = lines.next().and_then(crate::list_titles::item_link) {
        if let Some(linked) = crate::list_titles::page(page, target) {
            listed.insert(linked);
        }
    }
    listed
}

/// Whether `path`, below `root`, matches `pattern`: the same number of
/// parts, each the same, or holding the text around the pattern's `*`.
fn matches(root: &Path, path: &Path, pattern: &str) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let parts: Vec<_> = relative.iter().filter_map(|part| part.to_str()).collect();
    let wanted: Vec<_> = pattern.split('/').collect();
    parts.len() == wanted.len()
        && parts
            .iter()
            .zip(&wanted)
            .all(|(part, want)| match want.split_once('*') {
                Some((head, tail)) => {
                    part.len() >= head.len() + tail.len()
                        && part.starts_with(head)
                        && part.ends_with(tail)
                }
                None => part == want,
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_stands_for_part_of_one_name() {
        let root = Path::new("/w");
        let tool = Path::new("/w/tools/file-tool/docs/file/README.md");
        assert!(matches(root, tool, "tools/*/docs/*/README.md"));
        assert!(matches(root, tool, "tools/*-tool/docs/file/*.md"));
        assert!(!matches(root, tool, "tools/*/README.md"));
        assert!(!matches(root, tool, "tools/*/docs/*/more/README.md"));
        assert!(!matches(
            root,
            Path::new("/w/tools/x/docs/y/a.md"),
            "tools/*/docs/*/*-b.md"
        ));
    }

    #[test]
    fn the_opening_list_is_the_one_right_under_the_paragraph() {
        let page = Path::new("/w/docs/README.md");
        let text = "# Tools\n\n> Hook\n\nTools do things.\nAll of them.\n\n\
                    - [File](file.md)\n- **[Run](run/README.md)**\n\n## More\n\n- [Late](late.md)\n";
        let listed = opening_list(page, text);
        let want: BTreeSet<PathBuf> = ["/w/docs/file.md", "/w/docs/run/README.md"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(listed, want);
        assert!(
            opening_list(
                page,
                "# Tools\n\nTools do things.\n\n## Work\n\n- [File](file.md)\n"
            )
            .is_empty()
        );
    }
}
