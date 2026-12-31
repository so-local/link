//! A tool added again with a secret: what it keeps of what it was given
//! before, so the secret goes where the last one did, and nowhere it
//! wasn't given for.

use std::path::Path;

use super::{KEPT, Tool};

/// What a tool has that its new definition doesn't name.
#[derive(Debug, Default, PartialEq)]
pub struct Before {
    /// Whether each secret the new definition names is one the same server
    /// had, and goes where it did: the same service's, renewed.
    pub renewed: bool,
    /// The secrets the new definition names that server didn't have, or all
    /// it names where the tool is now set otherwise and keeps an address.
    pub new: Vec<String>,
    /// The variables it was given, none a secret, each with the address it
    /// holds where it's one.
    pub given: Vec<(String, Option<String>)>,
}

/// What `old` was given that `tool`, which names `named` variables of its
/// own, doesn't have: nothing where no secret is given again, or its
/// program is another, since that's another tool.
///
/// A plain variable given another value (`LNK_WEB_SEARCH`) may send a key
/// the tool had elsewhere, so where an address is kept, no secret counts as
/// had. One the old definition lacked counts only beside a secret it had
/// that isn't named again: which of them it used isn't known.
pub fn before(old: &Tool, tool: &Tool, named: &[String]) -> Before {
    let program = |tool: &Tool| Path::new(&tool.argv[0]).file_name().map(ToOwned::to_owned);
    let secret = |name: &String| link_secretive::process::names_a_secret(name);
    let named: Vec<String> = named
        .iter()
        .map(|pair| pair.split_once('=').map_or(pair.as_str(), |(name, _)| name))
        .map(String::from)
        .collect();
    if program(old) != program(tool) || !named.iter().any(secret) {
        return Before::default();
    }
    // One program runs many servers (`npx`, `python`), told which by its
    // arguments.
    let same = old.argv[1..] == tool.argv[1..];
    let given: Vec<_> = old
        .env
        .iter()
        .filter(|(name, value)| {
            !KEPT.contains(&name.as_str())
                && !name.starts_with("LC_")
                && !name.starts_with(crate::bridges::remote::HEADER_ENV)
                && !secret(name)
                && !named.contains(name)
                && !value.expose().is_empty()
        })
        .map(|(name, value)| (name.clone(), address(name, value.expose())))
        .collect();
    let dropped = old
        .env
        .keys()
        .any(|name| secret(name) && !named.contains(name));
    let repointed = given.iter().any(|(_, address)| address.is_some())
        && named.iter().filter(|name| !secret(name)).any(|name| {
            let now = tool.env.get(name).map(|value| value.expose().as_str());
            match old.env.get(name) {
                Some(had) => now != Some(had.expose().as_str()),
                None => dropped,
            }
        });
    let new: Vec<String> = named
        .iter()
        .filter(|name| secret(name))
        .filter(|name| repointed || !(same && old.env.contains_key(*name)))
        .cloned()
        .collect();
    Before {
        renewed: new.is_empty(),
        new,
        given,
    }
}

/// The address `value` is, for a person to read: its scheme, host and port,
/// never a login, a path or a query in it. A host alone is one where
/// variable `name` says so (`GH_HOST`).
pub fn address(name: &str, value: &str) -> Option<String> {
    let read = |url: &str| {
        let url = reqwest::Url::parse(url).ok()?; // no URL, so no address
        let web = ["http", "https", "ws", "wss"].contains(&url.scheme());
        (web && url.has_host()).then(|| url.origin().ascii_serialization())
    };
    read(value).or_else(|| {
        let says = ["HOST", "ENDPOINT", "URL", "ADDRESS"];
        let host = says
            .iter()
            .any(|end| name.to_ascii_uppercase().ends_with(end));
        host.then(|| read(&format!("https://{value}")))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_told_without_what_it_may_hide() {
        for (name, value, told) in [
            (
                "X",
                "https://me:pass@a.example:8443/k/abc?token=1",
                Some("https://a.example:8443"),
            ),
            ("X", "http://127.0.0.1:9/x", Some("http://127.0.0.1:9")),
            (
                "GH_HOST",
                "me:pass@git.example",
                Some("https://git.example"),
            ),
            ("MODE", "git.example", None),
            ("X", "file:///etc/x", None),
            ("X", "", None),
        ] {
            assert_eq!(address(name, value).as_deref(), told, "{name}={value}");
        }
    }
}
