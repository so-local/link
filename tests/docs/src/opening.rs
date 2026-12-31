//! The first sentence of each page of the website's outline, read alone:
//! the sections, their pages and those pages' pages. A reader skims the
//! outline by these sentences, so each is bold when more follows it, is
//! one clear idea of moderate length, and says its subject in its own
//! words. The limits are in `opening.toml`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::{Check, Finding, Rule, Scope, Tree, fail};

pub const RULES: &[Rule] = &[Rule {
    id: "opening-sentence",
    scope: Scope::Site,
    fix: "a page of the outline's first three levels opens with one bold sentence when more \
          follows, 40 to 120 characters, with no colon, no format named, no it, they, them or \
          these, and no title or sentence another page uses (`opening.toml`)",
    check: Check::Whole(check),
}];

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Settings {
    depth: usize,
    skip_kinds: Vec<String>,
    shortest: usize,
    longest: usize,
    formats: Vec<String>,
    stand_ins: Vec<String>,
    abbreviations: Vec<String>,
}

fn settings() -> &'static Settings {
    static SETTINGS: OnceLock<Settings> = OnceLock::new();
    SETTINGS.get_or_init(|| toml::from_str(include_str!("../opening.toml")).expect("opening.toml"))
}

/// One page of an outline: how deep it sits, its title there and its file.
#[derive(Debug, PartialEq)]
struct Entry {
    depth: usize,
    title: String,
    path: PathBuf,
}

/// The pages of an outline in its order: each `- [Title](path)` line, two
/// spaces of indent a level, with links to other sites left out.
fn entries(outline: &str, folder: &Path) -> Vec<Entry> {
    outline
        .lines()
        .filter_map(|line| {
            let item = line.trim_start().strip_prefix("- [")?;
            let (title, rest) = item.split_once("](")?;
            let target = rest.split([' ', ')']).next()?;
            if target.starts_with("http") {
                return None;
            }
            Some(Entry {
                depth: (line.len() - line.trim_start().len()) / 2 + 1,
                title: title.to_string(),
                path: folder.join(target.split('#').next()?),
            })
        })
        .collect()
}

