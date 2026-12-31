//! What a call on a part would do, in words for whoever is asked to allow
//! it: a part's number says nothing to them. The page names its parts, so
//! its name is quoted, shortened and escaped.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::tab::{Page, gone};

/// The calls it puts in words: those that act on a part by its number.
pub(crate) const CALLS: &[&str] = &["click", "type", "select"];

/// What a call would do, and what names exactly that.
#[derive(Debug, PartialEq)]
pub struct Described {
    pub words: String,
    pub asked: String,
    /// What the part is and the page's whole name for it.
    pub(crate) part: String,
}

impl Described {
    /// Refuses what isn't what was `asked` about.
    pub(crate) fn is_asked(&self, asked: &str) -> Result<()> {
        ensure!(
            self.asked == asked,
            "the page changed since your owner was asked, so nothing was done: 'read' it again, \
             then ask for what it shows now"
        );
        Ok(())
    }
}

impl Page<'_> {
    /// What `call` would do to part `n`, pressing Enter after with
    /// `submit`.
    pub(crate) fn described(&mut self, call: &str, n: u64, submit: bool) -> Result<Described> {
        let part = self.evaluate(&format!("({})({n})", include_str!("described.js").trim()))?;
        let field = |name: &str| part[name].as_str();
        let (Some(kind), Some(name), Some(url), Some(same)) =
            (field("kind"), field("name"), field("url"), field("same"))
        else {
            bail!("{}", gone(n));
        };
        let does = match call {
            "click" => "click",
            "type" => "type into",
            "select" => "choose in",
            _ => bail!("{call} isn't put in words"),
        };
        let enter = if submit { ", then press Enter" } else { "" };
        let words = format!(
            "On {}, {does} the {kind} {}{enter}.",
            whose(url),
            called(name)
        );
        let asked = json!([words, same]).to_string();
        Ok(Described {
            words,
            asked,
            part: format!("{kind} \"{name}\""),
        })
    }
}

/// The site of the page at `url`, whole, since a name cut short could pass
/// for another's; for one with no site, only what kind of address it has,
/// the rest being the page's to choose.
fn whose(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(url) if url.origin().is_tuple() => url.origin().ascii_serialization(),
        Ok(url) => format!("a page with no site ({}:)", url.scheme()),
        Err(_) => "a page with no address".into(),
    }
}

/// Characters that look like the quote a name is in, or like the backslash
/// that escapes one, and ones that do in a row, two apostrophes as one quote.
const QUOTES: &[char] = &[
    '\u{ab}',
    '\u{bb}',
    '\u{2ba}',
    '\u{2dd}',
    '\u{2ee}',
    '\u{2f5}',
    '\u{2f6}',
    '\u{5f4}',
    '\u{201c}',
    '\u{201d}',
    '\u{201e}',
    '\u{201f}',
    '\u{2033}',
    '\u{2034}',
    '\u{2036}',
    '\u{2037}',
    '\u{2057}',
    '\u{275d}',
    '\u{275e}',
    '\u{2760}',
    '\u{2e42}',
    '\u{3003}',
    '\u{301d}',
    '\u{301e}',
    '\u{301f}',
    '\u{ff02}',
    '\u{1f676}',
    '\u{1f677}',
    '\u{1f678}',
];
const APOSTROPHES: &[char] = &[
    '\'', '`', '\u{b4}', '\u{2b9}', '\u{2bb}', '\u{2bc}', '\u{2bd}', '\u{2be}', '\u{2bf}',
    '\u{2c8}', '\u{2ca}', '\u{2cb}', '\u{2f4}', '\u{55a}', '\u{5f3}', '\u{2018}', '\u{2019}',
    '\u{201a}', '\u{201b}', '\u{2032}', '\u{2035}', '\u{275b}', '\u{275c}', '\u{ff07}', '\u{ff40}',
];
const BACKSLASHES: &[char] = &['\u{2216}', '\u{29f5}', '\u{29f9}', '\u{fe68}', '\u{ff3c}'];

/// `name`, a page's word for a part, quoted and said to be the page's: at
/// most `asked_name_chars` of it, nothing in it ending the quote or hiding.
fn called(name: &str) -> String {
    let most = crate::settings::get().asked_name_chars;
    let name = link_format::clean(name);
    if name.trim().is_empty() {
        return "the page gives no name".into();
    }
    let mut short: String = name.chars().take(most).collect();
    if short.len() < name.len() {
        short.push('…');
    }
    let short = plain(&short);
    let short = short.replace('\\', "\\\\").replace('"', "\\\"");
    format!("the page calls \"{short}\"")
}

/// `text` with each look-alike of a quote or a backslash as the plain one.
fn plain(text: &str) -> String {
    let text = text.replace(QUOTES, "\"").replace(BACKSLASHES, "\\");
    let mut said = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find(APOSTROPHES) {
        let (before, from) = rest.split_at(at);
        let after = from.trim_start_matches(APOSTROPHES);
        let run = &from[..from.len() - after.len()];
        said.push_str(before);
        said.push_str(if run.chars().count() > 1 { "\"" } else { run });
        rest = after;
    }
    said + rest
}

/// The part and whether Enter follows, as `arguments` of `call` say.
pub(crate) fn asked_of(call: &str, arguments: &Value) -> Result<(u64, bool)> {
    let part = arguments["part"].as_u64().context("it needs 'part'")?;
    Ok((part, call == "type" && arguments["submit"] == true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page can't end its name's quote, hide in it, start a line, or make
    /// it long.
    #[test]
    fn a_parts_name_stays_in_its_quotes() {
        assert_eq!(
            called("Delete account"),
            "the page calls \"Delete account\""
        );
        assert_eq!(called(" \u{200b}"), "the page gives no name");
        let forged = called("Read\" on\nhttps://a.test \\\u{202e}");
        assert_eq!(forged, "the page calls \"Read\\\" onhttps://a.test \\\\\"");
        let curly = called("Read\u{201d} on \u{ff02}x\u{2033} \u{ff3c}");
        assert_eq!(curly, "the page calls \"Read\\\" on \\\"x\\\" \\\\\"");
        for quote in [
            "''",
            "\u{2019}\u{2019}",
            "'\u{2bc}'",
            "\u{1f676}",
            "\u{1f677}",
            "\u{2f5}",
            "\u{2f6}",
        ] {
            let said = called(&format!("Read{quote} on"));
            assert_eq!(said, "the page calls \"Read\\\" on\"", "{quote}");
        }
        assert_eq!(called("Tom's"), "the page calls \"Tom's\"");
        let most = crate::settings::get().asked_name_chars;
        let long = called(&"x".repeat(most + 1));
        assert_eq!(long, format!("the page calls \"{}…\"", "x".repeat(most)));
    }

    /// A site is said whole, however long, in plain ASCII, and an address
    /// that's all the page's own words isn't.
    #[test]
    fn a_site_is_said_whole_or_not_at_all() {
        let long = format!("https://bank.test.{}evil.test", "a.".repeat(100));
        assert_eq!(whose(&format!("{long}/pay?x")), long);
        assert_eq!(
            whose("https://b\u{430}nk.test/"),
            "https://xn--bnk-6cd.test"
        );
        assert_eq!(
            whose("data:text/html,https://bank.test"),
            "a page with no site (data:)"
        );
    }
}
