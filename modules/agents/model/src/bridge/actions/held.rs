//! What the bridge holds of its prompts while their answers stream: one
//! process answers every agent, and an answer can take minutes.

use super::tests::{answered, hosted_with};
#[cfg(target_os = "linux")]
use super::tests::{hosted_grant, provider_holding};
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

#[cfg(target_os = "linux")]
const FIXTURE: &str = "bridge::actions::held::open_answers_hold_no_prompt";
/// What the fixture opens: `pictures` or `text` through the typed action,
/// `native` to a hosted provider or `local` to a runtime here, a prompt's bytes and how
/// many answers are held open.
const OPENS: &str = "LNK_TEST_OPENS";
/// Where the fixture writes what it holds.
#[cfg(target_os = "linux")]
const FIGURES: &str = "LNK_TEST_FIGURES";
#[cfg(target_os = "linux")]
const PLACEHOLDER: &str = "sk-link-wire";
#[cfg(target_os = "linux")]
const MIB: usize = 1 << 20;

/// Memory of this process's own, and the most it has had resident.
#[cfg(target_os = "linux")]
fn memory() -> (usize, usize) {
    let kib = |file: &str, names: &[&str]| -> usize {
        let text = std::fs::read_to_string(file).unwrap();
        text.lines()
            .filter(|line| names.iter().any(|name| line.starts_with(name)))
            .map(|line| {
                line.split_whitespace()
                    .nth(1)
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
            })
            .sum()
    };
    (
        kib("/proc/self/smaps_rollup", &["Private_"]) * 1024,
        kib("/proc/self/status", &["VmHWM:"]) * 1024,
    )
}

/// A chat of `bytes`, as pictures of up to 5 MiB or as text; or, for a
/// route that takes a provider's own request, one of those.
#[cfg(target_os = "linux")]
fn chat(kind: &str, bytes: usize) -> Vec<u8> {
    let picture = |bytes: usize| {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(bytes, 7);
        json!(chat::Media::new("image/png", None, png).unwrap())
    };
    let (text, parts) = match kind {
        "pictures" => {
            let whole = bytes / (5 * MIB);
            let sizes = std::iter::repeat_n(5 * MIB, whole).chain(Some(bytes % (5 * MIB)));
            let parts: Vec<Value> = sizes.filter(|n| *n > 0).map(picture).collect();
            ("look".to_string(), parts)
        }
        _ => ("words ".repeat(bytes / 6), Vec::new()),
    };
    if matches!(kind, "native" | "local") {
        let said = if kind == "native" {
            "input"
        } else {
            "messages"
        };
        let native = json!({"model": "gpt-5.5", said: [{"role": "user", "content": text}]});
        return serde_json::to_vec(&native).unwrap();
    }
    let chat = json!({"system": "s", "answer": 512, "window": 8192,
        "messages": [{"role": "user", "text": text, "calls": [], "answers": [],
                      "thinking": [], "parts": parts}]});
    serde_json::to_vec(&chat).unwrap()
}

