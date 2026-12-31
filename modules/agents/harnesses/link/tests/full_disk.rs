//! A disk that fills while the agent answers: what the turn writes after
//! its answer can't be kept, and the answer is still the turn's.

use crate::common;

use std::sync::Arc;

use link_harness::{
    agent::{Agent, Agents, Thread},
    config::Config,
    event::{self, Event},
    store::{Files, Owing, Store, Took},
    turn::Harness,
};
use link_harness_contract::harness::Model;
use link_test_kit::TempDir;

/// Conversations, as [`Files`] keeps them, on a disk with no room for
/// the agent's answers: each assistant event's write fails as a full
/// disk's does.
struct Full {
    files: Files,
}

impl Store for Full {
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
        if event.role == event::ASSISTANT {
            return Err(std::io::Error::from_raw_os_error(libc::ENOSPC).into());
        }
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

    fn set_recovered(&self, agent: &Agent, thread: &Thread, kept: Owing) -> anyhow::Result<()> {
        self.files.set_recovered(agent, thread, kept)
    }

    fn take_recovered(&self, agent: &Agent) -> Vec<(Thread, Owing)> {
        self.files.take_recovered(agent)
    }

    fn recovered(&self, agent: &Agent) -> Vec<(Thread, Owing)> {
        self.files.recovered(agent)
    }

    fn drop_recovered(&self, agent: &Agent, thread: &Thread, kept: Owing) -> anyhow::Result<()> {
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

/// The model answers in full, its words streamed to the asker, and only
/// then does writing the answer down fail for a full disk: the answer is
/// the turn's, never an error of the turn's.
#[tokio::test]
async fn an_answer_the_disk_has_no_room_for_is_still_the_turns() {
    let root = TempDir::new("full-disk-answer");
    let model = common::model(common::Script {
        otherwise: "The write failed: no space left.".into(),
        pieces: 2,
        ..common::Script::default()
    });
    let port = model.port();
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    crate::turns::keep_config(
        &home,
        &files,
        Config {
            model: Model {
                provider: "local".into(),
                name: Some("fake".into()),
                base_url: Some(format!("http://127.0.0.1:{port}")),
                ..Model::default()
            },
            ..Config::default()
        },
    );
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let store = Arc::new(Full {
        files: Files::new(agents.clone()),
    });
    let harness = Harness::new(agents, store).unwrap();
    let thread = Thread::new("link:main").unwrap();
    let (pieces, mut heard) = tokio::sync::mpsc::channel(64);
    let answer = harness
        .turn(&agent, &thread, "Write a big file.", pieces)
        .await;
    let mut streamed = String::new();
    while let Ok(piece) = heard.try_recv() {
        streamed.push_str(&piece);
    }
    assert_eq!(streamed, "The write failed: no space left.");
    let answer = answer.unwrap_or_else(|err| panic!("the answered turn failed: {err:#}"));
    assert_eq!(answer.text, "The write failed: no space left.");
}
