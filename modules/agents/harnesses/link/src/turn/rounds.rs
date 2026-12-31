//! A turn's rounds: the model asked, and its calls made, until it answers
//! with none.

use link_connection_contract::access::Standing;
use link_model_contract::chat;

use super::*;
use crate::waiting::{self, Places};

/// What the last round is told after its calls' answers: why it can
/// call nothing now, so it answers in words. Told nothing, a model
/// offered tools it can't call may answer with nothing, and whoever
/// asked, a teammate waiting on its answer, never hears back. Kept with
/// the answer it asked for ([`Event::note`]), so every request after
/// sends it where it was.
pub(super) const LAST_ROUND: &str = "[Link: this turn has made all the rounds of calls it may, \
so no tool can be called now. Answer in words: say what you did, what's left to do, and what you \
owe whoever asked, since this answer is what they get.]";

/// What ends a turn whose model calls on its last round too: left with
/// its calls, the turn would count as unfinished, and be begun again.
pub const ROUNDS_SPENT: &str = "[Link: this turn ended here, since it had made all the rounds of \
calls it may. Ask to go on, or raise [turns] rounds in the agent's specification.]";

/// [`ROUNDS_SPENT`], for a turn someone else than the owner began.
pub const OTHERS_ROUNDS_SPENT: &str = "[Link: this turn ended here, since it had made all the \
rounds of calls a turn may that the agent's owner didn't begin. The owner may ask to go on, or \
raise [turns] others_rounds in the agent's specification.]";

