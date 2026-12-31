//! The guard on an error's causes dropped: outside tests, an error that
//! carries a chain (an `anyhow::Error`, or a `Within`) is never shown by
//! its `Display` alone, which prints the top line and drops every cause,
//! and a refusal's name is never shown without its message. A scan of
//! text can't see a type, so it counts each file's sites, and
//! `chain-dropped.toml`, beside `thrown-away.toml`, lists the files that
//! had sites when the rule came in, with how many, the same way: a count
//! above its entry fails, one below fails until the entry is lowered, so
//! the list only shrinks.
//!
//! # What counts
//!
//! A name is *chained* where the text binds it as one of:
//!
//! - a parameter or binding typed `anyhow::Error` (or `Error` where the
//!   file brings `anyhow::Error` in) or `Within`;
//! - `Err(name)` of a `match`, `if let` or `let ... else` whose scrutinee
//!   names `anyhow`, `.context(`, `.with_context(`, `Within` or a function
//!   this file declares as returning an `anyhow::Result`;
//! - a closure parameter of `.map_err`, `.or_else`, `.unwrap_or_else` or
//!   `.inspect_err` on a statement that does the same;
//! - `let name = anyhow!(..)`.
//!
//! It stays chained to the end of its block or until the name is bound
//! again as anything else. A site is a chained `name.to_string()`, a
//! `{name}` in a format string, or `name` as the argument of a `{}`.
//!
//! The second shape is a `.error.name.word()` with no `.message` within
//! three lines of it, or `.status(` on its line.
//!
//! # Limits
//!
//! The scan sees only what one file says. An error whose type another file
//! gives (a `let r = other::run();` matched later, a field, a returned
//! `Result` of a function from elsewhere) is not chained here, so a leaf
//! error is never named wrongly but a chained one can go unseen: the
//! rule narrows the harm, and `{err:#}` is the habit it teaches.

use std::collections::{BTreeMap, BTreeSet};

use crate::output::code_lines;
use crate::thrown_away::{Kind, compare};
use crate::{Check, Finding, Rule, Scope, Tree};

pub const RULES: &[Rule] = &[Rule {
    id: "chain-dropped",
    scope: Scope::Every,
    fix: "an error's causes are never dropped: say a chained error (an `anyhow::Error`, a \
          `Within`) with `{err:#}` or carry it as a source, never `err.to_string()` or \
          `{err}`, and a refusal's name with its message; chain-dropped.toml lists today's \
          files, each count lowered as it drops, never raised",
    check: Check::Whole(chain_dropped),
}];

fn chain_dropped(tree: &Tree) -> Vec<Finding> {
    compare(
        tree,
        &tree.large.chain_dropped,
        "chain-dropped.toml",
        "dropping an error's causes",
        |kind, text| match kind {
            Kind::Rust => sites(text),
            Kind::Shell => 0,
        },
    )
}

/// How many sites drop an error's causes in Rust `text`, outside its
/// tests and comments.
pub fn sites(text: &str) -> usize {
    found(text).len()
}

/// The code lines of each site in Rust `text`, one entry per site.
pub fn found(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    code_lines(text, |line| lines.push(line.code));
    let mut found = chained_displays(&lines);
    found.extend(names_without_messages(&lines));
    found
}

/// The text a scrutinee, a receiver or a signature says that marks its
/// error as chained.
fn hints(text: &str, anyhow_fns: &BTreeSet<String>) -> bool {
    ["anyhow", ".context(", ".with_context(", "Within"]
        .iter()
        .any(|h| text.contains(h))
        || anyhow_fns.iter().any(|name| calls(text, name))
}

/// What `text` says after its last `?`: a `?` unwraps a result, so what
/// came before it says nothing of the error that comes after.
fn after_question(text: &str) -> &str {
    text.rsplit_once('?').map_or(text, |(_, after)| after)
}

