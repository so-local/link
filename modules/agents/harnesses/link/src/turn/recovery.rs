//! Resolves incomplete work without claiming an unknown remote effect failed.

use std::collections::BTreeMap;

use link_harness_wire::evidence::{CallRef, Outcome};
use link_interactions::questions::{self, Fate};

use super::*;
use crate::waiting;

/// A call's answer when its turn ended before it was made.
pub const NEVER_MADE: &str = "It was never made: its turn ended first.";

/// A call's answer when it was made, and what it answered was lost.
pub const ANSWER_LOST: &str = "It was made, and its answer was lost.";

/// What a conversation has left to go on with.
enum Left {
    /// What was read of it, its lease taken.
    Read(Read),
    Nothing,
    /// Another turn has it.
    Another,
}

impl Harness {
    /// Keeps answer `kept` of `thread`, which nobody waited for, for the
    /// agent's bridge to send to its chat ([`Self::recovered`]), when it
    /// answered a message a person sent. One that read only other agents'
    /// messages went back to them as their reply, and isn't the owner's.
    fn keep_for_chat(&self, agent: &Agent, thread: &Thread, kept: Owing) -> anyhow::Result<()> {
        let events = self.tail(agent, thread)?;
        // Not among the last, it came before them, or its conversation was
        // deleted since: nothing is kept for one that's gone.
        if !events.iter().any(|e| e.seq == kept.seq) {
            let from = self.store.read_from(agent, thread, kept.seq)?;
            if !from.iter().any(|e| e.seq == kept.seq) {
                return Ok(());
            }
        }
        self.keep_read(agent, thread, kept, &events)
    }

    /// [`Self::keep_for_chat`], the conversation's `events` read already.
    pub(super) fn keep_read(
        &self,
        agent: &Agent,
        thread: &Thread,
        kept: Owing,
        events: &[Event],
    ) -> anyhow::Result<()> {
        if !answers_a_person(events, kept.seq) {
            return Ok(());
        }
        self.store.set_recovered(agent, thread, kept)
    }

    /// Goes on with what `agent`'s conversations have left over: a turn
    /// that crashed, and each message marked that no one waits for here
    /// and nothing holds. The model is asked to go on while a message is
    /// still to answer, its answer kept in the conversation and for the
    /// agent's bridge to send to the chat ([`Self::recovered`]). A turn
    /// that had answered before it crashed only has its lease let go.
    /// Nothing starts before it's known what the owner stopped. The
    /// conversations whose crashed turn is over.
    pub async fn recover(&self, agent: &Agent) -> Vec<Thread> {
        let left = off_runtime(|| {
            let marked = self.store.marked(agent).into_iter();
            let mut left: BTreeMap<Thread, (Vec<String>, bool)> =
                marked.map(|(thread, ids)| (thread, (ids, false))).collect();
            for thread in self.store.lapsed_turns(agent) {
                left.entry(thread).or_default().1 = true;
            }
            left
        });
        let threads: Vec<Thread> = left.keys().cloned().collect();
        self.stops_known(agent, &threads).await;
        let mut finished = Vec::new();
        for (thread, (marked, lapsed)) in left {
            if self.go_on(agent, &thread, &marked, lapsed).await && lapsed {
                finished.push(thread);
            }
        }
        finished
    }

    /// Goes on in `thread` with what waited until its owner resumed it, in
    /// a task of its own.
    pub fn resumed(self: &Arc<Self>, agent: &Agent, thread: &Thread) {
        let (harness, agent, thread) = (self.clone(), agent.clone(), thread.clone());
        tokio::spawn(async move {
            let marked = off_runtime(|| harness.store.marked(&agent));
            if let Some((_, marked)) = marked.into_iter().find(|(of, _)| *of == thread) {
                harness.go_on(&agent, &thread, &marked, false).await;
            }
        });
    }

    /// Goes on in `thread`, whose marks are `marked`, if it's to. `lapsed`:
    /// a turn of its crashed. Whether no other turn has it.
    async fn go_on(&self, agent: &Agent, thread: &Thread, marked: &[String], lapsed: bool) -> bool {
        let holder = match holder() {
            Ok(holder) => holder,
            Err(err) => {
                crate::warn!(crate::said::in_chat(agent, thread) => "naming the turn that goes on: {err:#}");
                return false;
            }
        };
        let read = match off_runtime(|| self.left(agent, thread, &holder, (marked, lapsed))) {
            Ok(Left::Read(read)) => read,
            Ok(Left::Nothing) => return true,
            Ok(Left::Another) => return false,
            Err(err) => {
                self.end_lease(agent, thread, &holder);
                crate::warn!(crate::said::in_chat(agent, thread) => "looking for what it left: {err:#}");
                return false;
            }
        };
        let (pieces, _) = mpsc::channel(64);
        let told = std::sync::Mutex::new(None);
        let ran = self
            .run(
                agent,
                thread,
                &holder,
                Some(read),
                Caller::new(&pieces, &told, false),
                Work::Answer,
            )
            .await;
        // Its answer was kept as it was written: nobody waited.
        if let Err(err) = ran {
            crate::warn!(crate::said::in_chat(agent, thread) => "finishing its turn: {err:#}");
        }
        true
    }

