//! Goals end to end, in process: `/goal` sets one, a model judges it
//! after each answer, and the agent goes on on its own until it holds.

use crate::common;

use std::sync::Arc;

use link_harness::{
    agent::{Agent, Agents, Thread},
    commands,
    config::Config,
    event::{self, Event},
    goal,
    server::{self, Server},
    store::{Files, Lease, Store as _, TURN},
    turn::{Asked, Harness},
};
use link_harness_contract::harness::Model;
use link_test_kit::TempDir;
use serde_json::json;

/// The fake model's answers, in turn: the goal's first turn, the judge,
/// a turn of the agent's own, the judge again.
const SAID: [&str; 4] = [
    "Working on it",
    "GOING one is left",
    "All done",
    "HOLDS all done",
];

/// An agent whose model says `said` in turn, each answer's rest held until
/// it's let go if `held`.
struct World {
    root: TempDir,
    asked: common::Model,
    endpoint: String,
    harness: Arc<Harness>,
    store: Arc<Files>,
    agent: Agent,
}

impl World {
    async fn new(name: &str, said: &[&str], held: bool) -> Self {
        let root = TempDir::new(name);
        let script = common::Script {
            answers: said
                .iter()
                .map(|said| link_model_stand_in::declared::Answer {
                    say: said.to_string(),
                    ..Default::default()
                })
                .collect(),
            otherwise: said[said.len() - 1].into(),
            pieces: 2,
            ..common::Script::default()
        };
        let asked = match held {
            true => common::model_holding(script, common::Hold::Until),
            false => common::model(script),
        };
        let port = asked.port();
        let (home, files) = (root.join("home"), root.join("files"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&files).unwrap();
        let agent = Agent::new("main").unwrap();
        let mut agents = Agents::default();
        agents.add(agent.clone(), home, common::flat(&files));
        let store = Files::new(agents.clone());
        link_harness::store::Store::set_config(
            &store,
            &agent,
            &Config {
                model: Model {
                    provider: "openrouter".into(),
                    name: Some("fake".into()),
                    base_url: Some(format!("http://127.0.0.1:{port}/v1")),
                    ..Model::default()
                },
                endpoint_key: Some("the-key".to_string().into()),
                ..Config::default()
            },
        )
        .unwrap();
        let store = Arc::new(store);
        let harness = Arc::new(Harness::new(agents, store.clone()).unwrap());
        let server = Arc::new(Server::sharing(harness.clone(), agent.clone()));
        let endpoint = common::acp(common::serve(server::router(server)).await);
        Self {
            root,
            asked,
            endpoint,
            harness,
            store,
            agent,
        }
    }

    /// What the owner's `text` is answered.
    async fn send(&self, text: &str) -> String {
        send(&self.endpoint, text).await
    }

    fn folder(&self) -> std::path::PathBuf {
        self.root.join("files/chats/telegram-42")
    }

    /// Every event's text, in order.
    fn texts(&self) -> Vec<String> {
        common::events(&self.folder())
            .iter()
            .filter_map(|e| e["text"].as_str().map(String::from))
            .collect()
    }

    /// Waits until the model was asked `n` times.
    async fn asked(&self, n: usize) {
        link_test_kit::wait::eventually_async(
            &format!("the model asked {n} times"),
            std::time::Duration::from_secs(10),
            || self.asked.asked().len() >= n,
        )
        .await;
    }
}

async fn send(endpoint: &str, text: &str) -> String {
    use link_agent_state_protocol::acp::schema::v1::{ContentBlock, TextContent};
    let text = ContentBlock::Text(TextContent::new(text));
    common::prompt(endpoint, "the-key", "telegram:42", vec![text])
        .await
        .unwrap()
}

#[tokio::test]
async fn a_goal_is_pursued_until_it_holds() {
    let world = World::new("goals", &SAID, false).await;
    assert_eq!(world.send("/goal the list is done").await, "Working on it");
    let folder = world.folder();
    let ended = || {
        common::events(&folder).iter().any(|e| {
            e["text"]
                .as_str()
                .is_some_and(|t| t.starts_with(goal::ENDED))
        })
    };
    link_test_kit::wait::eventually_async(
        "the goal ending",
        std::time::Duration::from_secs(10),
        ended,
    )
    .await;
    let events = common::conversation_events(&folder);
    let texts: Vec<&str> = events.iter().filter_map(|e| e["text"].as_str()).collect();
    assert!(
        texts[0].starts_with("/goal the list is done\n\n"),
        "{texts:?}"
    );
    assert_eq!(texts[1], "Working on it");
    assert!(texts[2].starts_with(goal::GOING_ON) && texts[2].ends_with("the list is done"));
    // What the judge said is a model's, never kept as the owner's words.
    assert!(!texts[..4].iter().any(|text| text.contains("one is left")));
    assert_eq!(texts[3], "All done");
    assert_eq!(texts[4], format!("{} it holds: all done", goal::ENDED));
    assert_eq!(events[4]["role"], "command");
    // The judge was asked alone, with its own words.
    let asked = world.asked.asked();
    assert_eq!(asked.len(), 4);
    let judge = asked[1]["messages"].to_string();
    assert!(
        judge.contains("You judge whether an agent's goal holds"),
        "{judge}"
    );
    assert!(judge.contains("The goal:\\nthe list is done") && judge.contains("Working on it"));
    assert!(asked[1]["tools"].is_null() || asked[1]["tools"] == json!([]));
    // Shown done, with why.
    assert_eq!(
        world.send("/goal").await,
        "No goal: the last ended, it holds: all done. /goal <condition> sets one."
    );
}

/// The owner's `/stop` ends the goal with the turn taken toward it, and
/// says so: nothing goes on after.
#[tokio::test]
async fn a_stop_ends_the_goal_with_its_turn() {
    let world = World::new("goals-stop", &["Some", "GOING more is left"], true).await;
    world.asked.stand_in.let_go_up_to(2);
    world.send("/goal the list is done").await;
    // Its own turn, held as it answers.
    world.asked(3).await;
    assert_eq!(world.send("/stop").await, commands::STOPPED_GOAL);
    stopped_for_good(&world).await;
}

/// So does one sent while no answer is written and the goal is only
/// being judged.
#[tokio::test]
async fn a_stop_ends_the_goal_as_its_judged() {
    let world = World::new("goals-stop-judged", &["Some", "GOING more is left"], true).await;
    world.asked.stand_in.let_go_up_to(1);
    world.send("/goal the list is done").await;
    world.asked(2).await;
    assert_eq!(world.send("/stop").await, commands::GOAL_STOPPED);
    stopped_for_good(&world).await;
}

/// A turn toward a goal its owner stopped just before it began isn't taken.
#[tokio::test]
async fn a_turn_toward_a_goal_that_ended_never_begins() {
    let world = World::new("goals-ended", &["Hi"], false).await;
    world.send("Hello").await;
    let before = world.texts();
    let toward = Event::user(&format!("{}\n\nthe list is done", goal::GOING_ON));
    let (pieces, _) = tokio::sync::mpsc::channel(1);
    let thread = Thread::new("telegram:42").unwrap();
    let asked = world
        .harness
        .ask(&world.agent, &thread, toward, pieces, None)
        .await
        .unwrap();
    assert!(matches!(asked, Asked::Steered));
    assert_eq!(world.texts(), before);
    assert_eq!(world.asked.asked().len(), 1);
}

/// A turn toward a goal cut off as its harness ended is finished by the
/// next, which goes on toward the goal, with no word from the owner.
#[tokio::test]
async fn a_goal_goes_on_after_a_restart() {
    let said = [
        "Half done",
        "GOING one is left",
        "All done",
        "HOLDS all done",
    ];
    let world = World::new("goals-restart", &said, false).await;
    let agent = &world.agent;
    let thread = Thread::new("telegram:42").unwrap();
    // As a harness killed at its own turn left them.
    let mut kept = Vec::new();
    for event in [
        Event::user(&goal::set("the list is done")),
        Event {
            role: event::ASSISTANT.into(),
            text: "Working on it".into(),
            ..Event::default()
        },
        Event::user(&format!("{}\n\nthe list is done", goal::GOING_ON)),
    ] {
        let event = Event {
            seq: kept.len() as u64 + 1,
            at: event::now(),
            ..event
        };
        world.store.append(agent, &thread, &event, &kept).unwrap();
        kept.push(event);
    }
    let lease = Lease {
        holder: "1-dead".into(),
        thread: thread.name().into(),
        started: 1,
        renewed: 1,
    };
    let lease = serde_json::to_vec(&lease).unwrap();
    std::fs::write(world.folder().join(TURN), lease).unwrap();
    world.harness.recovering(agent).await;
    let ended = format!("{} it holds: all done", goal::ENDED);
    link_test_kit::wait::eventually_async(
        "the goal ending",
        std::time::Duration::from_secs(10),
        || world.texts().contains(&ended),
    )
    .await;
    assert_eq!(world.asked.asked().len(), 4);
}

/// `world`'s goal ended by its owner, and once whatever was held goes, no
/// turn is taken toward it.
async fn stopped_for_good(world: &World) {
    let ended = format!("{} {}", goal::ENDED, goal::YOU_STOPPED);
    let before = world.texts();
    assert!(before.contains(&ended), "{before:?}");
    let toward = |texts: &[String]| {
        texts
            .iter()
            .filter(|text| text.starts_with(goal::GOING_ON))
            .count()
    };
    world.asked.stand_in.let_go();
    world.send("Hello").await;
    let after = world.texts();
    assert_eq!(toward(&after), toward(&before), "{after:?}");
    assert_eq!(
        after.iter().filter(|t| t.starts_with(goal::ENDED)).count(),
        1
    );
    assert_eq!(
        world.send("/goal").await,
        "No goal: the last ended, you stopped it. /goal <condition> sets one."
    );
}