impl Harness {
    /// The model asked, and its calls made, until it answers with none:
    /// with `ask.steer`, each round reads first what came while it ran,
    /// and an answer followed by a message steered in goes on to answer
    /// that too. Asked to end, it ends: a half-written answer kept,
    /// marked interrupted, and the calls still running cancelled.
    pub(super) async fn rounds(
        &self,
        turn: &Turn<'_>,
        ask: &Ask<'_>,
        toolbox: &Toolbox<'_>,
        mut events: Vec<Event>,
        // The second, as kept at the first round, then again only when it
        // moves.
        (mut mark, mut kept): (window::Mark, window::Mark),
    ) -> anyhow::Result<Event> {
        let (agent, thread, pieces) = (turn.agent, turn.thread, turn.pieces);
        let tools = toolbox.offered();
        let mut separate = false;
        let mut round = 0;
        // The instructions composed again, after a summary saved notes.
        let mut recomposed: Option<String> = None;
        // Where the window as last sent starts, while what leaves it is
        // summarized after the answer.
        let mut later: Option<usize>;
        // Once its fallback answered, the turn's other rounds go to it.
        let mut fell_back = None;
        // Whether the answer before was cut short, its calls not made.
        let mut cut = false;
        loop {
            if ask.steer {
                off_runtime(|| self.catch_up(agent, thread, &mut events))?;
                turn.begun.goes_on(&events)?;
            }
            let (mut start, moved) = window::walk(&events, &mark);
            // The summary the window starts with: the latest, or a new one
            // of what left it since that was written.
            let mut head = compact::head(&events).cloned();
            let covered = head.as_ref().map_or(1, |h| h.covers);
            let due = ask
                .compact
                .as_ref()
                .filter(|_| events.get(start).is_some_and(|e| e.seq > covered));
            // A mark with nothing counted before it is where the window
            // starts at the earliest.
            let least = match mark.before {
                0 => (events.iter().position(|e| e.seq == mark.seq)).unwrap_or_default(),
                _ => 0,
            };
            match due.map(|how| refit::sent(&events, head.as_ref(), covered, how.full, least)) {
                // Answered first with the window as last sent, which its
                // room still holds, and summarized after: its mark moves
                // once what leaves is summarized.
                Some(Some(sent)) => {
                    start = sent;
                    later = Some(sent);
                }
                // Grown past even that: summarized first, of what leaves
                // alone, and the window moves on.
                Some(None) => {
                    let unread = head.is_none() && mark.before > 0;
                    mark = moved;
                    later = None;
                    let at = events[start].seq;
                    let (said, leaving) =
                        (turn.refit).leaving(&events, head.as_ref(), start, &mark, unread);
                    if !leaving.is_empty()
                        && let Some(how) = due
                    {
                        // No notes once its prompt was refused: the answer
                        // waits on this.
                        let how = &Compact {
                            save: how.save && !turn.refit.again(),
                            ..*how
                        };
                        let saved = self
                            .summarize(
                                turn,
                                ask,
                                how,
                                toolbox,
                                system(&recomposed, ask),
                                (said, &leaving, at),
                                &mut events,
                                &mut mark,
                                &mut fell_back,
                            )
                            .await?;
                        head = compact::head(&events).cloned();
                        // Notes saved: the prompt from here on has them.
                        if saved {
                            recomposed = Some(
                                self.instructions(agent, turn.thread, ask.config, toolbox)?
                                    .system,
                            );
                        }
                    }
                }
                None => {
                    mark = moved;
                    later = None;
                }
            }
            // A summary that covers past the walk's start (a smaller
            // window since): the window starts where it ends.
            if let Some(covers) = head.as_ref().map(|h| h.covers)
                && let Some(after) = events.iter().position(|e| e.seq >= covers)
            {
                start = start.max(after);
            }
            // By whoever's messages it answers now, one that joined it too.
            let (rounds, spent) = ask.rounds_for(&events);
            // What the model has seen: a message of the owner's after it
            // came while it answered.
            let seen = events.last().map_or(0, |e| e.seq);
            let full = ask.full(mark.budget);
            let mut shown = (turn.refit).window(&events, head.as_ref(), start, &mark, full);
            // The last round, which may call nothing, told so.
            if round >= rounds {
                shown.push(Event {
                    seq: 0,
                    ..Event::user(LAST_ROUND)
                });
            }
            // Each part read from its file, as the store keeps it.
            let parts = |part: &event::Part| self.store.part(agent, thread, &part.file);
            let project = |room| {
                off_runtime(|| {
                    self.requested.digests().with(agent, thread, |digests| {
                        // What the request before sent and this one doesn't
                        // is forgotten.
                        digests.sweep();
                        turn.refit.told(model::projected_within(
                            &shown,
                            !tools.is_empty(),
                            &parts,
                            room,
                            digests,
                        ))
                    })
                })
            };
            let newest = model::fitting::newest(&shown);
            let whose = model::fitting::chat(agent, thread);
            let room = self.off.room(&ask.config.model, &whose, newest);
            let projected = project(room.clone());
            let prompt = model::Prompt {
                system: system(&recomposed, ask),
                messages: &projected.messages,
                tools: &tools,
                answer: ask.answer,
                window: ask.window,
                price: ask.price,
                above: &ask.above,
                offers: &ask.offers,
                thinking: ask.thinking,
                fast: ask.fast,
                chat: Some(thread.name()),
                spans: ask.spans,
                parent: None,
                data: None,
                cache: ask
                    .cache
                    .as_deref()
                    .map_or(model::Cache::Unasked, model::Cache::Lasts),
            };
            if let Some(measuring) = turn.measuring {
                measuring.clock.asking();
            }
            let asked = self
                .ask_model(
                    turn,
                    request::Attempt {
                        first: &ask.config.model,
                        second: ask.second.as_ref(),
                        prompt: &prompt,
                        shown: &model::fitting::Shown {
                            projection: &projected,
                            room,
                            newest,
                            chat: &whose,
                            project: &project,
                        },
                        phase: link_harness_wire::evidence::Phase::Turn,
                        pieces,
                        separate,
                    },
                    &mut fell_back,
                    &mut events,
                )
                .await;
            let (mut answer, left) = match asked {
                // Nothing was written yet: asked again, once an answer, with less.
                Err(err) if err.is::<model::TooLong>() => {
                    let sent = &events[start..];
                    match turn.refit.smaller(head.as_ref(), sent, &mut mark) {
                        true => continue,
                        false => return Err(refit::too_long(turn, &err)),
                    }
                }
                asked => asked?,
            };
            turn.refit.answered();
            // Asked to end as it answered: it makes no call.
            answer.interrupted |= *turn.cancelled.borrow() && !answer.calls.is_empty();
            separate |= !answer.text.is_empty();
            // An answer cut short makes none of its calls.
            if answer.interrupted {
                answer.calls.clear();
            }
            // One cut with nothing to ask again for, or cut again, ends the
            // turn, and says why.
            let again = std::mem::replace(&mut cut, answer.unfinished);
            if answer.unfinished && !answer.interrupted {
                let why = match again {
                    _ if answer.calls.is_empty() => Some(chat::ANSWER_CUT),
                    true => Some(chat::TURN_CUT),
                    false => (round >= rounds).then_some(chat::ANSWER_CUT),
                };
                if let Some(why) = why {
                    answer.calls.clear();
                    add_line(&mut answer, why, &mut separate, pieces).await;
                }
            }
            // Calls on the last round are never made.
            if round >= rounds && !answer.calls.is_empty() {
                answer.calls.clear();
                add_line(&mut answer, spent, &mut separate, pieces).await;
            }
            // A goal's tokens hold within a turn toward it, however many
            // rounds it may still make.
            if !answer.calls.is_empty()
                && let Some(why) = self.goal_spent(turn, ask, &events, &answer)?
            {
                answer.calls.clear();
                let line = crate::goal::ended_here(&why);
                add_line(&mut answer, &line, &mut separate, pieces).await;
            }
            // What the sender just sent that the model never saw is said
            // once, in the answer to it.
            if answer.is_answer() && !answer.interrupted {
                let before = events.iter().rev().find(|e| waiting::finished(e));
                let before = before.map_or(0, |answer| answer.seq);
                let came = |seq| {
                    let of = |e: &&Event| e.seq == seq && e.role == event::USER;
                    seq > before && events.iter().any(|e| of(&e))
                };
                let unseen: Vec<_> = left.iter().filter(|left| came(left.seq)).collect();
                if !unseen.is_empty() {
                    let why = model::fitting::unseen(&unseen);
                    add_line(&mut answer, &why, &mut separate, pieces).await;
                }
            }
            answer.seq = next_seq(&events);
            answer.seen = seen;
            if round >= rounds {
                answer.note = Some(LAST_ROUND.into());
            }
            if answer.is_answer() {
                mark.answered = answer.seq;
            }
            // Kept with the answer, when it moved.
            if mark != kept {
                answer.window = Some(mark.clone());
            }
            let provider_ids = answer.calls.iter().map(|call| call.id.clone()).collect();
            model::settle_ids(&mut answer)?;
            let clock = execution::Clock::new();
            if !answer.calls.is_empty() {
                answer.evidence = Some(
                    clock
                        .proposal(
                            turn,
                            &answer,
                            provider_ids,
                            link_harness_wire::evidence::Phase::Turn,
                        )
                        .into(),
                );
            }
            // An answer with no calls was streamed whole to its asker: one
            // the conversation can't keep (a full disk) is still the turn's,
            // and the next turn answers its message again.
            if let Err(err) =
                off_runtime(|| self.append_by(agent, thread, turn.begun, &mut answer, &mut events))
            {
                if !answer.is_answer() || err.is::<beginning::Overtaken>() {
                    return Err(err);
                }
                crate::warn!(crate::said::in_chat(agent, thread) => "its answer wasn't kept: {err:#}");
                return Ok(answer);
            }
            turn.wrote(&answer);
            if answer.calls.is_empty() {
                self.heard_by((agent, thread), turn.caller, &answer, &events);
            }
            if answer.is_answer() {
                mark.answered = answer.seq;
            }
            if let Some(window) = &answer.window {
                kept = window.clone();
            }
            if answer.interrupted {
                return Ok(answer);
            }
            if answer.calls.is_empty() {
                // While it summarizes after, or keeps a compaction for
                // when it's quiet, and until its lease is let go, a
                // message waits for a turn of its own: marked before
                // looking for one steered in.
                let first = later.is_some() || (ask.quiet && turn.work == Work::Answer);
                if first {
                    self.compacting.mark(agent, thread);
                }
                // Where a message stops being steered in, once the answer
                // is told: it answers what it read, or looks for more.
                let mut looked = seen;
                // A message steered in while it answered: answered too.
                if ask.steer {
                    off_runtime(|| self.catch_up(agent, thread, &mut events))?;
                    looked = events.last().map_or(0, |e| e.seq);
                    turn.begun.goes_on(&events)?;
                    let steered = events
                        .iter()
                        .any(|e| e.seq > seen && e.role == event::USER && !e.queued && !e.stopped);
                    if steered && round < ask.rounds_for(&events).0 {
                        self.compacting.release(agent, thread);
                        round += 1;
                        continue;
                    }
                }
                // Told before what comes after it, which its asker needn't
                // wait for.
                if first {
                    self.compacting.looked(agent, thread, looked);
                    if let Some(measuring) = turn.measuring {
                        measuring.ended();
                        turn.whole.store(true, Ordering::Relaxed);
                    }
                    turn.tell(&answer);
                }
                if let (Some(sent), Some(how)) = (later, &ask.compact) {
                    let window = (system(&recomposed, ask), shown, sent);
                    self.compact_after(
                        turn,
                        ask,
                        how,
                        toolbox,
                        window,
                        &answer,
                        events,
                        mark,
                        &mut fell_back,
                    )
                    .await;
                }
                return Ok(answer);
            }
            // Where the calls are made, for a tool that sends messages:
            // this conversation, its tools, and the message being answered,
            // of those the model had read.
            let read: Vec<&Event> = events.iter().filter(|e| e.seq <= seen).collect();
            let meta = call_meta(
                thread,
                &Stood::on(&read, &waiting::Places::of(&events)),
                turn.begun.work,
                &tools,
                ask.config.model.named().as_deref(),
            );
            self.execute(
                turn,
                toolbox,
                execution::Batch {
                    origin: answer.seq,
                    clock,
                    phase: link_harness_wire::evidence::Phase::Turn,
                    calls: &answer.calls,
                    at_once: ask.at_once,
                    seen: Some(seen),
                    meta,
                    policy: execution::Policy::Turn {
                        unfinished: answer.unfinished,
                    },
                },
                &mut events,
            )
            .await?;
            if *turn.cancelled.borrow() {
                return Ok(answer);
            }
            round += 1;
        }
    }
}

