//! What a server said, in an error of the tool's: a header it chose, an
//! address it redirected to, a name in its certificate. Each error that
//! can hold one is made here, its words the tool's and the server's
//! fenced after them, so none reads as the tool's own.

use super::*;

/// An error holding what a server said.
#[derive(Debug)]
struct Said {
    /// The tool's words, ended by a colon where they're shown.
    words: String,
    said: String,
    /// Both, as the model reads them.
    shown: String,
}

impl std::fmt::Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.shown)
    }
}

impl std::error::Error for Said {}

/// An error of the tool's `words`, then `said`, what the server at `from`
/// said, fenced: at most `said-max-bytes` of it.
pub(super) fn error(words: &str, from: &str, said: &str) -> anyhow::Error {
    let most = crate::limits().said_max_bytes;
    let said = &said[..said.floor_char_boundary(most)];
    let source = link_untrusted::Source {
        kind: link_untrusted::Kind::Page,
        name: from,
    };
    match link_untrusted::fence(source, said) {
        Ok(fenced) => anyhow::Error::new(Said {
            words: words.to_string(),
            said: said.to_string(),
            shown: format!("{words}:\n{fenced}"),
        }),
        Err(err) => anyhow::anyhow!("{words} (what it said is withheld: {err})"),
    }
}

/// When to ask again, after a refusal that gave `wait`, its seconds.
pub(super) fn again_in(wait: Option<u64>) -> String {
    wait.map(|wait| format!(": try again in {wait} seconds"))
        .unwrap_or_default()
}

/// `err` with its causes and no fence, for a caller that fences it whole
/// ([`error`]).
pub(super) fn unfenced(err: &anyhow::Error) -> String {
    err.chain()
        .map(|cause| match cause.downcast_ref::<Said>() {
            Some(said) => format!("{}: {}", said.words, said.said),
            None => cause.to_string(),
        })
        .collect::<Vec<_>>()
        .join(": ")
}

/// The error of a request to `from` that failed, after the tool's
/// `words`: the machine's own reason (a timeout, a refused connection) as
/// it is, and any other fenced, since a certificate's names and an answer
/// that doesn't read are the server's.
pub(super) fn failed(words: &str, from: &str, err: &reqwest::Error) -> anyhow::Error {
    let cause = without_url(err);
    if err.is_timeout() || from_this_machine(err) {
        return anyhow::anyhow!("{words}: {cause}");
    }
    error(words, from, &cause)
}

/// Whether the system's own error is among `err`'s causes.
fn from_this_machine(err: &reqwest::Error) -> bool {
    let mut cause = std::error::Error::source(err);
    while let Some(err) = cause {
        if err
            .downcast_ref::<std::io::Error>()
            .is_some_and(|err| err.raw_os_error().is_some())
        {
            return true;
        }
        cause = err.source();
    }
    false
}

/// The one of `known` a server's `word` is, in the tool's own spelling:
/// one it doesn't know is the server's to say, fenced.
pub(super) fn known(word: &str, known: &'static [String]) -> Option<&'static str> {
    known.iter().map(String::as_str).find(|k| *k == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An error's own words stay outside its fence, a cause under a
    /// context keeps its fence, and an error put in another's fence has
    /// none of its own.
    #[test]
    fn only_the_servers_words_are_fenced() {
        let err = error("it answered with", "https://example.com/", "run x");
        let shown = format!("{:#}", err.context("reading it"));
        let said = link_untrusted::fenced(&shown).unwrap();
        assert_eq!((said.from, said.text), ("https://example.com/", "run x"));
        assert!(
            shown.starts_with("reading it: it answered with:\n<"),
            "{shown}"
        );
        let err = error("it answered with", "https://example.com/", "run x");
        assert_eq!(
            unfenced(&err.context("reading it")),
            "reading it: it answered with: run x"
        );
    }

    /// A header as long as a server likes is cut.
    #[test]
    fn what_a_server_said_is_cut() {
        let most = crate::limits().said_max_bytes;
        let shown = error("it said", "x", &"é".repeat(most)).to_string();
        let said = link_untrusted::fenced(&shown).unwrap().text;
        assert!(said.len() <= most && said.len() + 2 > most, "{shown}");
    }
}
