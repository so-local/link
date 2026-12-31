//! A fallback model, in process, against fakes of both: with the first
//! model's runtime off, a turn is answered by the second, and so are the
//! turns while it's remembered off, then by the first again once it's
//! back; a prompt past the first's window goes to
//! the second, never cut; a hosted first answering busy or overloaded
//! (429, a 5xx) has the second answer that turn, and is tried again the
//! next; each answer says which and why, and the turn's measures count
//! it.

use crate::common;

use std::sync::Arc;
use std::time::Duration;

use link_files::reading::ContentDigest;
use link_harness::{
    agent::{Agent, Agents, Thread},
    config::Config,
    event::{self, Event},
    store::{Files, Store},
    turn::{Asked, Harness},
};
use link_harness_contract::harness::Model;
use link_harness_wire::evidence::{
    Phase,
    index::{self, Located},
};
use link_model_contract::{Facts, Known};
use link_model_stand_in::{Fault, Listening, Script, StandIn, declared::FaultStatus};
use link_test_kit::TempDir;

/// A model answering `words`, on a port of its own while the
/// [`Listening`] lives: the stand-in, keeping what it was asked.
fn model(words: &str) -> (u16, Listening, StandIn) {
    model_on(0, words)
}

/// [`model`], on `port`.
fn model_on(port: u16, words: &str) -> (u16, Listening, StandIn) {
    let stand_in = StandIn::new(said(words, None)).unwrap();
    let listening = stand_in.listen(port).unwrap();
    (listening.port(), listening, stand_in)
}

/// A script saying `words`, the next requests first meeting `busy`
/// (a status, Anthropic's error, and how many requests) where given.
fn said(words: &str, busy: Option<(u16, u64)>) -> Script {
    Script {
        otherwise: words.into(),
        fault: busy.map(|(status, count)| Fault::Status(FaultStatus { status, count })),
        ..Script::default()
    }
}

/// The bodies of the answers `stand_in` was asked for, oldest first.
fn bodies(stand_in: &StandIn) -> Vec<serde_json::Value> {
    stand_in.inferences().into_iter().map(|a| a.body).collect()
}

/// A port nothing listens on: a runtime that's off.
async fn off_port() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

fn local(name: &str, port: u16) -> Model {
    Model {
        provider: "local".into(),
        name: Some(name.into()),
        base_url: Some(format!("http://127.0.0.1:{port}")),
        ..Model::default()
    }
}

/// What's known of `name`: a window of `window` tokens.
fn facts(name: &str, window: u32) -> Known {
    Known {
        name: name.into(),
        facts: Facts {
            window: Some(window),
            answer: Some(256),
            ..Facts::default()
        },
        yours: vec!["window".into()],
    }
}

struct World {
    _root: TempDir,
    agent: Agent,
    thread: Thread,
    harness: Arc<Harness>,
    store: Arc<Files>,
    measures: std::path::PathBuf,
}

/// How long a first model found off is left alone, here.
const OFF_FOR: Duration = Duration::from_millis(1500);

/// Link Harness for `main`: its model `first` (`first_window` tokens)
/// and its fallback `second`, a big window.
fn world(name: &str, first: Model, first_window: u32, second: Model) -> World {
    let root = TempDir::new(&format!("fallback-{name}"));
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let agent = Agent::with_identity("main", "aaaaaaaaaaa1", "alice@box").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let (spec, defaults) = common::never_compacting();
    let store = Arc::new(Files::new(agents.clone()));
    store
        .set_config(
            &agent,
            &Config {
                model_facts: Some(facts(first.name.as_deref().unwrap(), first_window)),
                fallback_facts: Some(facts(second.name.as_deref().unwrap(), 100_000)),
                model: first,
                fallback: Some(second),
                defaults,
                spec: Some(spec),
                ..Config::default()
            },
        )
        .unwrap();
    let measures = root.join("measures.jsonl");
    World {
        agent,
        thread: Thread::new("telegram:42").unwrap(),
        harness: Arc::new(
            Harness::new(agents, store.clone())
                .unwrap()
                .with_measures(measures.clone())
                .with_off_for(OFF_FOR),
        ),
        store,
        measures,
        _root: root,
    }
}

