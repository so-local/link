//! What the owner stops, pauses and asks, through real harness, model and
//! tool boundaries: a deterministic model, and the agent's own approvals.
use crate::common;
use axum::{Json, Router, response::IntoResponse, routing::post};
use link_connection_contract::{
    access::STOPS_META,
    acp::{Heard, Made, NotStarted},
};
use link_harness::{
    agent::{Agent, Agents, Thread},
    config::Config,
    event::Event,
    store::{Files, Store as _},
    tools,
    turn::{Asked, Harness, STEERED},
};
use link_harness_contract::harness::Model;
use link_interactions::{
    questions::{self, Call, Open, Outcome, Questions, Shown, Waiting},
    reached::{self, Approvals},
    stops::{Change, Holds, News, Number, Stops},
    *,
};
use link_model_stand_in::{Listening, Rule, Script, ScriptHeld, StandIn};
use link_test_kit::{TempDir, net::Held, wait};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

mod crashes;
mod waiting;

const ID: &str = "aaaaaaaaaaa1";
const MAIN: &str = "chat:mainmainmain";
const SOON: Duration = Duration::from_secs(10);
/// What the model says once it has the answer to its question, and to any
/// other message.
const RECEIVED: &str = "I received the owner's exact answer.";

struct Serving(tokio::task::JoinHandle<()>);
impl Drop for Serving {
    fn drop(&mut self) {
        self.0.abort();
    }
}
async fn serve(app: Router) -> (String, Serving) {
    let listener = Held::loopback().listener();
    listener.set_nonblocking(true).unwrap();
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, Serving(serving))
}

/// How a harness reaches its agent's approvals: their folder, as an
/// unsandboxed one does, or its proxy's route, as a sandboxed one does.
#[derive(Clone, Copy)]
enum Reach {
    Folder,
    Route,
}

/// What the tool the model calls does.
#[derive(Clone)]
enum Tool {
    /// Asks the owner, and answers with their answer.
    Asks,
    /// Answers this at once.
    Says(&'static str),
    /// Isn't made, since the conversation was stopped a moment before.
    Held,
}

struct World {
    root: TempDir,
    _servers: Vec<Serving>,
    _model_server: Listening,
    harness: Arc<Harness>,
    agents: Agents,
    approvals: Approvals,
    agent: Agent,
    /// How often the tool was called, and what each call said of itself.
    called: Arc<AtomicUsize>,
    metas: Arc<Mutex<Vec<Value>>>,
    /// The model, the stand-in: what it was asked, and its answers held
    /// until let go where the test says.
    model: StandIn,
}

async fn world(hold: bool) -> World {
    world_of(hold, Reach::Folder, Tool::Asks).await
}

/// Asks what `message`, a call of the question tool, asks.
fn asks(approvals: &Path, message: &Value) -> anyhow::Result<Waiting> {
    let meta = &message["params"]["_meta"];
    let (thread, call) = (&meta["link.local/thread"], &meta["link.local/call"]);
    let call = Call::named(thread.as_str().unwrap(), call.as_str().unwrap());
    let proposal = serde_json::from_value(message["params"]["arguments"].clone()).unwrap();
    let asker = sources::Asker {
        service: "s1s2s3s4s5s6",
        label: "main",
        call: Some(&call.id),
    };
    let opinions = InteractionOpinions::default();
    let (requester, draft) = sources::asks(&asker, proposal, &opinions, 3 * SOON)?;
    let question = sources::question(
        requester,
        sources::owner(),
        DomainId::new("question").unwrap(),
        draft,
        approval::Effect::ReplyOnly,
        None,
        now(),
    )?;
    Questions::of(approvals, ID)?.ask(questions::Asked::of_call(question, call))
}

/// The answer to `message`, a call of the question tool.
fn answered(approvals: &Path, message: &Value) -> Value {
    let mut waiting = asks(approvals, message).unwrap();
    let ending = loop {
        if let Some(ending) = waiting.wait().unwrap() {
            break ending;
        }
    };
    let answer = serde_json::to_value(ending.resolution(waiting.asked().question())).unwrap();
    waiting.settle(Outcome::NoCall).unwrap();
    json!({"content": [{"type": "text", "text": answer.to_string()}], "structuredContent": answer})
}

async fn tool_server(
    approvals: PathBuf,
    tool: Tool,
    called: Arc<AtomicUsize>,
    metas: Arc<Mutex<Vec<Value>>>,
) -> (String, Serving) {
    let handle = move |Json(message): Json<Value>| {
        let (approvals, tool) = (approvals.clone(), tool.clone());
        let (called, metas) = (called.clone(), metas.clone());
        async move {
            let id = message["id"].clone();
            let result = match message["method"].as_str().unwrap_or_default() {
                "initialize" => json!({"protocolVersion": "2025-06-18",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "question", "version": "1"}}),
                "tools/list" => json!({"tools": [{"name": "create",
                    "description": "Ask the owner",
                    "inputSchema": QuestionProposal::schema()}]}),
                "tools/call" => {
                    metas
                        .lock()
                        .unwrap()
                        .push(message["params"]["_meta"].clone());
                    called.fetch_add(1, Ordering::SeqCst);
                    match tool {
                        Tool::Held => {
                            let stops = Stops::of(&approvals, ID).unwrap();
                            let news = stops.change(MAIN, Change::Stop, by()).unwrap();
                            json!({"content": [{"type": "text", "text": "You stopped this."}],
                                "isError": true, "_meta": {STOPS_META: news}})
                        }
                        Tool::Says(said) => json!({"content": [{"type": "text", "text": said}]}),
                        Tool::Asks => {
                            let answer = move || answered(&approvals, &message);
                            tokio::task::spawn_blocking(answer).await.unwrap()
                        }
                    }
                }
                _ => return axum::http::StatusCode::ACCEPTED.into_response(),
            };
            let answer = json!({"jsonrpc": "2.0", "id": id, "result": result});
            ([("mcp-session-id", "one")], Json(answer)).into_response()
        }
    };
    let route = post(handle).delete(|| async { axum::http::StatusCode::OK });
    let (url, serving) = serve(Router::new().route("/mcp", route)).await;
    (format!("{url}/mcp"), serving)
}

