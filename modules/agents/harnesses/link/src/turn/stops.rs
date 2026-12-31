//! What the owner stopped, paused, archived or deleted, as the harness
//! hears of it, and the turns it runs that those end. It asks for them
//! once, as it starts. After that it's told: by each message, by whoever
//! wrote the stop, and by a call that was refused for one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use link_connection_contract::acp::Heard;
use link_interactions::questions::{Call, Fate};
use link_interactions::reached::Approvals;
use link_interactions::stops::{Holds, News, Number, Work as Made};
use tokio::sync::watch;

use super::{Harness, LOOK_EVERY, off_runtime};
use crate::agent::{Agent, Thread};
use crate::event::Event;
use crate::waiting::{began, finished, waiting};

/// How long until it asks again what's stopped, where that failed.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// How much is remembered of what a file or a log says too: past this it's
/// let go, and read again when it's needed.
const REMEMBERED: usize = 1000;

/// What the harness heard, and the turns it runs.
#[derive(Default)]
pub(super) struct Stops {
    /// Each agent's approvals, by its ID.
    approvals: BTreeMap<String, Approvals>,
    known: Mutex<HashMap<Agent, Known>>,
    running: Mutex<HashMap<(Agent, Thread), Running>>,
    /// The messages whose askers wait here for their answers, by ID.
    asked: Mutex<HashSet<String>>,
    /// The marks found once with no message in their log. Found again,
    /// their message never landed.
    alone: Mutex<HashSet<String>>,
    /// The number of each call found to have made a job, by the call's
    /// name and the job.
    made: Mutex<HashMap<(String, String), Number>>,
    /// The calls given up whose end isn't in their log yet, by name.
    given_up: Mutex<HashSet<String>>,
}

/// What was heard of one agent.
#[derive(Default)]
struct Known {
    /// Held while it's asked for.
    asking: Arc<tokio::sync::Mutex<()>>,
    /// The conversations it was heard of.
    heard: HashSet<Thread>,
    /// What holds in all of the agent.
    agents: News,
    /// What was heard of each conversation that was ever stopped.
    of: HashMap<Thread, News>,
    /// The last deletion erased here of each.
    erased: HashMap<Thread, Number>,
}

/// A turn this process runs.
struct Running {
    /// What it's for: none until its first line says.
    work: Option<Made>,
    cancel: Arc<watch::Sender<bool>>,
}

impl Running {
    fn end(&self) {
        if self.cancel.send(true).is_err() {
            link_format::aside_failed("end a turn", &"it ended by itself");
        }
    }
}

/// A turn counted running until this is dropped.
pub(super) struct Runs<'a> {
    stops: &'a Stops,
    key: (Agent, Thread),
}

impl Runs<'_> {
    /// Its first line is written: `work` is what it's for.
    pub(super) fn began(&self, work: Made) {
        if let Some(running) = self.stops.running().get_mut(&self.key) {
            running.work = Some(work);
        }
    }
}

impl Drop for Runs<'_> {
    fn drop(&mut self) {
        self.stops.running().remove(&self.key);
    }
}

/// A message whose asker waits here until this is dropped.
pub(super) struct Asking<'a> {
    stops: &'a Stops,
    id: Option<String>,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        if let Some(id) = &self.id {
            self.stops.asked().remove(id);
        }
    }
}

fn locked<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(|e| e.into_inner())
}