impl World {
    /// `text` asked: its answer, and what was shown.
    async fn ask(&self, text: &str) -> (Event, String) {
        let (pieces, mut received) = tokio::sync::mpsc::channel::<String>(64);
        let shown = tokio::spawn(async move {
            let mut shown = String::new();
            while let Some(piece) = received.recv().await {
                shown.push_str(&piece);
            }
            shown
        });
        let asked = self
            .harness
            .ask(&self.agent, &self.thread, Event::user(text), pieces, None)
            .await
            .unwrap();
        let Asked::Answered(answer) = asked else {
            panic!("not answered: {asked:?}");
        };
        (*answer, shown.await.unwrap())
    }

    /// The fallback measures of its first `turns` turns, in order: off,
    /// window and overloaded.
    async fn fallbacks(&self, turns: usize) -> Vec<(Option<f64>, Option<f64>, Option<f64>)> {
        let lines = common::measures(&self.measures, turns).await;
        let mut reports: Vec<_> = lines
            .iter()
            .flat_map(link_measure_contract::client::read_otlp)
            .collect();
        // In the order the turns started: each turn's are written off its
        // answer's way, so a later turn's may be written first.
        reports.sort_by_key(|report| report.points.iter().filter_map(|p| p.start).min());
        reports
            .into_iter()
            .map(|report| {
                let value = |name: &str| {
                    report
                        .points
                        .iter()
                        .find(|p| p.measure.name == name)
                        .map(|p| p.value)
                };
                (
                    value("link.fallbacks.off.sum"),
                    value("link.fallbacks.window.sum"),
                    value("link.fallbacks.overloaded.sum"),
                )
            })
            .collect()
    }
}

#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn the_fallback_answers_while_the_first_is_off_and_the_first_again_after() {
    let port = off_port().await;
    let (second_port, _second, second_asked) = model("Hosted.");
    let world = world(
        "off",
        local("qwen3", port),
        32_000,
        local("hosted", second_port),
    );
    // Each model's own instructions, in its folder.
    let models = world._root.join("files/instructions/models/local");
    for (name, said) in [("qwen3", "Think in Qwen."), ("hosted", "Think hosted.")] {
        std::fs::create_dir_all(models.join(name)).unwrap();
        std::fs::write(models.join(name).join("instruction.md"), said).unwrap();
    }
    let system = |asked: &StandIn, n: usize| {
        bodies(asked)[n]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .to_string()
    };

    // Off: the second answers, and says so.
    let (answer, shown) = world.ask("Hi.").await;
    assert_eq!(shown, "Hosted.");
    assert_eq!(answer.fallback.as_deref(), Some("off"));
    assert_eq!(second_asked.inferences().len(), 1);
    // Asked as itself: its own name.
    assert_eq!(bodies(&second_asked)[0]["model"], "hosted");
    // Sent its own model's instructions, never the first's.
    let sent = system(&second_asked, 0);
    assert!(sent.ends_with("Think hosted."), "{sent}");
    assert!(!sent.contains("Think in Qwen."), "{sent}");

    // Back, on its own port.
    let (_, _first, first_asked) = model_on(port, "Local.");
    // Found off moments ago: the second answers at once, the first not
    // asked.
    let (answer, shown) = world.ask("Still?").await;
    assert_eq!(shown, "Hosted.");
    assert_eq!(answer.fallback.as_deref(), Some("off"));
    assert!(first_asked.inferences().is_empty());
    assert_eq!(second_asked.inferences().len(), 2);

    // Left alone long enough: the next turn is the first's.
    tokio::time::sleep(OFF_FOR).await;
    let (answer, shown) = world.ask("Again.").await;
    assert_eq!(shown, "Local.");
    assert_eq!(answer.fallback, None);
    assert_eq!(first_asked.inferences().len(), 1);
    assert_eq!(second_asked.inferences().len(), 2);
    let sent = system(&first_asked, 0);
    assert!(sent.ends_with("Think in Qwen."), "{sent}");
    assert!(!sent.contains("Think hosted."), "{sent}");

    // Each answer kept says which; the measures count the first turns'.
    let answers: Vec<Option<String>> = world
        .store
        .read(&world.agent, &world.thread)
        .unwrap()
        .into_iter()
        .filter(|e| e.role == event::ASSISTANT)
        .map(|e| e.fallback)
        .collect();
    assert_eq!(
        answers,
        [Some("off".to_string()), Some("off".to_string()), None]
    );
    assert_eq!(
        world.fallbacks(3).await,
        [
            (Some(1.0), None, None),
            (Some(1.0), None, None),
            (None, None, None)
        ]
    );
}

