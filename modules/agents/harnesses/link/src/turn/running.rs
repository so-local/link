//! A turn run: its lease taken, what it answers read, its answer asked
//! for and written, and its lease let go.

use super::*;
use crate::waiting;
use link_harness_contract::harness::tool_limits;

/// Whoever waits for a turn's answer, told it once it's whole.
pub(super) type Told = std::sync::Mutex<Option<Telling>>;

/// The agent's answer to a message whose turn failed: its sender was told
/// why, and the model reads it before the next message.
const FAILED: &str = "(This turn failed before an answer; your owner was told why.)";

/// What the chat is told of a turn that failed where nobody heard why: its
/// caller went with an answer before, or went, or it began by itself.
pub(super) const FAILED_UNHEARD: &str =
    "I couldn't answer your last message. Please send it again.";

/// What a turn says when its window, `window` tokens, is filled by the
/// agent's instructions and tools, `fixed` tokens, and its answer's room:
/// the smallest `[window] max` that fits, else that not even its model's
/// own window, `own`, does.
pub(crate) fn too_small(smallest: Option<u32>, window: u32, own: u32, fixed: usize) -> String {
    match smallest {
        Some(smallest) => format!(
            "the window, {window} tokens, is too small for the agent's instructions and tools (about {fixed} tokens) and its answer: lnk agent restart --window.max {smallest} gives it the smallest that fits"
        ),
        None => format!(
            "the agent's instructions and tools (about {fixed} tokens) and its answer don't fit its model's window of {own} tokens: lnk agent model set picks a model with a larger one"
        ),
    }
}

