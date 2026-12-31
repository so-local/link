//! Lining up a harness's own session with the conversation it's of.
//!
//! The person's messages of both are walked in order, each found at or
//! after the place of the one before it, never by its words alone. White
//! space counts for nothing, nor does what Link or the harness put in front.

use std::collections::BTreeSet;

use agent_client_protocol::schema::v1::{ContentBlock, SessionUpdate};
use link_harness_contract::{
    asp::forms::{Session, is_command},
    harness::{continuation::PREAMBLE, transcript::source},
};

/// How what Link itself says in a message starts, and how its word on a
/// turn that was cut off ends.
pub(crate) const FROM_LINK: &str = "(from Link: ";
pub(crate) const CHECK: &str = "Check before doing it again.)";

/// The longest a harness's own mark in front of a message is, such as its
/// time in brackets.
const MARK_MOST: usize = 40;

/// What a harness's own session holds that the kept conversation doesn't.
#[derive(PartialEq)]
pub(super) struct Since<'a> {
    /// Each answer missing in the middle, and the update it goes before.
    pub missing: Vec<(usize, &'a [SessionUpdate])>,
    /// What goes after all that's kept.
    pub rest: &'a [SessionUpdate],
    /// Whether it lacks an answer or a record of the harness's that's kept,
    /// though Link gave it no history with its first message: the harness
    /// let go of it, as when it's compacted.
    pub less: bool,
}

/// What `native`, a session Link began or brought in, holds more than
/// `kept`: the answers `kept` has none of, and what the person said after
/// its last message. None where the two can't be lined up.
pub(super) fn since<'a>(kept: &Session, native: &'a Session) -> Option<Since<'a>> {
    let sides = Sides {
        kept: Side::of(&kept.updates),
        native: Side::of(&native.updates),
    };
    let first = sides.native.said.first()?;
    if !unmarked(&bare(first.text)).starts_with(&bare(PREAMBLE)) {
        let start = sides.start()?;
        let mut since = sides.follow(start, true)?;
        since.less = sides.less(start) || sides.let_go();
        return Some(since);
    }
    let mut starts = Vec::new();
    // The whole of the message as it was sent is the longest that fits.
    for upto in (1..=sides.native.run(0)).rev() {
        starts = sides.seeds(&sides.native.text(0, upto), upto, 0);
        if !starts.is_empty() {
            break;
        }
    }
    let sure = starts.len() == 1;
    let mut since = None;
    for start in starts {
        let Some(found) = sides.follow(start, sure) else {
            continue;
        };
        if since.as_ref().is_some_and(|since| *since != found) {
            return None;
        }
        since = Some(found);
    }
    since
}

/// A piece of what the person said, and which update it is.
struct Piece<'a> {
    at: usize,
    text: &'a str,
    command: bool,
}

struct Side<'a> {
    updates: &'a [SessionUpdate],
    said: Vec<Piece<'a>>,
}

/// Pieces of both that are the same: which come next.
#[derive(Clone, Copy)]
struct Same {
    next_kept: usize,
    next_native: usize,
}

struct Sides<'k, 'a> {
    kept: Side<'k>,
    native: Side<'a>,
}

impl<'a> Side<'a> {
    fn of(updates: &'a [SessionUpdate]) -> Self {
        let said = updates.iter().enumerate().filter_map(|(at, update)| {
            let SessionUpdate::UserMessageChunk(chunk) = update else {
                return None;
            };
            Some(Piece {
                at,
                text: match &chunk.content {
                    ContentBlock::Text(text) => &text.text,
                    _ => "",
                },
                command: is_command(chunk),
            })
        });
        Side {
            updates,
            said: said.collect(),
        }
    }

    /// How many pieces from `piece` on come with nothing between them.
    fn run(&self, piece: usize) -> usize {
        let next = self.said[piece..].windows(2);
        1 + next.take_while(|two| two[0].at + 1 == two[1].at).count()
    }

    /// `pieces` from `piece` on, without white space.
    fn text(&self, piece: usize, pieces: usize) -> String {
        let said = &self.said[piece..piece + pieces];
        said.iter().map(|piece| bare(piece.text)).collect()
    }

    /// What came between the piece before `next` and it.
    fn answer(&self, next: usize) -> &'a [SessionUpdate] {
        let end = self.said.get(next).map_or(self.updates.len(), |p| p.at);
        &self.updates[self.said[next - 1].at + 1..end]
    }
}