#[tokio::test]
async fn a_prompt_past_the_first_window_goes_to_the_fallback_never_cut() {
    let (first_port, _first, first_asked) = model("Local.");
    let (second_port, _second, second_asked) = model("Hosted.");
    let world = world(
        "window",
        local("qwen3", first_port),
        2_000,
        local("hosted", second_port),
    );

    // A short message fits the first.
    let (answer, shown) = world.ask("Hi.").await;
    assert_eq!((shown.as_str(), answer.fallback), ("Local.", None));

    // One past its window: the second, sent the whole of it.
    let long = "word ".repeat(4_000);
    let (answer, shown) = world.ask(&long).await;
    assert_eq!(shown, "Hosted.");
    assert_eq!(answer.fallback.as_deref(), Some("window"));
    assert_eq!(first_asked.inferences().len(), 1);
    let sent = bodies(&second_asked)[0].to_string();
    assert!(sent.contains(long.trim_end()), "cut: {} bytes", sent.len());

    assert_eq!(
        world.fallbacks(2).await,
        [(None, None, None), (None, Some(1.0), None)]
    );
}

#[tokio::test]
async fn without_a_fallback_an_off_model_fails_the_turn_as_before() {
    let port = off_port().await;
    let root = TempDir::new("fallback-none");
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let agent = Agent::with_identity("main", "aaaaaaaaaaa1", "alice@box").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let store = Arc::new(Files::new(agents.clone()));
    store
        .set_config(
            &agent,
            &Config {
                model: local("qwen3", port),
                ..Config::default()
            },
        )
        .unwrap();
    let harness = Harness::new(agents, store).unwrap();
    let (pieces, _received) = tokio::sync::mpsc::channel::<String>(64);
    let thread = Thread::new("telegram:42").unwrap();
    let failed = harness
        .ask(&agent, &thread, Event::user("Hi."), pieces, None)
        .await
        .unwrap_err();
    assert!(
        format!("{failed:#}").contains("reaching the model"),
        "{failed:#}"
    );
}

/// A turn that failed leaves its message answered by the failure: the
/// next message, once the model answers again, is asked alone, the
/// failed one before it with the failure after it, so the model answers
/// the message sent, never the one whose turn failed.
#[tokio::test]
async fn the_message_after_a_failed_turn_is_answered_on_its_own() {
    let port = off_port().await;
    let root = TempDir::new("fallback-failed-then");
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let agent = Agent::with_identity("main", "aaaaaaaaaaa1", "alice@box").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let store = Arc::new(Files::new(agents.clone()));
    let config = |model| Config {
        model,
        ..Config::default()
    };
    store
        .set_config(&agent, &config(local("qwen3", port)))
        .unwrap();
    let harness = Harness::new(agents, store.clone()).unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let (pieces, _received) = tokio::sync::mpsc::channel::<String>(64);
    harness
        .ask(&agent, &thread, Event::user("Say one."), pieces, None)
        .await
        .unwrap_err();
    // The model fixed (`lnk agent model set`): the next message.
    let (fixed, _fixed, asked) = model("Two.");
    store
        .set_config(&agent, &config(local("qwen3", fixed)))
        .unwrap();
    let (pieces, _received) = tokio::sync::mpsc::channel::<String>(64);
    let answered = harness
        .ask(&agent, &thread, Event::user("Say two."), pieces, None)
        .await
        .unwrap();
    let Asked::Answered(answer) = answered else {
        panic!("the next message was steered: {answered:?}");
    };
    assert_eq!(answer.text, "Two.");
    let sent = bodies(&asked)[0]["messages"].clone();
    let messages = sent.as_array().unwrap();
    let last = messages.last().unwrap();
    assert_eq!(last["role"], "user", "{sent:#}");
    let last = last["content"].to_string();
    assert!(
        last.contains("Say two.") && !last.contains("Say one."),
        "the failed message is asked again with the next: {sent:#}"
    );
    // The failed message is still there, before the next, for context.
    assert!(sent.to_string().contains("Say one."), "{sent:#}");
}

/// Its spec turning the fallback off (`[model] fallback = false`): an
/// off model fails the turn, as with none, and the fallback is never
/// asked.
#[tokio::test]
async fn a_spec_turning_the_fallback_off_fails_the_turn_as_without_one() {
    let port = off_port().await;
    let (second_port, _second, second_asked) = model("Hosted.");
    let world = world(
        "spec-off",
        local("qwen3", port),
        32_000,
        local("hosted", second_port),
    );
    let mut config = world.store.config(&world.agent).unwrap();
    let spec = config.spec.as_mut().unwrap();
    spec.model.get_or_insert_default().fallback = Some(false);
    world.store.set_config(&world.agent, &config).unwrap();
    let (pieces, _received) = tokio::sync::mpsc::channel::<String>(64);
    let failed = world
        .harness
        .ask(
            &world.agent,
            &world.thread,
            Event::user("Hi."),
            pieces,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        format!("{failed:#}").contains("reaching the model"),
        "{failed:#}"
    );
    assert!(second_asked.inferences().is_empty());
}