impl Harness {
    /// The turn, its lease taken as `holder`: begun, and each message it
    /// takes answered, by `read`, what was read of its conversation. Its
    /// lease renewed while it runs, and let go after. With `[turns] busy`
    /// steer, a message steered in that the model didn't read gets another
    /// turn, by this one or the next, looked for again once its lease is
    /// let go, so one steered in as it ends is never left; one steered
    /// into a turn that failed is left to whoever takes its lease once it
    /// lapses. A turn that told its answer goes on for a message steered in
    /// before it summarized; one that came while it summarized has a turn
    /// of its own. Each answer goes to who waits for it as it's written, or
    /// is kept for the chat ([`Self::heard_by`]). Its measures kept
    /// whichever way it ends.
    pub(super) async fn run(
        &self,
        agent: &Agent,
        thread: &Thread,
        holder: &str,
        read: Option<Read>,
        caller: Caller<'_>,
        work: Work,
    ) -> anyhow::Result<Asked> {
        let config = self.config(agent).unwrap_or_else(|err| {
            crate::warn!(crate::said::in_chat(agent, thread) => "reading its settings, so Link's own are used: {err:#}");
            Config::default()
        });
        let (every, steer) = (config.lease().0, busy(&config) == Busy::Steer);
        let measures = self.measures.clone().filter(|_| work == Work::Answer);
        let measuring = measures.map(|path| {
            crate::measures::Measuring::new(path, self.store.clone(), agent.clone(), thread.clone())
        });
        let pieces = caller.pieces;
        let watched;
        let pieces = match &measuring {
            Some(measuring) => {
                watched = measuring.clock.watch(pieces.clone());
                &watched
            }
            None => pieces,
        };
        // Released however the turn ends, its future dropped too.
        let _released = Released(&self.compacting, agent, thread);
        // Counted held while it runs, so a stop lets it go.
        let _holds = self.holding.hold(agent, thread, holder);
        let mut found = read;
        // What the turn before this one answered, gone on for a message
        // that joined it.
        let mut before: Option<anyhow::Result<Event>> = None;
        let answered = loop {
            let (cancel, cancelled) = watch::channel(false);
            let cancel = Arc::new(cancel);
            let runs = self.stops.runs(agent, thread, cancel.clone());
            let mut last = 0;
            let beginning = off_runtime(|| {
                let read = match found.take() {
                    Some(read) => read,
                    None => self.tail_read(agent, thread)?,
                };
                last = read.events.last().map_or(0, |event| event.seq);
                self.begin(agent, thread, &runs, read, work)
            });
            let (begun, read) = match beginning {
                Ok(beginning::Beginning::Turn(begun, read)) => (begun, read),
                Ok(beginning::Beginning::Nothing(why)) => {
                    drop(runs);
                    // A message that came since it read found a turn
                    // running, and was left to it.
                    if self.let_go_after(agent, thread, holder, last) {
                        if work == Work::Answer {
                            continue;
                        }
                        self.answer_left(agent, thread, holder).await;
                    }
                    match (before, why) {
                        (Some(before), _) => break before,
                        (None, Some(why)) => return Ok(Asked::NotStarted(why)),
                        (None, None) => return Ok(Asked::Steered),
                    }
                }
                Err(err) => {
                    self.end_lease(agent, thread, holder);
                    return Err(err);
                }
            };
            let renewing = Renewing::start(&self.store, agent, thread, holder, every, cancel);
            let turn = Turn {
                begun: &begun,
                work,
                agent,
                thread,
                pieces,
                cancelled,
                measuring: measuring.as_ref(),
                caller: &caller,
                whole: Default::default(),
                unsummarized: Default::default(),
                refit: Default::default(),
                written: &self.written,
                cache: Default::default(),
            };
            let (result, lost) = tokio::select! {
                result = self.once(&turn, read) => (result, false),
                why = renewing.lost() => (Err(why), true),
            };
            drop(renewing);
            drop(runs);
            if let Err(err) = &result
                && err.is::<beginning::Overtaken>()
            {
                // Whoever took it over answers.
                self.compacting.release(agent, thread);
                return Ok(Asked::Steered);
            }
            // A message steered in after the last the model read; failed,
            // or a summary, which says none, after it began.
            let after = match &result {
                Ok(answer) => answer.seen.max(begun.at),
                Err(_) => begun.at,
            };
            let ended = *turn.cancelled.borrow();
            let since = self.since(agent, thread, begun.at);
            let joined =
                steer && self.joined(agent, thread, since.as_deref().unwrap_or_default(), after);
            if result.is_err() && joined {
                // Its lease left to lapse: whoever takes it next answers.
                self.compacting.release(agent, thread);
                break result;
            }
            // Failed, its lease still its own: its message is answered by
            // the failure, which its sender is told, so the next turn
            // asks the model with the message it's sent alone.
            if let Err(err) = &result
                && !lost
                && !ended
            {
                if caller.told() {
                    crate::warn!(crate::said::in_chat(agent, thread) => "going on after its answer: {err:#}");
                }
                if let Err(err) = off_runtime(|| self.write_failed(&turn)) {
                    crate::warn!(crate::said::in_chat(agent, thread) => "writing the failed turn: {err:#}");
                }
            }
            if !lost && let Some(since) = since {
                link_format::Reported::reported(
                    off_runtime(|| self.leave(agent, thread, &begun, since, (after, ended))),
                    "note what the turn left",
                );
            }
            // One steered in after the look above, before the lease was
            // let go, found this turn running and was left to it: looked
            // for again, now that a message finds none.
            let again = match joined || !steer {
                true => {
                    self.end_lease(agent, thread, holder);
                    joined && self.take_again(agent, thread, holder)
                }
                false => self.let_go_after(agent, thread, holder, after),
            };
            if !again {
                break result;
            }
            if work != Work::Answer {
                self.answer_left(agent, thread, holder).await;
                break result;
            }
            before = Some(result);
        };
        if let Some(measuring) = measuring {
            measuring.end(answered.is_err());
        }
        answered.map(|answer| Asked::Answered(Box::new(answer)))
    }