    /// What was read of `thread`, which has a message left to answer, its
    /// lease taken as `holder` for it: no lease, where there's nothing to
    /// go on with now.
    fn left(
        &self,
        agent: &Agent,
        thread: &Thread,
        holder: &str,
        (marked, lapsed): (&[String], bool),
    ) -> anyhow::Result<Left> {
        let news = self.stops.news(agent, thread);
        let rests = news.paused || news.archived || news.deleting.is_some();
        let unasked = marked.iter().any(|id| !self.stops.asks(id));
        // Not even its lease is taken: a paused conversation costs nothing.
        let marks = unasked && !rests;
        if !lapsed && !marks {
            return Ok(Left::Nothing);
        }
        let last = match self.store.take_turn(agent, thread, holder)? {
            Took::Held => return Ok(Left::Another),
            // It ended meanwhile, and marked what it left.
            Took::Took if !marks => (self.store.last_events(agent, thread, 1)?)
                .last()
                .map_or(0, |event| event.seq),
            _ => match self.left_to_answer(agent, thread, marked)? {
                (read, true) => return Ok(Left::Read(read)),
                (read, false) => read.events.last().map_or(0, |event| event.seq),
            },
        };
        match self.let_go_after(agent, thread, holder, last) {
            true => self.tail_read(agent, thread).map(Left::Read),
            false => Ok(Left::Nothing),
        }
    }

    /// What was read of `thread`, and whether a message is left to answer
    /// that no one waits for here. Lets go of each of `marked` that isn't
    /// one.
    fn left_to_answer(
        &self,
        agent: &Agent,
        thread: &Thread,
        marked: &[String],
    ) -> anyhow::Result<(Read, bool)> {
        let mut read = self.tail_read(agent, thread)?;
        let found = |events: &[Event], id: &String| {
            events.iter().any(|event| event.id.as_ref() == Some(id))
        };
        if !marked.iter().all(|id| found(&read.events, id)) {
            read = Read {
                events: self.store.read(agent, thread)?,
                from: 1,
            };
        }
        let waits = waiting::waiting(&read.events);
        for id in marked {
            let done = match found(&read.events, id) {
                true => !waits.iter().any(|event| event.id.as_ref() == Some(id)),
                // Marked before its line, which may be about to land.
                false => !self.stops.asks(id) && self.stops.alone_again(id),
            };
            if done {
                self.store.unmark(agent, thread, id)?;
            }
        }
        let asked = |event: &&&Event| event.id.as_ref().is_some_and(|id| self.stops.asks(id));
        // Where one's asker waits, it takes the lease next, and answers
        // all of them.
        let goes = !waits.is_empty() && !waits.iter().any(|event| asked(&event));
        Ok((read, goes))
    }

    /// The answers of `agent`'s turns finished after a crash that nobody
    /// has taken, by their conversation's name, each taken once: what its
    /// bridge sends to the chat. Any turn whose lease lapsed since is
    /// finished first, in a task of its own: a caller that goes doesn't
    /// leave it half done.
    pub async fn recovered(self: &Arc<Self>, agent: &Agent) -> Vec<(String, String)> {
        self.recovering(agent).await;
        let taken = off_runtime(|| self.store.take_recovered(agent));
        self.texts(agent, taken)
            .into_iter()
            // Its chat is shown it already.
            .filter(|kept| !kept.along)
            .map(|kept| (kept.thread, kept.text))
            .collect()
    }

    /// [`Self::recovered`] in two steps: each answer with its id, kept
    /// until [`Self::delivered`] is told it was sent.
    pub async fn recovered_kept(
        self: &Arc<Self>,
        agent: &Agent,
    ) -> Vec<link_connection_contract::Recovered> {
        self.recovering(agent).await;
        let kept = off_runtime(|| self.store.recovered(agent));
        self.texts(agent, kept)
    }

