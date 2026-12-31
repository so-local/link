//! What a server its owner added says, marked for the model as outside
//! words ([`marked`]). Link's own tools mark what they read themselves,
//! and know which of an answer's words are their own; an added server's
//! are all someone else's.

use super::*;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Names {
    own: Vec<String>,
    shared: Vec<String>,
}

static NAMES: std::sync::LazyLock<Names> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("outside.toml")).expect("the names of Link's tools")
});

/// Whether `server` is one of Link's own tools. A server the owner added
/// may have a name one of Link's is handed by (`browser`), so the name
/// alone doesn't say: the proxy serves Link's under one of its own
/// (`browser-<key>`), at the end of its address.
fn is_links(server: &Server) -> bool {
    let name = server.name.as_str();
    let served = server.url.rsplit('/').next().unwrap_or_default();
    // No other tool is given a kept server's name or a namespace's.
    server.kept
        || link_harness_contract::harness::NAMESPACES.contains(&name)
        || NAMES.own.iter().any(|own| {
            own == name
                && served
                    .strip_prefix(name)
                    .is_some_and(|key| key.starts_with('-'))
        })
        || NAMES.shared.iter().any(|own| own == name && own == served)
        // A team's memory: no other tool is granted such a name.
        || (served.starts_with("team-") && served.ends_with("-memory"))
}

/// `text`, which `server` said in answer to a call of `tool` (as the
/// model names it), fenced as outside words unless the server is Link's.
pub(super) fn marked(
    server: &Server,
    tool: &str,
    text: &str,
) -> Result<String, link_untrusted::NoRandomness> {
    if text.is_empty() || is_links(server) {
        return Ok(text.to_string());
    }
    let source = link_untrusted::Source {
        kind: link_untrusted::Kind::Output,
        name: tool,
    };
    link_untrusted::fence(source, text)
}

/// `answer`, its text and each text document in it [`marked`], and no
/// part of it named, unless the server is Link's: a part's name is the
/// server's words too, and is told outside the fence. A document's bytes as
/// they were sent are kept beside it, for its owner's file. One that can't be
/// marked isn't given: the model is told so, and what was observed of the
/// call is kept.
pub(super) fn answered(server: &Server, tool: &str, mut answer: Answered) -> Answered {
    if is_links(server) {
        return answer;
    }
    let mark = |answer: &mut Answered| {
        answer.text = marked(server, tool, &answer.text)?;
        for (n, part) in answer.media.iter_mut().enumerate() {
            part.name = None;
            if part.is_text() {
                let text = String::from_utf8_lossy(&part.bytes);
                let marked = marked(server, tool, &text)?.into_bytes();
                let sent = std::mem::replace(&mut part.bytes, marked);
                answer.media_sent.insert(n, sent);
            }
        }
        Ok::<_, link_untrusted::NoRandomness>(())
    };
    match mark(&mut answer) {
        Ok(()) => answer,
        Err(err) => Answered {
            text: format!("What {tool} answered isn't given, since it can't be marked: {err}"),
            failed: true,
            media: Vec::new(),
            media_sources: Vec::new(),
            media_sent: Default::default(),
            ..answer
        },
    }
}
