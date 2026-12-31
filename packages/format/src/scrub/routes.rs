//! The routes of model APIs, alike on every machine, and what each was
//! asked, which isn't.

use super::{shapes, spaced};

/// Whether `path` is a known API's route, its query aside ([`queries`]
/// stands in for that), or the one of a model by its ID
/// (`/v1/models/anthropic/claude-haiku-5-5`).
pub(super) fn api_route(path: &str) -> bool {
    let route = path.split_once('?').map_or(path, |(route, _)| route);
    let model = route.strip_prefix("/v1/models/").is_some_and(|id| {
        let part = |part: &str| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        };
        id.split('/').count() <= 2 && id.split('/').all(part)
    });
    model || shapes().api_routes.iter().any(|known| known == route)
}

/// `text`, the query after each known API's route stood in for
/// ([`query`]). In quotes it runs to the closing one (`"/v1/files?name=our
/// notes"`), or to the end when there's none.
pub(super) fn queries(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('?') {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        out.push('?');
        rest = &from[1..];
        let word = out[..out.len() - 1]
            .rsplit(|c: char| c.is_whitespace() || "\"'`()[]{}<>,;=|".contains(c))
            .next()
            .unwrap_or_default();
        let start = out.len() - 1 - word.len();
        // A link's path, past its host.
        let word = word.split_once("://").map_or(word, |(_, rest)| rest);
        if !word.find('/').is_some_and(|at| api_route(&word[at..])) {
            continue;
        }
        let quote = out[..start]
            .chars()
            .next_back()
            .filter(|c| "\"'`".contains(*c));
        let end = match quote {
            Some(quote) => rest.find(quote).unwrap_or(rest.len()),
            None => unquoted(rest),
        };
        let asked = rest[..end].trim_end_matches(|c: char| "\\.:,;)]}>".contains(c));
        out.push_str(&query(asked));
        rest = &rest[asked.len()..];
    }
    out + rest
}

/// Where the query `text` opens with ends, with no quotes around it: at a
/// space, but one inside quotes of its own or in a path it holds.
fn unquoted(text: &str) -> usize {
    let mut at = 0;
    while let Some(c) = text[at..].chars().next().filter(|c| !c.is_whitespace()) {
        at += c.len_utf8();
        if "\"'`".contains(c) {
            at += text[at..].find(c).map_or(0, |end| end + 1);
        } else if c == '/'
            && let Some(end) = spaced(&text[at..])
        {
            at += end;
        }
    }
    at
}

/// A route's query, each run of pairs `scrub.toml` doesn't list as
/// `<query>`.
pub(super) fn query(text: &str) -> String {
    let known = |pair: &str| pair.is_empty() || shapes().api_queries.iter().any(|q| q == pair);
    let mut pairs: Vec<&str> = text
        .split('&')
        .map(|pair| if known(pair) { pair } else { "<query>" })
        .collect();
    pairs.dedup();
    pairs.join("&")
}
