//! A turn whose conversation is kept a round trip away, as a harness
//! started blank keeps it through its store bridge: it asks its model
//! after a few calls to the store, never one for each look at its tail.
//! The bridge here stands for a store in another region, each call
//! taking [`ROUND_TRIP`], so a turn's time before its model request is
//! its calls' count times that.

use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use link_agent_spec::{Spec, Storage};
use link_harness_contract::harness::{Bind, BindAgent, Model, Settings};
use link_store_contract::store::Request;
use link_test_kit::TempDir;

use crate::common;

const ID: &str = "ada000000001";
const OWNER: &str = "acct-ada";
const KEY: &str = "b1d0000000000000000000000000000000000000000000000000000000000000";

/// What each call to the stand-in store takes.
const ROUND_TRIP: Duration = Duration::from_millis(100);

/// The most calls a turn makes before its model request: the lease, its
/// conversation's tail read under it, the message written, the turn's
/// first line, and the request's record. A harness that never read the conversation asks for
/// its last number too, once.
const CALLS_BEFORE_MODEL: usize = 5;

/// What the stand-in store was asked: each call's start, how many are
/// being answered, and when the last one ended.
#[derive(Default)]
struct Calls {
    started: Vec<(Instant, String)>,
    answering: usize,
    ended: Option<Instant>,
}

type Seen = Arc<Mutex<Calls>>;

/// The SQLite driver behind a store bridge at `socket`, each call taking
/// [`ROUND_TRIP`] first, proved with the keyring in `keys`.
fn distant_store(socket: &std::path::Path, keys: &std::path::Path, dir: &std::path::Path) -> Seen {
    let driver = link_store_contract::store::Driver::at("sqlite", common::sqlite(), dir);
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    let seen = Seen::default();
    let calls = seen.clone();
    let keys = link_sandbox_binding::Keyring::at(keys);
    std::thread::spawn(move || {
        let stop = std::sync::atomic::AtomicBool::new(false);
        link_store_contract::bridge::serve(
            listener,
            Arc::new(keys),
            &link_store_contract::store::BRIDGE_LIMITS,
            &stop,
            move |_, request: Request| {
                {
                    let mut calls = calls.lock().unwrap();
                    let op = serde_json::to_value(&request)
                        .ok()
                        .and_then(|call| call["op"].as_str().map(str::to_string))
                        .unwrap_or_default();
                    calls.started.push((Instant::now(), op));
                    calls.answering += 1;
                }
                #[expect(clippy::disallowed_methods, reason = "a store a region away")]
                std::thread::sleep(ROUND_TRIP);
                let answer = driver.call(&request);
                let mut calls = calls.lock().unwrap();
                calls.answering -= 1;
                calls.ended = Some(Instant::now());
                answer
            },
        )
    });
    seen
}

#[tokio::test]
async fn a_turn_asks_a_distant_store_a_few_times_before_its_model() {
    link_fetch::install_crypto_provider();
    let root = TempDir::new("distant-store");
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(files.join("instructions")).unwrap();
    std::fs::write(files.join("instructions/instruction.md"), "Be brief.\n").unwrap();
    let model = common::saying("Hi");
    let model_port = model.port();
    let keys = root.join("keys");
    let identity = link_sandbox_binding::Identity {
        agent: ID.into(),
        service: String::new(),
        owner: OWNER.into(),
        teams: Vec::new(),
    };
    link_sandbox_binding::Keyring::at(&keys)
        .bind(&identity, &link_secretive::Secret::from(KEY.to_string()))
        .unwrap();
    let socket = root.join("store.sock");
    let seen = distant_store(&socket, &keys, &files.join("chats"));
    let control = root.join("control.sock");
    let held = common::free_block();
    let port = held.number() as u16;
    let _harness = link_test_kit::process::ChildGroup::spawn(
        link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-harness"), &home)
            .args(["serve", "--control"])
            .arg(&control)
            .env_clear()
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(&home))
            .env("PATH", "/usr/bin:/bin")
            .env(link_harness_contract::harness::PORT_ENV, port.to_string())
            .stdout(Stdio::null()),
    )
    .unwrap();
    link_test_kit::wait::appears("its control socket", &control, Duration::from_secs(20));
    let mut spec: Spec = link_agent_spec::link();
    spec.storage = Some(Storage {
        conversations: Some("sqlite".into()),
        ..Storage::default()
    });
    let binding = Bind {
        agent: BindAgent {
            name: "ada".into(),
            id: ID.into(),
            service: String::new(),
            owner: OWNER.into(),
            teams: Vec::new(),
        },
        key: KEY.to_string().into(),
        settings: Settings {
            files: files.clone(),
            model: Model {
                provider: "local".into(),
                name: Some("fake".into()),
                base_url: Some(format!("http://127.0.0.1:{model_port}")),
                ..Model::default()
            },
            endpoint_key: Some("placeholder".to_string().into()),
            spec: Some(spec),
            ..Settings::default()
        },
        store: Some(socket.clone()),
        files: Some(root.join("files.sock")),
    };
    tokio::task::spawn_blocking(move || link_harness_contract::harness::bind(&control, &binding))
        .await
        .unwrap()
        .unwrap();

    // The conversation's first message, then two more, each once what
    // the one before left running has ended.
    for n in 0..3 {
        let quiet = ROUND_TRIP * 2;
        link_test_kit::wait::eventually_async("a quiet store", Duration::from_secs(20), || {
            let calls = seen.lock().unwrap();
            calls.answering == 0 && calls.ended.is_none_or(|ended| ended.elapsed() >= quiet)
        })
        .await;
        let start = Instant::now();
        let asking = common::Asking {
            key: KEY,
            ..Default::default()
        };
        let text = format!("Reply with one word, {n}.");
        let answer = common::ask_as(port, "link", &text, asking).await;
        assert_eq!(answer.as_deref(), Ok("Hi"), "message {n}");
        let model = model
            .stand_in
            .inferences()
            .last()
            .expect("the model was asked")
            .at;
        let before: Vec<String> = seen
            .lock()
            .unwrap()
            .started
            .iter()
            .filter(|(at, _)| *at >= start && *at < model)
            .map(|(_, op)| op.clone())
            .collect();
        let took = model.duration_since(start);
        let most = CALLS_BEFORE_MODEL + usize::from(n == 0);
        assert!(
            before.len() <= most,
            "message {n} made {} calls to its store before its model request, in {took:?}: {}",
            before.len(),
            before.join(", ")
        );
        // Each call a round trip, and twice that for the harness's own.
        let most = link_test_kit::wait::scaled(ROUND_TRIP * (most as u32 * 2));
        assert!(
            took < most,
            "message {n} asked its model {took:?} after it came, past {most:?}"
        );
    }
}
