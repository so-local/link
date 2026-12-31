//! A `.env` file's assignments, one parser for reading, replacing and
//! removing them, so what is read as a variable is what goes when it's
//! removed, however many lines its value spans.
//!
//! An assignment is `NAME=value` or `NAME: value`, an `export ` before it
//! allowed. Its name is letters, digits, `_`, `-` and `.`, the last two
//! never first. Its value is as the harnesses' own readers take it:
//!
//! - in quotes (`"`, `'` or a backtick), to the closing quote, across
//!   lines, with only a comment allowed after. A quote that never closes
//!   is its line's alone;
//! - a PEM block, as a private key is, to its END line, quoted or not, less
//!   a comment after it;
//! - else the rest of the line, less a comment.
//!
//! Values are as written: no escape in one is read. A line that's none of
//! these, as the rest of a value wrapped with no quotes, is [`unread`].

use std::ops::Range;

/// The quotes a value may be in.
const QUOTES: [char; 3] = ['"', '\'', '`'];

/// How a PEM block's first and last lines begin.
const PEM_BEGIN: &str = "-----BEGIN ";
const PEM_END: &str = "-----END ";

/// The headers a PEM block may have, which read as assignments.
const PEM_HEADERS: [&str; 7] = [
    "Proc-Type",
    "DEK-Info",
    "Version",
    "Comment",
    "Charset",
    "Hash",
    "MessageID",
];

/// What some editors begin a file with, no part of its first name.
const BYTE_ORDER_MARK: char = '\u{feff}';

/// An assignment of a `.env` file.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry<'a> {
    pub name: &'a str,
    /// Its value, its quotes off.
    pub value: &'a str,
    /// What assigns it: `=`, or the `:` a YAML file has too.
    pub sign: char,
    /// Its whole lines in the file, the last one's newline included.
    lines: Range<usize>,
    /// Where its value ends, its closing quote included.
    ends: usize,
}

/// Each assignment of `text`, in order. Comments, blank lines and lines
/// that assign nothing are no entry, nor is any line of a PEM block.
pub fn entries(text: &str) -> Vec<Entry<'_>> {
    parts(text).filter_map(|(entry, _)| entry).collect()
}

/// The number of each line of `text` that's no assignment, comment or
/// blank line: what a reader of its variables doesn't see.
pub fn unread(text: &str) -> Vec<usize> {
    let number = |at: usize| text[..at].matches('\n').count() + 1;
    parts(text)
        .filter(|(entry, lines)| {
            let line = text[lines.clone()].trim_start();
            entry.is_none() && !line.is_empty() && !line.starts_with('#')
        })
        .flat_map(|(_, lines)| number(lines.start)..=number(lines.end - 1))
        .collect()
}

/// `text` without each assignment `goes` picks, every line of it, and with
/// every other line as it was.
pub fn without(text: &str, goes: impl Fn(&Entry) -> bool) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut at = 0;
    for entry in entries(text).iter().filter(|entry| goes(entry)) {
        kept.push_str(&text[at..entry.lines.start]);
        at = entry.lines.end;
    }
    kept.push_str(&text[at..]);
    kept
}

/// The assignments of `text` alone: no comment, after a value or on its
/// own, which may hold an old secret, and no line that assigns nothing.
pub fn assignments_only(text: &str) -> String {
    entries(text)
        .iter()
        .map(|entry| {
            let lines = &text[entry.lines.clone()];
            let ending = &lines[lines.trim_end_matches(['\r', '\n']).len()..];
            text[entry.lines.start..entry.ends].trim_end().to_string() + ending
        })
        .collect()
}

/// Each part of `text`, in order: an assignment's lines and it, or lines
/// that are none.
fn parts(text: &str) -> impl Iterator<Item = (Option<Entry<'_>>, Range<usize>)> {
    let mut at = text.len() - text.trim_start_matches(BYTE_ORDER_MARK).len();
    let mut above = None;
    std::iter::from_fn(move || {
        let start = at;
        (start < text.len()).then(|| {
            let (entry, end) = read_at(text, start, above);
            at = end;
            above = entry.is_none().then(|| text[start..end].trim());
            (entry, start..end)
        })
    })
}

