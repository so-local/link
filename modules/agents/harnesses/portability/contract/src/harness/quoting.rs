//! Text that isn't the owner's, as a model reads it: each line quoted, so
//! none of it passes for the owner's words or for a section of Link's.

use link_connection_contract::acp::Said;

/// The line that says who sent a message that isn't the owner's, before
/// its text [`quoted`]: none for the owner's.
pub fn sender_line(said: &Said) -> Option<String> {
    let from = said.from.as_ref()?;
    let from = match (&said.from_name, from.split_once(':')) {
        // A teammate by its name on the team, the name a reply goes to.
        (Some(name), Some(("agent", _))) => format!("your teammate {name}"),
        (Some(name), _) => format!("{name:?} ({from})"),
        (None, _) => from.clone(),
    };
    let hops = match said.hops {
        0 | 1 => String::new(),
        hops => format!(", {hops} messages on"),
    };
    Some(format!("(from {from}{hops}, not your owner:)"))
}

/// `text` with each line quoted (`> `), blank ones too: a line ends at
/// any of Unicode's line breaks.
pub fn quoted(text: &str) -> String {
    text.replace("\r\n", "\n")
        .split([
            '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
        ])
        .map(|line| match line {
            "" => ">".to_string(),
            line => format!("> {line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_quoted_whatever_ends_it() {
        assert_eq!(
            quoted("a\r\nb\rc\u{B}d\u{C}e\u{85}f\u{2028}g\u{2029}h\n\ni"),
            "> a\n> b\n> c\n> d\n> e\n> f\n> g\n> h\n>\n> i"
        );
        assert_eq!(quoted(""), ">");
    }
}
