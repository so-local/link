//! A prompt its model refused as too long, made smaller and asked again,
//! once for each answer it gave: the older half of what was sent leaves the window, and
//! where one turn's tools answered more than the model takes, the oldest
//! of those answers are cut to their start. And what each prompt holds of a
//! conversation, which is kept within the window the same way.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

use link_files::reading::ContentDigest;
use link_harness_wire::evidence::request::{Coverage, Source};
use link_model_contract::chat::client::TooLong;

use super::*;
use crate::waiting;

/// What ends an answer that was cut.
const CUT: &str = "[Link: the rest of this answer was left out, since the model takes less at \
once. The conversation's record has it whole.]";

/// What stands for an answer none of which is sent.
const BARE: &str = "[Link: this answer was left out, since the model takes less at once. The \
conversation's record has it whole.]";

/// What ends a message of the turn's that was cut, sent before a window
/// that starts inside the turn.
const MESSAGE_CUT: &str = "[Link: the rest of this message was left out, since you read it whole \
earlier in this turn and it's long. The conversation's record has it whole.]";

/// What stands for what left the window with no summary of it.
const LEFT: &str = "[Link: what was said and done here before left your window with no summary of \
it. The conversation's record has it whole.]";

/// The part of the window's budget the messages sent before a window that
/// starts inside their turn may take whole: an eighth.
const ASKED_PART: usize = 8;

/// A tool's answer or a message a prompt holds less of than was said.
struct Cut {
    /// The digest of the whole.
    whole: ContentDigest,
    /// Whether none of it is sent, not even its start.
    bare: bool,
}

/// What a turn leaves out of its prompts since one was refused, or to hold
/// its window.
#[derive(Default)]
pub(super) struct Refit {
    /// Whether it was asked again already, since its model last answered.
    again: AtomicBool,
    /// The tools' answers and the messages cut, by number.
    cut: std::sync::Mutex<BTreeMap<u64, Cut>>,
    /// Where its window starts since, if that moved.
    mark: std::sync::Mutex<Option<window::Mark>>,
}

