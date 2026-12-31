use super::*;

/// What `pieces`, a response of `status` in `api`'s shape, is read
/// as, and the bytes it received.
async fn read(
    api: Api,
    status: u16,
    streamed: bool,
    pieces: &[&str],
) -> (anyhow::Result<Answered>, Vec<u8>) {
    let mut received = Vec::new();
    let answered = read_into(api, status, streamed, pieces, Some(&mut received)).await;
    (answered, received)
}

/// [`read`], its bytes kept in `received` where there is one.
async fn read_into(
    api: Api,
    status: u16,
    streamed: bool,
    pieces: &[&str],
    received: Option<&mut Vec<u8>>,
) -> anyhow::Result<Answered> {
    let source = Source::Here {
        status: reqwest::StatusCode::from_u16(status).unwrap(),
        streamed,
        pieces: pieces.iter().map(|p| p.as_bytes().to_vec()).collect(),
    };
    let (sent, _said) = mpsc::channel(64);
    let (_cancel, cancelled) = tokio::sync::watch::channel(false);
    let ask = Ask {
        name: "m".into(),
        api,
        url: String::new(),
        data: crate::policy::Data::NoTraining,
        betas: None,
        window: 10_000,
        price: None,
        above: Vec::new(),
        offers: Vec::new(),
        asked: None,
    };
    read_answer(
        source,
        ask,
        &Model::default(),
        &sent,
        false,
        cancelled,
        Instant::now(),
        "hr-1".into(),
        received,
    )
    .await
}

/// A stream is kept whole, its events in the order they came, and
/// what the contract has no place for in its answer is read into
/// typed values: a server tool's use and result, the citations, the
/// stop sequence and the service tier.
#[tokio::test]
async fn a_streamed_answer_keeps_its_whole_response_and_its_typed_parts() {
    let events = [
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg\",\"model\":\"m\",\"usage\":{\"input_tokens\":5,\"output_tokens\":1,\"service_tier\":\"standard\"}}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"server_tool_use\",\"id\":\"srv_1\",\"name\":\"web_search\",\"input\":{}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"query\\\":\\\"tides\\\"}\"}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"web_search_tool_result\",\"tool_use_id\":\"srv_1\",\"content\":[{\"type\":\"web_search_result\",\"url\":\"https://example.com\"}]}}\n\n",
        "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"citations_delta\",\"citation\":{\"type\":\"web_search_result_location\",\"url\":\"https://example.com\",\"title\":\"Tides\",\"cited_text\":\"High at noon.\"}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"Noon. END\"}}\n\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"stop_sequence\",\"stop_sequence\":\"END\"},\"usage\":{\"output_tokens\":9}}\n\n",
    ];
    let (answered, received) = read(Api::Anthropic, 200, true, &events).await;
    let answered = answered.unwrap();
    assert_eq!(received, events.concat().into_bytes());
    assert_eq!(answered.body.as_deref(), Some(events.concat().as_str()));
    assert_eq!(answered.text, "Noon. END");
    assert_eq!(
        answered.served,
        vec![Served {
            id: "srv_1".into(),
            name: "web_search".into(),
            input: json!({"query": "tides"}),
            result: Some(json!([{"type": "web_search_result", "url": "https://example.com"}])),
        }]
    );
    assert_eq!(
        answered.citations,
        vec![Citation {
            kind: "web_search_result_location".into(),
            url: Some("https://example.com".into()),
            title: Some("Tides".into()),
            cited: Some("High at noon.".into()),
        }]
    );
    let stop = answered.stop.unwrap();
    assert_eq!(
        (stop.reason, stop.sequence.as_deref()),
        (Stopped::Sequence, Some("END"))
    );
    assert_eq!(answered.tier.as_deref(), Some("standard"));
    assert!(answered.calls.is_empty(), "a server tool is no call to run");
}

/// A whole answer is kept as its body, and Responses' refusal, its
/// citations, the tool it ran and its tier are read from it.
#[tokio::test]
async fn a_whole_answer_keeps_its_body_and_its_typed_parts() {
    let body = json!({"id":"resp","model":"m","status":"completed","service_tier":"priority",
        "output":[
            {"type":"web_search_call","id":"ws_1","status":"completed","action":{"query":"tides"}},
            {"type":"message","content":[
                {"type":"output_text","text":"Noon.","annotations":[
                    {"type":"url_citation","url":"https://example.com","title":"Tides"}]},
                {"type":"refusal","refusal":"Not that part."}]}],
        "usage":{"input_tokens":5,"output_tokens":2}})
    .to_string();
    let (answered, _) = read(Api::Responses, 200, false, &[&body]).await;
    let answered = answered.unwrap();
    assert_eq!(answered.body.as_deref(), Some(body.as_str()));
    assert_eq!(answered.refusal.as_deref(), Some("Not that part."));
    assert_eq!(
        answered.citations[0].url.as_deref(),
        Some("https://example.com")
    );
    assert_eq!(answered.served[0].name, "web_search_call");
    assert_eq!(answered.served[0].input, json!({"query": "tides"}));
    assert_eq!(answered.tier.as_deref(), Some("priority"));
}

