//! Posts to webhooks, as they come and once they reached the agent.

use super::*;

fn seen_in(dir: &std::path::Path) -> (Arc<Seen>, PathBuf) {
    let path = dir.join(SEEN_FILE);
    (Arc::new(Seen::at(path.clone())), path)
}

/// A post's id is refused while it's handed to the agent, and kept
/// for its keep once it reached it, per hook; one that didn't reach it
/// is let go, so a redelivery is taken; an empty one is refused; one
/// past its keep is dropped as the file is written.
#[test]
fn a_repeat_is_refused_inside_its_keep() {
    let dir = link_test_kit::TempDir::new("pushed-seen");
    let (seen, path) = seen_in(&dir);
    let begin = |hook: &str, id: &str, at: u64| Seen::begin(&seen, hook, id, at).unwrap();
    let first = begin("h1", "d-1", 1_000).expect("new");
    assert!(begin("h1", "d-1", 1_000).is_none(), "while it's handed on");
    first.settle(1_000).unwrap();
    assert!(begin("h1", "d-1", 1_000 + LONGEST_KEEP - 1).is_none());
    assert!(begin("h2", "d-1", 1_000).is_some(), "another hook's");
    assert!(Seen::begin(&seen, "h1", "", 1_000).is_err());
    // Not delivered, so let go: its redelivery is taken.
    drop(begin("h3", "d-9", 1_000).expect("new"));
    assert!(begin("h3", "d-9", 1_000).is_some());
    // Past its keep: taken again, and the old entries gone.
    begin("h1", "d-1", 1_000 + LONGEST_KEEP)
        .expect("past its keep")
        .settle(1_000 + LONGEST_KEEP)
        .unwrap();
    let list: SeenList = link_files::saved::parse_json(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(list.posts.len(), 1);
    assert_eq!(list.posts[0].until, 1_000 + 2 * LONGEST_KEEP);
    // Readable only by you.
    let mode =
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
}

/// A link put where the file is is never followed: not read through,
/// and not written through either.
#[test]
fn the_file_is_never_followed() {
    let dir = link_test_kit::TempDir::new("pushed-seen-link");
    let (seen, path) = seen_in(&dir);
    let elsewhere = dir.join("elsewhere");
    std::fs::write(&elsewhere, r#"{"posts":[]}"#).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    assert!(Seen::begin(&seen, "h1", "d-1", 1_000).is_err());
    assert_eq!(
        std::fs::read_to_string(&elsewhere).unwrap(),
        r#"{"posts":[]}"#
    );
}

/// A `sift` that keeps what it was given (its environment) and answers
/// the verdict in `verdict.json` beside it.
const SIFT: &str = "#!/bin/sh\ndir=$(dirname \"$0\")\nenv > \"$dir/env\"\ncat > /dev/null\ncat \"$dir/verdict.json\"\necho\n";

/// Through the listener, with a `sift` of its own and an agent that
/// fails while `down` says: `sift` is handed no secret of the bridge's;
/// a post with no id is refused as the module's fault; a post that
/// didn't reach the agent is answered 503 and its redelivery taken; one
/// that did is answered 202 and its repeat refused.
#[test]
fn a_post_is_seen_once_it_reached_the_agent() {
    let dir = link_test_kit::TempDir::new("pushed-delivered");
    let program = dir.join("lnk-hooky");
    link_test_kit::write_program(&program, SIFT).unwrap();
    let verdict = |dedupe: &str| {
        std::fs::write(
            dir.join("verdict.json"),
            format!(r#"{{"take":{{"thread":"t","chat":"c","dedupe":"{dedupe}"}}}}"#),
        )
        .unwrap();
    };
    // A secret this process holds, as the bridge holds its own: `ours`
    // would hand it on, and `sift` must never be.
    // SAFETY: a name of this test's own, read by no other.
    unsafe { std::env::set_var("LNK_PUSHED_TEST_TOKEN", "held") };
    let down = Arc::new(AtomicBool::new(true));
    let delivered = Arc::new(Mutex::new(Vec::<String>::new()));
    let deliver: Deliver = {
        let (down, delivered) = (down.clone(), delivered.clone());
        Arc::new(move |firing| {
            let (down, delivered) = (down.clone(), delivered.clone());
            Box::pin(async move {
                anyhow::ensure!(!down.load(Ordering::Relaxed), "the harness is down");
                delivered.lock().unwrap().push(firing.text);
                Ok(())
            })
        })
    };
    let found = program.clone();
    let pushed = PushedIn::with(
        deliver,
        Arc::new(|id: &str| {
            (id == HOOK).then(|| Hook {
                connection: "hooky".into(),
                settings: serde_json::Value::Null,
                secret: link_secretive::Secret::new("s".into()),
                previous: None,
                from: "webhook:deploys".into(),
                thread: "webhook:deploys".into(),
                questions_per_day: QUESTIONS_PER_DAY,
            })
        }),
        Arc::new(move |_: &str| Some(found.clone())),
        Seen::at(dir.join(SEEN_FILE)),
    );
    let (listener, port) = loopback();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = pushed.serve(listener, stop.clone()).unwrap();
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let hook = format!("http://127.0.0.1:{port}/h/{HOOK}");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let post = |text: &str| {
        runtime.block_on(async {
            let sent = client.post(&hook).body(text.to_string()).send();
            sent.await.unwrap().status().as_u16()
        })
    };

    // No id: refused, and never handed on.
    verdict("");
    assert_eq!(post("no id"), 503);
    // Handed nothing: neither the secret this process holds nor the
    // pipe `ours` hands it on.
    let env = std::fs::read_to_string(dir.join("env")).unwrap();
    assert!(!env.contains("LNK_PUSHED_TEST_TOKEN"), "{env}");
    assert!(!env.contains(link_secretive::process::HANDED_ENV), "{env}");
    // The agent is down: 503, and kept nowhere.
    verdict("d-1");
    assert_eq!(post("first"), 503);
    assert!(delivered.lock().unwrap().is_empty());
    // Up again: its redelivery is taken, and its repeat refused.
    down.store(false, Ordering::Relaxed);
    assert_eq!(post("first"), 202);
    assert_eq!(post("first"), 401);
    assert_eq!(*delivered.lock().unwrap(), ["first"]);
    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap();
}

/// A sender that stops waiting while its post is handed over cuts nothing
/// off: the agent gets the post once, and its redelivery is a repeat. Each
/// post has a delivery ID of its own, so its harness knows one again too.
#[test]
fn a_sender_that_stops_waiting_is_never_taken_twice() {
    let dir = link_test_kit::TempDir::new("pushed-gone");
    let program = dir.join("lnk-hooky");
    link_test_kit::write_program(&program, SIFT).unwrap();
    std::fs::write(
        dir.join("verdict.json"),
        r#"{"take":{"thread":"t","chat":"c","dedupe":"d-1"}}"#,
    )
    .unwrap();
    let handed = Arc::new(Mutex::new(Vec::new()));
    let taken = Arc::new(tokio::sync::Semaphore::new(0));
    let (begun, mut begins) = tokio::sync::mpsc::unbounded_channel();
    let deliver: Deliver = {
        let (handed, taken) = (handed.clone(), taken.clone());
        Arc::new(move |firing| {
            handed.lock().unwrap().push(firing.delivery);
            begun.send(()).unwrap();
            let taken = taken.clone();
            Box::pin(async move {
                let _taken = taken.acquire().await?;
                Ok(())
            })
        })
    };
    let found = program.clone();
    let pushed = PushedIn::with(
        deliver,
        Arc::new(|id: &str| {
            is_hook_id(id).then(|| Hook {
                connection: "hooky".into(),
                settings: serde_json::Value::Null,
                secret: link_secretive::Secret::new("s".into()),
                previous: None,
                from: "webhook:deploys".into(),
                thread: "webhook:deploys".into(),
                questions_per_day: QUESTIONS_PER_DAY,
            })
        }),
        Arc::new(move |_: &str| Some(found.clone())),
        Seen::at(dir.join(SEEN_FILE)),
    );
    let (listener, port) = loopback();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = pushed.serve(listener, stop.clone()).unwrap();
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let at = |hook: &str| format!("http://127.0.0.1:{port}/h/{hook}");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let sent = tokio::spawn(client.post(at(HOOK)).body("a deploy").send());
        tokio::time::timeout(Duration::from_secs(10), begins.recv())
            .await
            .expect("handed over");
        sent.abort();
        assert!(sent.await.is_err(), "it was answered before it stopped");
        // Read as gone by the time another connection is answered.
        let looked = client.get(at(HOOK)).send().await.unwrap();
        assert_eq!(looked.status(), 405);
        taken.add_permits(8);
        let again = client.post(at(HOOK)).body("a deploy").send();
        assert_eq!(again.await.unwrap().status(), 401);
        // Another hook's, whose post has the same ID.
        let other = client.post(at(&"b".repeat(32))).body("a deploy").send();
        assert_eq!(other.await.unwrap().status(), 202);
    });
    let handed = handed.lock().unwrap();
    assert_eq!(handed.len(), 2, "one from each hook");
    assert!(handed[0].is_some() && handed[0] != handed[1], "{handed:?}");
    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap();
}

#[test]
fn a_hooks_id_is_hex_of_128_bits_at_least() {
    assert!(is_hook_id(&"a".repeat(32)));
    assert!(!is_hook_id(&"a".repeat(31)));
    assert!(!is_hook_id(&format!("{}g", "a".repeat(32))));
    assert!(!is_hook_id("../../etc"));
}

/// A listener on 127.0.0.1, on a port of its own, and the port: held
/// from the start, so no other test takes it between.
fn loopback() -> (std::net::TcpListener, u16) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

fn nowhere() -> Deliver {
    Arc::new(|_| Box::pin(async { Ok(()) }))
}

fn nobody() -> PushedIn {
    PushedIn::with(
        nowhere(),
        Arc::new(|_: &str| None),
        Arc::new(|_: &str| None),
        Seen::at(PathBuf::from("/nonexistent/seen.json")),
    )
}

/// One with a hook at [`HOOK`], whose module isn't here.
const HOOK: &str = "0123456789abcdef0123456789abcdef";

fn one_hook() -> PushedIn {
    PushedIn::with(
        nowhere(),
        Arc::new(|id: &str| {
            (id == HOOK).then(|| Hook {
                connection: "nowhere".into(),
                settings: serde_json::Value::Null,
                secret: link_secretive::Secret::new("s".into()),
                previous: None,
                from: "webhook:deploys".into(),
                thread: "webhook:deploys".into(),
                questions_per_day: QUESTIONS_PER_DAY,
            })
        }),
        Arc::new(|_: &str| None),
        Seen::at(PathBuf::from("/nonexistent/seen.json")),
    )
}

/// It listens on 127.0.0.1 alone: any other address is refused before
/// anything is bound.
#[test]
fn it_listens_on_127_0_0_1_alone() {
    for at in ["0.0.0.0:0", "[::]:0", "[::1]:0", "192.168.1.2:0"] {
        let at: SocketAddr = at.parse().unwrap();
        let err = nobody()
            .listen(at, Arc::new(AtomicBool::new(true)))
            .err()
            .unwrap_or_else(|| panic!("listened on {at}"));
        assert!(format!("{err:#}").contains("127.0.0.1 alone"), "{err:#}");
    }
    // A listener bound elsewhere already: refused too.
    let anywhere = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let err = nobody()
        .serve(anywhere, Arc::new(AtomicBool::new(true)))
        .expect_err("served on 0.0.0.0");
    assert!(format!("{err:#}").contains("127.0.0.1 alone"), "{err:#}");
    let (listener, port) = loopback();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = nobody().serve(listener, stop.clone()).unwrap();
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap();
}

/// What it answers before any module runs: a hook that isn't there,
/// first, holding no place and reading nothing; a body over the cap;
/// anything but a post to a hook; and a hook whose module isn't here.
#[test]
fn posts_refused_before_any_module() {
    let (listener, port) = loopback();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = one_hook().serve(listener, stop.clone()).unwrap();
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let at = |path: &str| format!("http://127.0.0.1:{port}{path}");
    let hook = at(&format!("/h/{HOOK}"));
    let unknown = at(&format!("/h/{}", "a".repeat(32)));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let status = |request: reqwest::RequestBuilder| {
        runtime.block_on(async { request.send().await.unwrap().status().as_u16() })
    };
    // A body over the cap, only declared: it's answered before any of
    // it is read, so none is sent (a client still sending it could
    // find the connection closed under it).
    let declared = |path: &str| {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "POST {path} HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-length: {}\r\n\r\n",
            UPDATE_MAX + 1
        )
        .unwrap();
        let mut head = [0u8; 12];
        stream.read_exact(&mut head).unwrap();
        String::from_utf8_lossy(&head[9..12])
            .parse::<u16>()
            .unwrap()
    };
    assert_eq!(declared(&format!("/h/{}", "a".repeat(32))), 404);
    assert_eq!(declared(&format!("/h/{HOOK}")), 413);
    // A body over the cap, declaring no length (chunked): refused once
    // the cap is read, 413 or the connection closed under the rest,
    // never past the cap (where the missing module would answer 503).
    let chunked = || {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let head = format!(
            "POST /h/{HOOK} HTTP/1.1\r\nhost: 127.0.0.1\r\ntransfer-encoding: chunked\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).unwrap();
        let chunk = format!("{:x}\r\n{}\r\n", 64 * 1024, "x".repeat(64 * 1024));
        for _ in 0..=UPDATE_MAX / (64 * 1024) {
            if stream.write_all(chunk.as_bytes()).is_err() {
                break;
            }
        }
        let _ = stream.write_all(b"0\r\n\r\n");
        let mut head = [0u8; 12];
        match stream.read_exact(&mut head) {
            Ok(()) => String::from_utf8_lossy(&head[9..12]).parse::<u16>().ok(),
            Err(_) => None,
        }
    };
    let answer = chunked();
    assert!(matches!(answer, Some(413) | None), "{answer:?}");
    assert_eq!(status(client.post(&unknown).body("{}")), 404);
    assert_eq!(status(client.post(at("/h/nothing")).body("{}")), 404);
    assert_eq!(
        status(client.post(at("/v1/chat/completions")).body("{}")),
        404
    );
    assert_eq!(status(client.get(&hook)), 405);
    // Its module isn't installed: the sender tries again later.
    assert_eq!(status(client.post(&hook).body("{}")), 503);
    stop.store(true, Ordering::Relaxed);
    thread.join().unwrap();
}

/// A post sent again has the ID its harness knows it by, whenever within its
/// keep it comes and though the bridge ended meanwhile. The same body a keep
/// later is a new post.
#[test]
fn a_posts_delivery_is_its_own_for_its_keep() {
    let dir = link_test_kit::TempDir::new("pushed-delivery");
    // The last second of any slot of the calendar's that long.
    let first = 700 * LONGEST_KEEP - 1;
    let of = |at| {
        let (seen, _) = seen_in(&dir);
        let pending = Seen::begin(&seen, "h1", "body", at).unwrap().expect("new");
        (pending.delivery().unwrap(), pending)
    };
    let (sent, cut_off) = of(first);
    drop(cut_off);
    let (again, taken) = of(first + 60);
    assert_eq!(sent, again);
    taken.settle(first + 60).unwrap();
    assert_ne!(sent, of(first + 60 + LONGEST_KEEP).0);
}