impl Refit {
    fn cut(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Cut>> {
        self.cut.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether its turn asked again already, since its model last answered.
    pub fn again(&self) -> bool {
        self.again.load(Ordering::Relaxed)
    }

    /// Its model answered: a turn that fills up again is made smaller again.
    pub fn answered(&self) {
        self.again.store(false, Ordering::Relaxed);
    }

    /// Where its window starts since a prompt was refused, if that moved.
    /// A turn that fails keeps it, so the next goes on from there, and a
    /// chat far too long is halved at each until it's answered.
    pub fn mark(&self) -> Option<window::Mark> {
        let mark = self.mark.lock().unwrap_or_else(|e| e.into_inner());
        mark.clone()
    }

    /// Makes the turn's prompt smaller, which held `head`, the window's
    /// summary, and `sent`: `mark` moves to where the newer half starts,
    /// and the answers of that half's tools are cut where it's still more
    /// than half. Whether to ask again: not twice for one answer, nor with nothing
    /// to leave out.
    pub fn smaller(&self, head: Option<&Event>, sent: &[Event], mark: &mut window::Mark) -> bool {
        if self.again.swap(true, Ordering::Relaxed) {
            return false;
        }
        let half = (head.map_or(0, compact::tokens) + held(sent)) / 2;
        let start = window::start(sent, half);
        let moved = start > 0;
        if moved {
            // Counted anew from here: the window never starts before it.
            *mark = window::Mark {
                answered: mark.answered,
                summary: mark.summary,
                ..window::Mark::at(&sent[start], mark.budget)
            };
            *self.mark.lock().unwrap_or_else(|e| e.into_inner()) = Some(mark.clone());
        }
        self.fit(&sent[start..], half, half) || moved
    }

    /// Cuts the tools' answers of `events` until they hold at most `most`
    /// tokens, the oldest first: each to its start, then, where those
    /// starts are still more, to nothing. The newest is cut last, and only
    /// where `events` hold more than `full` without the others. Whether any
    /// was cut.
    fn fit(&self, events: &[Event], most: usize, full: usize) -> bool {
        let newest = events.iter().rposition(|e| e.role == event::TOOL);
        let older = |i: usize, event: &Event| event.role == event::TOOL && Some(i) != newest;
        let starts = self.cut_down(events, most, false, older);
        let bare = self.cut_down(events, most, true, older);
        let last = self.cut_down(events, full, false, |i, _| Some(i) == newest);
        starts || bare || last
    }

    /// Cuts those of `events` that are `role`'s to their start, the oldest
    /// first, until `events` hold at most `most` tokens: whether any was.
    fn shorten(&self, events: &[Event], most: usize, role: &str) -> bool {
        self.cut_down(events, most, false, |_, event| event.role == role)
    }

    /// Cuts each of `events` that `may` be, by its index, the oldest first,
    /// to its start, or to nothing when `bare`, until `events` hold at most
    /// `most` tokens: whether any was.
    fn cut_down(
        &self,
        events: &[Event],
        most: usize,
        bare: bool,
        may: impl Fn(usize, &Event) -> bool,
    ) -> bool {
        let mut cut = self.cut();
        let sent = |event: &Event, cut: &BTreeMap<_, _>| window::tokens(&held_as(event, cut));
        let mut held: usize = events.iter().map(|event| sent(event, &cut)).sum();
        let mut any = false;
        for (_, event) in events.iter().enumerate().filter(|(i, e)| may(*i, e)) {
            if held <= most {
                break;
            }
            let short = window::tokens(&shortened(event.clone(), bare));
            let now = sent(event, &cut);
            if short < now {
                held -= now - short;
                let whole = ContentDigest::of(event.text.as_bytes());
                cut.insert(event.seq, Cut { whole, bare });
                any = true;
            }
        }
        any
    }

    /// The messages sent before a window that starts at `events[start]`,
    /// inside their turn, cut where they'd take more than their part of
    /// `budget`.
    fn asked(&self, events: &[Event], start: usize, budget: usize) -> Vec<Event> {
        let asked = window::asked(events, start);
        self.shorten(&asked, budget / ASKED_PART, event::USER);
        asked.into_iter().map(|event| self.shown(event)).collect()
    }

    /// What a prompt holds of the conversation when its window starts at
    /// `events[start]`, walked there from `mark`: `head`, its summary; that
    /// some of it left with none, where it did and the agent `summarizes` or
    /// it left within a turn; the messages of the turn it starts inside; and the events from there on, in the order the model
    /// read them. Where that's more than `full` tokens, the oldest of its
    /// tools' answers are cut until it's three quarters of that, so the
    /// provider's cache holds for a while after ([`Self::fit`]).
    pub fn window(
        &self,
        events: &[Event],
        head: Option<&Event>,
        start: usize,
        mark: &window::Mark,
        (full, summarizes): (usize, bool),
    ) -> Vec<Event> {
        let asked = self.asked(events, start, mark.budget);
        let since = waiting::shown(events, &events[start.min(events.len())..]);
        let beside = head.map_or(0, |head| compact::tokens(head) + 4) + held(&asked);
        let sent: Vec<Event> = since.iter().cloned().map(|e| self.shown(e)).collect();
        if beside + held(&sent) > full {
            let most = (full - full / 4).saturating_sub(beside);
            self.fit(&since, most, full.saturating_sub(beside));
        }
        let left = (summarizes || !asked.is_empty()) && left_out(events, head, start, mark, &asked);
        let left = left.then(|| Event::user(LEFT));
        let read = asked.into_iter().chain(since);
        head.cloned()
            .into_iter()
            .chain(left)
            .chain(rounds::noted(rounds::read_order(
                read.map(|event| self.shown(event)),
            )))
            .collect()
    }

    /// What a summary is asked of when the window moves on to
    /// `events[start]`, before the turn asks its model again: what it's
    /// asked with, and what of it leaves. That's what `head`, the summary
    /// before, doesn't cover, the oldest of its tools' answers cut to
    /// their start where it's more than `mark`'s budget, then the newest
    /// that fit it. `unread`: some before it was never summarized either.
    pub fn leaving(
        &self,
        events: &[Event],
        head: Option<&Event>,
        start: usize,
        mark: &window::Mark,
        unread: bool,
    ) -> (Vec<Event>, Vec<Event>) {
        let covered = head.map_or(1, |head| head.covers);
        let all = waiting::shown(events, compact::leaving(events, start, covered));
        self.shorten(&all, mark.budget, event::TOOL);
        let all: Vec<Event> = all.into_iter().map(|event| self.shown(event)).collect();
        let kept = compact::newest(&all, mark.budget);
        let Some(first) = kept.first() else {
            return (Vec::new(), Vec::new());
        };
        let left = (unread || kept.len() < all.len()).then(|| Event::user(LEFT));
        let from = events.iter().position(|e| e.seq == first.seq);
        let asked = self.asked(events, from.unwrap_or(start), mark.budget);
        let leaving: Vec<Event> = asked
            .into_iter()
            .filter(|asked| !kept.iter().any(|e| e.seq == asked.seq))
            .chain(kept.iter().cloned())
            .collect();
        let said = head.cloned().into_iter().chain(left);
        (said.chain(leaving.iter().cloned()).collect(), leaving)
    }

    /// `event` as the turn's prompts hold it: cut, when it's one that is.
    pub fn shown(&self, event: Event) -> Event {
        held_as(&event, &self.cut())
    }

    /// `projection` of events [`Self::shown`], each cut one's source said
    /// to be sent in part, with the digest of the whole.
    pub fn told(&self, mut projection: model::Projection) -> model::Projection {
        let cut = self.cut();
        for source in &mut projection.sources {
            if let Source::Native { seq } | Source::Imported { seq } = &source.source
                && let Some(cut) = cut.get(seq)
            {
                source.source_text = cut.whole.clone();
                let what = match cut.bare {
                    true => "left out",
                    false => "cut to its start",
                };
                source.coverage = Coverage::Omitted {
                    reason: format!("{what}: the model takes less at once"),
                };
            }
        }
        projection
    }

    /// The older half of `leaving`, for a summary refused as too long, up
    /// to a message, with the number of the first event after it; all of
    /// `leaving`, its tools' answers cut, where it's one turn. None with
    /// nothing to leave out.
    pub fn older(&self, leaving: &[Event]) -> Option<(Vec<Event>, Option<u64>)> {
        let half = held(leaving) / 2;
        let mut before = 0;
        let mut split = None;
        for (i, event) in leaving.iter().enumerate() {
            if i > 0 && window::opens(leaving, i) && (split.is_none() || before <= half) {
                split = Some(i);
            }
            before += window::tokens(event);
        }
        let older = &leaving[..split.unwrap_or(leaving.len())];
        let cut = self.shorten(older, half, event::TOOL);
        (cut || split.is_some()).then(|| {
            let older = older.iter().cloned().map(|event| self.shown(event));
            (older.collect(), split.map(|split| leaving[split].seq))
        })
    }
}

fn held(events: &[Event]) -> usize {
    events.iter().map(window::tokens).sum()
}

/// Whether any of `events` left the window that starts at `events[start]`
/// with no summary: `head`, the latest, doesn't cover up to there, and
/// there was something else than `asked`, which is sent.
fn left_out(
    events: &[Event],
    head: Option<&Event>,
    start: usize,
    mark: &window::Mark,
    asked: &[Event],
) -> bool {
    let covered = head.map_or(0, |head| head.covers);
    if events.get(start).is_none_or(|e| e.seq <= covered) {
        return false;
    }
    let between = waiting::shown(events, compact::leaving(events, start, covered));
    let sent = |e: &Event| asked.iter().any(|asked| asked.seq == e.seq);
    (head.is_none() && mark.before > 0) || between.iter().any(|e| !sent(e))
}

/// `event` as `cut` has it sent.
fn held_as(event: &Event, cut: &BTreeMap<u64, Cut>) -> Event {
    match cut.get(&event.seq) {
        Some(cut) => shortened(event.clone(), cut.bare),
        None => event.clone(),
    }
}

/// `event`, a tool's answer or a message, cut to its start: a message
/// without its files too. An answer cut `bare` keeps none of its text.
fn shortened(mut event: Event, bare: bool) -> Event {
    if bare && event.role == event::TOOL {
        if event.text.len() > BARE.len() {
            event.text = BARE.into();
        }
        return event;
    }
    let said = match event.role.as_str() {
        event::USER => MESSAGE_CUT,
        _ => CUT,
    };
    let files = event.role == event::USER && !event.parts.is_empty();
    let keeps = event.text.floor_char_boundary(limits::kept_of_an_answer());
    let long = event.text.len() > keeps + said.len();
    if long {
        event.text.truncate(keeps);
    }
    if files {
        event.parts.clear();
    }
    if long || files {
        event.text = format!("{}\n{said}", event.text);
    }
    event
}

/// What a person is told when their model still refuses, `refused` its own
/// words, which the agent's log keeps.
pub(super) fn too_long(turn: &Turn<'_>, refused: &anyhow::Error) -> anyhow::Error {
    crate::warn!(crate::said::in_chat(turn.agent, turn.thread) => "{refused:#}");
    TooLong(
        "this message is more than the model takes at once: send it in parts, or as a file".into(),
    )
    .into()
}

/// Where the window as last sent starts in `events`, when the window
/// starts with `head` (the summary that covers the events before number
/// `covered`), or with the first event without one; none when those
/// events weren't read, or it holds more than `full` tokens, its head
/// included. Never before `from`, where its walk began anew.
pub(super) fn sent(
    events: &[Event],
    head: Option<&Event>,
    covered: u64,
    full: usize,
    from: usize,
) -> Option<usize> {
    let first = events.first()?;
    let sent = match head {
        Some(_) if first.seq <= covered => events.iter().position(|e| e.seq >= covered)?,
        None if first.seq == 1 => 0,
        _ => return None,
    };
    let held = head.map_or(0, |h| compact::tokens(h) + 4)
        + held(&window::asked(events, sent)).min(full / ASKED_PART)
        + held(&events[sent..]);
    (held <= full && sent >= from).then_some(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A question, its call, a message steered in while the call ran, and
    /// the call's answer, far larger than the rest; `before` it, a turn.
    fn steered(before: bool) -> Vec<Event> {
        let assistant = |text: &str, calls: &[&str]| Event {
            role: event::ASSISTANT.into(),
            text: text.into(),
            calls: calls
                .iter()
                .map(|id| event::Call {
                    id: (*id).into(),
                    name: "t".into(),
                    ..Default::default()
                })
                .collect(),
            ..Event::default()
        };
        let answer = Event {
            role: event::TOOL.into(),
            call: Some("c1".into()),
            text: "word ".repeat(8_000),
            ..Event::default()
        };
        let turn = [Event::user("Hello."), assistant("Hi.", &[])];
        let events = turn.into_iter().filter(|_| before).chain([
            Event::user("Look it up."),
            assistant("", &["c1"]),
            Event::user("And be quick."),
            answer,
        ]);
        let numbered = |(event, seq)| Event { seq, ..event };
        events.zip(1..).map(numbered).collect()
    }

    /// Made smaller, a prompt never starts at a message steered in while a
    /// call ran, which would leave the call's answer without its call: the
    /// call stays with its question, and its answer is cut.
    #[test]
    fn a_smaller_prompt_keeps_a_call_with_its_answer() {
        for before in [true, false] {
            let events = steered(before);
            let refit = Refit::default();
            let mut mark = window::Mark::at(&events[0], 100_000);
            assert!(refit.smaller(None, &events, &mut mark));
            let question = if before { 3 } else { 1 };
            assert_eq!(mark.seq, question);
            let answer = refit.shown(events.last().unwrap().clone());
            assert!(answer.text.ends_with(CUT));
        }
    }

    /// A round whose answers alone are more than the window holds has the
    /// oldest cut, the newest whole; the message its turn answers, long
    /// itself, is whole for its first round and cut once that left.
    #[test]
    fn a_round_larger_than_the_window_is_cut_to_fit() {
        let call = |id: &str| event::Call {
            id: id.into(),
            name: "t".into(),
            ..Default::default()
        };
        let round = |ids: &[&str]| Event {
            role: event::ASSISTANT.into(),
            calls: ids.iter().map(|id| call(id)).collect(),
            ..Event::default()
        };
        let answer = |id: &str, words: usize| Event {
            role: event::TOOL.into(),
            call: Some(id.into()),
            text: "word ".repeat(words),
            ..Event::default()
        };
        let (full, budget) = (20_000, 16_000);
        let events: Vec<Event> = [
            Event::user(&"Build it. ".repeat(2_000)),
            round(&["c1"]),
            answer("c1", 4_000),
            round(&["c2", "c3", "c4"]),
            answer("c2", 6_000),
            answer("c3", 6_000),
            answer("c4", 6_000),
        ]
        .into_iter()
        .zip(1..)
        .map(|(event, seq)| Event { seq, ..event })
        .collect();
        let cut = |event: &Event| event.text.contains("was left out");
        let refit = Refit::default();
        let first = window::Mark::at(&events[0], budget);
        let early = refit.window(&events[..3], None, 0, &first, (full, true));
        assert!(early.len() == 3 && !early.iter().any(cut));

        let (start, mark) = window::walk(&events, &first);
        assert_eq!(events[start].seq, 4);
        let shown = refit.window(&events, None, start, &mark, (full, true));
        assert!(held(&shown) <= full, "{}", held(&shown));
        let said: Vec<_> = shown.iter().map(|e| (e.seq, cut(e))).collect();
        // That the first round left with no summary, then the message.
        assert_eq!(said[0], (0, false));
        assert_eq!(said[1..4], [(1, true), (4, false), (5, true)]);
        assert_eq!(said.last(), Some(&(7, false)));
    }

    /// Many answers of one round, whose starts alone fill the window, keep
    /// the newest whole: the oldest give up their starts before it's cut.
    #[test]
    fn a_round_of_many_answers_keeps_the_newest_whole() {
        let ids: Vec<String> = (0..12).map(|n| format!("c{n}")).collect();
        let call = |id: &String| event::Call {
            id: id.clone(),
            name: "t".into(),
            ..Default::default()
        };
        let round = Event {
            role: event::ASSISTANT.into(),
            calls: ids.iter().map(call).collect(),
            ..Event::default()
        };
        let words = 4 * limits::kept_of_an_answer() / 5;
        let answer = |id: &String| Event {
            role: event::TOOL.into(),
            call: Some(id.clone()),
            text: "word ".repeat(words),
            ..Event::default()
        };
        let events: Vec<Event> = [Event::user("Is there a fee?"), round]
            .into_iter()
            .chain(ids.iter().map(answer))
            .zip(1..)
            .map(|(event, seq)| Event { seq, ..event })
            .collect();
        // The newest whole and the starts of half the others.
        let one = window::tokens(&events[2]);
        let start_of = window::tokens(&shortened(events[2].clone(), false));
        let full = (one + 6 * start_of) * 4 / 3;
        let refit = Refit::default();
        let mark = window::Mark::at(&events[0], full);
        let shown = refit.window(&events, None, 0, &mark, (full, true));
        assert!(held(&shown) <= full, "{}", held(&shown));
        assert_eq!(shown.len(), events.len());
        assert_eq!(shown.last(), events.last());
        assert_eq!(shown[2].text, BARE);
        assert!(shown[12].text.ends_with(CUT));
    }

    /// So does the older half a summary is asked again with.
    #[test]
    fn a_smaller_summary_keeps_a_call_with_its_answer() {
        let (older, until) = Refit::default().older(&steered(true)).unwrap();
        assert_eq!((older.len(), until), (2, Some(3)));
        let (older, until) = Refit::default().older(&steered(false)).unwrap();
        assert_eq!((older.len(), until), (4, None));
        assert!(older[3].text.ends_with(CUT));
    }
}