impl Stops {
    fn asked(&self) -> MutexGuard<'_, HashSet<String>> {
        locked(&self.asked)
    }

    /// The number of the call that made a job, by `key`, if it was found.
    pub(super) fn made(&self, key: &(String, String)) -> Option<Number> {
        locked(&self.made).get(key).copied()
    }

    /// Remembers that the call and job of `key` go under `number`.
    pub(super) fn found_made(&self, key: (String, String), number: Number) {
        let mut made = locked(&self.made);
        if made.len() >= REMEMBERED {
            made.clear();
        }
        made.insert(key, number);
    }

    /// Counts `message`'s asker waiting here.
    pub(super) fn asking(&self, message: &Event) -> Asking<'_> {
        let id = message.id.clone();
        if let Some(id) = &id {
            self.asked().insert(id.clone());
        }
        Asking { stops: self, id }
    }

    /// Whether the asker of message `id` waits here.
    pub(super) fn asks(&self, id: &str) -> bool {
        self.asked().contains(id)
    }

    /// Whether the mark of message `id`, which no log holds, was found so
    /// before.
    pub(super) fn alone_again(&self, id: &str) -> bool {
        let mut alone = locked(&self.alone);
        match alone.remove(id) {
            true => true,
            false => {
                if alone.len() >= REMEMBERED {
                    alone.clear();
                }
                !alone.insert(id.into())
            }
        }
    }

    /// Those of `threads` nothing was heard of. Too many heard of, the
    /// others are asked of again when they're needed.
    fn unheard(&self, agent: &Agent, threads: &[Thread]) -> Vec<Thread> {
        let mut known = self.known();
        let heard = &mut known.entry(agent.clone()).or_default().heard;
        if heard.len() > REMEMBERED {
            heard.retain(|thread| threads.contains(thread));
        }
        let unheard = threads.iter().filter(|thread| !heard.contains(*thread));
        unheard.cloned().collect()
    }

    fn known(&self) -> MutexGuard<'_, HashMap<Agent, Known>> {
        locked(&self.known)
    }

    fn running(&self) -> MutexGuard<'_, HashMap<(Agent, Thread), Running>> {
        locked(&self.running)
    }

    pub(super) fn approvals(&self, agent: &Agent) -> Option<&Approvals> {
        self.approvals.get(agent.id())
    }

    /// Counts a turn of `thread`'s running, which `cancel` ends.
    pub(super) fn runs(
        &self,
        agent: &Agent,
        thread: &Thread,
        cancel: Arc<watch::Sender<bool>>,
    ) -> Runs<'_> {
        let key = (agent.clone(), thread.clone());
        let running = Running { work: None, cancel };
        self.running().insert(key.clone(), running);
        Runs { stops: self, key }
    }

    /// The conversations of `agent`'s a turn runs in here, in order.
    fn threads_running(&self, agent: &Agent) -> Vec<String> {
        let running = self.running();
        let its = running.keys().filter(|(whose, _)| whose == agent);
        let mut threads: Vec<_> = its.map(|(_, thread)| thread.name().to_string()).collect();
        threads.sort();
        threads
    }

    /// What holds in `thread`, by all that was heard.
    pub(super) fn news(&self, agent: &Agent, thread: &Thread) -> News {
        let known = self.known();
        let Some(known) = known.get(agent) else {
            return News::default();
        };
        match known.of.get(thread) {
            Some(news) => news.clone().newest(known.agents.clone()),
            None => known.agents.clone(),
        }
    }

    /// Takes in `news` of `thread`, however late it comes, and gives what
    /// holds there now.
    fn hear(&self, agent: &Agent, thread: &Thread, news: News) -> News {
        {
            let mut known = self.known();
            let known = known.entry(agent.clone()).or_default();
            let agents = News {
                number: news.number,
                lost: news.lost,
                ..News::default()
            };
            known.agents = std::mem::take(&mut known.agents).newest(agents);
            known.heard.insert(thread.clone());
            // One that was never stopped is as any other, so it's not kept.
            if news.changed > Number::default() {
                let its = known.of.entry(thread.clone()).or_default();
                *its = std::mem::take(its).newest(news);
            }
        }
        self.news(agent, thread)
    }

    /// Ends the turn of `thread`'s that runs here, where `news` holds what
    /// it's for. One that hasn't begun looks for itself as it does. None
    /// where none runs here.
    fn end(&self, agent: &Agent, thread: &Thread, news: &News) -> Option<bool> {
        let running = self.running();
        let running = running.get(&(agent.clone(), thread.clone()))?;
        let held = running.work.is_some_and(|work| news.holds(work).is_some());
        if held {
            running.end();
        }
        Some(held)
    }
}