async fn world_of(hold: bool, reach: Reach, tool: Tool) -> World {
    let root = TempDir::new("stops-loop");
    let folder = root.join("approvals");
    let (called, metas) = (Arc::<AtomicUsize>::default(), Arc::<Mutex<_>>::default());
    let (tool_url, tool_server) =
        tool_server(folder.clone(), tool, called.clone(), metas.clone()).await;
    // The model asks the owner through the question tool for the report,
    // as it was first asked or as it's steered, then says it has the
    // answer, as it says to any other turn; held until let go where the
    // test says.
    let asks = |when: &str| Rule {
        when: when.into(),
        tool: Some("question__create".into()),
        arguments: Some(json!({"title": "Report", "questions": [{"id": "focus",
            "prompt": "What should it emphasize?",
            "answer_shape": {"kind": "text", "max_bytes": 1000, "allow_empty": false}}]})),
        say: RECEIVED.into(),
        no_tool: "I have no tool for that.".into(),
        calls: Vec::new(),
        pick: None,
        before: String::new(),
        again: false,
    };
    let model = StandIn::new(Script {
        otherwise: RECEIVED.into(),
        rules: vec![asks("Prepare a report"), asks("Use the corrected brief")],
        held: match hold {
            true => ScriptHeld::Whole,
            false => ScriptHeld::None,
        },
        ..Script::default()
    })
    .unwrap();
    let model_server = model.listen(0).unwrap();
    let agent = Agent::with_identity("main", ID, "alice@box").unwrap();
    let mut agents = Agents::default();
    agents.add(
        agent.clone(),
        root.join("harness"),
        common::flat(root.join("files")),
    );
    agents.allow_tools(
        &agent,
        tools::from_env([("LNK_TOOL_QUESTION".into(), tool_url)]),
    );
    let (spec, defaults) = common::never_compacting();
    let config = Config {
        model: Model {
            provider: "local".into(),
            name: Some("fake".into()),
            base_url: Some(model_server.url()),
            ..Default::default()
        },
        spec: Some(spec),
        defaults,
        ..Default::default()
    };
    Files::new(agents.clone())
        .set_config(&agent, &config)
        .unwrap();
    let mut servers = vec![tool_server];
    let approvals = match reach {
        Reach::Folder => Approvals::Folder {
            approvals: folder,
            agent: ID.into(),
        },
        Reach::Route => {
            let answers = move |body: axum::body::Bytes| async move {
                let answer = move || reached::serve(&folder, ID, &body);
                tokio::task::spawn_blocking(answer).await.unwrap()
            };
            let (url, serving) = serve(Router::new().route("/work", post(answers))).await;
            servers.push(serving);
            let url = format!("{url}/work");
            let named = |name: &str| (name == WORK_URL_VAR).then(|| url.clone());
            Approvals::of(named, ID).unwrap().unwrap()
        }
    };
    let harness = harness_of(&agents, &approvals);
    World {
        root,
        _servers: servers,
        _model_server: model_server,
        harness,
        agents,
        approvals,
        agent,
        called,
        metas,
        model,
    }
}