    /// Keeps the answer `kept` of `agent`'s conversation `thread`, whose
    /// caller went before it was told it (its bridge stopped), for the
    /// bridge to send, as a crashed turn's is ([`Self::recovered`]).
    pub fn untaken(&self, agent: &Agent, thread: &Thread, kept: Owing) {
        if let Err(err) = self.keep_for_chat(agent, thread, kept) {
            crate::warn!(crate::said::in_chat(agent, thread) => "keeping its answer: {err:#}");
        }
    }

    /// Lets go of each answer of [`Self::recovered_kept`] whose id is in
    /// `ids`: it was sent. An id that isn't one is passed over.
    pub fn delivered(&self, agent: &Agent, ids: &[String]) {
        for id in ids {
            let Some((thread, kept)) = Owing::named(id) else {
                continue;
            };
            if let Err(err) = off_runtime(|| self.store.drop_recovered(agent, &thread, kept)) {
                crate::warn!(crate::said::in_chat(agent, &thread) => "letting its answer go: {err:#}");
            }
        }
    }

    /// [`Self::recover`], in a task of its own: it runs to its end even
    /// when the caller goes. Each conversation's goal, if it has one, is
    /// pursued on after, as it is after any other turn.
    pub async fn recovering(self: &Arc<Self>, agent: &Agent) {
        let (harness, agent) = (self.clone(), agent.clone());
        let recovered = tokio::spawn(async move {
            for thread in harness.recover(&agent).await {
                let (harness, agent) = (harness.clone(), agent.clone());
                tokio::spawn(crate::server::turning::pursue(harness, agent, thread));
            }
        });
        link_format::Reported::reported(recovered.await, "recover the agent's unfinished turns");
    }

    /// The text of each answer of `kept` in `thread`, in order, but one
    /// that can't be read.
    pub(crate) fn texts_of(&self, agent: &Agent, thread: &Thread, kept: &[Owing]) -> Vec<String> {
        let kept = kept.iter().map(|kept| (thread.clone(), *kept)).collect();
        let answers = self.texts(agent, kept).into_iter();
        answers.map(|answer| answer.text.trim().into()).collect()
    }

    /// Each answer of `kept` that is one, by its id ([`Owing::id`]).
    pub(super) fn texts(
        &self,
        agent: &Agent,
        kept: Vec<(Thread, Owing)>,
    ) -> Vec<link_connection_contract::Recovered> {
        let mut answers = Vec::new();
        for (thread, kept) in kept {
            let seq = kept.seq;
            let read = off_runtime(|| self.store.read_from(agent, &thread, seq));
            let Some(answer) = read
                .ok()
                .and_then(|events| events.into_iter().find(|e| e.seq == seq))
                .filter(|e| e.is_answer() || e.is_failure())
            else {
                continue;
            };
            let name = thread.name().to_string();
            // Whose messages it read, which say where it goes: found from
            // the answer before it.
            let events = match off_runtime(|| self.tail(agent, &thread)) {
                Ok(events) if events.first().is_some_and(|e| e.seq < seq) => events,
                _ => off_runtime(|| self.store.read(agent, &thread)).unwrap_or_default(),
            };
            let person = waiting::first_read(&events, seq).any(Event::from_person);
            let read = waiting::read_by(&answer);
            let unread = (events.iter())
                .filter(|e| read < e.seq && e.seq < seq)
                .any(|e| e.from_person() && !e.queued && !e.stopped);
            let from = waiting::first_read(&events, seq)
                .filter(|e| !e.from_person())
                .last()
                .and_then(|e| e.from.clone());
            // Each part is sent by itself, never as the other's.
            let (person, from) = match kept.part {
                Part::Whole => (person, from),
                Part::Firing => (false, from),
                Part::Chat => (true, None),
            };
            answers.push(link_connection_contract::Recovered {
                thread: name,
                // Whoever was to be told why went before they were.
                text: match answer.is_failure() {
                    true => running::FAILED_UNHEARD.into(),
                    false => answer.text,
                },
                id: Some(kept.id(&thread)),
                for_chat: person,
                unread,
                along: kept.along(),
                from,
            });
        }
        answers
    }