/// What begins at `start`, a line's first byte: its assignment, if it's
/// one, and where the next begins. `above` is the line before it, when that
/// assigns nothing.
fn read_at<'a>(text: &'a str, start: usize, above: Option<&str>) -> (Option<Entry<'a>>, usize) {
    let line_end = line_end(text, start);
    let line = &text[start..line_end];
    let assigned = assigned(line).filter(|_| !above.is_some_and(|above| ends_wrapped(above, line)));
    let Some((name, sign, value_at)) = assigned else {
        return (None, pem_end(text, start, line_end).unwrap_or(line_end));
    };
    let at = start + value_at;
    // Quoted first: a block in quotes ends where they close.
    let (value, ends, end) = match quoted(text, at, line_end) {
        Some((value, end)) => (value, at + 1 + value.len() + 1, end),
        None => match pem_end(text, start, line_end) {
            Some(end) => {
                let last = text[..end].trim_end().rfind('\n').map_or(at, |n| n + 1);
                let block = &text[at..last + uncommented(text, last..end).len()];
                // One whose quote never closes has it off all the same.
                (block.trim_matches(QUOTES), at + block.len(), end)
            }
            None => {
                let value = uncommented(text, at..line_end);
                (value, at + value.len(), line_end)
            }
        },
    };
    let entry = Entry {
        name,
        value,
        sign,
        lines: start..end,
        ends,
    };
    (Some(entry), end)
}

/// The name `line` assigns, the sign it does so with, and where in it its
/// value begins. The last line of a value in base64 wrapped with no quotes
/// is none, though its padding reads as a sign: no harness's variable is
/// empty and named in lowercase or from a digit, with nothing between its
/// words.
fn assigned(line: &str) -> Option<(&str, char, usize)> {
    let named = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
    let from = line.trim_start();
    let from = from
        .strip_prefix("export")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map(str::trim_start)
        .filter(|rest| rest.starts_with(named))
        .unwrap_or(from);
    let (name, after) = from.split_at(from.find(|c| !named(c)).unwrap_or(from.len()));
    if name.is_empty() || name.starts_with(['-', '.']) {
        return None;
    }
    let (sign, value) = match after.trim_start().strip_prefix('=') {
        Some(value) => ('=', value),
        None => (
            ':',
            after
                .strip_prefix(':')
                .filter(|v| v.starts_with([' ', '\t']))?,
        ),
    };
    let word = !name.contains(['_', '-', '.'])
        && (name.contains(|c: char| c.is_ascii_lowercase())
            || name.starts_with(|c: char| c.is_ascii_digit()));
    let padding = match value.trim() {
        "" => word && sign == '=',
        rest => rest.bytes().all(|b| b == b'='),
    };
    let value = value.trim_start_matches([' ', '\t']);
    (!padding).then(|| (name, sign, line.len() - value.len()))
}

/// Whether `line` is the last of a value in base64 wrapped with no quotes,
/// whose line before is `above`: the alphabet that has `_` and `-` may give
/// it a name's shape (`x_9k=`), so what's above tells. That's a line of
/// base64 alone, with no padding, which ends a value, and no shorter. A
/// name in capitals is a variable's all the same.
fn ends_wrapped(above: &str, line: &str) -> bool {
    let base64 = |text: &str| {
        let sign = |b: u8| b.is_ascii_alphanumeric() || b"+/_-".contains(&b);
        !text.is_empty() && text.bytes().all(sign)
    };
    let line = line.trim();
    line.strip_suffix('=').is_some_and(|end| {
        base64(end)
            && end.contains(|c: char| c.is_ascii_lowercase())
            && base64(above)
            && line.len() <= above.len()
    })
}

/// The value in quotes that begins at `at`, and where the line that closes
/// it ends: none when it isn't in quotes, or they don't close with only a
/// comment after.
fn quoted(text: &str, at: usize, line_end: usize) -> Option<(&str, usize)> {
    let quote = text[at..].chars().next().filter(|c| QUOTES.contains(c))?;
    let inside = at + quote.len_utf8();
    let mut escaped = false;
    for (offset, c) in text[inside..].char_indices() {
        let close = inside + offset;
        if escaped {
            escaped = false;
        } else if c == '\\' && quote == '"' {
            escaped = true;
        } else if c == quote {
            let end = self::line_end(text, close);
            let after = text[close + quote.len_utf8()..end].trim_start();
            if after.is_empty() || after.starts_with('#') {
                return Some((&text[inside..close], end));
            }
            // A quote inside the value's own line. Past it, this one opens
            // another value, and the first never closed.
            if close >= line_end {
                return None;
            }
        }
    }
    None
}

