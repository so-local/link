//! Bounded source excerpts with the line where their shown text starts.

use std::collections::HashSet;

/// Choose body text when a heading has more to introduce. Matching uses
/// the caller's normalized terms, so highlighting agrees with retrieval.
pub(crate) fn select(
    body: &str,
    terms: &[String],
    normalize: impl Fn(&str) -> Vec<String>,
) -> (String, usize) {
    let limits = crate::limits::limits();
    let terms: HashSet<&str> = terms.iter().map(String::as_str).collect();
    let matches = |text: &str| {
        !terms.is_empty()
            && normalize(text)
                .iter()
                .any(|term| terms.contains(term.as_str()))
    };
    let lines: Vec<_> = body
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .collect();
    let has_body = lines.iter().any(|(_, line)| !heading(line));
    let eligible = |line: &str| !has_body || !heading(line);
    let first = lines.iter().position(|(_, line)| eligible(line));
    let Some(first) = first else {
        return (String::new(), 1);
    };
    let selected = lines
        .iter()
        .position(|(_, line)| eligible(line) && matches(line))
        .unwrap_or(first);
    let line = lines[selected].0;
    let tokens: Vec<_> = lines[selected..]
        .iter()
        .take_while(|(number, text)| *number == line || !heading(text))
        .flat_map(|(_, text)| text.split_whitespace())
        .collect();
    let matched: Vec<_> = tokens.iter().map(|token| matches(token)).collect();
    let Some(at) = matched.iter().position(|matched| *matched) else {
        let flat = tokens.join(" ");
        let text = match flat.char_indices().nth(limits.excerpt_characters) {
            Some((end, _)) => format!("{}{}", &flat[..end], limits.snippet_ellipsis),
            None => flat,
        };
        return (text, line + 1);
    };
    // Balance context around the first match, using the available
    // budget for earlier text when the end is close.
    let start = at
        .saturating_sub(limits.snippet_words / 2)
        .min(tokens.len().saturating_sub(limits.snippet_words));
    let end = (start + limits.snippet_words).min(tokens.len());
    let shown: Vec<_> = (start..end)
        .map(|n| {
            if matched[n] {
                format!("**{}**", tokens[n])
            } else {
                tokens[n].to_string()
            }
        })
        .collect();
    let before = if start > 0 {
        limits.snippet_ellipsis.as_str()
    } else {
        ""
    };
    let after = if end < tokens.len() {
        limits.snippet_ellipsis.as_str()
    } else {
        ""
    };
    (format!("{before}{}{after}", shown.join(" ")), line + 1)
}

/// The line of `body`, from 1, that holds the most of `terms`, the first of
/// those that tie; none when no line holds half of them, as in a text
/// found by its meaning, where a stray word would name the wrong line.
pub(crate) fn best_line(
    body: &str,
    terms: &[String],
    normalize: impl Fn(&str) -> Vec<String>,
) -> Option<usize> {
    let terms: HashSet<&str> = terms.iter().map(String::as_str).collect();
    let mut best = (0, None);
    for (n, line) in body.lines().enumerate() {
        let held: HashSet<String> = normalize(line)
            .into_iter()
            .filter(|term| terms.contains(term.as_str()))
            .collect();
        if held.len() > best.0 {
            best = (held.len(), Some(n + 1));
        }
    }
    best.1.filter(|_| best.0 * 2 >= terms.len())
}

fn heading(line: &str) -> bool {
    let line = line.trim_start();
    let marks = line.bytes().take_while(|byte| *byte == b'#').count();
    (1..=6).contains(&marks) && line[marks..].chars().next().is_none_or(char::is_whitespace)
}

/// Keep a validated contiguous context window, including later sections.
/// Leading headings do not displace the first body line in its citation.
pub(crate) fn expanded(
    body: &str,
    terms: &[String],
    normalize: impl Fn(&str) -> Vec<String>,
) -> (String, usize) {
    let lines: Vec<_> = body.lines().collect();
    let first = lines
        .iter()
        .position(|line| !line.trim().is_empty() && !heading(line))
        .unwrap_or(0);
    let text = lines[first..].join("\n");
    if terms.is_empty() {
        return (text, first + 1);
    }
    let terms: HashSet<_> = terms.iter().map(String::as_str).collect();
    let mut shown = String::new();
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        if normalize(word)
            .iter()
            .any(|term| terms.contains(term.as_str()))
        {
            shown.push_str(&format!("**{word}**{}", &piece[word.len()..]));
        } else {
            shown.push_str(piece);
        }
    }
    (shown, first + 1)
}

#[cfg(test)]
mod tests {
    use super::best_line;
    use super::select;

    fn words(text: &str) -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    #[test]
    fn long_source_context_starts_on_the_selected_line() {
        let body = format!(
            "{}\nwe renewed the Passport at the office on the corner of Main and Elm \
             after a long wait in line with everyone else\n",
            "nothing here\n".repeat(10)
        );
        let (text, line) = select(&body, &["passport".into()], words);
        assert_eq!(line, 12);
        assert_eq!(
            text,
            format!(
                "we renewed the **Passport** at the office on the corner of Main and Elm after a{}",
                crate::limits::limits().snippet_ellipsis
            )
        );
    }

    #[test]
    fn the_best_line_holds_the_most_searched_words() {
        let body = "the last day\nof the week\nshe bought the last blue lantern\na blue lantern\n";
        let terms = ["last", "blue", "lantern"].map(String::from);
        assert_eq!(best_line(body, &terms, words), Some(3));
        assert_eq!(best_line(body, &["ferry".into()], words), None);
        let astray = ["week", "ferry", "ledger"].map(String::from);
        assert_eq!(best_line(body, &astray, words), None);
    }

    #[test]
    fn fallback_bounds_unicode_without_splitting_a_character() {
        let text = "\u{e9}".repeat(300);
        let (shown, line) = select(&format!("# Heading\n\n{text}\n"), &[], words);
        let limits = crate::limits::limits();
        assert_eq!(line, 3);
        assert_eq!(
            shown,
            format!(
                "{}{}",
                "\u{e9}".repeat(limits.excerpt_characters),
                limits.snippet_ellipsis
            )
        );
        assert!(select("", &[], words).0.is_empty());
    }
}