/// A harness of `agents`, as one that starts: it has heard of nothing.
fn harness_of(agents: &Agents, approvals: &Approvals) -> Arc<Harness> {
    let store = Arc::new(Files::new(agents.clone()));
    let harness = Harness::new(agents.clone(), store).unwrap();
    Arc::new(harness.with_approvals([(ID.to_string(), approvals.clone())]))
}

impl World {
    fn stops(&self) -> Stops {
        Stops::of(&self.root.join("approvals"), ID).unwrap()
    }

    fn questions(&self) -> Questions {
        Questions::of(&self.root.join("approvals"), ID).unwrap()
    }

    /// The bodies of the answers the model was asked for, oldest first.
    fn requests(&self) -> Vec<Value> {
        let asked = self.model.inferences().into_iter();
        asked.map(|a| a.body).collect()
    }

    fn events(&self, thread: &str) -> Vec<Event> {
        let thread = Thread::new(thread).unwrap();
        self.harness.events(&self.agent, &thread).unwrap()
    }

    /// How often `text` is in `thread`'s log.
    fn said(&self, thread: &str, text: &str) -> usize {
        self.events(thread)
            .iter()
            .filter(|e| e.text == text)
            .count()
    }

    /// `text` as the bridge hands it over: under the agent's number now.
    fn message(&self, text: &str) -> Event {
        Event {
            number: self.stops().make().unwrap().number,
            ..Event::user(text)
        }
    }

    /// The owner's change to `thread`, told to the harness as its bridge
    /// does.
    async fn change(&self, thread: &str, change: Change) -> Heard {
        let news = self.changed(thread, change);
        self.told(thread, news).await
    }

    fn changed(&self, thread: &str, change: Change) -> News {
        self.stops().make().unwrap();
        self.stops().change(thread, change, by()).unwrap()
    }

    async fn told(&self, thread: &str, news: News) -> Heard {
        let thread = Thread::new(thread).unwrap();
        let heard = self.harness.stopping(&self.agent, &thread, news).await;
        self.harness.resumed(&self.agent, &thread);
        heard
    }

    async fn model_asked(&self, times: usize) {
        let what = format!("the model asked {times} times");
        wait::eventually_async(&what, SOON, || {
            let asked = self.requests().len();
            (asked >= times).then_some(()).ok_or(asked)
        })
        .await;
    }

    async fn question(&self) -> Open {
        let questions = self.questions();
        wait::eventually_async("the model's question", SOON, || {
            questions.list().unwrap().into_iter().next()
        })
        .await
    }

    fn answer(&self, open: &Open, text: &str) {
        let question = open.asked.question();
        let value = reply::parse(question, text, false, false, false).unwrap();
        let event = TransportEventId::new("answer").unwrap();
        self.questions()
            .answer(&open.code, by(), value, event, Shown::Here)
            .unwrap();
    }
}

fn by() -> Ingress {
    Ingress {
        actor: sources::owner(),
        route: "cli".into(),
        surface: "cli".into(),
        input_kind: InputKind::Typed,
    }
}

type Asking = tokio::task::JoinHandle<anyhow::Result<Asked>>;

/// `message` asked on `thread`, as the harness's way in hands it.
fn ask(w: &World, thread: &str, message: Event) -> Asking {
    ask_on(&w.harness, w, thread, message, None)
}

fn ask_on(
    harness: &Arc<Harness>,
    w: &World,
    thread: &str,
    message: Event,
    busy: Option<link_agent_spec::Busy>,
) -> Asking {
    let (harness, agent) = (harness.clone(), w.agent.clone());
    let thread = Thread::new(thread).unwrap();
    tokio::spawn(async move {
        let (pieces, mut received) = tokio::sync::mpsc::channel(64);
        let drain = tokio::spawn(async move { while received.recv().await.is_some() {} });
        let asked = harness
            .ask_told(&agent, &thread, message, pieces, None, None, busy)
            .await;
        drain.await.unwrap();
        asked
    })
}

