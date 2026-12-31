//! A gateway's client ends when nothing uses it, and the next message
//! starts it again.

use super::*;

/// A hub over a gateway, whether the gateway runs, and the starts so far.
fn resting(
    dir: &std::path::Path,
    asked: &Asked,
) -> (
    Arc<Hub>,
    Arc<std::sync::atomic::AtomicBool>,
    Arc<AtomicUsize>,
) {
    let runs = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let starts = Arc::new(AtomicUsize::new(0));
    let (asked, counted, started) = (asked.clone(), starts.clone(), runs.clone());
    let hub = Hub::new(Config {
        // A start starts the gateway too, as an adapter's does.
        start: Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            started.store(true, Ordering::SeqCst);
            Ok(fake(asked.clone(), 1, true))
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    });
    let gateway = runs.clone();
    let hub = hub.with_gateway(move || gateway.load(Ordering::SeqCst), || true);
    (hub, runs, starts)
}

/// Until its gateway has opened, a hub that listens says that it's
/// starting, to whoever asks, and starts nothing for it.
#[tokio::test]
async fn a_hub_says_that_its_gateway_has_not_opened() {
    let dir = temp("hub-gateway-starting");
    let (hub, _runs, starts) = resting(&dir, &Asked::default());
    let opened = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let has = opened.clone();
    let hub = hub.with_gateway(|| true, move || has.load(Ordering::SeqCst));
    let at = served(hub).await;
    for open in [false, true] {
        opened.store(open, Ordering::SeqCst);
        let request = reqwest::Client::new().head(format!("http://{at}/"));
        let answer = request.send().await.unwrap();
        assert_eq!(answer.status(), 404);
        let says = answer
            .headers()
            .contains_key(link_harness_contract::harness::STARTING_HEADER);
        assert_eq!(says, !open);
    }
    assert_eq!(starts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_unused_client_ends_and_the_next_message_takes_its_session_up() {
    let dir = temp("hub-rest");
    let asked = Asked::default();
    let (hub, _runs, starts) = resting(&dir, &asked);
    let at = served(hub.clone()).await;
    let thread = "telegram:42";
    say(&at, thread, "one", Said::default()).await.1.unwrap();
    hub.rest(Duration::from_secs(3600));
    assert!(!hub.harness.resting(), "it was just used");
    hub.rest(Duration::ZERO);
    assert!(hub.harness.running().is_none());
    // The gateway answers for it, and nothing starts it but a message.
    assert!(hub.healthy().await);
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    // Each end is one the hub chose, never a harness that keeps failing.
    for _ in 0..harness::RESTARTS.most_in_a_row + 1 {
        let (heard, ended) = say(&at, thread, "on", Said::default()).await;
        ended.unwrap();
        assert_eq!(heard.pieces, ["echo: on"]);
        hub.rest(Duration::ZERO);
        assert!(hub.harness.resting());
    }
    assert_eq!(asked.lock().unwrap()[2..4], ["resume s1", "s1: on"]);
}

#[tokio::test]
async fn a_client_in_use_is_never_ended() {
    let dir = temp("hub-rest-in-use");
    let asked = Asked::default();
    let (hub, _runs, _) = resting(&dir, &asked);
    hub.up().await.unwrap();
    let turn = hub.activity.enter("telegram:42").await;
    hub.rest(Duration::ZERO);
    assert!(
        hub.harness.running().is_some(),
        "a message is being answered"
    );
    drop(turn);
    let export = hub.activity.capture().await.unwrap();
    hub.rest(Duration::ZERO);
    assert!(hub.harness.running().is_some(), "an export is being made");
    drop(export);
    hub.rest(Duration::ZERO);
    assert!(hub.harness.running().is_none());
}

#[tokio::test]
async fn a_gateway_that_stops_while_its_client_rests_is_started_again() {
    let dir = temp("hub-rest-gateway");
    let asked = Asked::default();
    let (hub, runs, starts) = resting(&dir, &asked);
    hub.up().await.unwrap();
    hub.clone().tend(Some(Duration::ZERO)).await;
    assert!(hub.harness.resting());
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    // It ends by itself: no message comes, and no one asks after it.
    runs.store(false, Ordering::SeqCst);
    hub.clone().tend(Some(Duration::ZERO)).await;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    hub.clone().tend(Some(Duration::ZERO)).await;
    assert!(hub.harness.resting(), "and its client rests again");
}

#[tokio::test]
async fn a_harness_with_no_gateway_is_never_ended() {
    let dir = temp("hub-rest-none");
    let (hub, _) = hub(&dir, &Asked::default(), 1);
    hub.up().await.unwrap();
    hub.rest(Duration::ZERO);
    assert!(hub.harness.running().is_some());
}

/// A hub over a gateway whose every start after the first `quick` waits to
/// be let go, and says that it began.
fn slow(
    dir: &std::path::Path,
    asked: &Asked,
    quick: usize,
) -> (
    Arc<Hub>,
    tokio::sync::mpsc::UnboundedReceiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (began, begins) = tokio::sync::mpsc::unbounded_channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let (asked, wait) = (asked.clone(), Mutex::new(wait));
    let starts = AtomicUsize::new(0);
    let hub = Hub::new(Config {
        start: Box::new(move || {
            if starts.fetch_add(1, Ordering::SeqCst) >= quick {
                began.send(()).map_err(std::io::Error::other)?;
                (wait.lock().unwrap().recv()).map_err(std::io::Error::other)?;
            }
            Ok(fake(asked.clone(), 1, true))
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    });
    (hub.with_gateway(|| true, || true), begins, go)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_slow_start_holds_up_neither_a_health_check_nor_a_stop() {
    let dir = temp("hub-slow-start");
    let (hub, mut begins, go) = slow(&dir, &Asked::default(), 0);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(hub.serve_on(listener, Duration::from_millis(10), async {
        stopped.await.unwrap();
    }));
    let soon = Duration::from_secs(10);
    begins.recv().await.unwrap();
    let health = async {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut asking = tokio::net::TcpStream::connect(at).await.unwrap();
        let ask = b"GET /health HTTP/1.1\r\nhost: hub\r\nconnection: close\r\n\r\n";
        asking.write_all(ask).await.unwrap();
        let mut answer = String::new();
        asking.read_to_string(&mut answer).await.unwrap();
        answer
    };
    let health = tokio::time::timeout(soon, health).await;
    stop.send(()).unwrap();
    let ended = tokio::time::timeout(soon, serving).await;
    // Let the start go before anything is asserted: a runtime waits for it.
    drop(go);
    let health = health.expect("no answer");
    assert!(health.starts_with("HTTP/1.1 503"), "{health}");
    ended.expect("never stopped").unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_while_the_harness_starts_stops_the_message_that_waits() {
    let dir = temp("hub-stop-starting");
    let asked = Asked::default();
    let (hub, mut begins, go) = slow(&dir, &asked, 1);
    let at = served(hub.clone()).await;
    let resting = hub.clone();
    let saying = tokio::spawn(async move {
        let rests = || resting.rest(Duration::ZERO);
        say_after(&at, "telegram:42", "one", Said::default(), rests).await
    });
    begins.recv().await.unwrap();
    hub.cancel("telegram:42");
    go.send(()).unwrap();
    let (heard, ended) = saying.await.unwrap();
    ended.unwrap();
    assert!(heard.pieces.is_empty(), "{heard:?}");
    let asked = asked.lock().unwrap();
    assert_eq!(*asked, ["new"], "it's never forwarded");
}

#[tokio::test]
async fn a_gateway_that_stops_under_its_client_is_started_again_with_it() {
    let dir = temp("hub-gateway-under-client");
    let asked = Asked::default();
    let (hub, runs, starts) = resting(&dir, &asked);
    hub.up().await.unwrap();
    runs.store(false, Ordering::SeqCst);
    // Never under a message, which its own client answers for.
    let turn = hub.activity.enter("telegram:42").await;
    hub.clone().tend(None).await;
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert!(!hub.healthy().await, "no message could be answered");
    drop(turn);
    hub.clone().tend(None).await;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    assert!(hub.healthy().await);
    hub.clone().tend(None).await;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_message_that_hangs_keeps_no_gateway_down() {
    let dir = temp("hub-gateway-hung");
    let (hub, runs, starts) = resting(&dir, &Asked::default());
    hub.up().await.unwrap();
    let _hung = hub.activity.enter("telegram:42").await;
    runs.store(false, Ordering::SeqCst);
    hub.clone().tend(None).await;
    assert_eq!(starts.load(Ordering::SeqCst), 1, "it may yet answer");
    hub.clone().tend(None).await;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_message_after_the_gateway_stopped_is_answered() {
    let dir = temp("hub-gateway-message");
    let asked = Asked::default();
    let (hub, runs, starts) = resting(&dir, &asked);
    let at = served(hub.clone()).await;
    let thread = "telegram:42";
    say(&at, thread, "one", Said::default()).await.1.unwrap();
    // It stops as the message comes, before anything looked. Then it does so
    // while another chat's message hangs.
    for (starting, hung) in [(2, None), (3, Some("telegram:7"))] {
        let _hung = match hung {
            Some(other) => Some(hub.activity.enter(other).await),
            None => None,
        };
        let stops = || runs.store(false, Ordering::SeqCst);
        let (heard, ended) = say_after(&at, thread, "two", Said::default(), stops).await;
        ended.unwrap();
        assert_eq!(heard.pieces, ["echo: two"]);
        assert_eq!(starts.load(Ordering::SeqCst), starting);
    }
}

#[test]
fn a_gateway_is_steady_only_if_it_surely_ran_long_enough() {
    let steady = Duration::from_secs(60);
    let look = harness::REST.look();
    assert!(harness::steady(steady, Duration::ZERO));
    // Seen gone at 65 s, it may have stopped at 35 s.
    assert!(!harness::steady(Duration::from_secs(65), look));
    assert!(harness::steady(steady + look, look));
}

#[tokio::test]
async fn a_client_rests_only_where_the_specification_says() {
    let dir = temp("hub-rest-after");
    let after = |rest_after: Option<&str>| {
        let run = rest_after.map_or("schema = 1\n".to_string(), |after| {
            format!("schema = 1\n[run]\nrest_after = \"{after}\"\n")
        });
        let spec = link_harness_contract::agent_spec::parse(&run).unwrap();
        let settings = link_harness_contract::harness::Settings {
            spec: Some(spec),
            ..Default::default()
        };
        contract::continuation::Context::configure(&dir, "example", &settings).unwrap();
        let hub = resting(&dir, &Asked::default()).0;
        hub.with_continuity(&dir).unwrap().idle()
    };
    assert_eq!(after(None), None);
    assert_eq!(after(Some("never")), None);
    assert_eq!(after(Some("5m")), Some(Duration::from_secs(300)));
    // The default never ends a client, however long it's unused.
    let (hub, _, starts) = resting(&dir, &Asked::default());
    hub.up().await.unwrap();
    hub.clone().tend(None).await;
    assert!(!hub.harness.resting());
    assert_eq!(starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_stop_keeps_what_an_answer_said_so_far() {
    let dir = temp("hub-stop-keeps");
    contract::continuation::Context::configure(&dir, "example", &Default::default()).unwrap();
    let hub = resting(&dir, &Asked::default()).0;
    let hub = hub.with_continuity(&dir).unwrap();
    let archive = hub.continuity.clone().unwrap();
    let thread = "telegram:42";
    let asked = PromptRequest::new("s", vec!["hello".into()]);
    archive.admit(thread, &asked, false).unwrap();
    let piece = SessionUpdate::AgentMessageChunk(ContentChunk::new("so far".into()));
    archive.gather(thread, piece).unwrap();
    let kept = || archive.session(thread).unwrap().unwrap().updates.len();
    assert_eq!(kept(), 1);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let look = Duration::from_secs(30);
    hub.serve_on(listener, look, async {}).await.unwrap();
    assert_eq!(kept(), 2);
}