/// `line`, Link's, ends `answer` on a line of its own, and goes to whoever
/// reads it as it's written (`pieces`): `separate`, some of it went before.
async fn add_line(
    answer: &mut Event,
    line: &str,
    separate: &mut bool,
    pieces: &mpsc::Sender<String>,
) {
    let said = answer.text.trim_end().len();
    answer.text = chat::ended_by_link(&answer.text, line);
    let mut piece = answer.text[said..].to_string();
    // After what an earlier round said, on its own line too.
    if said == 0 && *separate {
        piece.insert_str(0, "\n\n");
    }
    // not an error: whoever asked may be gone, and the turn goes on
    drop(pieces.send(piece).await);
    *separate = true;
}

/// Where a turn's calls are made, for a tool that sends messages: its
/// conversation, its tools (a subagent it starts gets those or fewer),
/// what the calls stand on, and what they go on under.
pub(super) fn call_meta(
    thread: &Thread,
    stood: &Stood,
    work: link_interactions::stops::Work,
    tools: &[crate::tools::Tool],
    model: Option<&str>,
) -> serde_json::Value {
    use link_connection_contract::access::{NUMBER_META, OWNERS_META, STANDING_META, THREAD_META};
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    let mut meta = serde_json::json!({"link.local/hops": stood.hops, "link.local/tools": names});
    meta[THREAD_META] = serde_json::json!(thread.name());
    meta[STANDING_META] = serde_json::json!(stood.standing);
    meta[NUMBER_META] = serde_json::json!(work.number);
    meta[OWNERS_META] = serde_json::json!(work.owners);
    if let Some(from) = &stood.from {
        meta["link.local/from"] = serde_json::json!(from);
    }
    if let Some(model) = model {
        meta["link.local/model"] = serde_json::json!(model);
    }
    meta
}

