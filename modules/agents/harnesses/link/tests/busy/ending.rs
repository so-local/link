//! A message steered in as a turn ends: after the turn looked for one
//! and before it let its lease go. Its sender found a turn running and
//! left it there, so the turn ending is the only one that can see it.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Conversations as [`Files`] keeps them, where a teammate's reply is
/// steered in once, just as the first turn lets its lease go: written
/// while the turn still holds it, as a message that finds a turn running
/// is ([`Asked::Steered`]).
struct Ending {
    files: Files,
    armed: AtomicBool,
}

impl Ending {
    /// The teammate's reply, written as the next event.
    fn steer_in(&self, agent: &Agent, thread: &Thread) {
        let before = self.files.read(agent, thread).unwrap();
        let reply = Event {
            seq: before.last().map_or(1, |e| e.seq + 1),
            from: Some("agent:bbbbbbbbbbb2".into()),
            from_name: Some("cfo".into()),
            ..Event::user("CFO here: I keep the books.")
        };
        self.files.append(agent, thread, &reply, &before).unwrap();
    }
}

impl Store for Ending {
    fn config(&self, agent: &Agent) -> anyhow::Result<Config> {
        self.files.config(agent)
    }

    fn set_config(&self, agent: &Agent, config: &Config) -> anyhow::Result<()> {
        self.files.set_config(agent, config)
    }

    fn instruction_read(
        &self,
        agent: &Agent,
        path: &str,
    ) -> anyhow::Result<Option<link_harness::store::InstructionRead>> {
        self.files.instruction_read(agent, path)
    }

    fn skills(&self, agent: &Agent) -> anyhow::Result<Vec<link_harness_wire::skill::Skill>> {
        self.files.skills(agent)
    }

    fn read_from(&self, agent: &Agent, thread: &Thread, first: u64) -> anyhow::Result<Vec<Event>> {
        self.files.read_from(agent, thread, first)
    }

    fn append(
        &self,
        agent: &Agent,
        thread: &Thread,
        event: &Event,
        before: &[Event],
    ) -> anyhow::Result<()> {
        self.files.append(agent, thread, event, before)
    }

    fn last_events(&self, agent: &Agent, thread: &Thread, n: u64) -> anyhow::Result<Vec<Event>> {
        self.files.last_events(agent, thread, n)
    }

    fn tools(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Option<Vec<String>>> {
        self.files.tools(agent, thread)
    }

    fn narrow_tools(&self, agent: &Agent, thread: &Thread, tools: &[String]) -> anyhow::Result<()> {
        self.files.narrow_tools(agent, thread, tools)
    }

    fn take_turn(&self, agent: &Agent, thread: &Thread, holder: &str) -> anyhow::Result<Took> {
        self.files.take_turn(agent, thread, holder)
    }

    fn renew_turn(&self, agent: &Agent, thread: &Thread, holder: &str) -> anyhow::Result<()> {
        self.files.renew_turn(agent, thread, holder)
    }

    fn end_turn(&self, agent: &Agent, thread: &Thread, holder: &str) -> anyhow::Result<()> {
        if self.armed.swap(false, Ordering::SeqCst) {
            assert!(self.files.turn_running(agent, thread));
            self.steer_in(agent, thread);
        }
        self.files.end_turn(agent, thread, holder)
    }

    fn turn_running(&self, agent: &Agent, thread: &Thread) -> bool {
        self.files.turn_running(agent, thread)
    }

    fn interrupt_turn(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<()> {
        self.files.interrupt_turn(agent, thread)
    }

    fn interrupted(&self, agent: &Agent, thread: &Thread) -> bool {
        self.files.interrupted(agent, thread)
    }

    fn lapsed_turns(&self, agent: &Agent) -> Vec<Thread> {
        self.files.lapsed_turns(agent)
    }

    fn set_recovered(&self, agent: &Agent, thread: &Thread, seq: u64) -> anyhow::Result<()> {
        self.files.set_recovered(agent, thread, seq)
    }

    fn take_recovered(&self, agent: &Agent) -> Vec<(Thread, u64)> {
        self.files.take_recovered(agent)
    }

    fn recovered(&self, agent: &Agent) -> Vec<(Thread, u64)> {
        self.files.recovered(agent)
    }

    fn drop_recovered(&self, agent: &Agent, thread: &Thread, seq: u64) -> anyhow::Result<()> {
        self.files.drop_recovered(agent, thread, seq)
    }
}

/// A message steered in while the answer is written is numbered before
/// that answer, yet the next round shows it after it, the last message
/// the model reads: met as new, never as one it answered already.
#[tokio::test]
async fn a_steered_message_is_the_last_the_next_round_shows() {
    let (let_go, hold) = common::LetGo::new();
    let world = world("steered-last", "", hold, None).await;
    let first = world.ask("Ask the CFO and the CMO.");
    world.asked_times(1).await;
    let (steered, _) = world
        .ask("CMO here: I tell the story.")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(steered, Asked::Steered);
    let_go.all();
    first.await.unwrap().unwrap();
    let asked = world.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2, "{asked:#?}");
    let last = asked[1]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    assert_eq!(last["role"], "user", "{:#}", asked[1]);
    assert!(
        last["content"].to_string().contains("I tell the story"),
        "{last}"
    );
    world.each_answered_once();
}

/// A teammate's reply steered in after the turn's last look for one,
/// before its lease is let go, is answered by that turn going on: the
/// model is asked again with the reply, and nothing is left unanswered.
#[tokio::test]
async fn a_reply_steered_in_as_the_turn_ends_is_answered() {
    let world = world("ending", "", Duration::ZERO, None).await;
    let store = Arc::new(Ending {
        files: Files::new(world.agents.clone()),
        armed: AtomicBool::new(true),
    });
    let harness = Harness::new(world.agents.clone(), store.clone()).unwrap();
    let (pieces, _heard) = tokio::sync::mpsc::channel(64);
    let asked = harness
        .ask(
            &world.agent,
            &world.thread,
            Event::user("Ask the CFO for a one-line introduction."),
            pieces,
            None,
        )
        .await
        .unwrap();
    let Asked::Answered(answer) = asked else {
        panic!("the owner's message joined another turn: {asked:?}");
    };
    let asked = world.asked.lock().unwrap().clone();
    assert_eq!(
        asked.len(),
        2,
        "the reply was never asked about: {asked:#?}"
    );
    assert!(
        asked[1]["messages"]
            .to_string()
            .contains("I keep the books"),
        "{:#}",
        asked[1]
    );
    assert_eq!(answer.text, "Answer 2");
    world.each_answered_once();
    assert!(!store.turn_running(&world.agent, &world.thread));
}