impl<'a> Sides<'_, 'a> {
    /// Where both start that Link gave no history with a message: after what
    /// is the same in both, as it was brought in, or their first message.
    fn start(&self) -> Option<Same> {
        let both = self.kept.updates.iter().zip(self.native.updates);
        let same = both.take_while(|(kept, native)| kept == native).count();
        let before = |side: &Side| side.said.partition_point(|piece| piece.at < same);
        match before(&self.kept) {
            0 => (self.next(0, 0)).filter(|first| first.next_kept <= self.kept.run(0)),
            next_kept => Some(Same {
                next_kept,
                next_native: before(&self.native),
            }),
        }
    }

    /// Whether the native session has no answer to a message from `same` on
    /// that `kept` has one to.
    fn less(&self, mut same: Same) -> bool {
        loop {
            let answered = |next: usize| !answer(self.kept.answer(next)).is_empty();
            if answered(same.next_kept) && answer(self.native.answer(same.next_native)).is_empty() {
                return true;
            }
            let from = same.next_kept;
            let found = (self.native.said.get(same.next_native))
                .and_then(|_| self.next(same.next_native, from));
            // What's between is what the native session passed over, unless
            // it was given that with this message.
            let given = found.is_some() && self.given(same.next_native);
            let to = found.map_or(self.kept.said.len() + 1, |found| found.next_kept);
            if !given && (from + 1..to).any(answered) {
                return true;
            }
            match found {
                Some(found) => same = found,
                None => return false,
            }
        }
    }

    /// Whether `kept` has a record of the harness's own that the native
    /// session has no more, or has otherwise.
    fn let_go(&self) -> bool {
        let of = |updates: &[SessionUpdate]| -> Vec<_> {
            let records = updates.iter().filter_map(|update| {
                let (from, _) = source(update)?;
                Some((from.adapter.clone(), super::source(update)?))
            });
            records.collect()
        };
        let own: BTreeSet<_> = of(self.native.updates).into_iter().collect();
        let adapters: BTreeSet<_> = own.iter().map(|(adapter, _)| adapter).collect();
        let kept = of(self.kept.updates);
        let mut kept = kept
            .iter()
            .filter(|(adapter, _)| adapters.contains(adapter));
        kept.any(|record| !own.contains(record))
    }

    /// Whether the native message at `native` came with history Link gave.
    fn given(&self, native: usize) -> bool {
        let said = bare(self.native.said[native].text);
        unmarked(&said).starts_with(&bare(PREAMBLE))
    }

    /// Each place of `kept` from `from` on that ends `text`, the native
    /// session's up to `next_native`: a message with what Link gave before
    /// it. The longest ones, as "yes" ends "say yes" too.
    fn seeds(&self, text: &str, next_native: usize, from: usize) -> Vec<Same> {
        let mut found: Vec<(usize, Same)> = Vec::new();
        for kept in from..self.kept.said.len() {
            for run in 1..=self.kept.run(kept) {
                let said = self.kept.text(kept, run);
                let front = text.strip_suffix(said.as_str());
                if !said.is_empty() && front.is_some_and(|front| front.ends_with([']', ')'])) {
                    let same = Same {
                        next_kept: kept + run,
                        next_native,
                    };
                    found.push((said.len(), same));
                }
            }
        }
        let most = found.iter().map(|(long, _)| *long).max();
        found.retain(|(long, _)| Some(*long) == most);
        found.into_iter().map(|(_, same)| same).collect()
    }

    /// What the native session holds past `kept` once `same` is where both
    /// start: `sure`, or only if it was answered the same.
    fn follow(&self, mut same: Same, sure: bool) -> Option<Since<'a>> {
        if !sure && !self.agrees(&same) {
            return None;
        }
        let mut missing = Vec::new();
        let rest = loop {
            let (kept, native) = (
                self.kept.answer(same.next_kept),
                self.native.answer(same.next_native),
            );
            if answer(kept).is_empty() && !answer(native).is_empty() {
                let start = self.native.said[same.next_native - 1].at + 1;
                let start = start + already(kept, native);
                let Some(next) = self.kept.said.get(same.next_kept) else {
                    break start;
                };
                // Between two messages only where both go on the same.
                let native = self.native.said.get(same.next_native)?;
                let found = self.next(same.next_native, same.next_kept)?;
                if found.next_kept > same.next_kept + self.kept.run(same.next_kept) {
                    return None;
                }
                missing.push((next.at, &self.native.updates[start..native.at]));
                same = found;
                continue;
            }
            let Some(next) = self.native.said.get(same.next_native) else {
                break self.native.updates.len();
            };
            match self.next(same.next_native, same.next_kept) {
                Some(found) => same = found,
                None if self.links_own(same.next_native) => return None,
                // What's new is all there is from here on.
                None => {
                    let mut later = same.next_native + 1..self.native.said.len();
                    let parted = same.next_kept < self.kept.said.len()
                        && later.any(|native| self.next(native, same.next_kept).is_some());
                    if parted {
                        return None;
                    }
                    break next.at;
                }
            }
        };
        let rest = &self.native.updates[rest..];
        Some(Since {
            missing,
            rest,
            less: false,
        })
    }

    /// The first of `kept` from `from` on that's the native message at
    /// `native`. One that isn't next in both, or that's said again later,
    /// is the same only if it was answered the same.
    fn next(&self, native: usize, from: usize) -> Option<Same> {
        for pieces in (1..=self.native.run(native)).rev() {
            let said = self.native.text(native, pieces);
            // What it remembers changed, and was given with this message.
            if unmarked(&said).starts_with(&bare(PREAMBLE)) {
                match self.seeds(&said, native + pieces, from).first() {
                    Some(same) => return Some(*same),
                    None => continue,
                }
            }
            let fronts = fronts(&said);
            let mut skipped = false;
            for kept in from..self.kept.said.len() {
                let found = fronts.iter().find_map(|said| self.same(said, kept));
                if let Some(next_kept) = found {
                    let same = Same {
                        next_kept,
                        next_native: native + pieces,
                    };
                    if self.agrees(&same) || (!skipped && !self.again(&same, &fronts)) {
                        return Some(same);
                    }
                }
                skipped |= !self.kept.said[kept].command;
            }
        }
        None
    }

    /// The piece of `kept` after those from `kept` on that say `said`.
    fn same(&self, said: &str, kept: usize) -> Option<usize> {
        let mut left = said;
        for next in kept..kept + self.kept.run(kept) {
            let mut chars = left.chars();
            for char in self.kept.said[next].text.chars() {
                if !char.is_whitespace() && chars.next() != Some(char) {
                    return None;
                }
            }
            left = chars.as_str();
            if left.is_empty() {
                return Some(next + 1);
            }
        }
        None
    }

    /// Whether the native session says one of `fronts`, what `same` says,
    /// again later.
    fn again(&self, same: &Same, fronts: &[&str]) -> bool {
        let mut later = self.native.said[same.next_native..].iter();
        later.any(|piece| {
            let said = bare(piece.text);
            fronts.contains(&unmarked(&said))
        })
    }

    /// Whether both have an answer to `same`, and one holds the other: a
    /// harness may keep less of it, or more, than Link was sent.
    fn agrees(&self, same: &Same) -> bool {
        let kept = answer(self.kept.answer(same.next_kept));
        let native = answer(self.native.answer(same.next_native));
        !kept.is_empty() && !native.is_empty() && (kept.contains(&native) || native.contains(&kept))
    }

    /// Whether the native message at `native` starts with Link's own words:
    /// Link sent it, so it's no new one.
    fn links_own(&self, native: usize) -> bool {
        let said = bare(self.native.said[native].text);
        let said = unmarked(&said);
        [FROM_LINK, PREAMBLE]
            .iter()
            .any(|own| said.starts_with(&bare(own)))
    }
}

