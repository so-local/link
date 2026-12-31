//! What Link leaves out of an agent's requests, where its owner looks.

use super::*;

/// A field Link left out of the requests of an agent's own harness shows
/// with the agent's model, each once, and with no other agent's.
#[tokio::test]
async fn a_field_left_out_of_a_harness_s_requests_shows_with_its_model() {
    let dir = link_test_kit::TempDir::new("model-left-out");
    let grant = hosted_grant();
    let Backend::Hosted { hosted } = &grant.backend else {
        unreachable!("a hosted grant")
    };
    let key = hosted.with_key(REAL_KEY.to_string().into()).unwrap();
    let body = json!({"model": "m", "messages": [], "made_up": "a secret thing"}).to_string();
    let head = format!(
        "POST /_link/model/v1/chat/completions HTTP/1.1\r\nAuthorization: Bearer {}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        key.placeholder.expose(),
        body.len()
    );
    let of = |agent: &str| Identity {
        agent: agent.into(),
        ..agent_one()
    };
    for _ in 0..2 {
        let counter = crate::bridge::usage::Counter::new();
        let (mut program, wire) = tokio::io::duplex(1 << 16);
        let pool = link_sandbox_route::pool::Pool::<tokio::io::DuplexStream>::new();
        let relayed = crate::bridge::hosted::relay_to(
            Unsaid(wire),
            head.as_bytes(),
            body.clone().into_bytes(),
            &key,
            false,
            &pool,
            link_sandbox_route::pool::WayOut::new(&of("left-out"), "direct"),
            &counter,
            |_| async { anyhow::bail!("no provider here") },
        );
        let mut told = String::new();
        let (relayed, read) = tokio::join!(relayed, program.read_to_string(&mut told));
        read.unwrap();
        relayed.unwrap_err();
        crate::bridge::keep(&dir, &of("left-out").agent, &counter).unwrap();
    }
    for (agent, left_out) in [
        ("left-out", json!(["openai made_up"])),
        ("another", Value::Null),
    ] {
        let shown = shown(&grant, &of(agent), &dir).await;
        assert_eq!(shown["fields_left_out"], left_out, "{agent}: {shown}");
        assert!(!shown.to_string().contains("a secret thing"), "{shown}");
    }
}

/// What `grant`'s model shows `who`, its provider listing none.
async fn shown(grant: &Api, who: &Identity, settings: &Path) -> Value {
    let none = answered("404 Not Found", &json!({}));
    let (port, provider) = streaming(none.into_bytes().leak()).await;
    let (mut client, server) = tokio::io::duplex(1 << 16);
    let head = b"GET /_link/model/show HTTP/1.1\r\nContent-Length: 0\r\n\r\n";
    let serving = serve(
        Unsaid(server),
        head,
        Vec::new(),
        grant,
        settings,
        who,
        "direct",
    );
    let mut answer = String::new();
    let (served, read) = tokio::join!(
        endpoint::TEST_PROVIDER.scope(port, serving),
        client.read_to_string(&mut answer)
    );
    served.unwrap();
    read.unwrap();
    provider.await.unwrap();
    body(&answer)
}