/// A first model that the owner's data rule keeps every prompt from, as
/// Link's proxy refuses it, has the second answer the turn.
#[tokio::test]
async fn the_fallback_answers_a_turn_the_data_rule_refuses_the_first() {
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = proxy.local_addr().unwrap().port();
    let refusing = tokio::spawn(async move {
        loop {
            let (mut stream, _) = proxy.accept().await.unwrap();
            // The whole request is read before it's answered.
            let mut asked = Vec::new();
            loop {
                let read = tokio::io::AsyncReadExt::read_buf(&mut stream, &mut asked).await;
                assert!(read.unwrap() > 0, "the request ended early");
                let text = String::from_utf8_lossy(&asked).to_ascii_lowercase();
                let Some((head, _)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length: usize = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .map_or(0, |length| length.parse().unwrap());
                if asked.len() >= head.len() + 4 + length {
                    break;
                }
            }
            let why = "Link's sandbox: your data rule is zero_retention, so Link sent nothing\n";
            let answer = format!(
                "HTTP/1.1 403 Forbidden\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{why}",
                why.len()
            );
            tokio::io::AsyncWriteExt::write_all(&mut stream, answer.as_bytes())
                .await
                .unwrap();
        }
    });
    let (second_port, _second, second_asked) = model("Hosted.");
    let first = Model {
        base_url: Some(format!("http://127.0.0.1:{port}/_link/model-at")),
        ..hosted("claude-opus-5-6", port)
    };
    let world = world("data-rule", first, 100_000, local("hosted", second_port));
    let (answer, shown) = world.ask("Hi.").await;
    assert_eq!(shown, "Hosted.");
    assert_eq!(answer.fallback.as_deref(), Some("no_host"));
    assert_eq!(second_asked.inferences().len(), 1);
    refusing.abort();
}

fn hosted(name: &str, port: u16) -> Model {
    Model {
        actions_url: None,
        names_requests: false,
        account_url: None,
        secret: None,
        provider: "anthropic".into(),
        api_key: "sk-ant-placeholder".to_string().into(),
        name: Some(name.into()),
        base_url: Some(format!("http://127.0.0.1:{port}")),
    }
}

#[tokio::test]
async fn the_fallback_answers_a_turn_the_first_is_overloaded_for_and_the_next_tries_it() {
    // Overloaded (529), rate-limited (429), unavailable (503), its account
    // out of credit (402), then well.
    let (first_port, _first, first_asked) = model("Opus.");
    let (second_port, _second, second_asked) = model("Sonnet.");
    let world = world(
        "overloaded",
        hosted("claude-opus-5-6", first_port),
        100_000,
        hosted("claude-sonnet-5-6", second_port),
    );
    let models = world._root.join("files/instructions/models/anthropic");
    for (model, words) in [
        ("claude-opus-5-6", "Think in Opus."),
        ("claude-sonnet-5-6", "Think in Sonnet."),
    ] {
        std::fs::create_dir_all(models.join(model)).unwrap();
        std::fs::write(models.join(model).join("instruction.md"), words).unwrap();
    }

    let mut answers = Vec::new();
    for (n, (text, status)) in [
        ("Hi.", 529),
        ("Again.", 429),
        ("Still?", 503),
        ("Paid?", 402),
    ]
    .into_iter()
    .enumerate()
    {
        // Busy: the second answers that turn, and says why.
        first_asked.set(said("Opus.", Some((status, 1)))).unwrap();
        let (answer, shown) = world.ask(text).await;
        assert_eq!(shown, "Sonnet.");
        assert_eq!(answer.fallback.as_deref(), Some("overloaded"));
        // Never left alone: each turn tried the first.
        assert_eq!(first_asked.inferences().len(), n + 1);
        assert_eq!(second_asked.inferences().len(), n + 1);
        assert_eq!(bodies(&second_asked)[n]["model"], "claude-sonnet-5-6");
        answers.push(answer);
    }

    // Well again: the next turn is the first's.
    let (answer, shown) = world.ask("And now?").await;
    assert_eq!(shown, "Opus.");
    assert_eq!(answer.fallback, None);
    assert_eq!(first_asked.inferences().len(), 5);
    assert_eq!(second_asked.inferences().len(), 4);
    answers.push(answer);

    let overloaded = (None, None, Some(1.0));
    assert_eq!(
        world.fallbacks(5).await,
        [
            overloaded,
            overloaded,
            overloaded,
            overloaded,
            (None, None, None)
        ]
    );

    let state = world
        .harness
        .exported_state(&world.agent, &[link_agent_state_protocol::Kind::Sessions])
        .unwrap();
    let session = state
        .sessions
        .unwrap()
        .into_iter()
        .find(|session| {
            session
                .evidence
                .as_ref()
                .is_some_and(|native| native.conversation.thread == world.thread.name())
        })
        .unwrap();
    let native = session.evidence.unwrap();
    native.validate(session.updates.len()).unwrap();
    let trace = index::index_with_responses(
        native.events.iter().filter_map(|event| {
            event.evidence.as_ref().map(|evidence| Located {
                seq: event.seq,
                evidence,
            })
        }),
        native
            .events
            .iter()
            .filter_map(|event| event.request.map(|request| (event.seq, request))),
    )
    .unwrap();
    let requests: Vec<_> = trace.requests.iter().collect();
    let first = bodies(&first_asked);
    let second = bodies(&second_asked);
    let observed = [
        (&first[0], "Think in Opus.", "Think in Sonnet."),
        (&second[0], "Think in Sonnet.", "Think in Opus."),
        (&first[1], "Think in Opus.", "Think in Sonnet."),
        (&second[1], "Think in Sonnet.", "Think in Opus."),
        (&first[2], "Think in Opus.", "Think in Sonnet."),
        (&second[2], "Think in Sonnet.", "Think in Opus."),
        (&first[3], "Think in Opus.", "Think in Sonnet."),
        (&second[3], "Think in Sonnet.", "Think in Opus."),
        (&first[4], "Think in Opus.", "Think in Sonnet."),
    ];
    assert_eq!(requests.len(), observed.len());
    for ((_, request), (body, own, other)) in requests.iter().zip(observed) {
        // These are the actual Messages API bodies received by the fakes.
        assert_eq!(request.provider, "anthropic");
        assert_eq!(request.model.as_deref(), body["model"].as_str());
        assert_eq!(request.phase, Phase::Turn);
        let system = body["system"].as_array().unwrap();
        assert_eq!(system.len(), 1);
        let sent = system[0]["text"].as_str().unwrap();
        assert!(sent.contains(own), "{sent}");
        assert!(!sent.contains(other), "{sent}");
        assert_eq!(request.system, ContentDigest::of(sent.as_bytes()));
    }
    assert_ne!(requests[0].1.system, requests[1].1.system);
    assert_eq!(trace.responses.len(), answers.len());
    for (turn, answer) in answers.iter().enumerate() {
        let producing = *requests[if turn < 4 { turn * 2 + 1 } else { 8 }].0;
        assert_eq!(answer.request, Some(producing));
        assert_eq!(trace.responses.get(&producing), Some(&answer.seq));
        let exported = native
            .events
            .iter()
            .find(|event| event.seq == answer.seq)
            .unwrap();
        assert_eq!(exported.role, event::ASSISTANT);
        assert_eq!(exported.request, answer.request);
        if turn < 4 {
            let rejected = *requests[turn * 2].0;
            assert_ne!(answer.request, Some(rejected));
            assert!(!trace.responses.contains_key(&rejected));
        }
    }
}

#[tokio::test]
async fn without_a_fallback_an_overloaded_model_fails_the_turn_as_before() {
    let (port, _listening, busy) = model("Opus.");
    busy.set(said("Opus.", Some((529, 1)))).unwrap();
    let root = TempDir::new("fallback-overloaded-none");
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let agent = Agent::with_identity("main", "aaaaaaaaaaa1", "alice@box").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let store = Arc::new(Files::new(agents.clone()));
    store
        .set_config(
            &agent,
            &Config {
                model: hosted("claude-opus-5-6", port),
                ..Config::default()
            },
        )
        .unwrap();
    let harness = Harness::new(agents, store).unwrap();
    let (pieces, _received) = tokio::sync::mpsc::channel::<String>(64);
    let thread = Thread::new("telegram:42").unwrap();
    let failed = harness
        .ask(&agent, &thread, Event::user("Hi."), pieces, None)
        .await
        .unwrap_err();
    assert!(
        format!("{failed:#}")
            .contains("the model answered 529 <unknown status code> the stand-in's fault"),
        "{failed:#}"
    );
}