/// `text` without its white space.
fn bare(text: &str) -> String {
    text.chars().filter(|char| !char.is_whitespace()).collect()
}

/// `said` without a harness's mark in front, such as `[12:00]`.
fn unmarked(said: &str) -> &str {
    let mark = said.strip_prefix('[').and_then(|rest| rest.split_once(']'));
    match mark {
        Some((mark, rest)) if mark.len() <= MARK_MOST && !rest.is_empty() => rest,
        _ => said,
    }
}

/// `said`, and what's left of it without each thing put in front of it.
fn fronts(said: &str) -> Vec<&str> {
    let mut fronts = vec![said];
    let marked = unmarked(said);
    if marked != said {
        fronts.push(marked);
    }
    if marked.starts_with(&bare(FROM_LINK))
        && let Some((_, rest)) = marked.split_once(&bare(CHECK))
    {
        fronts.push(rest);
    }
    fronts
}

/// What the agent says in `updates`, without white space.
fn answer(updates: &[SessionUpdate]) -> String {
    let said = updates.iter().filter_map(|update| match update {
        SessionUpdate::AgentMessageChunk(chunk) => match &chunk.content {
            ContentBlock::Text(text) => Some(bare(&text.text)),
            _ => None,
        },
        _ => None,
    });
    said.collect()
}

/// How much of `native`, a turn whose answer `kept` has none of, it has all
/// the same: what came up to its last tool, where it holds any.
fn already(kept: &[SessionUpdate], native: &[SessionUpdate]) -> usize {
    let tool = |update: &SessionUpdate| {
        matches!(
            update,
            SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_)
        )
    };
    let last = native.iter().rposition(tool);
    match kept.iter().any(tool) {
        true => last.map_or(0, |last| last + 1),
        false => 0,
    }
}