    /// Lets go of `holder`'s lease on `thread`, and tells whoever waits for
    /// its turn to end. A message from here on finds no turn running.
    pub(super) fn end_lease(&self, agent: &Agent, thread: &Thread, holder: &str) {
        link_format::Reported::reported(
            off_runtime(|| self.store.end_turn(agent, thread, holder)),
            "end the turn",
        );
        self.compacting.release(agent, thread);
    }

    /// [`Self::end_lease`], and whether `holder` has it again, for a
    /// message that came after event `last` while it was held: its sender
    /// may have left it to the turn it found.
    pub(super) fn let_go_after(
        &self,
        agent: &Agent,
        thread: &Thread,
        holder: &str,
        last: u64,
    ) -> bool {
        self.end_lease(agent, thread, holder);
        let since = self.since(agent, thread, last).unwrap_or_default();
        self.joined(agent, thread, &since, last) && self.take_again(agent, thread, holder)
    }

    /// Answers what waits in `thread`, whose lease `holder` has, for a
    /// sender who left it: its answer is kept for the chat.
    pub(super) async fn answer_left(&self, agent: &Agent, thread: &Thread, holder: &str) {
        let (pieces, _) = mpsc::channel(1);
        let told = std::sync::Mutex::new(None);
        let nobody = Caller::new(&pieces, &told, false);
        let ran = Box::pin(self.run(agent, thread, holder, None, nobody, Work::Answer)).await;
        if let Err(err) = ran {
            crate::warn!(crate::said::in_chat(agent, thread) => "finishing its turn: {err:#}");
        }
    }

    fn take_again(&self, agent: &Agent, thread: &Thread, holder: &str) -> bool {
        off_runtime(|| self.store.take_turn(agent, thread, holder)).is_ok_and(|t| t != Took::Held)
    }

    /// Writes that the turn failed, as the agent's answer to every message
    /// still to answer, up to one that joined it whose sender waits, who has
    /// a turn of its own: kept, with where its window starts if a refused
    /// prompt moved that, and shown to the model. The chat is told it only
    /// where the turn's caller isn't there to be told why.
    fn write_failed(&self, turn: &Turn<'_>) -> anyhow::Result<()> {
        let (agent, thread, caller) = (turn.agent, turn.thread, turn.caller);
        let mut events = self.tail(agent, thread)?;
        let seen = events
            .iter()
            .find(|e| e.seq > turn.begun.at && self.senders.wait_for(agent, thread, e))
            .map_or_else(|| events.last().map_or(0, |e| e.seq), |e| e.seq - 1);
        let read = events.partition_point(|e| e.seq <= seen);
        if waiting::waiting(&events[..read]).is_empty() {
            return Ok(());
        }
        let mut failed = Event {
            role: event::ASSISTANT.into(),
            text: match caller.hears() {
                true => FAILED,
                false => FAILED_UNHEARD,
            }
            .into(),
            failed: true,
            at: event::now(),
            seen,
            window: turn.refit.mark(),
            ..Event::default()
        };
        self.append_by(agent, thread, turn.begun, &mut failed, &mut events)?;
        self.heard_by((agent, thread), caller, &failed, &events);
        Ok(())
    }