/// Opens `count` answers to `body` and says what the process then holds
/// past what it did.
#[cfg(target_os = "linux")]
async fn open(kind: &str, body: Vec<u8>, count: usize) {
    let body: std::sync::Arc<[u8]> = body.into();
    let (port, provider) = provider_holding().await;
    let settings: &'static Path = Box::leak(std::env::temp_dir().into_boxed_path());
    let (before, _) = memory();
    let live = LIVE.load(Relaxed);
    let mut callers = Vec::new();
    for _ in 0..count {
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let server = link_sandbox_route::Unsaid(server);
        let to = match kind {
            "native" => "/_link/model/v1/responses",
            "local" => "/v1/chat/completions",
            _ => "/_link/model/chat",
        };
        let head = format!(
            "POST {to} HTTP/1.1\r\nAuthorization: Bearer {PLACEHOLDER}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        let kind = kind.to_owned();
        tokio::spawn(async move {
            let (head, rest) = (head.as_bytes(), Vec::new());
            let counter = crate::bridge::usage::Counter::new();
            let served = match kind.as_str() {
                "native" => {
                    let pool = link_sandbox_route::pool::Pool::new();
                    let key = link_model_contract::route::ModelKey {
                        provider: "openai".into(),
                        key: "sk-real-key".to_string().into(),
                        placeholder: PLACEHOLDER.to_string().into(),
                        server_tools: false,
                        at: None,
                        models: None,
                    };
                    let way = crate::bridge::WayOut::new(&Default::default(), "direct");
                    let dial = |_| async move {
                        Ok(tokio::net::TcpStream::connect(("127.0.0.1", port)).await?)
                    };
                    crate::bridge::hosted::relay_to(
                        server, head, rest, &key, true, &pool, way, &counter, dial,
                    )
                    .await
                }
                "local" => {
                    crate::bridge::local::relay_request(
                        server,
                        head,
                        rest,
                        port,
                        &Default::default(),
                        None,
                        &counter,
                    )
                    .await
                }
                _ => {
                    let grant = hosted_grant();
                    let who = super::tests::agent_one();
                    let serving = serve(server, head, rest, &grant, settings, &who, "direct");
                    super::endpoint::TEST_PROVIDER.scope(port, serving).await
                }
            };
            link_format::Reported::reported(served, "serve a held answer");
        });
        let body = body.clone();
        callers.push(tokio::spawn(async move {
            client.write_all(&body).await.unwrap();
            let mut answer = Vec::new();
            while !String::from_utf8_lossy(&answer).contains("first words") {
                let read = client.read_buf(&mut answer).await.unwrap();
                assert!(read > 0, "{}", String::from_utf8_lossy(&answer));
            }
            client
        }));
    }
    let mut clients = Vec::new();
    for caller in callers {
        clients.push(caller.await.unwrap());
    }
    let (after, most) = memory();
    let figures = format!(
        "live={} held={} most={}",
        LIVE.load(Relaxed).saturating_sub(live),
        after.saturating_sub(before),
        most.saturating_sub(before)
    );
    std::fs::write(std::env::var_os(FIGURES).unwrap(), figures).unwrap();
    drop(clients);
    provider.abort();
}

/// What a process with `count` answers open to prompts of `bytes` holds
/// past what it did: of its allocator, and in memory of its own, now and
/// at its most.
#[cfg(target_os = "linux")]
fn held(kind: &str, bytes: usize, count: usize) -> [usize; 3] {
    let home = link_test_kit::TempDir::short_by_real_path("model-held");
    let log = home.join("fixture.log");
    let mut fixture = link_test_kit::process::rerun(FIXTURE, &home, &log).unwrap();
    fixture.env(OPENS, format!("{kind} {bytes} {count}"));
    let figures = home.join("figures");
    fixture.env(FIGURES, &figures);
    // A freed block this large goes back to the machine at once, as musl's
    // allocator, which a release is built with, always has it.
    fixture.env("MALLOC_MMAP_THRESHOLD_", "131072");
    let fixture = link_test_kit::ChildGroup::spawn(&mut fixture).unwrap();
    let ended = link_test_kit::wait::eventually(
        "the fixture holding answers open",
        Duration::from_secs(120),
        || fixture.try_status().unwrap(),
    );
    assert!(
        ended.success(),
        "{}",
        link_test_kit::process::rerun_said(&log)
    );
    let said = std::fs::read_to_string(figures).unwrap();
    let figure = |name: &str| -> usize {
        let after = said.split_once(name).expect(name).1;
        after.split_whitespace().next().unwrap().parse().unwrap()
    };
    ["live=", "held=", "most="].map(figure)
}

/// However many answers stream, the bridge holds none of their prompts: a
/// program's request, its parsed copy and what the provider was sent are
/// each gone once nothing reads them. Answers to long prompts hold what as
/// many to short ones do.
#[test]
#[cfg(target_os = "linux")]
fn open_answers_hold_no_prompt() {
    if let Ok(opens) = std::env::var(OPENS) {
        let mut opens = opens.split(' ');
        let kind = opens.next().unwrap();
        let mut number = || opens.next().unwrap().parse().unwrap();
        let (bytes, count) = (number(), number());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        return runtime.block_on(open(kind, chat(kind, bytes), count));
    }
    let over = |kind: &str, bytes: usize, count: usize| {
        let small = match kind {
            "pictures" => "text",
            other => other,
        };
        let [live, held, _] = self::held(small, 1024, count);
        let [more_live, more_held, most] = self::held(kind, bytes, count);
        let (live, held) = (
            more_live.saturating_sub(live),
            more_held.saturating_sub(held),
        );
        let said =
            format!("{kind} of {bytes}, {count} open: {live} live, {held} held, {most} at most");
        // One agent's large requests arrive and are read one at a time,
        // so many take little more than one, and far less than their own
        // bytes.
        let together = bytes > MIB && most > 64 * MIB;
        // A connection's buffers, full of a long prompt; and what the
        // allocator keeps of small blocks.
        (live > count * MIB / 8 || held > 16 * MIB || together).then_some(said)
    };
    let kinds = [
        ("text", MIB),
        ("pictures", 4 * MIB),
        ("native", 4 * MIB),
        ("local", 4 * MIB),
    ];
    // Each measures a process of its own, so they run beside each other.
    let over: Vec<String> = std::thread::scope(|scope| {
        let running: Vec<_> = [1, 8]
            .into_iter()
            .flat_map(|count| kinds.map(|(kind, bytes)| (kind, bytes, count)))
            .map(|(kind, bytes, count)| scope.spawn(move || over(kind, bytes, count)))
            .collect();
        running
            .into_iter()
            .filter_map(|running| running.join().unwrap())
            .collect()
    });
    assert!(over.is_empty(), "{over:#?}");
}

/// The bytes each thread has asked the allocator for: a test on a runtime
/// of one thread reads its own, whatever runs beside it.
struct Counted;

thread_local! {
    static ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The bytes the whole process has asked the allocator for: a test in a
/// process of its own reads its, whichever threads its work went to.
static ASKED_BY_ALL: AtomicUsize = AtomicUsize::new(0);

/// The bytes the whole process holds of the allocator now: what's freed
/// is gone from it, whatever the allocator keeps to use again.
static LIVE: AtomicUsize = AtomicUsize::new(0);

fn asked_for(bytes: usize) {
    LIVE.fetch_add(bytes, Relaxed);
    ASKED_BY_ALL.fetch_add(bytes, Relaxed);
    // A count is dropped by nothing, so a thread that's ending has it too.
    ASKED.with(|asked| asked.set(asked.get() + bytes));
}

// SAFETY: the system's allocator, with a count beside each call.
unsafe impl std::alloc::GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        asked_for(layout.size());
        // SAFETY: as the caller asks of `alloc`.
        unsafe { std::alloc::System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: std::alloc::Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        // SAFETY: as the caller asks of `dealloc`.
        unsafe { std::alloc::System.dealloc(at, layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        asked_for(size.saturating_sub(layout.size()));
        LIVE.fetch_sub(layout.size().saturating_sub(size), Relaxed);
        // SAFETY: as the caller asks of `realloc`.
        unsafe { std::alloc::System.realloc(at, layout, size) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

/// How many times each byte of a prompt is allocated, of each of `sizes`,
/// past what a call with none costs, by what `asked` counts.
async fn times_over(sizes: &[usize], asked: impl Fn() -> usize) -> Vec<(usize, f64)> {
    let dir = link_test_kit::TempDir::new("model-once");
    let mut spent = Vec::new();
    // The first call reads the models Link knows, once for the process.
    for bytes in [0, 0].iter().chain(sizes) {
        let chat = json!({"system": "s", "answer": 512, "window": 8192,
            "messages": [{"role": "user", "text": "x".repeat(*bytes)}]});
        let before = asked();
        drop(serde_json::to_vec(&chat).unwrap());
        // Written by the test once more, and read once by its provider.
        let own = asked() - before + bytes;
        let answer = answered(
            "503 Service Unavailable",
            &json!({"error": {"message": "no"}}),
        );
        let before = asked();
        hosted_with("chat", chat, answer, &dir).await;
        spent.push((*bytes, asked() - before - own));
    }
    let empty = spent[1].1;
    let times = |(bytes, spent): &(usize, usize)| (*spent as f64 - empty as f64) / *bytes as f64;
    spent[2..].iter().map(|one| (one.0, times(one))).collect()
}

/// A prompt is parsed once, made into its provider's request once and
/// written once: past what the call and its body cost a test, each byte of
/// a prompt is allocated a few times. Each is short enough to be worked on
/// in place, by the thread whose bytes are counted.
#[tokio::test]
async fn a_prompt_is_worked_over_once() {
    let sizes = [16 << 10, 32 << 10, 60 << 10];
    for (bytes, times) in times_over(&sizes, || ASKED.get()).await {
        assert!(
            times < 3.5,
            "{bytes} bytes: each allocated {times:.1} times"
        );
    }
}

/// So is a long one, whose work goes from thread to thread: every thread's
/// is counted, in a process of its own.
#[test]
fn a_long_prompt_is_worked_over_once() {
    const NAME: &str = "bridge::actions::held::a_long_prompt_is_worked_over_once";
    if std::env::var_os(OPENS).is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let counted = || ASKED_BY_ALL.load(Relaxed);
        let (bytes, times) = runtime.block_on(times_over(&[512 << 10], counted))[0];
        assert!(
            times < 3.5,
            "{bytes} bytes: each allocated {times:.1} times"
        );
        return;
    }
    let home = link_test_kit::TempDir::short_by_real_path("model-long");
    let log = home.join("fixture.log");
    let mut fixture = link_test_kit::process::rerun(NAME, &home, &log).unwrap();
    let fixture = link_test_kit::ChildGroup::spawn(fixture.env(OPENS, "long")).unwrap();
    let ended = link_test_kit::wait::eventually(
        "the fixture working over a long prompt",
        Duration::from_secs(60),
        || fixture.try_status().unwrap(),
    );
    let said = link_test_kit::process::rerun_said(&log);
    assert!(ended.success(), "{said}");
}

/// A field's name given over and over costs its own bytes a few times.
#[test]
fn a_name_given_over_and_over_costs_its_own_bytes() {
    use crate::bridge::hosted::{Body, prepared, tests};
    let key = tests::key("openai");
    let spent = |again: usize| {
        let again = r#""made_up_name": [1], "#.repeat(again);
        let request = format!(r#"{{{again}"model": "m", "messages": []}}"#);
        let head = tests::wired(
            format!(
                "POST /_link/model/v1/chat/completions HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                request.len()
            )
            .as_bytes(),
        );
        let (length, body) = (request.len(), Body::Bytes(request.into()));
        let before = ASKED.get();
        let sent = prepared(&key, &head, body, false).unwrap();
        assert!(!String::from_utf8_lossy(&sent.bytes).contains("made_up_name"));
        (ASKED.get() - before) as f64 / length as f64
    };
    // The first reads what Link lists as safe, once for the process.
    spent(1);
    let times = spent(3000);
    // 9.8 with this package built alone. Built with those that keep an
    // object's order, a parsed value is larger, and it's 17.4.
    assert!(times < 20.0, "each byte allocated {times:.1} times");
}
