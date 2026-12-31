//! A conversation's caching, as the agent's spec and its model's facts
//! say: how long its requests ask the provider's cache to keep its
//! prompt, and when, if ever, a quiet conversation is compacted. The
//! choice is [`link_model_contract::caching`]'s, from what this reads of
//! the conversation: its size, its summary and its pauses.

use std::time::Duration;

use link_model_contract::caching::{self, Conversation};
use link_model_contract::{Offer, Price};

use super::*;

/// What a conversation's caching is chosen from.
pub(super) struct Caching {
    offers: Vec<Offer>,
    price: Price,
    conversation: Conversation,
    /// The lifetime its spec names (`[connections] cache`); none, the
    /// cheapest.
    named: Option<String>,
}

impl Caching {
    /// `thread`'s, whose events since its window's start are `events`,
    /// as `config` says: none where its model's cache or price isn't
    /// known.
    pub(super) fn of(config: &Config, thread: &Thread, events: &[Event]) -> Option<Caching> {
        let known = crate::limits::known(config.model_facts.as_ref(), &config.model)?;
        let price = known.facts.price?;
        if known.facts.cache.is_empty() {
            return None;
        }
        let opinions = config.opinions();
        // A conversation's connection is its name's first part
        // (`telegram:42`), as its other opinions are read.
        let connection = link_connection_contract::connection_of(thread.name());
        let mut pauses = connection.map(|c| opinions.pauses(c)).unwrap_or_default();
        pauses.extend(seen(events));
        let now = event::seconds(&event::now()).unwrap_or(0);
        Some(Caching {
            offers: known.facts.cache,
            price,
            conversation: sizes(events, pauses, now),
            named: connection.and_then(|c| opinions.cache_for(c)),
        })
    }

    /// The offer its requests ask for: the one its spec names, where the
    /// provider offers it, else the cheapest.
    fn offer(&self) -> Option<&Offer> {
        if let Some(named) = &self.named {
            return self.offers.iter().find(|o| &o.lasts == named);
        }
        caching::lifetime(&self.offers, &self.price, &self.conversation)
            .and_then(|index| self.offers.get(index))
    }

    /// What its requests ask of the provider's cache: none for the one
    /// the provider keeps unasked (the first).
    pub(super) fn asked(&self) -> Option<String> {
        let offer = self.offer()?;
        (self.offers.first() != Some(offer)).then(|| offer.lasts.clone())
    }

    /// How long after its last request it's worth compacting when quiet,
    /// its requests having asked for `asked`: just before that cache ends,
    /// when the summary costs less than reading it again. None when it
    /// isn't.
    pub(super) fn compaction(&self, asked: Option<&str>) -> Option<Duration> {
        let offer = match asked {
            Some(asked) => self.offers.iter().find(|o| o.lasts == asked)?,
            None => self.offers.first()?,
        };
        caching::compaction(offer, &self.price, &self.conversation)
    }
}

/// The pauses between the owner's messages in `events`, the latest
/// [`caching::Figures::kept`].
fn seen(events: &[Event]) -> Vec<Duration> {
    let times: Vec<u64> = events
        .iter()
        .filter(|e| e.role == event::USER && e.from.is_none())
        .filter_map(|e| event::seconds(&e.at))
        .collect();
    let pauses: Vec<Duration> = times
        .windows(2)
        .map(|pair| Duration::from_secs(pair[1].saturating_sub(pair[0])))
        .collect();
    let kept = caching::figures().kept;
    pauses[pauses.len().saturating_sub(kept)..].to_vec()
}

/// How long the provider's cache holds `events`' prompt at `now`, in
/// seconds: the lifetime its latest write was at, while that hasn't ended
/// since its last request. None once it has, or before anything was
/// written.
fn held(events: &[Event], now: u64) -> Option<Duration> {
    let last = events.iter().rev().find(|e| e.tokens.is_some())?;
    let lasts = events.iter().rev().find_map(|e| {
        let written = &e.tokens.as_ref()?.cache_write;
        let (lasts, _) = written
            .iter()
            .filter(|(_, n)| **n > 0)
            .max_by_key(|(_, n)| **n)?;
        caching::duration(lasts)
    })?;
    let since = Duration::from_secs(now.saturating_sub(event::seconds(&last.at)?));
    (since < lasts).then_some(lasts)
}