/// `path` with its `.` and `..` steps folded, as the tree names a file.
fn folded(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Where each character of `text` sits outside a code span.
fn outside_code(text: &str) -> Vec<(usize, char)> {
    let mut code = false;
    text.char_indices()
        .filter(|(_, c)| {
            if *c == '`' {
                code = !code;
            }
            !code
        })
        .collect()
}

/// `text` cut into sentences, each with its closing mark.
fn sentences(text: &str) -> Vec<&str> {
    let chars = outside_code(text);
    let mut found = Vec::new();
    let mut start = 0;
    for (n, (at, c)) in chars.iter().enumerate() {
        if !matches!(c, '.' | '?' | '!') {
            continue;
        }
        let mut end = at + c.len_utf8();
        let mut next = n + 1;
        while let Some((at, c)) = chars
            .get(next)
            .filter(|(_, c)| matches!(c, ')' | '"' | '*' | '_'))
        {
            end = at + c.len_utf8();
            next += 1;
        }
        let ends = chars.get(next).is_none_or(|(_, c)| c.is_whitespace());
        let word = text[start..end.min(text.len())]
            .rsplit(' ')
            .next()
            .unwrap_or("");
        let abbreviated = settings()
            .abbreviations
            .iter()
            .any(|a| word.eq_ignore_ascii_case(a));
        if ends && !abbreviated && end > start {
            found.push(text[start..end].trim());
            start = end;
        }
    }
    if !text[start..].trim().is_empty() {
        found.push(text[start..].trim());
    }
    found
}

/// The index of the `[` that opens a link, never one inside a code span.
fn open_bracket(text: &str) -> Option<usize> {
    outside_code(text)
        .into_iter()
        .find(|(_, c)| *c == '[')
        .map(|(at, _)| at)
}

/// Markdown as a reader sees it: a link's text without its target and no
/// images, with bold and code kept.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = open_bracket(rest) {
        let image = rest[..open].ends_with('!');
        let Some(close) = rest[open..].find("](").map(|at| open + at) else {
            break;
        };
        let Some(end) = rest[close..].find(')').map(|at| close + at) else {
            break;
        };
        out.push_str(&rest[..if image { open - 1 } else { open }]);
        if !image {
            out.push_str(&rest[open + 1..close]);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// A page's opening paragraph as a reader sees it: after the title and its
/// hook, without HTML, with links as their text.
fn opening(text: &str) -> Option<String> {
    let mut lines: Vec<&str> = Vec::new();
    let mut html = false;
    for line in crate::md::body(text).lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("<div") {
            html = true;
        }
        if html {
            html = !trimmed.contains("</div>");
        } else {
            lines.push(trimmed);
        }
    }
    let start = lines
        .iter()
        .position(|line| line.starts_with("# "))
        .map_or(0, |at| at + 1);
    let mut paragraph: Vec<&str> = Vec::new();
    for line in &lines[start..] {
        let skipped =
            line.is_empty() || *line == "---" || line.starts_with('>') || line.starts_with('<');
        if paragraph.is_empty() && skipped {
            continue;
        }
        let ends = skipped
            || line.starts_with('#')
            || line.starts_with("```")
            || line.starts_with("- ")
            || line.starts_with('|');
        if ends {
            break;
        }
        paragraph.push(line);
    }
    (!paragraph.is_empty()).then(|| plain(&paragraph.join(" ")))
}

/// Each way one first sentence trips a reader. `more` says another
/// sentence follows in its paragraph, and `seen` holds the sentences
/// already read, by the title of the page that held each.
fn problems(
    sentence: &str,
    more: bool,
    title: &str,
    seen: &mut HashMap<String, String>,
) -> Vec<String> {
    let set = settings();
    let bold = sentence.starts_with("**") && sentence.ends_with("**");
    let text = sentence.replace("**", "");
    let mut found = Vec::new();
    if more && !bold {
        found.push("is not bold, and more follows it".to_string());
    }
    if bold && !more {
        found.push("is bold with nothing after it".to_string());
    }
    let length = text.chars().count();
    if length < set.shortest {
        found.push(format!("is {length} characters, under {}", set.shortest));
    }
    if length > set.longest {
        found.push(format!("is {length} characters, over {}", set.longest));
    }
    if text.starts_with('`') {
        found.push("opens with a command".to_string());
    }
    let prose: String = outside_code(&text).into_iter().map(|(_, c)| c).collect();
    if prose.contains(':') {
        found.push("has a colon".to_string());
    }
    let words: Vec<String> = prose
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    for format in &set.formats {
        if words.contains(&format.to_lowercase()) {
            found.push(format!("names {format}"));
        }
    }
    for stand_in in &set.stand_ins {
        if words.contains(stand_in) {
            found.push(format!("says \"{stand_in}\""));
        }
    }
    if let Some(first) = seen.insert(text, title.to_string()) {
        found.push(format!("is the same sentence as {first}'s"));
    }
    found
}

fn check(tree: &Tree) -> Vec<Finding> {
    let set = settings();
    let mut found = Vec::new();
    for site in tree.web() {
        let outline = site.app.join("docs/navigation.md");
        let Some(text) = tree.text(&outline) else {
            continue;
        };
        let folder = outline.parent().unwrap_or(&site.app);
        let mut seen = HashMap::new();
        let mut titles: HashMap<String, String> = HashMap::new();
        let mut parents: Vec<String> = Vec::new();
        let mut left_out: Option<usize> = None;
        for entry in entries(text, folder) {
            parents.truncate(entry.depth - 1);
            let parent = parents.last().cloned().unwrap_or_default();
            parents.push(entry.title.clone());
            if left_out.is_some_and(|at| entry.depth > at) || entry.depth > set.depth {
                continue;
            }
            left_out = None;
            let Some(page) = tree.text(&folded(&entry.path)) else {
                continue;
            };
            let kind = crate::kinds::of(&folded(&entry.path), page).1;
            if entry.depth > 1 && set.skip_kinds.contains(&kind.id) {
                left_out = Some(entry.depth);
                continue;
            }
            let shown = tree.shown(&folded(&entry.path));
            let mut said = Vec::new();
            match opening(page).as_deref().map(sentences) {
                Some(all) if !all.is_empty() => {
                    said = problems(all[0], all.len() > 1, &entry.title, &mut seen);
                }
                _ => said.push("has no opening sentence".to_string()),
            }
            if let Some(other) = titles.insert(entry.title.clone(), parent.clone())
                && other != parent
            {
                said.push(format!("has a title also under {other}"));
            }
            for problem in said {
                found.push(fail(format!("{shown}: the opening sentence {problem}")));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(sentence: &str, more: bool) -> Vec<String> {
        problems(sentence, more, "Page", &mut HashMap::new())
    }

    const GOOD: &str = "**Local Link installs as one small program on your machine.**";

    #[test]
    fn a_bold_sentence_with_more_after_passes() {
        assert!(read(GOOD, true).is_empty());
    }

    #[test]
    fn a_plain_sentence_with_more_after_is_not_bold() {
        let plain = GOOD.replace("**", "");
        assert_eq!(read(&plain, true), ["is not bold, and more follows it"]);
    }

    #[test]
    fn a_bold_sentence_alone_is_flagged() {
        assert_eq!(read(GOOD, false), ["is bold with nothing after it"]);
    }

    #[test]
    fn length_has_a_band() {
        assert_eq!(read("**Too short.**", true), ["is 10 characters, under 40"]);
        let long = format!("**{} sentence.**", "word ".repeat(30));
        assert!(read(&long, true)[0].contains("over 120"));
    }

    #[test]
    fn a_colon_a_format_and_a_stand_in_are_each_flagged() {
        let said = read(
            "**Write TOML: it holds everything a machine needs to run.**",
            true,
        );
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(said.contains(&"names TOML".to_string()));
        assert!(said.contains(&"says \"it\"".to_string()));
    }

    #[test]
    fn code_hides_a_colon_and_a_name() {
        assert!(
            read(
                "**Run `lnk env: toml` to check your machine before work starts.**",
                true
            )
            .is_empty()
        );
    }

    #[test]
    fn a_repeated_sentence_names_the_first_page() {
        let mut seen = HashMap::new();
        problems(GOOD, true, "First", &mut seen);
        assert_eq!(
            problems(GOOD, true, "Second", &mut seen),
            ["is the same sentence as First's"]
        );
    }

    #[test]
    fn the_opening_skips_the_title_and_its_hook() {
        let page = "# Title\n\n> A hook\n\n**One sentence here.** Two.\n\n## Next\n";
        assert_eq!(
            opening(page).as_deref(),
            Some("**One sentence here.** Two.")
        );
    }

    #[test]
    fn a_link_reads_as_its_text() {
        assert_eq!(
            plain("See [the page](a.md) and `[x]`."),
            "See the page and `[x]`."
        );
    }

    #[test]
    fn an_abbreviation_does_not_end_a_sentence() {
        assert_eq!(sentences("Use a tool, e.g. a shell. Then stop.").len(), 2);
    }

    #[test]
    fn the_outline_lists_nested_pages() {
        let outline = "- [A](a.md)\n  - [B](b.md#x)\n- [C](https://x)\n";
        let found = entries(outline, Path::new("d"));
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].depth, 2);
        assert_eq!(found[1].path, Path::new("d/b.md"));
    }
}