    /// Answers each call of a turn before `begun` in `events` that has no
    /// answer. The lease held, no turn is making them: the one that did
    /// crashed, or failed. From here on no yes runs one either, and what
    /// became of it is said, where anyone knows.
    pub(super) fn finish(
        &self,
        agent: &Agent,
        thread: &Thread,
        begun: &beginning::Begun,
        events: &mut Vec<Event>,
    ) -> anyhow::Result<()> {
        use link_harness_wire::evidence::{
            Evidence, Phase, Record,
            index::{self, Located},
        };
        let first = events.first().map_or(1, |event| event.seq);
        let trace = index::index(events.iter().filter_map(|event| {
            let evidence = event.evidence.as_ref()?;
            let in_range = match &evidence.record {
                // Each lists every message before it: a request never
                // leaves a call to answer, so a turn doesn't read them.
                Record::ModelRequested { .. } => false,
                Record::Dispatched { call, .. } | Record::Finished { call, .. } => {
                    call.proposal >= first
                }
                Record::SkillLoaded { load } => match load.anchor {
                    link_harness_wire::evidence::SkillAnchor::Call { call } => {
                        call.proposal >= first
                    }
                    _ => true,
                },
                _ => true,
            };
            in_range.then_some(Located {
                seq: event.seq,
                evidence,
            })
        }))?;
        let pending: Vec<_> = trace
            .executions
            .iter()
            .filter(|(_, execution)| execution.finished.is_none())
            .map(|(reference, execution)| {
                (
                    *reference,
                    execution.proposal.phase,
                    execution.proposal.attempt.clone(),
                    execution.proposed.call.clone(),
                )
            })
            .collect();
        for (reference, phase, turn, call) in pending {
            let (text, outcome) = self.became(agent, thread, &turn, reference, events)?;
            let mut event = Event {
                role: if phase == Phase::Turn {
                    event::TOOL
                } else {
                    event::EVIDENCE
                }
                .into(),
                text,
                call: Some(call.id),
                tool: Some(call.name),
                failed: true,
                at: event::now(),
                evidence: Some(
                    Evidence::new(Record::Finished {
                        call: reference,
                        offset_ns: None,
                        outcome,
                    })
                    .into(),
                ),
                ..Event::default()
            };
            self.append_by(agent, thread, begun, &mut event, events)?;
            self.ended(agent, thread, &turn, reference);
        }
        let Some(last) = events.iter().rposition(|e| e.role == event::ASSISTANT) else {
            return Ok(());
        };
        // Imported and hand-written events can have calls without native
        // observations. Keep their model history usable, without inventing
        // evidence of dispatch or a remote outcome.
        if events[last].evidence.is_some() {
            return Ok(());
        }
        let answered: Vec<String> = events[last..]
            .iter()
            .filter_map(|e| e.call.clone())
            .collect();
        for call in events[last].calls.clone() {
            if answered.contains(&call.id) {
                continue;
            }
            let mut event = Event {
                role: event::TOOL.into(),
                text: NOT_MADE_AGAIN.into(),
                call: Some(call.id.clone()),
                tool: Some(call.name.clone()),
                failed: true,
                at: event::now(),
                ..Event::default()
            };
            self.append_by(agent, thread, begun, &mut event, events)?;
        }
        Ok(())
    }

    /// What became of `call` of the turn `turn`, which has no answer in
    /// `events`: as its model reads it, and as it's recorded.
    fn became(
        &self,
        agent: &Agent,
        thread: &Thread,
        turn: &str,
        call: CallRef,
        events: &[Event],
    ) -> anyhow::Result<(String, Outcome)> {
        use link_harness_wire::evidence::Record;
        let told = |made, reason: &str| {
            let reason = reason.to_string();
            (reason.clone(), Outcome::Told { made, reason })
        };
        let sent = events.iter().rev().find(|event| {
            matches!(
                event.evidence.as_ref().map(|evidence| &evidence.record),
                Some(Record::Dispatched { call: of, .. }) if *of == call
            )
        });
        match sent {
            // Its line comes before the call.
            None => return Ok(told(false, NEVER_MADE)),
            // It only reads, so nothing hangs on whether it ran.
            Some(sent) if !sent.lasts => return Ok(told(true, ANSWER_LOST)),
            Some(_) => {}
        }
        // Said, and no reason to keep the owner's message waiting: its turn
        // is over, so nobody waits to make it.
        let fate = self
            .give_up(agent, thread, turn, call)
            .unwrap_or_else(|err| {
                let what = "end what an earlier turn still asks its owner";
                link_format::aside_failed(what, &format!("{err:#}"));
                Fate::NotKnown
            });
        Ok(match fate {
            Fate::NeverMade | Fate::Ended(questions::Outcome::NeverMade { .. }) => {
                told(false, NEVER_MADE)
            }
            Fate::Ended(questions::Outcome::Ran) => told(true, ANSWER_LOST),
            Fate::Ended(questions::Outcome::Failed { why }) => told(true, &why),
            Fate::NotKnown
            | Fate::StillGoing
            | Fate::Ended(questions::Outcome::NoCall | questions::Outcome::NotKnown) => (
                NOT_MADE_AGAIN.into(),
                Outcome::Unknown {
                    reason: "Interrupted work has no recorded reply; remote effects are unknown."
                        .into(),
                },
            ),
        })
    }
}

