//! A turn's compaction: what leaves the window summarized, before a round
//! or after the answer, and the instructions it's asked with.

use super::*;
use crate::waiting;

/// The conversations whose summaries failed, in this harness: how many
/// times in a row, and the last event there was then.
#[derive(Default)]
pub(super) struct Unsummarized(
    std::sync::Mutex<std::collections::HashMap<(Agent, Thread), (u32, u64)>>,
);

impl Unsummarized {
    fn failures(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<(Agent, Thread), (u32, u64)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn failed(&self, agent: &Agent, thread: &Thread, last: u64) {
        let mut failures = self.failures();
        let failed = failures.entry((agent.clone(), thread.clone()));
        let (times, at) = failed.or_default();
        (*times, *at) = (times.saturating_add(1), last);
    }

    /// Summarized, or asked for by the owner: tried from here on.
    fn release(&self, agent: &Agent, thread: &Thread) {
        self.failures().remove(&(agent.clone(), thread.clone()));
    }

    /// Whether `thread`'s summary waits: it failed as often as
    /// `limits.toml` says, and `events` haven't grown since by its part of
    /// `full`, the conversation's share of the window.
    fn waits(&self, agent: &Agent, thread: &Thread, events: &[Event], full: usize) -> bool {
        let retried = crate::limits::retried();
        let failures = self.failures();
        let Some((times, last)) = failures.get(&(agent.clone(), thread.clone())) else {
            return false;
        };
        let since = events.iter().rev().take_while(|event| event.seq > *last);
        let grown: usize = since.map(window::tokens).sum();
        *times >= retried.failures && grown < full * retried.grown as usize / 100
    }
}

/// What a summary's last round is told: no tool can be called now, so it
/// writes the summary with what it has.
pub(super) const LAST_SUMMARY_ROUND: &str = "[Link: the summary has made all the rounds of calls \
it may, so no tool can be called now. Write the summary with what you have.]";

impl Harness {
    /// A summary, asked of the model with `system` and the events of
    /// `said`, `request` after them: the prompt it was last sent and its
    /// answer, so the provider's cache holds up to there, or what leaves
    /// alone. With `save`, it may first save what matters to its notes,
    /// `notepad__remember` the only call made, in as many rounds as a turn
    /// takes, each added to `saved`; else it calls nothing. Offered its tools as every round is,
    /// so the cache holds for them too. None when it was cut short, wrote
    /// nothing, or its work was halted meanwhile ([`Self::same_work`]): a
    /// message steered in meanwhile leaves it standing. The summary's
    /// `covers` is the caller's to set. Asked of the fallback as a turn
    /// is (`using`, the turn's).
    #[expect(
        clippy::too_many_arguments,
        reason = "the turn's parts a compaction reads and the fallback it sets, each used apart"
    )]
    async fn compact(
        &self,
        turn: &Turn<'_>,
        ask: &Ask<'_>,
        how: &Compact,
        toolbox: &Toolbox<'_>,
        system: &str,
        mut said: Vec<Event>,
        (request, save, saved): (String, bool, &mut Vec<event::Call>),
        meta: &serde_json::Value,
        using: &mut Option<crate::fallback::Why>,
        events: &mut Vec<Event>,
    ) -> anyhow::Result<Option<Event>> {
        let tools = toolbox.offered();
        // The fallback, its summary no longer than the first's room.
        let second = ask.second.as_ref().map(|second| crate::fallback::Second {
            answer: second.answer.min(how.room),
            ..second.duplicate()
        });
        let mut seq = said.iter().map(|e| e.seq).max().unwrap_or(0);
        let mut number = || {
            seq += 1;
            seq
        };
        said.push(Event {
            seq: 0,
            ..Event::user(&request)
        });
        // Nobody reads it as it's written: it's the agent's own.
        let (unread, _) = mpsc::channel(1);
        let started = std::time::Instant::now();
        let mut summary = Event {
            role: event::SUMMARY.into(),
            at: event::now(),
            ..Event::default()
        };
        // Its calls are the thread's, apart from its turns'.
        let chat = format!("{}/compaction", turn.thread.name());
        let mut round = 0;
        loop {
            // Its last round is told it can call nothing, with the same
            // tools offered, so the provider's cache still holds them.
            if round == ask.others_rounds {
                said.push(Event {
                    seq: 0,
                    ..Event::user(LAST_SUMMARY_ROUND)
                });
            }
            let parts = |part: &event::Part| self.store.part(turn.agent, turn.thread, &part.file);
            let project = |room| {
                off_runtime(|| {
                    self.requested
                        .digests()
                        .with(turn.agent, turn.thread, |digests| {
                            digests.sweep();
                            turn.refit.told(model::projected_within(
                                &said,
                                !tools.is_empty(),
                                &parts,
                                room,
                                digests,
                            ))
                        })
                })
            };
            let newest = model::fitting::newest(&said);
            let whose = model::fitting::chat(turn.agent, turn.thread);
            let room = self.off.room(&ask.config.model, &whose, newest);
            let projected = project(room.clone());
            let prompt = model::Prompt {
                chat: Some(&chat),
                spans: ask.spans,
                parent: Some(turn.thread.name()),
                data: None,
                cache: ask
                    .cache
                    .as_deref()
                    .map_or(model::Cache::Unasked, model::Cache::Lasts),
                system,
                messages: &projected.messages,
                tools: &tools,
                answer: how.room,
                window: ask.window,
                price: ask.price,
                above: &ask.above,
                offers: &ask.offers,
                thinking: ask.thinking,
                fast: ask.fast,
            };
            let (mut answer, _) = self
                .ask_model(
                    turn,
                    request::Attempt {
                        first: &ask.config.model,
                        second: second.as_ref(),
                        prompt: &prompt,
                        shown: &model::fitting::Shown {
                            projection: &projected,
                            room,
                            newest,
                            chat: &whose,
                            project: &project,
                        },
                        phase: link_harness_wire::evidence::Phase::Summary,
                        pieces: &unread,
                        separate: false,
                    },
                    using,
                    events,
                )
                .await?;
            summary.request = answer.request;
            summary.model = answer.model.clone();
            summary.provider = answer.provider.clone();
            if let Some(tokens) = &answer.tokens {
                summary.tokens.get_or_insert_default().add(tokens);
            }
            if let Some(cost) = answer.cost {
                *summary.cost.get_or_insert(0.0) += cost;
            }
            // Half a summary would stand for all that leaves.
            if answer.interrupted || answer.unfinished {
                return Ok(None);
            }
            let last = answer.calls.is_empty() || round >= ask.others_rounds;
            // The summary the model answered stands, whatever was
            // steered in meanwhile, which is answered next.
            if *turn.cancelled.borrow() {
                return Ok(None);
            }
            if last {
                summary.text = answer.text.trim().to_string();
                break;
            }
            answer.seq = number();
            let provider_ids = answer.calls.iter().map(|call| call.id.clone()).collect();
            model::settle_ids(&mut answer)?;
            let clock = execution::Clock::new();
            let mut proposed = Event {
                role: event::EVIDENCE.into(),
                text: answer.text.clone(),
                at: event::now(),
                model: answer.model.clone(),
                provider: answer.provider.clone(),
                response_id: answer.response_id.clone(),
                request: answer.request,
                evidence: Some(
                    clock
                        .proposal(
                            turn,
                            &answer,
                            provider_ids,
                            link_harness_wire::evidence::Phase::Summary,
                        )
                        .into(),
                ),
                ..Event::default()
            };
            off_runtime(|| {
                self.append_by(turn.agent, turn.thread, turn.begun, &mut proposed, events)
            })?;
            turn.wrote(&proposed);
            answer.seq = proposed.seq;
            let made = self
                .execute(
                    turn,
                    toolbox,
                    execution::Batch {
                        origin: proposed.seq,
                        clock,
                        phase: link_harness_wire::evidence::Phase::Summary,
                        calls: &answer.calls,
                        at_once: ask.at_once,
                        seen: None,
                        meta: meta.clone(),
                        policy: execution::Policy::Summary { save },
                    },
                    events,
                )
                .await?;
            for (call, result) in answer.calls.iter().zip(&made) {
                if call.name == compact::REMEMBER
                    && matches!(
                        result.evidence.as_ref().map(|e| &e.record),
                        Some(link_harness_wire::evidence::Record::Finished { outcome: link_harness_wire::evidence::Outcome::Completed { reply }, .. }) if !reply.is_error
                    )
                {
                    saved.push(call.clone());
                }
            }
            said.push(answer.clone());
            said.extend(made.into_iter().map(|mut event| {
                event.role = event::TOOL.into();
                event
            }));
            if *turn.cancelled.borrow() {
                return Ok(None);
            }
            round += 1;
        }
        summary.calls = std::mem::take(saved);
        summary.latency_ms = Some(started.elapsed().as_millis() as u64);
        Ok((!summary.text.is_empty()).then_some(summary))
    }

    /// The summary of what leaves the window, `leaving`, which starts at
    /// `at`, added to `events` and the window's head: asked of `said`,
    /// what the model is sent up to there. Notes are the owner's: saved
    /// only from a conversation the owner spoke in, never one of
    /// teammates', schedules' or subagents' alone. Whether it saved any.
    /// Cut short, or saying nothing, or failing, the turns leave
    /// unsummarized, and the next turn tries again: never this one's later
    /// rounds, each of which would pay for it again. One that keeps
    /// failing waits for the conversation to grow. Refused as too
    /// long, it's asked once more, of the older half of what leaves, and
    /// covers that. Asked of the
    /// fallback as the turn is (`using`, the turn's).
    #[expect(
        clippy::too_many_arguments,
        reason = "the turn's parts a compaction reads and the fallback it sets, each used apart"
    )]
    pub(super) async fn summarize(
        &self,
        turn: &Turn<'_>,
        ask: &Ask<'_>,
        how: &Compact,
        toolbox: &Toolbox<'_>,
        system: &str,
        (mut said, leaving, mut at): (Vec<Event>, &[Event], u64),
        events: &mut Vec<Event>,
        mark: &mut window::Mark,
        using: &mut Option<crate::fallback::Why>,
    ) -> anyhow::Result<bool> {
        let (agent, thread) = (turn.agent, turn.thread);
        if turn.unsummarized.load(Ordering::Relaxed)
            || self.unsummarized.waits(agent, thread, events, how.full)
        {
            return Ok(false);
        }
        let last = events.last().map_or(0, |event| event.seq);
        let mut save = how.save
            && leaving
                .iter()
                .any(|e| e.role == event::USER && e.from.is_none());
        let mut again = false;
        // What the summary refused saved first is never saved twice.
        let mut saved = Vec::new();
        let summary = loop {
            // Between two rounds of a turn, it's asked of all it's sent.
            let staying = events
                .iter()
                .find(|e| e.seq == at && e.role == event::USER)
                .filter(|_| said.iter().any(|s| s.seq == at));
            let request = compact::request(save, staying);
            // What a note saved now stands on: the messages the summary's
            // model reads, never one that came after them, nor what Link
            // says to it (unnumbered).
            let read: Vec<&Event> = said.iter().filter(|e| e.seq > 0).collect();
            let meta = call_meta(
                thread,
                &rounds::Stood::on(&read, &waiting::Places::of(events.iter())),
                turn.begun.work,
                &toolbox.offered(),
                ask.config.model.named().as_deref(),
            );
            let summary = self
                .compact(
                    turn,
                    ask,
                    how,
                    toolbox,
                    system,
                    std::mem::take(&mut said),
                    (request, save, &mut saved),
                    &meta,
                    using,
                    events,
                )
                .await;
            match summary {
                Err(err) if !again && err.is::<model::TooLong>() => {
                    let Some((older, until)) = turn.refit.older(leaving) else {
                        break Err(err);
                    };
                    again = true;
                    save &= saved.is_empty();
                    at = until.unwrap_or(at);
                    said = compact::head(events)
                        .cloned()
                        .into_iter()
                        .chain(older)
                        .collect();
                }
                summary => break summary,
            }
        };
        match summary {
            Ok(Some(mut summary)) => {
                summary.covers = at;
                let before = compact::head(events);
                let covered = before.map_or(0, |summary| summary.covers);
                let start = events.partition_point(|e| e.seq < at);
                let left = compact::leaving(events, start, covered);
                summary.files = compact::files(before, &waiting::shown(events, left));
                let saved = !summary.calls.is_empty();
                off_runtime(|| self.append_by(agent, thread, turn.begun, &mut summary, events))?;
                turn.wrote(&summary);
                mark.summary = summary.seq;
                self.unsummarized.release(agent, thread);
                Ok(saved)
            }
            Ok(None) => {
                turn.unsummarized.store(true, Ordering::Relaxed);
                self.unsummarized.failed(agent, thread, last);
                Ok(false)
            }
            Err(err) => {
                turn.unsummarized.store(true, Ordering::Relaxed);
                self.unsummarized.failed(agent, thread, last);
                crate::warn!(crate::said::in_chat(agent, thread) => "summarizing: {err:#}");
                Ok(false)
            }
        }
    }

    /// After the turn's answer, told to whoever waits for it: what left
    /// the window it was asked with summarized, asked as that prompt,
    /// `window` (its instructions, its events, and where they start in
    /// `events`), and the answer after it, so the provider's cache holds
    /// for all of it. The turn's lease is held till it's done. Asked of
    /// the fallback as the turn was (`using`, the turn's).
    #[expect(
        clippy::too_many_arguments,
        reason = "the turn's parts a compaction reads and the fallback it sets, each used apart"
    )]
    pub(super) async fn compact_after(
        &self,
        turn: &Turn<'_>,
        ask: &Ask<'_>,
        how: &Compact,
        toolbox: &Toolbox<'_>,
        (system, shown, sent): (&str, Vec<Event>, usize),
        answer: &Event,
        mut events: Vec<Event>,
        mut mark: window::Mark,
        using: &mut Option<crate::fallback::Why>,
    ) {
        let start = window::walk(&events, &mark).0;
        let Some(at) = events.get(start).map(|e| e.seq) else {
            return;
        };
        let leaving = waiting::shown(&events, &events[sent..start.max(sent)]);
        if leaving.is_empty() {
            return;
        }
        let mut said = shown;
        said.push(answer.clone());
        let summarized = self
            .summarize(
                turn,
                ask,
                how,
                toolbox,
                system,
                (said, &leaving, at),
                &mut events,
                &mut mark,
                using,
            )
            .await;
        if let Err(err) = summarized {
            crate::warn!(crate::said::in_chat(turn.agent, turn.thread) => "keeping its summary: {err:#}");
        }
    }

    /// `/chat:compact`'s turn: what of `events` is before the owner's
    /// last message summarized now, as what leaves the window is, that
    /// message and what follows it staying. What the owner is told comes
    /// back, as a command's event, never kept.
    pub(super) async fn compact_now(
        &self,
        turn: &Turn<'_>,
        ask: &Ask<'_>,
        toolbox: &Toolbox<'_>,
        mut events: Vec<Event>,
        mark: Option<window::Mark>,
    ) -> anyhow::Result<Event> {
        let told = |text: &str| Event {
            role: event::COMMAND.into(),
            text: text.into(),
            at: event::now(),
            ..Event::default()
        };
        let Some(how) = ask.compact.as_ref() else {
            return Ok(told(crate::commands::NO_COMPACTION));
        };
        self.unsummarized.release(turn.agent, turn.thread);
        let head = compact::head(&events).cloned();
        let covered = head.as_ref().map_or(1, |h| h.covers);
        // The owner's last message the model reads, where it reads it.
        let places = waiting::Places::of(&events);
        let staying = events
            .iter()
            .filter(|e| e.role == event::USER && e.from.is_none())
            .filter_map(|e| places.place(e))
            .max()
            .and_then(|place| events.iter().position(|e| e.seq == place));
        let until = staying.unwrap_or_default();
        let from = events[..until].partition_point(|e| e.seq < covered);
        let leaving: Vec<Event> = waiting::shown(&events, &events[from..until])
            .into_iter()
            .filter(|e| e.role != event::COMMAND)
            .collect();
        let (Some(at), Some(mut mark)) = (
            staying
                .map(|i| events[i].seq)
                .filter(|_| !leaving.is_empty()),
            mark,
        ) else {
            return Ok(told(crate::commands::NOTHING_TO_COMPACT));
        };
        let said: Vec<Event> = head.iter().chain(&leaving).cloned().collect();
        let saved = self
            .summarize(
                turn,
                ask,
                how,
                toolbox,
                ask.instructions,
                (said, &leaving, at),
                &mut events,
                &mut mark,
                &mut None,
            )
            .await?;
        // Up to the last message, or as much of it as the model took.
        let until = compact::head(&events).map_or(1, |h| h.covers);
        if until <= covered {
            return Ok(told(crate::commands::NOT_COMPACTED));
        }
        let summarized = leaving.iter().filter(|e| e.seq < until).count();
        Ok(told(&crate::commands::compacted(
            summarized,
            saved,
            until == at,
        )))
    }

    /// `agent`'s instructions, composed from the sections its spec says,
    /// through the store, for its model and the tools in `toolbox`, in
    /// conversation `thread`: its notes only in one of the owner's.
    pub(super) fn instructions(
        &self,
        agent: &Agent,
        thread: &Thread,
        config: &Config,
        toolbox: &Toolbox<'_>,
    ) -> anyhow::Result<crate::prompt::Prompt> {
        let folder = self.agents.paths(agent)?.folder();
        let tools = toolbox.instructions();
        let given = crate::prompt::Given {
            model: Some(&config.model),
            tools: &tools,
            others: !link_agent_identity::access::is_owners_thread(thread.name()),
            notepad: toolbox.offers(crate::prompt::NOTEPAD),
        };
        off_runtime(|| crate::prompt::compose(self.store.as_ref(), agent, config, &folder, given))
    }
}
