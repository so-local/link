//! Which of the sessions a sandbox keeps makes room for its next.

/// Which of a sandbox's `kept` sessions (each its tool and when it was last
/// called) a new session of `tool` ends: none while `tool` has fewer than
/// `most`, else its own least recently called. The cap is each tool's, so
/// a sandbox starting more tools than `most` at once never ends another
/// tool's session, its own start among them.
pub(super) fn to_end(
    kept: &[(&str, std::time::Instant)],
    tool: &str,
    most: usize,
) -> Option<usize> {
    let mine = || kept.iter().enumerate().filter(|(_, (t, _))| *t == tool);
    if mine().count() < most {
        return None;
    }
    mine()
        .min_by_key(|(_, (_, used))| *used)
        .map(|(index, _)| index)
}