impl Harness {
    /// The conversations of `agent`'s a turn runs in here.
    pub fn running(&self, agent: &Agent) -> Vec<String> {
        self.stops.threads_running(agent)
    }

    /// Where the approvals of each agent are, by its ID: what's stopped
    /// and what became of a call. An agent with none is stopped by its
    /// harness alone.
    pub fn with_approvals(
        mut self,
        approvals: impl IntoIterator<Item = (String, Approvals)>,
    ) -> Self {
        self.stops.approvals.extend(approvals);
        self
    }

    /// Why `work` may not go on in `thread`, by what was heard.
    pub fn holds(&self, agent: &Agent, thread: &Thread, work: Made) -> Option<Holds> {
        self.stops.news(agent, thread).holds(work)
    }

    /// Hears `news` of `thread`, and ends the turn there that it holds.
    /// What holds there now.
    pub fn hears(&self, agent: &Agent, thread: &Thread, news: News) -> News {
        let news = self.stops.hear(agent, thread, news);
        self.end_held(agent, thread, &news);
        news
    }

    /// Asks the turn running on `thread` to end, where `news` holds it.
    /// Whether it does.
    fn end_held(&self, agent: &Agent, thread: &Thread, news: &News) -> bool {
        // Nothing holds even the least of work.
        let least = Made {
            number: Number::default(),
            owners: false,
        };
        if news.holds(least).is_none() {
            return false;
        }
        if let Some(held) = self.stops.end(agent, thread, news) {
            return held;
        }
        // One of another process, as while a harness is replaced: its
        // first line says what it's for.
        let held = off_runtime(|| {
            self.store.turn_running(agent, thread)
                && self
                    .under_way(agent, thread)
                    .is_some_and(|work| news.holds(work).is_some())
        });
        if held {
            link_format::Reported::reported(
                off_runtime(|| self.store.interrupt_turn(agent, thread)),
                "ask a turn that's stopped to end",
            );
        }
        held
    }

    /// What the last turn of `thread`'s log is for: none where it
    /// answered, or never began.
    fn under_way(&self, agent: &Agent, thread: &Thread) -> Option<Made> {
        let events = self.tail(agent, thread).ok()?;
        let turn = events
            .iter()
            .rev()
            .take_while(|e| !finished(e))
            .find_map(began)?;
        Some(Made {
            number: Number(turn.number),
            owners: turn.owners,
        })
    }