/// What came of it, in time.
async fn done(asking: Asking) -> Asked {
    tokio::time::timeout(SOON, asking)
        .await
        .expect("it ends in time")
        .unwrap()
        .unwrap()
}

fn text(asked: Asked) -> String {
    match asked {
        Asked::Answered(answer) => answer.text,
        other => panic!("it wasn't answered: {other:?}"),
    }
}

/// The owner's answer reaches the very call the model made, whether its
/// harness reaches the approvals' folder or its proxy's route.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_reaches_the_call_that_asked() {
    for (reach, thread) in [
        (Reach::Folder, MAIN),
        (Reach::Folder, "telegram:42"),
        (Reach::Route, MAIN),
    ] {
        let w = world_of(false, reach, Tool::Asks).await;
        let task = ask(&w, thread, w.message("Prepare a report"));
        let open = w.question().await;
        let call = open.asked.call().unwrap().clone();
        assert_eq!(call.conversation.as_deref(), Some(thread));
        w.answer(&open, "Emphasize the measured cost, please.");
        assert_eq!(text(done(task).await), RECEIVED);
        let events = w.events(thread);
        let result = events.iter().find(|e| e.call.is_some()).unwrap();
        assert!(result.text.contains("Emphasize the measured cost"));
        assert_eq!(w.called.load(Ordering::SeqCst), 1);
        assert_eq!(w.requests().len(), 2);
        // Its name is its turn's and its place's, so no other has it.
        let meta = w.metas.lock().unwrap()[0].clone();
        assert_eq!(meta["link.local/owners"], true);
        assert_eq!(meta["link.local/standing"], "owner");
        let name = meta["link.local/call"].as_str().unwrap();
        assert_eq!(Call::named(thread, name), call);
    }
}

/// A stop ends the turn as the model writes: none of its calls is made,
/// and what it was asked is never taken up again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_ends_the_turn_and_what_it_was_asked() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    w.model_asked(1).await;
    let heard = w.change(MAIN, Change::Stop).await;
    assert!(heard.ended && !heard.idle);
    w.model.let_go();
    done(task).await;
    assert!(w.change(MAIN, Change::Stop).await.idle, "it's over");
    assert_eq!(w.called.load(Ordering::SeqCst), 0);
    w.harness.recover(&w.agent).await;
    assert_eq!(
        w.requests().len(),
        1,
        "a stopped message isn't taken up again"
    );
    // What's asked next is answered, and by itself.
    let next = ask(&w, MAIN, w.message("Hello again")).await;
    assert_eq!(text(next.unwrap().unwrap()), RECEIVED);
    assert_eq!(w.called.load(Ordering::SeqCst), 0);
}

/// A command that died before it told the harness is heard from the call
/// that's refused for it: the turn ends there.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_refused_for_a_stop_ends_its_turn() {
    let w = world_of(false, Reach::Folder, Tool::Held).await;
    done(ask(&w, MAIN, w.message("Prepare a report"))).await;
    assert_eq!(w.called.load(Ordering::SeqCst), 1);
    assert_eq!(w.requests().len(), 1, "the model isn't asked again");
    w.harness.recover(&w.agent).await;
    assert_eq!(w.requests().len(), 1);
    // The harness heard it itself, so the next message goes on.
    let next = done(ask(&w, MAIN, w.message("Hello again"))).await;
    assert_eq!(text(next), RECEIVED);
}

/// A stop with nothing under way asks the model nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_of_an_idle_conversation_does_nothing() {
    let w = world(false).await;
    let heard = w.change(MAIN, Change::Stop).await;
    assert!(heard.ended && heard.idle);
    assert!(w.requests().is_empty() && w.events(MAIN).is_empty());
}

/// A message a stop was given above never starts, however late it comes:
/// a schedule's firing made before its owner's stop.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_from_before_a_stop_never_starts() {
    let w = world(false).await;
    let mut late = w.message("Tell me the time.");
    late.from = Some("schedule:every-minute".into());
    let on_time = late.clone();
    assert_eq!(text(done(ask(&w, MAIN, on_time)).await), RECEIVED);
    w.change(MAIN, Change::Stop).await;
    let held = done(ask(&w, MAIN, late)).await;
    assert_eq!(held, Asked::NotStarted(NotStarted::Held(Holds::Stopped)));
    assert_eq!(w.requests().len(), 1);
    // The next occurrence is made under the number after the stop.
    let mut next = w.message("Tell me the time.");
    next.from = Some("schedule:every-minute".into());
    assert_eq!(text(done(ask(&w, MAIN, next)).await), RECEIVED);
}

