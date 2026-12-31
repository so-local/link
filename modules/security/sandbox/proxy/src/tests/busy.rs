//! A call to a bridge that's busy: kept, and handed over once it can be.

use super::*;

/// Ten calls at once on a route whose bridge takes one at a time: each
/// waits its turn and is answered with what it sent, once, and one the
/// bridge was busy to after taking it isn't made again.
#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "each call holds the bridge a moment"
)]
async fn a_call_to_a_busy_bridge_waits_its_turn() {
    use link_sandbox_binding::{Binding, Failure, Identity, Keyring, Why};
    use link_sandbox_route::{Bridge, Route, Verdict};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = link_test_kit::TempDir::new("proxy-busy");
    let caller = Binding {
        identity: Identity {
            agent: "agent-1".into(),
            service: String::new(),
            owner: "me@here".into(),
            teams: Vec::new(),
        },
        key: "k".repeat(32).into(),
    };
    Keyring::at(&dir.join("keys"))
        .bind(&caller.identity, &caller.key)
        .unwrap();
    let started = link_sandbox_route::bridge::Started {
        socket: dir.join("bridges").join("one.sock"),
        keys: dir.join("keys"),
        settings: dir.to_path_buf(),
        runtime: dir.join("runtime"),
    };
    let limits = link_sandbox_binding::Limits {
        name: "the bridge of one",
        calls: 1,
        per_agent: 1,
        per_owner: 1,
        action_max: 1 << 20,
        action_wait: std::time::Duration::from_secs(5),
        answer_wait: std::time::Duration::from_secs(5),
    };
    let ran = Arc::new(AtomicUsize::new(0));
    let (serving, running) = (started.clone(), ran.clone());
    tokio::spawn(async move {
        let _ = link_sandbox_route::bridge::serve(
            &serving,
            &limits,
            std::time::Duration::from_secs(60),
            |_, call, mut stream| {
                let running = running.clone();
                async move {
                    running.fetch_add(1, Ordering::SeqCst);
                    let link_sandbox_route::To::Request { head } = &call.to else {
                        anyhow::bail!("not a request");
                    };
                    if head.contains("/taken") {
                        return Err(Failure::new(Why::Busy, "another bridge is busy").into());
                    }
                    let mut body = [0u8; 2];
                    stream.read_exact(&mut body).await?;
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                    stream.verdict(&Verdict::allowed("one")).await?;
                    let body = String::from_utf8_lossy(&body);
                    let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{body}");
                    stream.write_all(answer.as_bytes()).await?;
                    stream.shutdown().await?;
                    Ok(())
                }
            },
        )
        .await;
    });
    link_test_kit::wait::eventually_async(
        "the bridge takes calls",
        std::time::Duration::from_secs(10),
        || std::os::unix::net::UnixStream::connect(&started.socket).is_ok(),
    )
    .await;
    let rules = Filter::new(Upstream::Direct)
        .with_routes(
            crate::routes::Routes {
                routes: vec![Route {
                    name: "one".into(),
                    prefix: "/_link/one".into(),
                    bridge: Bridge {
                        socket: started.socket.clone(),
                        start: Vec::new(),
                    },
                    given: "{}".to_string().into(),
                    ..Route::default()
                }],
            },
            None,
        )
        .calling(crate::bridged::Calling {
            caller,
            sandbox: "run-1".into(),
            upstream: "direct".into(),
            inbound: None,
        });
    let post = |path: &str, body: usize| {
        format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{body}")
    };
    let calls = (10..20).map(|n| {
        let request = post("/_link/one", n);
        async move { (n, through(rules, &request).await) }
    });
    let calls: tokio::task::JoinSet<_> = calls.collect();
    for (n, got) in calls.join_all().await {
        assert!(
            got.starts_with("HTTP/1.1 200") && got.ends_with(&n.to_string()),
            "{n}: {got}"
        );
    }
    assert_eq!(ran.load(Ordering::SeqCst), 10);
    let got = through(rules, &post("/_link/one/taken", 20)).await;
    assert!(got.starts_with("HTTP/1.1 502"), "{got}");
    assert_eq!(
        ran.load(Ordering::SeqCst),
        11,
        "a call taken was made again"
    );
}