/// What a turn's calls stand on: whom it answers.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stood {
    pub standing: Standing,
    /// Whose it stands as: none, the owner's.
    pub from: Option<String>,
    pub hops: u32,
}

impl Stood {
    /// On the owner's word alone.
    pub(super) fn owners() -> Self {
        Self {
            standing: Standing::Owner,
            from: None,
            hops: 0,
        }
    }

    /// On the messages of `read`, what the model had read when it wrote
    /// them, since the last answer that ended a turn, each read at its
    /// place in `places`. A message that came while it wrote them lends
    /// them nothing. A schedule or subagent a call makes keeps it, so it
    /// never fires as more. A call that answers no message stands as the
    /// least.
    pub(super) fn on(read: &[&Event], places: &Places) -> Self {
        let asked = stood_on(read, places);
        let standing = asked
            .iter()
            .map(|(_, e)| standing_of(e))
            .reduce(Standing::at_most)
            .unwrap_or(Standing::Stranger);
        // The newest of those who stand no higher.
        let whose = asked
            .iter()
            .filter(|(_, e)| standing_of(e) == standing)
            .max_by_key(|(place, e)| (*place, e.seq));
        Self {
            standing,
            from: whose.and_then(|(_, e)| e.from.clone()),
            hops: asked.iter().map(|(_, e)| e.hops).max().unwrap_or(0),
        }
    }
}

