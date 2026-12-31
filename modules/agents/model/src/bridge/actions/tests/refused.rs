//! What a chat is told when a hosted provider refuses it, by the shape
//! each documents for its own refusals.

use super::*;
use link_model_contract::route::{At, account::AccountUrl};

/// The one event of a chat whose provider answers `status`, `asks` more
/// headers and `body`.
async fn refused(status: &str, asks: &str, body: Value) -> Value {
    let dir = link_test_kit::TempDir::new("model-refused");
    let chat =
        json!({"system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192});
    let answer = answered(status, &body).replacen("\r\n", &format!("\r\n{asks}"), 1);
    let mut events = events(&hosted_with("chat", chat, answer, &dir).await);
    assert_eq!(events.len(), 1, "{events:?}");
    events.remove(0)
}

/// Seconds since 1970, `later` from now.
fn at(later: u64) -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap().as_secs() + later
}

const DAY: u64 = 24 * 60 * 60;

/// An allowance that's used up says which, when it works again and
/// whether adding credit helps, and never to try again in a minute.
#[tokio::test]
async fn a_limit_that_is_used_up_says_which_and_when() {
    for (kind, words) in [
        ("period", "limit for the month"),
        ("week", "limit for the week"),
        ("day", "limit for the day"),
    ] {
        let again = at(9 * DAY - 60);
        let event = refused(
            "402 Payment Required",
            "Retry-After: 60\r\n",
            json!({"error": {"message": "visit https://pay.example", "type": "insufficient_quota",
                "code": 402, "limit": {"kind": kind, "again_at": again, "more": true}}}),
        )
        .await;
        assert_eq!(event["kind"], "no_credit", "{event}");
        assert_eq!(
            event["limited"],
            json!({"kind": kind, "again_at": again, "more": true})
        );
        let said = event["message"].as_str().unwrap();
        assert!(said.contains(words), "{said}");
        assert!(said.contains("works again in 9 days"), "{said}");
        assert!(said.contains("add credit"), "{said}");
        assert!(!said.contains("pay.example"), "{said}");
    }
}

/// Waiting never helps a request that's over the whole limit, so no time
/// is told, though the provider gives one.
#[tokio::test]
async fn a_request_over_the_whole_limit_is_told_to_be_shorter() {
    let event = refused(
        "402 Payment Required",
        "",
        json!({"error": {"message": "m", "code": 402,
            "limit": {"kind": "request", "again_at": at(DAY), "more": false}}}),
    )
    .await;
    assert_eq!(event["limited"], json!({"kind": "request"}));
    let said = event["message"].as_str().unwrap();
    assert!(
        said.contains("a shorter message or a new conversation helps"),
        "{said}"
    );
    assert!(!said.contains("again in"), "{said}");
}

/// What no one here knows, or no one could mean, is left out: the words
/// are the general ones, and true.
#[tokio::test]
async fn a_limit_that_cant_be_read_is_left_out() {
    for limit in [
        json!({"kind": "fortnight", "again_at": at(40 * DAY), "more": "yes"}),
        json!({"kind": "share", "again_at": 5}),
        json!({"kind": ["day"], "again_at": "soon"}),
        json!("day"),
        json!(null),
    ] {
        let event = refused(
            "402 Payment Required",
            "",
            json!({"error": {"message": "m", "code": 402, "limit": limit}}),
        )
        .await;
        assert_eq!(event["kind"], "no_credit", "{event}");
        assert_eq!(event.get("limited"), None, "{event}");
        let said = event["message"].as_str().unwrap();
        assert!(said.contains("can't pay"), "{said}");
        assert!(!said.contains("again in"), "{said}");
    }
}

/// A pause is the provider's side, and a share the account's: each is
/// busy, in its own words.
#[tokio::test]
async fn a_busy_provider_says_whose_doing_it_is() {
    for (kind, words) in [("share", "used a lot"), ("paused", "isn't your doing")] {
        let event = refused(
            "503 Service Unavailable",
            "Retry-After: 5400\r\n",
            json!({"error": {"message": "m", "limit": {"kind": kind}}}),
        )
        .await;
        assert_eq!(event["kind"], "overloaded", "{event}");
        assert_eq!(event["limited"]["kind"], kind, "{event}");
        let said = event["message"].as_str().unwrap();
        assert!(said.contains(words), "{said}");
        assert!(said.contains("again in 90 minutes"), "{said}");
    }
}

/// Each provider's own shapes for a spent account, as it documents them,
/// say what the agreed one does.
#[tokio::test]
async fn each_providers_own_words_for_a_spent_account_are_read() {
    let resets =
        link_format::time::rfc3339(std::time::SystemTime::now() + Duration::from_secs(3 * DAY));
    let cases = [
        // Anthropic's own cap, and a limit its owner set.
        (
            "429 Too Many Requests",
            "",
            json!({"type": "error", "error": {"type": "rate_limit_error", "message": "You have reached your API usage limits.",
                "details": {"error_code": "enforced_spend_limit_reached"}}}),
            json!({"kind": "period"}),
        ),
        (
            "400 Bad Request",
            "",
            json!({"type": "error", "error": {"type": "invalid_request_error",
                "message": "You have reached your specified workspace API usage limits."}}),
            json!({"kind": "period"}),
        ),
        // OpenAI's, whose Retry-After never means one of these.
        (
            "429 Too Many Requests",
            "Retry-After: 60\r\n",
            json!({"error": {"type": "insufficient_quota", "code": "credit_balance_exhausted", "message": "m"}}),
            json!({"more": true}),
        ),
        (
            "429 Too Many Requests",
            "Retry-After: 60\r\n",
            json!({"error": {"type": "insufficient_quota", "code": "project_spend_limit_exceeded", "message": "m"}}),
            json!({"kind": "period"}),
        ),
        // OpenRouter's.
        (
            "402 Payment Required",
            "",
            json!({"error": {"code": 402, "message": "m", "metadata": {"reason": "weight_exceeds_budget", "limit_source": "openrouter_credits"}}}),
            json!({"kind": "request", "more": true}),
        ),
        (
            "402 Payment Required",
            "",
            json!({"error": {"code": 402, "message": "m", "metadata": {"reason": "in_flight_budget_exhausted", "limit_source": "openrouter_in_flight_budget"}}}),
            json!({"kind": "session", "more": true}),
        ),
        (
            "403 Forbidden",
            "",
            json!({"error": {"code": 403, "message": "m", "metadata": {"limit_source": "openrouter_guardrail_budget", "resets_at": resets}}}),
            json!({"again_at": at(3 * DAY)}),
        ),
    ];
    for (status, asks, body, limited) in cases {
        let event = refused(status, asks, body.clone()).await;
        assert_eq!(event["kind"], "no_credit", "{body}: {event}");
        let mut said = event["limited"].clone();
        // The clock may turn a second between the two.
        if let (Some(said), Some(at)) = (said.get_mut("again_at"), limited["again_at"].as_u64()) {
            assert!(at - said.as_u64().unwrap() <= 5, "{event}");
            *said = json!(at);
        }
        assert_eq!(said, limited, "{body}");
    }
}

/// A rate limit that says when it ends is told so, never "a minute".
#[tokio::test]
async fn a_rate_limit_says_how_long_only_when_it_knows() {
    let body = json!({"error": {"code": "rate_limit_exceeded", "message": "m"}});
    let event = refused(
        "429 Too Many Requests",
        "Retry-After: 300\r\n",
        body.clone(),
    )
    .await;
    assert_eq!(event["kind"], "rate_limited", "{event}");
    let said = event["message"].as_str().unwrap();
    assert!(said.contains("try again in 5 minutes"), "{said}");
    let event = refused("429 Too Many Requests", "", body).await;
    let said = event["message"].as_str().unwrap();
    assert!(!said.contains("minute"), "{said}");
}

/// A model its provider no longer has is that, not a refused request.
#[tokio::test]
async fn a_model_that_is_gone_is_told() {
    for error in [
        json!({"code": "model_not_found", "message": "m"}),
        json!({"type": "not_found_error", "message": "m"}),
        json!({"code": 404, "message": "m", "metadata": {"error_type": "not_found"}}),
    ] {
        let event = refused("404 Not Found", "", json!({"error": error})).await;
        assert_eq!(event["kind"], "model_gone", "{event}");
        let said = event["message"].as_str().unwrap();
        assert!(said.contains("doesn't have the model"), "{said}");
        assert!(said.contains("lnk agent model set"), "{said}");
    }
    let event = refused(
        "404 Not Found",
        "",
        json!({"error": {"code": 404, "message": "No endpoints found that support tools"}}),
    )
    .await;
    assert_eq!(event["kind"], "refused", "{event}");
}

/// A refusal of no kind Link knows says its status and code, and none of
/// the provider's words, which may quote the chat.
#[tokio::test]
async fn a_refusal_of_no_known_kind_says_its_status_and_code() {
    let body = json!({"error": {"type": "invalid_request_error", "code": "bad_tool",
        "message": "messages.0: my private words"}});
    let event = refused("400 Bad Request", "", body).await;
    assert_eq!(event["kind"], "refused", "{event}");
    let said = event["message"].as_str().unwrap();
    assert!(
        said.contains("its provider refused the request (400, bad_tool): "),
        "{said}"
    );
    assert!(!event.to_string().contains("private"), "{event}");
}

/// What `agent`'s harness is told of its last minute.
async fn ended(agent: &str) -> Value {
    let (mut client, server) = tokio::io::duplex(4096);
    let minute = link_model_contract::route::refusal::asking(Duration::from_secs(60));
    let head = format!("GET /_link/model-refusal/{minute} HTTP/1.1\r\n\r\n");
    let answering = crate::bridge::refusals::answer(Unsaid(server), head.as_bytes(), agent);
    let mut answer = String::new();
    let (answered, read) = tokio::join!(answering, client.read_to_string(&mut answer));
    answered.unwrap();
    read.unwrap();
    body(&answer)
}

/// A harness that speaks its provider's own API, asking as `agent`, whose
/// provider answers `status` and `body`.
async fn native(agent: &str, status: &str, body: Value) {
    native_with(agent, status, body, "/_link/model", None).await;
}

/// [`native`], its provider reached on `route`, at an address of its own
/// if it's `at` one.
async fn native_with(agent: &str, status: &str, body: Value, route: &str, at: Option<At>) {
    let body = body.to_string();
    let answer = format!(
        "HTTP/1.1 {status}\r\nRetry-After: 60\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (mut program, wire) = tokio::io::duplex(1 << 16);
    let (origin, mut provider) = tokio::io::duplex(1 << 16);
    let asked = json!({"model": "gpt-6", "messages": [{"role": "user", "content": "hi"}]});
    let asked = asked.to_string().into_bytes();
    let head = crate::bridge::hosted::tests::wired(
        format!(
            "POST {route}/v1/chat/completions HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            asked.len()
        )
        .as_bytes(),
    );
    let mut key = crate::bridge::hosted::tests::key("openai");
    key.at = at.map(Box::new);
    let (pool, counter) = (
        link_sandbox_route::pool::Pool::new(),
        crate::bridge::usage::Counter::new(),
    );
    let whose = Whose(agent.into());
    let relayed = crate::bridge::hosted::relay_built(
        Unsaid(wire),
        &head,
        asked,
        None,
        &whose,
        &key,
        true,
        &pool,
        crate::bridge::WayOut::new(&Default::default(), "direct"),
        &counter,
        |_| async { Ok(origin) },
    );
    let answering = async {
        let mut asked = vec![0; 4096];
        assert!(provider.read(&mut asked).await.unwrap() > 0);
        provider.write_all(answer.as_bytes()).await.unwrap();
        let mut told = String::new();
        program.read_to_string(&mut told).await.unwrap();
        assert!(told.contains(status), "{told}");
    };
    let both = async { tokio::join!(relayed, answering) };
    let (relayed, ()) = tokio::time::timeout(Duration::from_secs(10), both)
        .await
        .expect("an answer in ten seconds");
    relayed.unwrap();
}

/// A harness that speaks its provider's own API tells a refusal in words
/// of its own, so whoever ran its turn asks the bridge what it was. Its
/// next answer ends that, and no other agent's is told.
#[tokio::test]
async fn a_harness_can_ask_what_refused_its_turn() {
    let again = at(DAY);
    let used_up = json!({"error": {"message": "visit https://pay.example", "code": 402,
        "limit": {"kind": "week", "again_at": again, "more": true}}});
    native("relayed", "402 Payment Required", used_up).await;
    assert_eq!(
        ended("relayed").await,
        json!({"alone": true, "known_by": ["visithttpspayexample"], "refusal": {"kind": "no_credit",
            "limited": {"kind": "week", "again_at": again, "more": true},
            "known_by": ["visithttpspayexample"]}})
    );
    assert_eq!(ended("beside").await, json!({}));
    native("relayed", "401 Unauthorized", json!({})).await;
    assert_eq!(ended("relayed").await["refusal"]["kind"], "unauthorized");
    native("relayed", "400 Bad Request", json!({})).await;
    assert_eq!(ended("relayed").await, json!({}));
    native("relayed", "200 OK", json!({"choices": []})).await;
    assert_eq!(ended("relayed").await, json!({}));
}

/// Where to buy more is the endpoint's own configuration's, told only
/// where buying more helps, and never what an answer names.
#[tokio::test]
async fn where_to_buy_more_is_the_configurations() {
    let at = || {
        let mut at = At::new("openai", "https://gw.example/v1").unwrap();
        at.account_url = AccountUrl::new("https://gw.example/more").ok();
        Some(at)
    };
    for (agent, more, told) in [
        ("agent-buys-more", true, json!("https://gw.example/more")),
        ("agent-waits", false, Value::Null),
    ] {
        let body = json!({"error": {"type": "insufficient_quota", "code": 402,
            "account_url": "https://other.example",
            "limit": {"kind": "week", "more": more, "account_url": "https://other.example"}}});
        native_with(agent, "402 Payment Required", body, "/_link/model-at", at()).await;
        let ended = ended(agent).await;
        assert_eq!(ended["refusal"]["limited"]["kind"], "week", "{ended}");
        assert_eq!(ended["refusal"]["account_url"], told, "{ended}");
    }
}

/// A key refused at an address the owner set is that address's to mend,
/// never the provider's key.
#[tokio::test]
async fn a_key_refused_at_an_address_of_your_own_says_so() {
    let mut at = At::new("openai", "https://gw.example/v1").unwrap();
    at.keyless = true;
    let status = "401 Unauthorized";
    native_with(
        "agent-keyless",
        status,
        json!({}),
        "/_link/model-at",
        Some(at),
    )
    .await;
    let ended = ended("agent-keyless").await;
    let refusal: chat::refusal::Refusal = serde_json::from_value(ended["refusal"].clone()).unwrap();
    let told = refusal.owner("OpenAI's", std::time::SystemTime::now());
    assert!(
        told.contains("--base-url") && told.contains("--secret"),
        "{told}"
    );
}

/// A 413 crosses the bridge as its own kind, so a harness asks again with
/// fewer images; one that speaks of tokens is a prompt too long.
#[tokio::test]
async fn a_request_too_large_is_told_from_a_prompt_too_long() {
    for (why, kind) in [
        ("Payload Too Large", "too_large"),
        ("too many tokens", "too_long"),
    ] {
        let body = format!(r#"{{"error":{{"message":"{why}"}}}}"#);
        let response = format!(
            "HTTP/1.1 413 Payload Too Large\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let events = chat_with(Box::leak(response.into_bytes().into_boxed_slice())).await;
        assert_eq!(events.last().unwrap()["kind"], kind, "{events:?}");
    }
}