/// Whether `text` calls `name(`, as itself and not the end of another name.
fn calls(text: &str, name: &str) -> bool {
    let call = format!("{name}(");
    text.match_indices(&call).any(|(i, _)| {
        let before = &text[..i];
        // This file's own: bare, `Self::name(` or `self.name(`; a method
        // or a path of another type is another function.
        !before.ends_with(is_ident)
            && (!before.ends_with(['.', ':'])
                || before.ends_with("Self::")
                || before.ends_with("self."))
    })
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The functions this file declares returning an `anyhow::Result` or
/// `anyhow::Error`, or a one-argument `Result` where `anyhow::Result` is
/// brought in.
fn anyhow_fns(lines: &[String], bare_result: bool) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(at) = line.find("fn ") else {
            continue;
        };
        if line[..at].ends_with(is_ident) {
            continue;
        }
        let name: String = line[at + 3..]
            .chars()
            .take_while(|c| is_ident(*c))
            .collect();
        if name.is_empty() {
            continue;
        }
        // The signature: up to the line that opens its body or ends it.
        let mut signature = String::new();
        for line in &lines[i..lines.len().min(i + 12)] {
            signature.push_str(line);
            signature.push(' ');
            if line.contains('{') || line.trim_end().ends_with(';') {
                break;
            }
        }
        let Some((_, returned)) = signature.split_once("->") else {
            continue;
        };
        let one_argument = returned
            .trim_start()
            .strip_prefix("Result<")
            .is_some_and(|rest| {
                let mut depth = 1;
                for c in rest.chars() {
                    match c {
                        '<' | '(' | '[' => depth += 1,
                        '>' | ')' | ']' => depth -= 1,
                        ',' if depth == 1 => return false,
                        _ => {}
                    }
                    if depth == 0 {
                        break;
                    }
                }
                true
            });
        if returned.contains("anyhow::Result")
            || returned.contains("anyhow::Error")
            || (bare_result && one_argument)
        {
            found.insert(name);
        }
    }
    // A `let name = |..|` closure is no function of that name.
    for line in lines {
        if let Some((_, rest)) = line.split_once("let ") {
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let name: String = rest.chars().take_while(|c| is_ident(*c)).collect();
            let value = rest[name.len()..]
                .split_once('=')
                .map_or("", |(_, v)| v.trim_start());
            if value.starts_with(['|']) || value.starts_with("move |") || value.starts_with("||") {
                found.remove(&name);
            }
        }
    }
    found
}

/// Whether the file brings `item` in from `anyhow` by name.
fn brings_in(lines: &[String], item: &str) -> bool {
    let mut uses = String::new();
    let mut open = false;
    for line in lines {
        if line.trim_start().starts_with("use anyhow") || open {
            open = !line.contains(';');
            uses.push_str(line);
            uses.push(' ');
        }
    }
    let words = |text: &str| -> BTreeSet<String> {
        text.split(|c: char| !is_ident(c))
            .map(str::to_owned)
            .collect()
    };
    words(&uses).contains(item)
}

/// How a name is bound on a line: the name, whether it is chained from
/// there, and the character it ends at.
type Binding = (String, bool);

/// The name `text` ends with, if it ends with one.
fn name_before(text: &str) -> Option<&str> {
    let text = text.trim_end();
    let start = text.rfind(|c: char| !is_ident(c)).map_or(0, |i| i + 1);
    let name = &text[start..];
    (!name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit())).then_some(name)
}