/// A pause ends the turn as the model writes, making none of its calls.
/// A resume goes on with what it was asked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pause_makes_no_call_and_a_resume_goes_on() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    w.model_asked(1).await;
    assert!(w.change(MAIN, Change::Pause).await.ended);
    w.model.let_go();
    done(task).await;
    assert_eq!(w.called.load(Ordering::SeqCst), 0);
    w.harness.recover(&w.agent).await;
    assert_eq!(w.requests().len(), 1, "it's paused");
    let again = w.change(MAIN, Change::Pause).await;
    assert!(!again.idle, "what's paused waits");
    w.change(MAIN, Change::Resume).await;
    let open = w.question().await;
    w.answer(&open, "Use the cost figures");
    wait::eventually_async("its answer", SOON, || w.said(MAIN, RECEIVED) == 1).await;
    assert_eq!(w.said(MAIN, "Prepare a report"), 1);
}

/// The owner's steer reaches the model before anything it decided on
/// without it is done.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steer_invalidates_the_calls_made_without_it() {
    let w = world(true).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    w.model_asked(1).await;
    let steer = done(ask(&w, MAIN, w.message("Use the corrected brief"))).await;
    assert_eq!(steer, Asked::Steered);
    w.model.let_go();
    let open = w.question().await;
    w.answer(&open, "Use the cost figures");
    assert_eq!(text(done(task).await), RECEIVED);
    assert_eq!(
        w.called.load(Ordering::SeqCst),
        1,
        "the first was never made"
    );
    let requests = w.requests();
    assert_eq!(requests.len(), 3);
    assert!(!requests[0].to_string().contains("Use the corrected brief"));
    assert!(requests[1].to_string().contains("Use the corrected brief"));
    assert_eq!(w.said(MAIN, "Use the corrected brief"), 1);
    let told = |event: &&Event| event.text.contains(STEERED);
    assert_eq!(w.events(MAIN).iter().filter(told).count(), 1);
}

/// The owner writes instead of answering: the question ends, and the
/// turn goes on with what they wrote.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_in_place_of_an_answer_ends_the_question() {
    let w = world(false).await;
    let task = ask(&w, MAIN, w.message("Prepare a report"));
    let open = w.question().await;
    let instead = w.message("Produce a one-page summary instead");
    assert_eq!(done(ask(&w, MAIN, instead)).await, Asked::Steered);
    assert_eq!(text(done(task).await), RECEIVED);
    assert!(w.questions().list().unwrap().is_empty());
    assert!(w.questions().settled(&open.code).unwrap().is_some());
    assert_eq!(w.said(MAIN, "Produce a one-page summary instead"), 1);
    assert_eq!(w.called.load(Ordering::SeqCst), 1);
}

/// A subagent starts only for a call its parent's own log shows, under
/// the number that call's turn had: a stop of the parent since holds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_subagent_starts_only_if_its_parent_made_it() {
    let w = world_of(false, Reach::Folder, Tool::Says("Started job lake.")).await;
    let task = done(ask(&w, MAIN, w.message("Prepare a report"))).await;
    assert_eq!(text(task), RECEIVED);
    let meta = w.metas.lock().unwrap()[0].clone();
    let call = meta["link.local/call"].as_str().unwrap().to_string();
    let made = |call: &str, job: &str| {
        let made = Made {
            thread: MAIN.into(),
            call: call.into(),
            job: job.into(),
        };
        w.harness.made(&w.agent, &made).unwrap()
    };
    let number: Number = serde_json::from_value(meta["link.local/number"].clone()).unwrap();
    assert_eq!(made(&call, "lake"), Ok(number));
    let (turn, at) = call.rsplit_once(':').unwrap();
    for (call, job) in [
        (call.as_str(), "river"),
        ("orphan", "lake"),
        (&format!("another:{at}"), "lake"),
        (&format!("{turn}:1.0"), "lake"),
    ] {
        assert_eq!(made(call, job), Err(NotStarted::NeverMade), "{call} {job}");
    }
}