    /// The number the last turn of `thread` was made under: what goes on
    /// from it by itself is made under the same.
    pub fn last_number(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Number> {
        let events = off_runtime(|| self.tail(agent, thread))?;
        let last = events.iter().rev().find_map(began);
        Ok(last.map_or_else(Number::default, |turn| Number(turn.number)))
    }

    /// Waits until it's known what's stopped in each of `threads`: asked
    /// of those nothing was heard of since the harness started, and again
    /// each second until that's answered.
    #[expect(clippy::disallowed_methods, reason = "how long until it's asked again")]
    pub async fn stops_known(&self, agent: &Agent, threads: &[Thread]) {
        let Some(approvals) = self.stops.approvals(agent) else {
            return;
        };
        let unheard = || self.stops.unheard(agent, threads);
        if unheard().is_empty() {
            return;
        }
        let asking = self
            .stops
            .known()
            .entry(agent.clone())
            .or_default()
            .asking
            .clone();
        let _asking = asking.lock().await;
        loop {
            let threads = unheard();
            if threads.is_empty() {
                return;
            }
            let names: Vec<String> = threads.iter().map(|t| t.name().to_string()).collect();
            match off_runtime(|| approvals.news(&names)) {
                Ok(all) => {
                    for (thread, news) in threads.iter().zip(all) {
                        self.hears(agent, thread, news);
                    }
                }
                Err(err) => {
                    crate::warn!(crate::said::Ids::agent(agent.id()) => "it couldn't be learned what its owner stopped, so what's left over waits: {err:#}");
                    tokio::time::sleep(ASK_AGAIN).await;
                }
            }
        }
    }

    /// Whether `number` is above any `agent` has given out: a tool taken
    /// over wrote it, or the clock was set back.
    pub(super) fn never_given(
        &self,
        agent: &Agent,
        thread: &Thread,
        work: Made,
    ) -> anyhow::Result<bool> {
        if work.number <= self.stops.news(agent, thread).number {
            return Ok(false);
        }
        let Some(approvals) = self.stops.approvals(agent) else {
            return Ok(false);
        };
        let (holds, news) = off_runtime(|| approvals.look(thread.name(), work))?;
        self.hears(agent, thread, news);
        Ok(holds == Some(Holds::NotGiven))
    }

    /// Gives up `call` of the turn `turn`, made in `thread`: from here on
    /// no yes runs it. What became of it, where anyone knows.
    pub(super) fn give_up(
        &self,
        agent: &Agent,
        thread: &Thread,
        turn: &str,
        call: link_harness_wire::evidence::CallRef,
    ) -> anyhow::Result<Fate> {
        let Some(approvals) = self.stops.approvals(agent) else {
            return Ok(Fate::NotKnown);
        };
        let name = named(turn, call);
        let call = Call::named(thread.name(), &name);
        locked(&self.stops.given_up).insert(name);
        off_runtime(|| approvals.give_up(&call))
    }

    /// The end of `call` of the turn `turn` is in `thread`'s log, so
    /// nothing has to remember that it was given up, if it was.
    pub(super) fn ended(
        &self,
        agent: &Agent,
        thread: &Thread,
        turn: &str,
        call: link_harness_wire::evidence::CallRef,
    ) {
        if locked(&self.stops.given_up).remove(&named(turn, call)) {
            let gone = self.forget_given_up(agent, thread, turn, call);
            link_format::Reported::reported(gone, "let go of a call given up");
        }
    }

    /// Has nothing remember any more that `call` was given up.
    pub(super) fn forget_given_up(
        &self,
        agent: &Agent,
        thread: &Thread,
        turn: &str,
        call: link_harness_wire::evidence::CallRef,
    ) -> anyhow::Result<()> {
        let Some(approvals) = self.stops.approvals(agent) else {
            return Ok(());
        };
        let call = Call::named(thread.name(), &named(turn, call));
        off_runtime(|| approvals.let_go(&call))
    }

    /// The owner stopped, paused, archived, deleted or resumed `thread`:
    /// ends its turn where `news` holds it, waits for that, and erases the
    /// conversation where it's being deleted.
    #[expect(clippy::disallowed_methods, reason = "its own period of looking")]
    pub async fn stopping(&self, agent: &Agent, thread: &Thread, news: News) -> Heard {
        let by = tokio::time::Instant::now() + link_connection_contract::constants::ENDING_WAIT;
        let deleting = news.deleting;
        let idle = self.idle(agent, thread);
        let news = self.stops.hear(agent, thread, news);
        while self.end_held(agent, thread, &news) {
            if tokio::time::Instant::now() >= by {
                return Heard {
                    ended: false,
                    ..Heard::default()
                };
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
        let (erased, gone) = match deleting {
            Some(number) => match self.erase(agent, thread, number) {
                Ok(Some(gone)) => (Some(number), gone),
                Ok(None) => (None, false),
                Err(err) => {
                    crate::warn!(crate::said::in_chat(agent, thread) => "erasing it: {err:#}");
                    (None, false)
                }
            },
            None => (None, false),
        };
        Heard {
            ended: true,
            erased,
            gone,
            idle,
        }
    }

    /// Whether `thread` has nothing a stop would end, by what was heard so
    /// far: no turn, no message still to answer, and no goal. One whose log
    /// can't be read isn't.
    fn idle(&self, agent: &Agent, thread: &Thread) -> bool {
        if off_runtime(|| self.store.turn_running(agent, thread)) {
            return false;
        }
        let stopped = self.stops.news(agent, thread).stopped;
        let read = || -> anyhow::Result<bool> {
            let events = off_runtime(|| self.tail(agent, thread))?;
            let waits = waiting(&events).iter().any(|e| e.number > stopped);
            let goal = self.pursued(agent, thread)?;
            Ok(!waits && goal.is_none_or(|(goal, _)| goal.number <= stopped))
        };
        read().unwrap_or_else(|err| {
            crate::warn!(crate::said::in_chat(agent, thread) => "looking for what a stop ends: {err:#}");
            false
        })
    }

    /// Erases `thread` for the deletion `number`, and gives whether nothing
    /// was there. None where it isn't erased: a deletion that comes before
    /// what's known, or one that's over, erases nothing.
    fn erase(
        &self,
        agent: &Agent,
        thread: &Thread,
        number: Number,
    ) -> anyhow::Result<Option<bool>> {
        let erased = {
            let known = self.stops.known();
            known.get(agent).and_then(|k| k.erased.get(thread).copied())
        };
        if erased == Some(number) {
            return Ok(Some(false));
        }
        if erased > Some(number) || self.stops.news(agent, thread).deleting != Some(number) {
            return Ok(None);
        }
        // Nothing starts there while it's being deleted, so the lease is
        // free, or left by a turn that crashed.
        let holder = super::holder()?;
        let gone = off_runtime(|| {
            // One that can't be read is there.
            let last = self.store.last_events(agent, thread, 1);
            let gone = last.is_ok_and(|events| events.is_empty());
            let took = self.store.take_turn(agent, thread, &holder)?;
            anyhow::ensure!(took != crate::store::Took::Held, "a turn still runs there");
            let erased = self.store.erase(agent, thread);
            if erased.is_err() {
                link_format::Reported::reported(
                    self.store.end_turn(agent, thread, &holder),
                    "let the conversation's turn go",
                );
            }
            erased.map(|()| gone)
        })?;
        let mut known = self.stops.known();
        let known = known.entry(agent.clone()).or_default();
        known.erased.insert(thread.clone(), number);
        Ok(Some(gone))
    }
}

/// How the turn `turn` names its call `call`, wherever it's named.
pub(super) fn named(turn: &str, call: link_harness_wire::evidence::CallRef) -> String {
    Call::name(turn, &format!("{}.{}", call.proposal, call.ordinal))
}

/// The turn and the call that `name` names, if [`named`] made it.
pub(super) fn called(name: &str) -> Option<(&str, link_harness_wire::evidence::CallRef)> {
    let (turn, call) = name.rsplit_once(':')?;
    let (proposal, ordinal) = call.split_once('.')?;
    let call = link_harness_wire::evidence::CallRef {
        proposal: proposal.parse().ok()?,
        ordinal: ordinal.parse().ok()?,
    };
    Some((turn, call))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A harness of many conversations and jobs remembers a limited number,
    /// and never fewer than it was asked for at once.
    #[test]
    fn what_it_remembers_is_limited() {
        let (stops, agent) = (Stops::default(), Agent::new("main").unwrap());
        let threads: Vec<Thread> = (0..REMEMBERED + 1)
            .map(|n| Thread::new(&format!("telegram:{n}")).unwrap())
            .collect();
        for thread in &threads {
            stops.hear(&agent, thread, News::default());
        }
        assert!(stops.unheard(&agent, &threads).is_empty());
        assert!(stops.unheard(&agent, &threads[..1]).is_empty());
        assert_eq!(stops.unheard(&agent, &threads).len(), REMEMBERED);

        let key = |n: usize| (format!("call-{n}"), "job".to_string());
        for n in 0..=REMEMBERED {
            stops.found_made(key(n), Number(7));
            assert!(!stops.alone_again(&n.to_string()));
        }
        assert_eq!(stops.made(&key(REMEMBERED)), Some(Number(7)));
        assert_eq!(stops.made(&key(0)), None);
        assert_eq!(locked(&stops.alone).len(), 1);
    }
}