/// Whether answer `seq` of `events` read a message no agent sent: one
/// after the answer before it. As it read them, when that can't be told.
fn answers_a_person(events: &[Event], seq: u64) -> bool {
    let mut messages = waiting::first_read(events, seq).peekable();
    messages.peek().is_none()
        || messages.any(|e| !e.from.as_deref().is_some_and(|f| f.starts_with("agent:")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_harness_wire::evidence::{
        CallRef, Evidence, Outcome, Phase, Proposal, ProposedCall, Record,
    };

    #[test]
    fn what_became_of_a_call_without_an_answer_is_said_once() {
        for phase in [Phase::Turn, Phase::Summary] {
            // Never sent; sent, only reading; and sent, doing something.
            for (dispatched, lasts) in [(false, false), (true, false), (true, true)] {
                let root = link_test_kit::TempDir::new("recover-evidence");
                let agent = Agent::new("main").unwrap();
                let thread = Thread::new("chat:recoverrecov").unwrap();
                let mut agents = Agents::default();
                agents.add(
                    agent.clone(),
                    root.join("harness"),
                    crate::agent::Folder {
                        home: root.join("home"),
                        agent: root.join("own"),
                        data: root.join("data"),
                    },
                );
                let store = Arc::new(crate::store::Files::new(agents.clone()));
                let harness = Harness::new(agents, store.clone()).unwrap();
                let call = event::Call {
                    id: "repeated-provider-id".into(),
                    name: "task__run".into(),
                    arguments: serde_json::json!({"command":"effect"}),
                };
                let begun = beginning::Begun {
                    name: "next".into(),
                    at: 0,
                    work: link_interactions::stops::Work {
                        number: Default::default(),
                        owners: true,
                    },
                    line: Event::default(),
                    took: Vec::new(),
                };
                let mut events = vec![Event {
                    seq: 1,
                    role: if phase == Phase::Turn {
                        event::ASSISTANT
                    } else {
                        event::EVIDENCE
                    }
                    .into(),
                    calls: vec![call.clone()],
                    at: event::now(),
                    evidence: Some(
                        Evidence::new(Record::Proposed(Proposal {
                            phase,
                            attempt: "fixture".into(),
                            started_unix_ms: 0,
                            calls: vec![ProposedCall {
                                provider_id: call.id.clone(),
                                call,
                            }],
                        }))
                        .into(),
                    ),
                    ..Default::default()
                }];
                store.append(&agent, &thread, &events[0], &[]).unwrap();
                if dispatched {
                    let marker = Event {
                        seq: 2,
                        role: event::EVIDENCE.into(),
                        at: event::now(),
                        evidence: Some(
                            Evidence::new(Record::Dispatched {
                                call: CallRef {
                                    proposal: 1,
                                    ordinal: 0,
                                },
                                offset_ns: 5,
                                request: link_harness_wire::evidence::McpDispatch {
                                    server: "task".into(),
                                    operation: "run".into(),
                                    arguments: link_harness_wire::evidence::Captured::Retained {
                                        value: serde_json::json!({"command":"effect"}),
                                    },
                                },
                            })
                            .into(),
                        ),
                        lasts,
                        ..Default::default()
                    };
                    store.append(&agent, &thread, &marker, &events).unwrap();
                    events.push(marker);
                    std::fs::write(root.join("effect"), "happened once").unwrap();
                }
                harness
                    .finish(&agent, &thread, &begun, &mut events)
                    .unwrap();
                let recovered = events.last().unwrap();
                let Some(Record::Finished {
                    offset_ns: None,
                    outcome,
                    ..
                }) = recovered.evidence.as_ref().map(|e| &e.record)
                else {
                    panic!("{recovered:?}");
                };
                match (dispatched, lasts) {
                    (true, true) => assert!(matches!(outcome, Outcome::Unknown { .. })),
                    (made, _) => {
                        let is =
                            matches!(outcome, Outcome::Told { made: said, .. } if *said == made);
                        assert!(is, "{outcome:?}");
                    }
                }
                let count = events.len();
                harness
                    .finish(&agent, &thread, &begun, &mut events)
                    .unwrap();
                assert_eq!(events.len(), count);
                assert_eq!(store.read(&agent, &thread).unwrap(), events);
                if dispatched {
                    assert_eq!(
                        std::fs::read_to_string(root.join("effect")).unwrap(),
                        "happened once"
                    );
                }
            }
        }
    }
}