/// The names `code` binds, each with whether it is chained there.
fn bindings(
    code: &str,
    receiver: &str,
    scrutinee: &str,
    anyhow_fns: &BTreeSet<String>,
    bare_error: bool,
) -> Vec<Binding> {
    let mut found: Vec<Binding> = Vec::new();
    let chars: Vec<(usize, char)> = code.char_indices().collect();
    // A typed name: `name: anyhow::Error`, `name: &Within`.
    for (k, (i, c)) in chars.iter().enumerate() {
        let prev = k.checked_sub(1).map(|p| chars[p].1);
        let next = chars.get(k + 1).map(|n| n.1);
        if *c != ':' || prev == Some(':') || next == Some(':') {
            continue;
        }
        let Some(name) = name_before(&code[..*i]) else {
            continue;
        };
        let mut ty = code[i + 1..].trim_start();
        ty = ty.strip_prefix('&').unwrap_or(ty).trim_start();
        if ty.starts_with('\'') {
            ty = ty.split_once(' ').map_or("", |(_, rest)| rest);
        }
        ty = ty.strip_prefix("mut ").unwrap_or(ty);
        let named = |t: &str| {
            ty.strip_prefix(t)
                .is_some_and(|rest| !rest.starts_with(is_ident))
        };
        let chained = named("anyhow::Error")
            || named("Within")
            || named("link_format::trace::Within")
            || (bare_error && named("Error"));
        found.push((name.to_owned(), chained));
    }
    // `Err(name)` and its kin.
    for (marker, chains) in [("Err(", true), ("Ok(", false), ("Some(", false)] {
        for (i, _) in code.match_indices(marker) {
            if code[..i].ends_with(is_ident) {
                continue;
            }
            let inner = &code[i + marker.len()..];
            let inner = inner
                .strip_prefix("ref ")
                .or_else(|| inner.strip_prefix("mut "))
                .unwrap_or(inner);
            let name: String = inner.chars().take_while(|c| is_ident(*c)).collect();
            if name.is_empty() || !inner[name.len()..].starts_with(')') {
                continue;
            }
            found.push((name, chains && hints(after_question(scrutinee), anyhow_fns)));
        }
    }
    // `let name`, `let mut name`, `for name in`.
    for marker in ["let ", "for "] {
        for (i, _) in code.match_indices(marker) {
            if code[..i].ends_with(is_ident) {
                continue;
            }
            let rest = &code[i + marker.len()..];
            let rest = rest.strip_prefix("mut ").unwrap_or(rest);
            let name: String = rest.chars().take_while(|c| is_ident(*c)).collect();
            if name.is_empty() {
                continue;
            }
            let value = rest[name.len()..]
                .split_once('=')
                .map_or("", |(_, value)| value.trim_start());
            let chained = marker == "let "
                && (value.starts_with("anyhow!") || value.starts_with("anyhow::anyhow!"));
            found.push((name, chained));
        }
    }
    // A closure handed an error: `.map_err(|name| ..)`.
    for method in [
        ".map_err(",
        ".or_else(",
        ".unwrap_or_else(",
        ".inspect_err(",
    ] {
        for (i, _) in code.match_indices(method) {
            let rest = code[i + method.len()..].trim_start();
            let rest = rest.strip_prefix("move ").unwrap_or(rest);
            let Some(params) = rest.strip_prefix('|') else {
                continue;
            };
            let Some((params, _)) = params.split_once('|') else {
                continue;
            };
            let (name, ty) = params.split_once(':').unwrap_or((params, ""));
            let name = name.trim();
            if name.is_empty() || !name.chars().all(is_ident) {
                continue;
            }
            // A line carrying on a chain (`.map_err(` under a call) has the
            // statement before it as its receiver; any other has its own.
            let before = &code[..i];
            let text = match before.trim_start().starts_with('.') || before.trim().is_empty() {
                true => format!("{receiver} {before}"),
                false => before.to_owned(),
            };
            let typed = ty.contains("anyhow::Error") || ty.contains("Within");
            found.push((
                name.to_owned(),
                typed || hints(after_question(&text), anyhow_fns),
            ));
        }
    }
    found
}

