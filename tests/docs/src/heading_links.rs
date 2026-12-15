//! A heading is a link whole or not at all, and a Docs list opens pages.
//! A link that covers part of a heading reads as two things, a symbol
//! in a heading reads as a third, and a Docs list entry that scrolls the
//! same page up beside entries that open another page breaks the list.

use std::path::Path;

use crate::{Check, Finding, Rule, Scope, Tree};

pub const RULES: &[Rule] = &[Rule {
    id: "heading-links",
    scope: Scope::Every,
    fix: "link a heading whole or not at all, keep symbols out of headings, and list only \
          nested pages in a Docs block, never a heading of the same page",
    check: Check::Each(check),
}];

/// The punctuation outside ASCII a heading may hold: curly quotes, the
/// ellipsis, and the en and em dashes.
const PUNCTUATION: &[char] = &[
    '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2026}', '\u{2013}', '\u{2014}',
];

/// Whether a heading holds a symbol: a character outside ASCII that is no
/// letter, no number and no basic punctuation, such as a chevron, an arrow
/// or an emoji.
fn has_symbol(heading: &str) -> bool {
    heading
        .chars()
        .any(|c| !c.is_ascii() && !c.is_alphanumeric() && !PUNCTUATION.contains(&c))
}

fn check(tree: &Tree, path: &Path, text: &str) -> Vec<Finding> {
    if path.extension().is_none_or(|e| e != "md") || tree.is_data(path) {
        return Vec::new();
    }
    let (prose, _) = crate::md::split(text);
    let mut found = Vec::new();
    let mut docs = false;
    for line in prose {
        let marker = line.trim();
        if marker.starts_with("<!-- docs-tree:") {
            docs = marker.ends_with(":start -->");
            continue;
        }
        if docs && is_anchor_item(marker) {
            found.push(crate::fail(format!(
                "{}: a Docs list links a heading of its own page: {marker}",
                tree.shown(path)
            )));
        }
        if !line.starts_with('#') {
            continue;
        }
        let heading = without_code(line.trim_start_matches('#').trim());
        let heading = heading.as_str();
        if has_symbol(heading) {
            found.push(crate::fail(format!(
                "{}: a heading holds a symbol that is no letter or number: {heading}",
                tree.shown(path)
            )));
        }
        if partly_linked(heading) {
            found.push(crate::fail(format!(
                "{}: a heading links only part of itself: {heading}",
                tree.shown(path)
            )));
        }
    }
    found
}

/// A list item whose link opens a heading of the same page.
fn is_anchor_item(line: &str) -> bool {
    let rest = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
    rest.and_then(|r| r.strip_prefix("**").or(Some(r)))
        .and_then(|r| r.strip_prefix('['))
        .and_then(|r| r.split_once("](#"))
        .is_some()
}

/// Whether a heading holds a link that isn't all of it.
fn partly_linked(heading: &str) -> bool {
    let Some(start) = heading.find('[') else {
        return false;
    };
    let Some(mid) = heading[start..].find("](") else {
        return false;
    };
    let Some(end) = heading[start + mid..].find(')') else {
        return false;
    };
    let whole = start == 0 && start + mid + end + 1 == heading.len();
    !whole
}

/// A heading with its code spans taken out, since code may hold anything.
fn without_code(heading: &str) -> String {
    heading
        .split('`')
        .enumerate()
        .filter(|(i, _)| i % 2 == 0)
        .map(|(_, part)| part)
        .collect()
}