/// Where the last line of the PEM block beginning on the line at `start`
/// ends: none when none does, as in a comment that only names one, or its
/// END is on the same line.
fn pem_end(text: &str, start: usize, line_end: usize) -> Option<usize> {
    let line = &text[start..line_end];
    let begins = line.find(PEM_BEGIN)?;
    if line[begins..].contains(PEM_END) {
        return None;
    }
    let mut at = line_end;
    while at < text.len() {
        let end = self::line_end(text, at);
        let line = &text[at..end];
        if line.contains(PEM_END) {
            return Some(end);
        }
        let variable = assigned(line).is_some_and(|(name, _, value)| {
            !line[value..].trim().is_empty() && !PEM_HEADERS.contains(&name)
        });
        if variable || line.contains(PEM_BEGIN) {
            return None;
        }
        at = end;
    }
    None
}

/// Where the line holding byte `at` ends, its newline included.
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |n| at + n + 1)
}

/// The value with no quotes in `at` of `text`, without the comment after it.
fn uncommented(text: &str, at: Range<usize>) -> &str {
    let value = &text[at.clone()];
    value
        .match_indices('#')
        .find(|(n, _)| text[..at.start + n].ends_with([' ', '\t']))
        .map_or(value, |(n, _)| &value[..n])
        .trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(&str, &str)> {
        entries(text)
            .into_iter()
            .map(|entry| (entry.name, entry.value))
            .collect()
    }

    #[test]
    fn values_are_read_as_written() {
        for (text, value) in [
            ("A=1", "1"),
            (" export  A = 1 \r\n", "1"),
            ("A=", ""),
            ("A=x#y # note", "x#y"),
            ("A= # note", ""),
            ("\u{feff}A=1", "1"),
            ("A: 1", "1"),
            ("A=\"x # y\" # note", "x # y"),
            ("A='x\\'", "x\\"),
            ("A='it's'", "it's"),
            ("A=\"a \\\" b\"", "a \\\" b"),
            ("A=`x\ny`\n", "x\ny"),
            ("A=\"x\r\ny\"\r\n", "x\r\ny"),
            (
                "A=-----BEGIN K-----\\nx\\n-----END K-----",
                "-----BEGIN K-----\\nx\\n-----END K-----",
            ),
            (
                "A=\"-----BEGIN K-----\nx=\n-----END K-----\n",
                "-----BEGIN K-----\nx=\n-----END K-----",
            ),
        ] {
            assert_eq!(read(text), [("A", value)], "{text:?}");
        }
        assert!(read("# A=1\n\n#A=1\nplain\n-a=1\nb c=1\n=1\n").is_empty());
    }

    /// A quote that never closes takes no other variable with it.
    #[test]
    fn an_open_quote_is_its_lines_alone() {
        assert_eq!(
            read("A=\"open\nB=\"two\"\nC='open\nD=4\n"),
            [("A", "\"open"), ("B", "two"), ("C", "'open"), ("D", "4")]
        );
    }

    /// A commented key's body is no variable, though a line of it reads as
    /// one.
    #[test]
    fn no_line_of_a_block_is_a_variable() {
        let text = "#OLD=-----BEGIN K-----\nabc=\n-----END K-----\nA=1\n";
        assert_eq!(read(text), [("A", "1")]);
        assert_eq!(assignments_only(text), "A=1\n");
    }

    #[test]
    fn a_removed_assignment_leaves_every_other_line() {
        let text = "# mine\nA=\"x\nB=2\"\n\nB=3\nstray\nC=4";
        assert_eq!(
            without(text, |e| e.name == "A"),
            "# mine\n\nB=3\nstray\nC=4"
        );
        assert_eq!(
            without(text, |e| e.name == "B"),
            "# mine\nA=\"x\nB=2\"\n\nstray\nC=4"
        );
        assert_eq!(without(text, |_| false), text);
        assert_eq!(assignments_only(text), "A=\"x\nB=2\"\nB=3\nC=4");
    }

    /// A name may hold a dash or a dot, as the harnesses' readers allow,
    /// and never begin with one.
    #[test]
    fn a_name_may_hold_a_dash_or_a_dot() {
        assert_eq!(
            read("MY-KEY=1\nmy.key=2\nexport B-2: 3\n-c=4\n.d=5\nhttps://e=6\n"),
            [("MY-KEY", "1"), ("my.key", "2"), ("B-2", "3")]
        );
    }

    /// A comment that only mentions a block's first line takes no variable
    /// after it, though a later value is a block that ends.
    #[test]
    fn a_comment_naming_a_block_takes_no_variable() {
        let text = "# paste the -----BEGIN K----- block here\nA=1\nB=-----BEGIN K-----\nabc=\n\
                    -----END K-----\nC=3\n";
        assert_eq!(
            read(text),
            [
                ("A", "1"),
                ("B", "-----BEGIN K-----\nabc=\n-----END K-----"),
                ("C", "3")
            ]
        );
        // One with headers is a block all the same.
        let text = "#O=-----BEGIN K-----\nProc-Type: 4,ENCRYPTED\n\nabc=\n-----END K-----\nA=1\n";
        assert_eq!(read(text), [("A", "1")]);
        for header in ["Charset: UTF-8", "Hash: SHA512", "MessageID: a1b2"] {
            let block = format!("-----BEGIN K-----\n{header}\n\nabc=\n-----END K-----");
            let text = format!("A={block}\nB=1\n");
            assert_eq!(read(&text), [("A", &block[..]), ("B", "1")], "{header}");
        }
    }

    /// A comment after a block with no quotes is no part of it, and a `#`
    /// within it is.
    #[test]
    fn a_comment_after_a_block_is_no_part_of_it() {
        let block = "-----BEGIN K-----\nComment: a # b\n\nabc=\n-----END K-----";
        let text = format!("A={block} # was old\nB=1\n");
        assert_eq!(read(&text), [("A", block), ("B", "1")]);
        assert_eq!(assignments_only(&text), format!("A={block}\nB=1\n"));
    }

    /// The end of a value wrapped over lines, its padding read as a sign,
    /// is no variable; an empty variable is one.
    #[test]
    fn the_end_of_a_wrapped_value_is_no_variable() {
        assert_eq!(
            read("A=c2VjcmV0\nbW9yZSBv/g\nZiBpdA==\ndGFpbA=\n7Q=\nEMPTY=\n"),
            [("A", "c2VjcmV0"), ("EMPTY", "")]
        );
        // A name of words is no padding, in lowercase too.
        assert_eq!(read("my_key=\nmy-key=\n"), [("my_key", ""), ("my-key", "")]);
        assert_eq!(unread("my_key=\n"), [0; 0]);
    }

    /// The end of one in base64's other alphabet, which has a name's `_` and
    /// `-`, is told by the line it ends: unread, and as long or longer.
    #[test]
    fn the_end_of_a_wrapped_value_may_have_a_names_signs() {
        let text = "A=c2VjcmV0\nbW9yZS_v-g\nx_9k=\nB=1\n";
        assert_eq!(read(text), [("A", "c2VjcmV0"), ("B", "1")]);
        assert_eq!(unread(text), [2, 3]);
        // After one that ended, words, a shorter line or a comment, it's a
        // variable, and so is one named in capitals.
        for before in ["dGFpbA==", "some stray words", "stray", "# bW9yZS_v-g", ""] {
            assert_eq!(read(&format!("{before}\nmy_key=\n")), [("my_key", "")]);
        }
        assert_eq!(read("bW9yZS_v-g\nMY_KEY=\n"), [("MY_KEY", "")]);
        assert_eq!(read("bW9yZS_v-g\nmy_key=1\n"), [("my_key", "1")]);
    }

    /// Every line no reader sees is numbered: not a comment's, a blank one's
    /// or a value's.
    #[test]
    fn a_line_that_is_no_assignment_is_numbered() {
        let text = "\u{feff}A=1\n# mine\n\nstray words\nB='x\ny'\ndGFpbA==\n-----BEGIN K-----\n\
                    abc=\n-----END K-----\n#-----BEGIN K-----\nabc=\n-----END K-----\nC=1";
        assert_eq!(unread(text), [4, 7, 8, 9, 10]);
        assert_eq!(unread("A=1\n"), [0; 0]);
    }

    /// A copy keeps a value and never the comment after it.
    #[test]
    fn a_kept_assignment_loses_the_comment_after_it() {
        let text = "A=1 # was old\nB=\"x # y\" # was old\r\nC='two\nlines' # was old\nD= # was old";
        assert_eq!(
            assignments_only(text),
            "A=1\nB=\"x # y\"\r\nC='two\nlines'\nD="
        );
    }
}
