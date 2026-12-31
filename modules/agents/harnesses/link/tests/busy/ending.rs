//! A message steered in as a turn ends: after the turn looked for one
//! and before it let its lease go. Its sender found a turn running and
//! left it there, so the turn ending is the only one that can see it.

use super::*;
use link_interactions::stops::{News, Number};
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
            number: Number(9),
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

    fn set_recovered(
        &self,
        agent: &Agent,
        thread: &Thread,
        kept: link_harness::store::Owing,
    ) -> anyhow::Result<()> {
        self.files.set_recovered(agent, thread, kept)
    }

    fn take_recovered(&self, agent: &Agent) -> Vec<(Thread, link_harness::store::Owing)> {
        self.files.take_recovered(agent)
    }

    fn recovered(&self, agent: &Agent) -> Vec<(Thread, link_harness::store::Owing)> {
        self.files.recovered(agent)
    }

    fn drop_recovered(
        &self,
        agent: &Agent,
        thread: &Thread,
        kept: link_harness::store::Owing,
    ) -> anyhow::Result<()> {
        self.files.drop_recovered(agent, thread, kept)
    }

    fn mark_waiting(&self, agent: &Agent, thread: &Thread, id: &str) -> anyhow::Result<()> {
        self.files.mark_waiting(agent, thread, id)
    }

    fn unmark(&self, agent: &Agent, thread: &Thread, id: &str) -> anyhow::Result<()> {
        self.files.unmark(agent, thread, id)
    }

    fn marked(&self, agent: &Agent) -> Vec<(Thread, Vec<String>)> {
        self.files.marked(agent)
    }
}

/// A message steered in while the answer is written is numbered before
/// that answer, yet the next round shows it after it, the last message
/// the model reads: met as new, never as one it answered already.
#[tokio::test]
async fn a_steered_message_is_the_last_the_next_round_shows() {
    let world = world("steered-last", "", common::Hold::Until, None).await;
    let first = world.ask("Ask the CFO and the CMO.");
    world.asked_times(1).await;
    let (steered, _) = world
        .ask("CMO here: I tell the story.")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(steered, Asked::Steered);
    world.asked.stand_in.let_go();
    first.await.unwrap().unwrap();
    let asked = world.asked.asked();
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
    let asked = world.asked.asked();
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

/// One left to a turn that then has nothing to answer, as when what waited
/// was stopped, is answered all the same.
#[tokio::test]
async fn a_message_left_to_a_turn_with_nothing_to_do_is_answered() {
    let world = world("ending-nothing", "", Duration::ZERO, None).await;
    let store = Arc::new(Ending {
        files: Files::new(world.agents.clone()),
        armed: AtomicBool::new(true),
    });
    let waited = Event {
        seq: 1,
        id: Some("0123456789abcdef".into()),
        number: Number(1),
        ..Event::user("Never mind this.")
    };
    let (agent, thread) = (&world.agent, &world.thread);
    store.append(agent, thread, &waited, &[]).unwrap();
    store
        .mark_waiting(agent, thread, "0123456789abcdef")
        .unwrap();
    let harness = Harness::new(world.agents.clone(), store.clone()).unwrap();
    let harness = Arc::new(harness);
    let stopped = News {
        number: Number(5),
        changed: Number(5),
        stopped: Number(5),
        ..News::default()
    };
    harness.stopping(agent, thread, stopped).await;
    harness.recover(agent).await;
    let asked = world.asked.asked();
    assert_eq!(asked.len(), 1, "{asked:#?}");
    let said = asked[0]["messages"].to_string();
    assert!(said.contains("I keep the books"), "{said}");
    assert!(!store.turn_running(agent, thread));
}

/// A model that calls on every round, its last too: the turn ends there
/// and says why, and nothing begins it again to make its calls anew.
#[tokio::test]
async fn a_turn_ended_at_its_last_round_is_never_begun_again() {
    let (tool, called) = slow_tool(Duration::ZERO, ended()).await;
    let world = world(
        "last-round",
        "[turns]\nrounds = 2\n",
        Duration::ZERO,
        Some(&tool),
    )
    .await;
    let asked = Arc::new(Mutex::new(0));
    let model = Router::new().route(
        "/{*any}",
        post({
            let asked = asked.clone();
            move || async move {
                let n = {
                    let mut asked = asked.lock().unwrap();
                    *asked += 1;
                    *asked
                };
                let call = json!({"index": 0, "id": format!("call_{n}"), "type": "function",
                    "function": {"name": "slow__wait", "arguments": "{}"}});
                let events = [
                    json!({"choices": [{"index": 0, "delta": {"tool_calls": [call]}}]}),
                    json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
                ];
                let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
                ([("content-type", "text/event-stream")], body)
            }
        }),
    );
    let mut config = world.store.config(&world.agent).unwrap();
    config.model.base_url = Some(format!(
        "http://127.0.0.1:{}/v1",
        common::serve(model).await
    ));
    world.store.set_config(&world.agent, &config).unwrap();

    let (answer, said) = world.ask("Search forever").await.unwrap().unwrap();
    let Asked::Answered(answer) = answer else {
        panic!("{answer:?}");
    };
    let counts = || (*asked.lock().unwrap(), called.lock().unwrap().0);
    assert_eq!(counts(), (3, 2));
    for _ in 0..2 {
        assert!(world.harness.recovered_kept(&world.agent).await.is_empty());
        assert_eq!(counts(), (3, 2), "begun again");
    }
    assert!(world.store.marked(&world.agent).is_empty());
    assert_eq!(
        (answer.text.as_str(), said.as_str()),
        (ROUNDS_SPENT, ROUNDS_SPENT)
    );
}