    /// The conversation's events from where its window's mark goes on (all
    /// of them without one): enough to find the next number and the last
    /// answer.
    pub(super) fn tail(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Vec<Event>> {
        Ok(self.tail_read(agent, thread)?.events)
    }

    /// [`Self::tail`], as a [`Read`].
    pub(super) fn tail_read(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Read> {
        // Its last events, which say where: for a short conversation,
        // they're all there is.
        let mut last = self
            .store
            .last_events(agent, thread, crate::store::MARK_EVENTS)?;
        let mark = last.iter().rev().find_map(|event| event.window.as_ref());
        let first = match mark {
            Some(mark) => mark.first(),
            None if last.first().is_none_or(|event| event.seq <= 1) => 1,
            // Further back: a long run of calls.
            None => (self.store.mark(agent, thread)).map_or(1, |mark| mark.first()),
        };
        let events = match last.first().is_none_or(|event| event.seq <= first) {
            true => last.split_off(last.partition_point(|event| event.seq < first)),
            false => self.store.read_from(agent, thread, first)?,
        };
        // Read from the first, it's all there is, none included.
        match events.first().map_or(first == 1, |e| e.seq == first) {
            true => Ok(Read {
                events,
                from: first,
            }),
            false => Ok(Read {
                events: self.store.read(agent, thread)?,
                from: 1,
            }),
        }
    }

    /// The events written since `events` ends, added to it: what came
    /// while the turn ran.
    pub(super) fn catch_up(
        &self,
        agent: &Agent,
        thread: &Thread,
        events: &mut Vec<Event>,
    ) -> anyhow::Result<()> {
        let next = next_seq(events);
        let newer = self.store.read_from(agent, thread, next)?;
        if newer.first().is_some_and(|e| e.seq == next) {
            events.extend(newer);
        }
        Ok(())
    }

    /// One turn, its lease held: its settings, instructions and tools,
    /// then its rounds.
    async fn once(&self, turn: &Turn<'_>, read: Read) -> anyhow::Result<Event> {
        let agent = turn.agent;
        // As the conversation it's of chose: its model, effort and fast,
        // from what it read as it began, which its window reuses.
        let (config, read) = self.conversing_with(agent, turn.thread, read)?;
        // The agent's tools, or those its conversation was narrowed to; a
        // session with one only to call it, memory's kept for the turns
        // after until idle, the rest ended with the turn.
        let only = off_runtime(|| self.store.tools(agent, turn.thread))?;
        let mut toolbox = self.toolbox(agent, &config).await;
        if let Some(only) = &only {
            toolbox.only(only);
        }
        // Its prompt, from the sections its spec says, through the store,
        // and what the tools it's offered say of themselves.
        // Ended as any turn's, if it can't be read.
        let answered = match self.instructions(agent, turn.thread, &config, &toolbox) {
            Ok(instructions) => {
                self.answer(turn, &config, &instructions, &toolbox, &read)
                    .await
            }
            Err(err) => Err(err),
        };
        // Its answer whole, unless it was before it summarized.
        if let Some(measuring) = turn.measuring
            && !turn.whole.load(Ordering::Relaxed)
        {
            measuring.ended();
        }
        if answered.is_ok() {
            self.keep_quiet(turn, &config, &toolbox).await;
        }
        toolbox.close().await;
        self.keep_lists(agent);
        answered
    }

    /// Lists `agent`'s tools as a turn does, and keeps what each says of
    /// itself: done at a start, so the prompt `lnk agent show --instructions`
    /// prints has the tools section its first turn sends.
    pub async fn list_tools(&self, agent: &Agent) {
        let config = match self.config(agent) {
            Ok(config) => config,
            Err(err) => return crate::warn!("listing the tools: {err:#}"),
        };
        self.toolbox(agent, &config).await.close().await;
        self.keep_lists(agent);
    }

    /// Begins `agent`'s tools' starts and waits for none, for a harness
    /// bound because a message is about to come: its first turn joins
    /// the starts under way.
    pub fn start_tools(&self, agent: &Agent) {
        let config = match self.config(agent) {
            Ok(config) => config,
            Err(err) => return crate::warn!("starting the tools: {err:#}"),
        };
        self.read_lists(agent, &config);
        crate::tools::start_ahead(
            &self.tools_client,
            (&self.listed, &self.kept),
            agent,
            self.agents.tools(agent),
            self.start_limit,
            &config.opinions(),
        );
    }

    /// Asks `agent`'s model's provider for its list, so the first turn
    /// finds the way there open and its key already checked. The list
    /// itself is dropped, and a failure is the turn's to meet and say.
    pub async fn reach_model(&self, agent: &Agent) {
        let asked = match self.config(agent) {
            Ok(config) => crate::model::listed(&self.client, &config.model).await,
            Err(err) => Err(err),
        };
        if let Err(err) = asked {
            crate::warn!(crate::said::Ids::agent(agent.id()) => "reaching its model ahead: {err:#}");
        }
    }

    /// What the last process listed of `agent`'s tools, read once.
    fn read_lists(&self, agent: &Agent, config: &Config) {
        let servers = self.agents.tools(agent);
        if !servers.is_empty() && !self.listed.read(agent) {
            let kept = off_runtime(|| self.store.tool_lists(agent));
            self.listed
                .read_kept(agent, kept, servers, &config.tool_marks);
        }
    }

    /// `agent`'s tools, opened for a turn: what the last process listed
    /// read once, for a tool that would list the same now, or fails to.
    pub(super) async fn toolbox(&self, agent: &Agent, config: &Config) -> Toolbox<'_> {
        let servers = self.agents.tools(agent);
        self.read_lists(agent, config);
        let room = self.tools_room(config).await;
        let mut toolbox = Toolbox::open(
            &self.tools_client,
            (&self.listed, &self.kept),
            agent,
            servers,
            (self.open_timeout, self.start_limit),
            config.opinions(),
            // Every model the turn may be asked of takes them.
            (
                std::iter::once(&config.model)
                    .chain(&config.fallback)
                    .map(|model| tool_limits::request_max(&model.provider))
                    .min()
                    .unwrap_or(tool_limits::TOOLS_MAX),
                room,
            ),
        )
        .await;
        toolbox.register_reads(&config.read_sources);
        toolbox
    }

    /// The bytes of tools the model is offered: a quarter of its window,
    /// at about four bytes a token, within [`crate::tools::OFFERED_MAX`] and
    /// never under [`crate::tools::OFFERED_LEAST`], so a small model keeps room
    /// for the conversation. All of the former for a window nobody
    /// described.
    async fn tools_room(&self, config: &Config) -> usize {
        let opinions = config.opinions();
        let window = opinions.window.clone().unwrap_or_default();
        let known = limits::known(config.model_facts.as_ref(), &config.model);
        let limits = self
            .reported
            .of(
                &self.client,
                &config.model,
                known.as_ref(),
                window.unknown.unwrap_or(1024),
            )
            .await
            .within(&opinions, &config.model.provider, &config.links());
        match limits.source {
            limits::Source::Known => (limits.window as usize)
                .clamp(crate::tools::OFFERED_LEAST, crate::tools::OFFERED_MAX),
            _ => crate::tools::OFFERED_MAX,
        }
    }

    /// `agent`'s tools' lists, kept for the next process when a tool
    /// listed anything new.
    fn keep_lists(&self, agent: &Agent) {
        if let Some(lists) = self.listed.to_keep(agent, self.agents.tools(agent))
            && let Err(err) = off_runtime(|| self.store.set_tool_lists(agent, &lists))
        {
            crate::warn!("keeping the tools' lists: {err:#}");
        }
    }

    /// What a turn of `thread`'s is asked with, its settings,
    /// instructions and tools given: the window is the model's, less what
    /// the system prompt and tools take; and the events of the
    /// conversation the chat is on, from where its window's walk goes
    /// on, with its mark. Nothing is written.
    pub(super) async fn prepare<'a>(
        &self,
        agent: &Agent,
        thread: &Thread,
        config: &'a Config,
        prompt: &'a crate::prompt::Prompt,
        toolbox: &Toolbox<'_>,
        given: Option<&Read>,
    ) -> anyhow::Result<Prepared<'a>> {
        let instructions = prompt.system.as_str();
        let opinions = config.opinions();
        let window = opinions.window.clone().unwrap_or_default();
        let model = opinions.model_for(&config.model.provider);
        let known = limits::known(config.model_facts.as_ref(), &config.model);
        let own = self
            .reported
            .of(
                &self.client,
                &config.model,
                known.as_ref(),
                window.unknown.unwrap_or(1024),
            )
            .await;
        let limits = own.within(&opinions, &config.model.provider, &config.links());
        let turns = opinions.turns.clone().unwrap_or_default();
        let rounds = turns.rounds.unwrap_or(1) as usize;
        let fixed = window::text_tokens(instructions)
            + toolbox
                .offered()
                .iter()
                .map(|t| {
                    window::text_tokens(&t.name)
                        + window::text_tokens(&t.description)
                        + window::text_tokens(&t.schema.to_string())
                })
                .sum::<usize>();
        // A known window its instructions and tools fill leaves the
        // conversation nothing: refused in Link's words, never sent for
        // the provider to refuse. One assumed for a model nobody
        // described is sent as it is: the model may well take more.
        if self.budget.is_none()
            && limits.source == limits::Source::Known
            && limits.room(fixed) == 0
        {
            anyhow::bail!(too_small(
                own.smallest(&opinions, &config.model.provider, fixed),
                limits.window,
                own.window,
                fixed
            ));
        }
        let full = self.budget.unwrap_or_else(|| limits.budget(fixed));
        // Compacted, the conversation fills the spec's share of what the
        // window holds of it: the rest is room for the summary.
        let compacting = window.compact_at.and_then(|at| at.share());
        // Walked with a steady budget, so a small change to the prompt
        // keeps the window and its mark.
        let budget = window::steady(
            compacting.map_or(full, |share| ((full as f64 * share) as usize).max(1)),
        );
        let compact = compacting.map(|_| Compact {
            full,
            room: u32::try_from(full - budget)
                .unwrap_or(u32::MAX)
                .min(limits.answer)
                .max(1),
            save: window.save_notes.unwrap_or(false)
                && toolbox
                    .offered()
                    .iter()
                    .any(|t| t.name == compact::REMEMBER),
        });
        let (events, mark, kept) = off_runtime(|| self.read(agent, thread, budget, given))?;
        // The conversation the chat is on: its every event read when a
        // fork or a resume began it.
        let events = match crate::commands::needs_all(&events) {
            true => match given.and_then(|given| given.from(1)) {
                Some(events) => events,
                None => off_runtime(|| self.store.read(agent, thread))?,
            },
            false => events,
        };
        let (events, mark) = crate::commands::conversation(events, mark, budget);
        let cache = caching::Caching::of(config, thread, &events).and_then(|c| c.asked());
        let ask = Ask {
            config,
            instructions,
            spans: &prompt.spans,
            answer: limits.answer,
            window: limits.window,
            price: limits.price,
            offers: known
                .as_ref()
                .map(|k| k.facts.cache.clone())
                .unwrap_or_default(),
            above: known.map(|k| k.facts.above).unwrap_or_default(),
            thinking: model::Think {
                thinks: limits.thinks,
                level: model.thinking.unwrap_or(link_agent_spec::Thinking::Off),
                budget: model.thinking_budget.unwrap_or(0),
            },
            fast: config.fast
                && config.model.named().is_some_and(|name| {
                    link_model_contract::chat::offers_fast(&config.model.provider, &name)
                }),
            rounds,
            others_rounds: (turns.others_rounds).map_or(rounds, |most| rounds.min(most as usize)),
            goals: crate::goal::limits(&opinions),
            at_once: turns.calls.unwrap_or(1) as usize,
            steer: turns.busy == Some(Busy::Steer),
            quiet: idle::quiet_after(thread, config, toolbox).is_some(),
            compact,
            second: match crate::fallback::Second::of(config, &self.reported, &self.client).await {
                // Sent its own model's section in place of the first's.
                Some(mut second) => {
                    let (_, own) = off_runtime(|| {
                        crate::prompt::model_section(
                            self.store.as_ref(),
                            agent,
                            config,
                            &second.model,
                        )
                    })?;
                    second.swap = prompt.swap(own);
                    Some(second)
                }
                None => None,
            },
            cache,
        };
        Ok(Prepared {
            ask,
            events,
            mark,
            kept,
            budget,
        })
    }

    /// The turn, with its settings, instructions and tools: as
    /// [`Self::prepare`] asks it, and answered,
    /// or, for `work` [`Work::Compact`], what's before the owner's last
    /// message summarized.
    async fn answer(
        &self,
        turn: &Turn<'_>,
        config: &Config,
        prompt: &crate::prompt::Prompt,
        toolbox: &Toolbox<'_>,
        read: &Read,
    ) -> anyhow::Result<Event> {
        let (agent, thread) = (turn.agent, turn.thread);
        let Prepared {
            ask,
            mut events,
            mark,
            kept,
            budget,
            ..
        } = self
            .prepare(agent, thread, config, prompt, toolbox, Some(read))
            .await?;
        let _ = turn.cache.set(ask.cache.clone());
        // One that waited since before the conversation its chat is on
        // began is read in this one, where the turn took it.
        let missing: Vec<Event> = read
            .events
            .iter()
            .filter(|e| e.queued && e.seq >= turn.begun.least())
            .filter(|e| !events.iter().any(|event| event.seq == e.seq))
            .cloned()
            .collect();
        events.splice(0..0, missing);
        // Where this turn's events start, for its measures.
        if let Some(measuring) = turn.measuring {
            measuring.starts(turn.begun.at + 1);
        }
        if turn.work != Work::Answer {
            let mark = mark.or_else(|| events.first().map(|first| window::Mark::at(first, budget)));
            return self.compact_now(turn, &ask, toolbox, events, mark).await;
        }
        let Some(first) = events.first() else {
            anyhow::bail!("nothing to answer");
        };
        let mark = mark.unwrap_or_else(|| window::Mark::at(first, budget));
        self.rounds(turn, &ask, toolbox, events, (mark, kept)).await
    }

    /// What a turn needs of `thread`'s events: from its window's start,
    /// or from the agent's last answer if that's earlier, with where the
    /// window's walk goes on, and the mark as kept. All of them, and a
    /// mark made from them, when the mark is missing or isn't theirs.
    fn read(
        &self,
        agent: &Agent,
        thread: &Thread,
        budget: usize,
        given: Option<&Read>,
    ) -> anyhow::Result<(Vec<Event>, Option<window::Mark>, window::Mark)> {
        let read_from = |first: u64| match given.and_then(|given| given.from(first)) {
            Some(events) => Ok(events),
            None => self.store.read_from(agent, thread, first),
        };
        let kept = self.store.mark(agent, thread);
        if let Some(mark) = kept.clone()
            && mark.budget == budget
            && mark.seq >= 1
            && mark.fits(EVENT_TOKENS_MAX)
        {
            let first = match mark.answered {
                0 => 1,
                _ => mark.first(),
            };
            let events = read_from(first)?;
            let theirs = events.first().is_some_and(|e| e.seq == first)
                && events.iter().any(|e| e.seq == mark.seq && e.at == mark.at)
                && (mark.answered == 0
                    || events
                        .iter()
                        .any(|e| e.seq == mark.answered && e.is_answer()))
                && (mark.summary == 0
                    || events
                        .iter()
                        .any(|e| e.seq == mark.summary && e.role == event::SUMMARY));
            // One that holds no answer that ended a turn may leave out a
            // message still to answer, which this turn's calls stand on.
            let whole = first == 1 || events.iter().any(waiting::finished);
            if theirs && whole {
                return Ok((events, Some(mark.clone()), mark));
            }
        }
        let events = read_from(1)?;
        let mark = window::Mark::of(&events, budget);
        Ok((events, mark, kept.unwrap_or_default()))
    }
}
