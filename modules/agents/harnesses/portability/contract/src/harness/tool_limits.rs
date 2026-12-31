//! What a harness takes of a tool server: how much of its list and of its
//! answers, and how long it waits for them, for a harness that reads its
//! tools itself.

use std::time::Duration;

use link_agent_spec::Spec;

/// The most tools a request takes, whatever the provider: what one server
/// may offer, and every server together.
pub const TOOLS_MAX: usize = 128;

/// The most tools a request to Anthropic is offered, and the most of one
/// server's list that's read: it takes far more than [`TOOLS_MAX`].
pub const LISTED_MAX: usize = 512;

/// The most tools a request to `provider` is offered.
pub fn request_max(provider: &str) -> usize {
    match provider {
        "anthropic" => LISTED_MAX,
        _ => TOOLS_MAX,
    }
}

/// The most of a tool's description kept, in bytes: the rest is cut.
pub const DESCRIPTION_MAX: usize = 2 << 10;

/// The most a tool's schema may take, as JSON: a tool with a larger one
/// is left out.
pub const SCHEMA_MAX: usize = 64 << 10;

/// The bytes of tools a model of any window is offered, when its window
/// takes no more.
pub const OFFERED_LEAST: usize = 128 << 10;

/// The most every tool offered takes, together: names, descriptions and
/// schemas, in bytes. A tool past it is left out, so the tools can't
/// crowd out the conversation in every prompt.
pub const OFFERED_MAX: usize = 256 << 10;

/// The longest tool name every provider takes.
pub const NAME_MAX: usize = 64;

/// How long a turn waits for a server to start a session and list its
/// tools, before it's left out of the turn.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a call may take when no spec says: Link's (`[tools] timeout`).
const CALL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How long a harness that reads Link's tools itself is told to wait for a
/// call, and what passes one on waits: longer than any tool may take and
/// its owner may be asked, so the tool's own limit ends it and never the
/// one waiting. A millisecond timer holds it.
pub const PATIENCE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The longest a request may set its own wait for the owner.
const INTERACTION_MAX_WAIT_MS: u64 = 24 * 60 * 60 * 1000;

/// The least of a tool's answer kept, in bytes, whatever a spec says: a
/// spec's own floor ([`link_agent_spec`] refuses less).
const ANSWER_FLOOR: usize = link_agent_spec::ANSWER_LEAST as usize;

/// `name` as a tool's name for any provider: letters, digits, `_` and
/// `-` only, at most [`NAME_MAX`].
pub fn plain_name(name: &str) -> String {
    name.chars()
        .map(
            |c| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                true => c,
                false => '_',
            },
        )
        .take(NAME_MAX)
        .collect()
}

/// The most of server `name`'s answers kept, in bytes: its spec's
/// (`[tool.<name>] answer`, else `[tools] answer`), so one answer can't
/// fill the window.
pub fn answer_max(opinions: &Spec, name: &str) -> usize {
    opinions
        .tool(name)
        .answer
        .and_then(|answer| link_agent_spec::size(&answer).ok())
        .map_or(ANSWER_FLOOR, |bytes| bytes as usize)
        .max(ANSWER_FLOOR)
}

/// How long a call to server `name` may take: its spec's (`[tool.<name>]
/// timeout`, else `[tools] timeout`), else Link's, and beside it as long
/// as a call may wait for its owner to allow it (`[connections]
/// ask_wait`), which its time doesn't count. The sandbox asks, so a
/// harness never knows which call waits: every call's most holds both.
pub fn call_timeout(opinions: &Spec, name: &str) -> Duration {
    let of = |spec: &Spec| {
        let timeout = spec.tool(name).timeout?;
        u64::try_from(timeout.get().as_millis()).ok()
    };
    let asking = |spec: &Spec| {
        let wait = spec.connections.as_ref()?.ask_wait?;
        u64::try_from(wait.get().as_millis()).ok()
    };
    let own = of(opinions)
        .or_else(|| of(&link_agent_spec::link()))
        .map_or(CALL_TIMEOUT, Duration::from_millis);
    let mut wait = asking(opinions).or_else(|| asking(&link_agent_spec::link()));
    if let Some(approvals) = &opinions.approvals {
        for domain in approvals.domains.values() {
            let duration = if domain.allow_request_overrides == Some(true) {
                Some(INTERACTION_MAX_WAIT_MS)
            } else {
                domain.wait_secs.map(|s| s.saturating_mul(1000))
            };
            if let Some(duration) = duration {
                wait = Some(wait.unwrap_or_default().max(duration));
            }
        }
    }
    own + wait.map_or(Duration::ZERO, Duration::from_millis)
}

/// `text` in at most `max` bytes, cut at a character, saying how much
/// was left out.
pub fn cut(mut text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let end = text.floor_char_boundary(max);
    let left = text.len() - end;
    text.truncate(end);
    text.push_str(&format!("\n[{left} more bytes cut]"));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_plain_and_short() {
        assert_eq!(plain_name("memory__search"), "memory__search");
        assert_eq!(plain_name("gh__repo.view"), "gh__repo_view");
        assert_eq!(plain_name(&"x".repeat(80)).len(), NAME_MAX);
    }

    /// Whatever waits for a call outlasts the longest one, its owner asked
    /// for as long as one may be, and every harness's timers hold it.
    #[test]
    fn patience_outlasts_a_call() {
        let asked = Duration::from_millis(INTERACTION_MAX_WAIT_MS);
        assert!(PATIENCE > asked + call_timeout(&Spec::default(), "gh"));
        assert!(PATIENCE.as_millis() < i32::MAX as u128);
    }

    #[test]
    fn a_long_text_is_cut_at_a_character_and_says_so() {
        assert_eq!(cut("abc".into(), 3), "abc");
        assert_eq!(cut("a\u{e9}b".into(), 2), "a\n[3 more bytes cut]");
    }
}