/// `standing`, in the word a call says it by.
pub(super) fn word(standing: Standing) -> String {
    match standing {
        Standing::Owner => "owner",
        Standing::Member => "member",
        Standing::Stranger => "stranger",
    }
    .into()
}

/// The standing of message `event`: its sender's, at most what its
/// firing carried.
fn standing_of(event: &Event) -> Standing {
    let of = link_connection_contract::access::standing_from(event.from.as_deref());
    event.standing.map_or(of, |cap| of.at_most(cap))
}

/// Whether the owner began any of what the turn running in `events`
/// answers.
fn is_owners_turn(events: &[Event]) -> bool {
    waiting::answering(events).any(began_by_owner)
}

/// Whether the owner began what message `event` asks: their own message, a
/// schedule, subagent or goal of theirs, or a teammate's message sent as
/// the teammate worked on the owner's word. Any other's, and all that such
/// a turn makes, says a lower standing.
fn began_by_owner(event: &Event) -> bool {
    let teammate = event
        .from
        .as_deref()
        .is_some_and(|from| from.starts_with("agent:"));
    standing_of(event) == Standing::Owner || (teammate && event.standing == Some(Standing::Owner))
}

impl Ask<'_> {
    /// The most rounds of calls a turn makes that answers what waits in
    /// `events`, and what ends it past them: someone else's fewer
    /// ([`Ask::others_rounds`]), unless the owner began any of it.
    fn rounds_for(&self, events: &[Event]) -> (usize, &'static str) {
        match is_owners_turn(events) {
            true => (self.rounds, ROUNDS_SPENT),
            false => (self.others_rounds, OTHERS_ROUNDS_SPENT),
        }
    }
}

/// The messages of `read` a call made now stands on, each with its place:
/// the newest, and all the others read since the last answer that ended a
/// turn before it. Two people's read together both count, since either
/// may be why it's made.
fn stood_on<'e>(read: &[&'e Event], places: &Places) -> Vec<(u64, &'e Event)> {
    let messages: Vec<_> = read
        .iter()
        .filter(|e| e.role == event::USER)
        .filter_map(|e| Some((places.place(e)?, *e)))
        .collect();
    let newest = messages.iter().map(|(place, _)| *place).max().unwrap_or(0);
    let answered = read
        .iter()
        .filter(|e| waiting::finished(e))
        .map(|answer| waiting::read_by(answer))
        .filter(|read| *read < newest)
        .max();
    let after = |place| answered.is_none_or(|read| place > read);
    messages
        .into_iter()
        .filter(|(place, _)| after(*place))
        .collect()
}