/// How many times `name` is an argument of the macro call whose format
/// string, on this line, has a `{}`.
fn holed_arguments(code: &str, name: &str) -> usize {
    let mut n = 0;
    let mut from = 0;
    while let Some(open) = code[from..].find('"').map(|i| from + i) {
        let Some(close) = code[open + 1..].find('"').map(|i| open + 1 + i) else {
            break;
        };
        from = close + 1;
        if !code[open..close].contains("{}") {
            continue;
        }
        // The arguments after it, to the call's closing parenthesis.
        let mut depth = 0i32;
        let mut argument = String::new();
        let mut arguments = Vec::new();
        for c in code[close + 1..].chars() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth == 0 => break,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => {
                    arguments.push(std::mem::take(&mut argument));
                    continue;
                }
                _ => {}
            }
            argument.push(c);
        }
        arguments.push(argument);
        n += arguments
            .iter()
            .filter(|a| a.trim().trim_start_matches('&').trim() == name)
            .count();
    }
    n
}

/// How many times `code` says the chained `name` by its `Display`.
fn displays(code: &str, name: &str) -> usize {
    let mut n = code.matches(&format!("{name}.to_string()")).count()
        // `to_string` of a field or longer name is another value.
        - code
            .match_indices(&format!("{name}.to_string()"))
            .filter(|(i, _)| code[..*i].ends_with(|c: char| is_ident(c) || c == '.'))
            .count();
    n += code.matches(&format!("{{{name}}}")).count();
    n += holed_arguments(code, name);
    n
}

/// Each chained name's `Display`, counted line by line.
fn chained_displays(lines: &[String]) -> Vec<String> {
    let bare_error = brings_in(lines, "Error");
    let bare_result = brings_in(lines, "Result");
    let fns = anyhow_fns(lines, bare_result);
    let mut n = Vec::new();
    // Chained names in scope, with the depth and line they were bound at.
    let mut chained: BTreeMap<String, (i64, usize)> = BTreeMap::new();
    let mut depth = 0i64;
    // The statement so far, from the line before.
    let mut statement = String::new();
    // The `match`, `if let` and `while let` open, each with the depth its
    // line starts at and its scrutinee: what's between its keyword and the
    // line that opens its body.
    let mut scrutinees: Vec<(i64, String)> = Vec::new();
    let mut scrutinee_open = false;
    for (index, code) in lines.iter().enumerate() {
        let leading = code.trim_start().chars().take_while(|c| *c == '}').count() as i64;
        let opened = depth - leading;
        let keyword = ["match ", "if let ", "while let ", "let Err("]
            .iter()
            .filter_map(|k| code.find(k).filter(|i| !code[..*i].ends_with(is_ident)))
            .min();
        let head = |text: &str| text.split('{').next().unwrap_or_default().to_owned();
        if let Some(at) = keyword {
            scrutinees.retain(|(d, _)| *d < opened);
            scrutinees.push((opened, head(&code[at..])));
            scrutinee_open = !code.contains('{');
        } else if scrutinee_open && let Some((_, text)) = scrutinees.last_mut() {
            text.push(' ');
            text.push_str(&head(code));
            scrutinee_open = !code.contains('{');
        }
        // An arm's scrutinee is the one a level out; a keyword line's, its own.
        let scrutinee = match keyword {
            Some(_) => scrutinees.last(),
            None => scrutinees.iter().rev().find(|(d, _)| *d == opened - 1),
        }
        .map_or("", |(_, text)| text.as_str());
        for (name, chains) in bindings(code, &statement, scrutinee, &fns, bare_error) {
            chained.remove(&name);
            if chains {
                chained.insert(name, (opened, index));
            }
        }
        for name in chained.keys() {
            n.extend(std::iter::repeat_n(
                code.trim().to_owned(),
                displays(code, name),
            ));
        }
        depth += braces(code);
        let closes = code.contains('}');
        chained.retain(|_, (bound, at)| {
            !(depth < *bound || (depth == *bound && closes && *at != index))
        });
        // The statement continues until a `;`, `{` or `}`.
        statement.push(' ');
        statement.push_str(code);
        if let Some(end) = statement.rfind([';', '{', '}']) {
            statement = statement[end + 1..].to_owned();
        }
    }
    n
}