/// `events` as their caching costs them at `now`, in seconds, their
/// pauses `pauses`: the prompt and its writes as the provider last
/// counted them, else estimated.
fn sizes(events: &[Event], pauses: Vec<Duration>, now: u64) -> Conversation {
    let head = compact::head(events);
    let covered = head.map_or(0, |h| h.covers);
    let estimated: u64 = events.iter().map(|e| window::tokens(e) as u64).sum();
    let counted = events.iter().rev().find_map(|e| e.tokens.as_ref());
    let (prompt, written) = match counted {
        // not an error: a bucket its provider didn't report counts none
        Some(t) => {
            let answer = t.answer().unwrap_or(0);
            let prompt = t.prompt().unwrap_or(0);
            let read = t.cache_read.unwrap_or(0);
            (prompt + answer, prompt.saturating_sub(read) + answer)
        }
        None => (estimated, estimated),
    };
    let last = events
        .iter()
        .rposition(|e| e.role == event::USER && e.from.is_none())
        .unwrap_or(events.len());
    let history = events[..last]
        .iter()
        .filter(|e| {
            e.seq >= covered
                && !matches!(
                    e.role.as_str(),
                    event::SUMMARY | event::COMMAND | event::EVIDENCE
                )
        })
        .map(|e| window::tokens(e) as u64)
        .sum();
    Conversation {
        prompt,
        history,
        written,
        summary: head.map_or(caching::figures().summary, |h| compact::tokens(h) as u64),
        pauses,
        held: held(events, now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(at: u64, role: &str, from: Option<&str>) -> Event {
        Event {
            role: role.into(),
            at: event::timestamp(at),
            from: from.map(str::to_string),
            text: "word ".repeat(200),
            ..Event::default()
        }
    }

    /// The pauses are between the owner's own messages, others' left out.
    #[test]
    fn pauses_are_between_the_owners_messages() {
        let events = [
            said(0, event::USER, None),
            said(30, event::ASSISTANT, None),
            said(60, event::USER, None),
            said(600, event::USER, Some("schedule:aaaaaaaaaaa1")),
            said(1260, event::USER, None),
        ];
        assert_eq!(
            seen(&events),
            [Duration::from_secs(60), Duration::from_secs(1200)]
        );
    }

    /// The history a summary would replace is before the owner's last
    /// message; the prompt, as the provider last counted it.
    #[test]
    fn sizes_count_what_a_summary_replaces() {
        let mut answer = said(30, event::ASSISTANT, None);
        answer.tokens = Some(event::Tokens {
            uncached: Some(1000),
            cache_read: Some(8000),
            output: Some(500),
            ..Default::default()
        });
        let events = [
            said(0, event::USER, None),
            answer,
            said(60, event::USER, None),
        ];
        let sized = sizes(&events, Vec::new(), 60);
        assert_eq!((sized.prompt, sized.written), (9500, 1500));
        let each = window::tokens(&events[0]) as u64;
        assert_eq!(sized.history, each + window::tokens(&events[1]) as u64);
        assert_eq!(sized.summary, caching::figures().summary);
        assert_eq!(sized.held, None, "nothing was written");
    }

    /// The cache is held at the lifetime its latest write asked, until
    /// that ends after the last request.
    #[test]
    fn the_cache_is_held_at_its_latest_writes_lifetime_while_warm() {
        let mut wrote = said(30, event::ASSISTANT, None);
        wrote.tokens = Some(event::Tokens {
            cache_write: [("1h".into(), 900)].into(),
            ..Default::default()
        });
        let mut read = said(90, event::ASSISTANT, None);
        read.tokens = Some(event::Tokens {
            cache_read: Some(900),
            ..Default::default()
        });
        let events = [said(0, event::USER, None), wrote, read];
        let hour = Some(Duration::from_secs(3600));
        assert_eq!(held(&events, 90 + 3599), hour);
        assert_eq!(held(&events, 90 + 3600), None, "it ended");
        assert_eq!(held(&events[..1], 10), None);
    }
}