/// A kept response reads again as the answer it was read as.
#[tokio::test]
async fn a_kept_response_reads_again_as_its_answer() {
    let events = [
        "data: {\"id\":\"c\",\"model\":\"m\",\"choices\":[{\"delta\":{\"content\":\"Fo\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"ur.\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n",
    ];
    let (answered, _) = read(Api::Chat, 200, true, &events).await;
    let answered = answered.unwrap();
    let again = reread(Api::Chat, answered.body.as_deref().unwrap()).unwrap();
    assert_eq!(again.text, "Four.");
    assert_eq!(again.tokens, answered.tokens);
    assert_eq!(again.stop, answered.stop);
    let whole = json!({"content":[{"type":"text","text":"Hi."}],"stop_reason":"end_turn"});
    let again = reread(Api::Anthropic, &whole.to_string()).unwrap();
    assert_eq!(again.text, "Hi.");
}

/// A refusal keeps the body its provider answered with, though no
/// answer came.
#[tokio::test]
async fn a_refused_attempt_keeps_what_its_provider_answered() {
    let said = r#"{"error":{"message":"bad request"}}"#;
    let (answered, received) = read(Api::Chat, 400, false, &[said]).await;
    assert!(answered.is_err());
    assert_eq!(received, said.as_bytes());
}

/// An answer that stopped before its end, at its longest or as its
/// stream closed, says so, and no caller makes its calls: what one was to
/// say never came whole.
#[tokio::test]
async fn an_answer_stopped_before_its_end_makes_no_calls() {
    let call = "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"c1\",\"name\":\"notes__delete\",\"input\":{}}}\n\n";
    let longest = "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"},\"usage\":{\"output_tokens\":9}}\n\n";
    for pieces in [&[call][..], &[call, longest]] {
        let (answered, _) = read(Api::Anthropic, 200, true, pieces).await;
        // Its calls are kept to be answered, and never made: it's unfinished.
        let answered = answered.unwrap();
        assert!(answered.unfinished, "{:?}", answered.calls);
    }
}

/// An answer whose caller doesn't ask for its whole response holds what it
/// says, and none of the events it came in.
#[tokio::test]
async fn reading_an_answer_holds_about_what_it_says() {
    let event =
        "data: {\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"word \"}}]}\n\n";
    let answered = read_into(Api::Chat, 200, true, &[event; 60], None).await;
    let answered = answered.unwrap();
    assert_eq!(answered.text, "word ".repeat(60));
    assert_eq!(answered.body, None);
    let whole = "{\"choices\":[{\"message\":{\"content\":\"Hi.\"}}]}";
    let answered = read_into(Api::Chat, 200, false, &[whole], None).await;
    assert_eq!(answered.unwrap().body, None);
}

/// A streamed answer of Anthropic's costs its tokens at the model's list
/// price, for a request that named no lifetime, which is most of them.
#[tokio::test]
async fn a_streamed_answer_that_wrote_to_the_cache_has_its_cost() {
    let pieces = [
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"model\":\"x\",\"usage\":{\"input_tokens\":1000,\"cache_read_input_tokens\":20000,\"cache_creation_input_tokens\":4000,\"cache_creation\":{\"ephemeral_5m_input_tokens\":4000,\"ephemeral_1h_input_tokens\":0},\"output_tokens\":1}}}\n\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi.\"}}\n\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"input_tokens\":1000,\"cache_read_input_tokens\":20000,\"cache_creation_input_tokens\":4000,\"output_tokens\":500}}\n\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    ];
    let offer = |lasts: &str, write| crate::Offer {
        lasts: lasts.into(),
        write,
    };
    let ask = Ask {
        name: "x".into(),
        api: Api::Anthropic,
        url: String::new(),
        data: crate::policy::Data::NoTraining,
        betas: None,
        window: 100_000,
        price: Some(crate::Price {
            input: 4.0,
            output: 20.0,
            cached: Some(0.2),
            thinking: None,
        }),
        above: Vec::new(),
        offers: vec![offer("5m", 1.25), offer("1h", 2.0)],
        asked: None,
    };
    let source = Source::Here {
        status: reqwest::StatusCode::OK,
        streamed: true,
        pieces: pieces.iter().map(|p| p.as_bytes().to_vec()).collect(),
    };
    let (sent, _said) = mpsc::channel(64);
    let (_cancel, cancelled) = tokio::sync::watch::channel(false);
    let answered = read_answer(
        source,
        ask,
        &Model::default(),
        &sent,
        false,
        cancelled,
        Instant::now(),
        "hr-1".into(),
        None,
    )
    .await
    .unwrap();
    // 1000 x $4 + 20000 x $0.20 + 4000 x $5 + 500 x $20, a million each.
    let cost = answered.cost.expect("its cost");
    assert!((cost - 0.038).abs() < 1e-9, "{cost}");
}