fn braces(line: &str) -> i64 {
    line.matches('{').count() as i64 - line.matches('}').count() as i64
}

/// Each refusal's name said with no message near it.
fn names_without_messages(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .enumerate()
        .filter(|(i, line)| {
            line.contains("error.name.word()") && !line.contains(".status(") && {
                let near = &lines[i.saturating_sub(3)..lines.len().min(i + 4)];
                !near.iter().any(|l| l.contains(".message"))
            }
        })
        .map(|(_, line)| line.trim().to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(text: &str) -> usize {
        sites(text)
    }

    #[test]
    fn a_typed_anyhow_error_shown_whole_is_a_site() {
        let text = concat!(
            "fn failed(what: &str, err: anyhow::Error) -> String {\n",
            "    format!(\"{what}: {err}\")\n",
            "}\n",
            "fn again(err: &anyhow::Error) -> String { err.to_string() }\n",
            "fn said(err: &anyhow::Error) -> String { format!(\"{err:#}\") }\n",
            "fn leaf(err: &std::io::Error) -> String { err.to_string() }\n",
        );
        assert_eq!(count(text), 2);
    }

    #[test]
    fn an_err_arm_of_an_anyhow_call_is_a_site_and_a_leaf_is_not() {
        let text = concat!(
            "use anyhow::Result;\n",
            "fn run() -> Result<()> { Ok(()) }\n",
            "fn main() {\n",
            "    match run() {\n",
            "        Err(err) => eprintln!(\"{err}\"),\n",
            "        Ok(()) => {}\n",
            "    }\n",
            "    match std::fs::read(\"x\") {\n",
            "        Err(err) => eprintln!(\"{err}\"),\n",
            "        Ok(_) => {}\n",
            "    }\n",
            "    if let Err(why) = work().context(\"x\") { say(why.to_string()); }\n",
            "}\n",
        );
        assert_eq!(count(text), 2);
    }

    #[test]
    fn a_map_err_on_a_chained_statement_is_a_site() {
        let text = concat!(
            "fn main() {\n",
            "    let a = read().context(\"reading\").map_err(|e| e.to_string());\n",
            "    let b = std::fs::read(\"x\").map_err(|e| e.to_string());\n",
            "    let c = read().with_context(|| \"x\").map_err(|e| format!(\"x: {}\", e));\n",
            "}\n",
        );
        assert_eq!(count(text), 2);
    }

    #[test]
    fn a_name_bound_again_or_out_of_its_block_is_not_chained() {
        let text = concat!(
            "fn main() {\n",
            "    {\n",
            "        let err = anyhow::anyhow!(\"x\");\n",
            "        log(err.to_string());\n",
            "    }\n",
            "    let err = std::io::Error::other(\"y\");\n",
            "    log(err.to_string());\n",
            "}\n",
            "fn other(err: anyhow::Error) {}\n",
            "fn after(err: std::io::Error) { log(err.to_string()); }\n",
        );
        assert_eq!(count(text), 1);
    }

    #[test]
    fn a_refusals_name_without_its_message_is_a_site() {
        let text = concat!(
            "fn a(failed: Failed) { bail!(\"refused ({})\", failed.error.name.word()); }\n",
            "fn b(failed: Failed) {\n",
            "    bail!(\n",
            "        \"{}: {}\",\n",
            "        failed.error.name.word(),\n",
            "        failed.error.message\n",
            "    );\n",
            "}\n",
            "fn c(error: Error) -> u16 { t.status(error.name.word()) }\n",
        );
        assert_eq!(count(text), 1);
    }

    #[test]
    fn tests_and_comments_are_not_sites() {
        let text = concat!(
            "// err.to_string()\n",
            "fn f(err: anyhow::Error) {}\n",
            "#[cfg(test)]\n",
            "mod tests {\n",
            "    fn t(err: anyhow::Error) { say(err.to_string()); }\n",
            "}\n",
        );
        assert_eq!(count(text), 0);
    }
}