/// `events` with each answer's note before it, as its request ended:
/// the model is sent again what it was told.
pub(super) fn noted(events: Vec<Event>) -> Vec<Event> {
    let mut shown = Vec::with_capacity(events.len());
    for event in events {
        if let Some(note) = &event.note {
            shown.push(Event {
                seq: 0,
                ..Event::user(note)
            });
        }
        shown.push(event);
    }
    shown
}

/// `events` in the order the model read them. A message of someone's
/// written while an answer was asked for, which that answer didn't read
/// (past its `seen`), is numbered before it, since it was written first.
/// It goes after the answer and its calls' answers, so the model meets it
/// as new, never as one it answered already. An answer that doesn't say
/// what it read, kept by an older harness, read every event before it.
pub(super) fn read_order(events: impl IntoIterator<Item = Event>) -> Vec<Event> {
    let mut ordered: Vec<Event> = Vec::new();
    // Steered in while the last answer was written: shown after it.
    let mut held: Vec<Event> = Vec::new();
    for event in events {
        if !held.is_empty() && event.role != event::TOOL {
            ordered.append(&mut held);
        }
        if event.role == event::ASSISTANT && event.seen > 0 {
            // Only what came after all it read, at the end so far, can be
            // unread: what's before stays where it is.
            let read = ordered.iter().rposition(|e| e.seq <= event.seen);
            let (unread, mut others) = ordered
                .split_off(read.map_or(0, |n| n + 1))
                .into_iter()
                .partition(|e: &Event| e.role == event::USER);
            ordered.append(&mut others);
            held = unread;
        }
        ordered.push(event);
    }
    ordered.append(&mut held);
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_interactions::stops::{Number, Work as Made};

    /// What calls made after `read` say of themselves.
    fn said_of(thread: &Thread, read: &[Event], model: Option<&str>) -> serde_json::Value {
        let work = Made {
            number: Number(7),
            owners: true,
        };
        let seen: Vec<&Event> = read.iter().collect();
        call_meta(
            thread,
            &Stood::on(&seen, &Places::of(read)),
            work,
            &[],
            model,
        )
    }

    fn numbered(seq: u64, event: Event) -> Event {
        Event { seq, ..event }
    }

    fn answered(seq: u64, seen: u64, calls: &[&str]) -> Event {
        Event {
            seq,
            seen,
            role: event::ASSISTANT.into(),
            text: format!("answer {seq}"),
            calls: calls
                .iter()
                .map(|id| event::Call {
                    id: (*id).into(),
                    name: "t".into(),
                    ..Default::default()
                })
                .collect(),
            ..Event::default()
        }
    }

    fn tool(seq: u64, id: &str) -> Event {
        Event {
            seq,
            role: event::TOOL.into(),
            call: Some(id.into()),
            text: "done".into(),
            ..Event::default()
        }
    }

    fn seqs(events: &[Event]) -> Vec<u64> {
        events.iter().map(|e| e.seq).collect()
    }

    /// Two teammates' replies written while the lead's answer was asked
    /// for come after that answer, as the model meets them: a request
    /// that put them first would show them answered already.
    #[test]
    fn replies_steered_in_while_it_answered_come_after_the_answer() {
        let events = vec![
            numbered(1, Event::user("Ask everyone.")),
            numbered(2, Event::user("> CFO here.")),
            numbered(3, Event::user("> CMO here.")),
            answered(4, 1, &[]),
        ];
        assert_eq!(seqs(&read_order(events)), [1, 4, 2, 3]);
    }

    /// One steered in while an answer that called tools was written comes
    /// after those calls' answers, which stay right after their calls.
    #[test]
    fn a_message_steered_in_during_calls_comes_after_their_answers() {
        let events = vec![
            numbered(1, Event::user("Ask everyone.")),
            numbered(2, Event::user("> CFO here.")),
            answered(3, 1, &["c1", "c2"]),
            tool(4, "c1"),
            tool(5, "c2"),
            answered(6, 5, &[]),
        ];
        assert_eq!(seqs(&read_order(events)), [1, 3, 4, 5, 2, 6]);
    }

    /// What every answer read keeps its order, as does an older answer
    /// that doesn't say what it read.
    #[test]
    fn what_was_read_keeps_its_order() {
        let events = vec![
            numbered(1, Event::user("One.")),
            answered(2, 1, &[]),
            numbered(3, Event::user("Two.")),
            numbered(4, Event::user("Three.")),
            answered(5, 0, &[]),
            numbered(6, Event::user("Four.")),
            answered(7, 6, &[]),
        ];
        assert_eq!(seqs(&read_order(events)), [1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn tool_calls_identify_the_schedule_being_answered() {
        let mut event = Event::user("Send the joke on Discord");
        event.from = Some("schedule:abcdef123456".into());
        let thread = Thread::new("chat:reminderremi").unwrap();
        let meta = said_of(&thread, &[event], None);
        assert_eq!(meta["link.local/from"], "schedule:abcdef123456");
        assert_eq!(meta["link.local/thread"], "chat:reminderremi");
        let owner = said_of(&thread, &[Event::user("Hi")], None);
        assert!(owner.get("link.local/from").is_none());
    }

    /// A sandbox's question about a call leaves out these fields, all Link's
    /// own, and shows any it doesn't know: a new one here goes there too
    /// (`ordinary` in the sandbox's `bridges/tools/gating.rs`).
    #[test]
    fn a_calls_metadata_is_what_a_question_leaves_out() {
        let thread = Thread::new("telegram:42").unwrap();
        let meta = said_of(&thread, &[Event::user("Hi")], Some("maker/model"));
        assert_eq!(
            meta,
            serde_json::json!({
                "link.local/hops": 0,
                "link.local/tools": [],
                "link.local/thread": "telegram:42",
                "link.local/standing": "owner",
                "link.local/number": 7,
                "link.local/owners": true,
                "link.local/model": "maker/model",
            })
        );
    }

    /// Each call says the standing of the message its turn answers: its
    /// sender's, at most what its firing carried, so what the call makes
    /// never stands as more.
    #[test]
    fn tool_calls_say_the_turns_standing() {
        use link_connection_contract::access::Standing;
        let thread = Thread::new("telegram:42").unwrap();
        let said = |from: Option<&str>, cap: Option<Standing>| {
            let mut event = Event::user("Again tomorrow.");
            event.from = from.map(str::to_string);
            event.standing = cap;
            said_of(&thread, &[event], None)["link.local/standing"].clone()
        };
        assert_eq!(said(None, None), "owner");
        assert_eq!(said(Some("member:telegram:7"), None), "member");
        assert_eq!(said(Some("webhook:deploys"), None), "stranger");
        // A schedule a stranger's conversation made fires as a stranger.
        assert_eq!(
            said(Some("schedule:abcdef123456"), Some(Standing::Stranger)),
            "stranger"
        );
        // A cap never raises it.
        assert_eq!(
            said(Some("member:telegram:7"), Some(Standing::Owner)),
            "member"
        );
        // With no message read, a call stands on nothing.
        let none = said_of(&thread, &[], None);
        assert_eq!(none["link.local/standing"], "stranger");
    }

    /// The owner begins their own messages, schedules, goals and subagents,
    /// and what a teammate is sent as it works for them. Nobody else's
    /// message is theirs, nor is what a turn it began starts: its subagents
    /// and its messages to teammates say its standing.
    #[test]
    fn what_the_owner_began() {
        let (task, agent) = ("task:abcdef123456", "agent:abcdef123456");
        let schedule = "schedule:abcdef123456";
        for (from, standing, owners) in [
            (None, None, true),
            (Some(schedule), None, true),
            (Some(schedule), Some(Standing::Owner), true),
            (Some(task), Some(Standing::Owner), true),
            (Some(agent), Some(Standing::Owner), true),
            (Some(task), Some(Standing::Member), false),
            (Some(task), Some(Standing::Stranger), false),
            (Some(agent), Some(Standing::Member), false),
            (Some(agent), Some(Standing::Stranger), false),
            (Some(agent), None, false),
            (Some("member:telegram:7"), Some(Standing::Owner), false),
            (Some("webhook:deploys"), None, false),
        ] {
            let event = Event {
                from: from.map(str::to_string),
                standing,
                ..Event::user("Go on.")
            };
            assert_eq!(began_by_owner(&event), owners, "{from:?} {standing:?}");
        }
        assert!(began_by_owner(&Event::user(crate::goal::GOING_ON)));
    }

    /// The owner's message that joins someone else's turn makes it theirs.
    /// One that waits for a turn of its own doesn't.
    #[test]
    fn a_queued_message_isnt_the_turns() {
        let hook = Event {
            from: Some("webhook:deploys".into()),
            ..Event::user("Deployed.")
        };
        for queued in [true, false] {
            let owners = Event {
                queued,
                ..Event::user("And now?")
            };
            let events = [numbered(1, hook.clone()), numbered(2, owners)];
            assert_eq!(is_owners_turn(&events), !queued);
        }
    }

    /// Calls stand as the least of the messages read since the last
    /// answer that ended a turn, and as the most messages on, whichever
    /// came first; what an earlier turn answered counts for nothing.
    #[test]
    fn calls_stand_as_the_least_read_since_the_last_answer() {
        let thread = Thread::new("telegram:42").unwrap();
        let said = |seq: u64, from: Option<&str>, hops: u32| Event {
            seq,
            hops,
            from: from.map(str::to_string),
            ..Event::user("Again.")
        };
        let owner = |seq| said(seq, None, 1);
        let member = |seq| said(seq, Some("member:telegram:7"), 4);
        let hook = |seq| said(seq, Some("webhook:deploys"), 2);
        let calls = |seq, seen| answered(seq, seen, &["c"]);
        let ended = |seq, seen| answered(seq, seen, &[]);
        let cut = |seq, seen| Event {
            interrupted: true,
            ..ended(seq, seen)
        };
        for (case, read, standing, hops, from) in [
            (
                "the owner's alone",
                vec![owner(1), owner(2)],
                "owner",
                1,
                None,
            ),
            (
                "a member's first",
                vec![member(1), owner(2)],
                "member",
                4,
                Some("member:telegram:7"),
            ),
            (
                "a member's last",
                vec![owner(1), member(2)],
                "member",
                4,
                Some("member:telegram:7"),
            ),
            (
                "three",
                vec![member(1), hook(2), owner(3)],
                "stranger",
                4,
                Some("webhook:deploys"),
            ),
            (
                "a round between",
                vec![member(1), calls(2, 1), owner(3)],
                "member",
                4,
                Some("member:telegram:7"),
            ),
            (
                "a turn between",
                vec![member(1), ended(2, 1), owner(3)],
                "owner",
                1,
                None,
            ),
            (
                "a turn cut short",
                vec![member(1), cut(2, 1), owner(3)],
                "member",
                4,
                Some("member:telegram:7"),
            ),
            // It came as the answer was written, which never read it.
            (
                "one unread",
                vec![owner(1), member(2), ended(3, 1), owner(4)],
                "member",
                4,
                Some("member:telegram:7"),
            ),
            // A summary reads the answer too, and stands as what it answered.
            (
                "answered",
                vec![owner(1), ended(2, 1), member(3), ended(4, 3)],
                "member",
                4,
                Some("member:telegram:7"),
            ),
        ] {
            let meta = said_of(&thread, &read, None);
            assert_eq!(meta["link.local/standing"], standing, "{case}");
            assert_eq!(meta["link.local/hops"], hops, "{case}");
            assert_eq!(meta["link.local/from"].as_str(), from, "{case}");
        }
    }
}
