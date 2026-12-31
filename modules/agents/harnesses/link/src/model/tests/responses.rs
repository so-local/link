//! A conversation carried from one maker to OpenAI's Responses.

use super::*;

/// A conversation begun on Anthropic, thinking signatures and all, then
/// carried on a summary, is rebuilt for OpenAI's Responses with nothing
/// stored (`store` false): the summary a message of the owner's side, each
/// call before its answer by one `call_id`, every item of a kind Responses
/// takes, and none of Anthropic's thinking in the request.
#[test]
fn a_conversation_from_another_maker_rebuilds_as_valid_responses_items() {
    let mut events = vec![
        Event {
            covers: 1,
            ..said(event::SUMMARY, "test-summary-hotel-lisbon")
        },
        Event::user("find the hotel"),
        called("Looking.", &["call-a", "call-b"]),
        answered("call-a", "one"),
        answered("call-b", "two"),
        said(event::ASSISTANT, "Found it."),
        Event::user("and the dates?"),
    ];
    events[2].thinking =
        vec![json!({"type": "thinking", "thinking": "hmm", "signature": "sig-anthropic"})];
    let kept = messages(&events, true, &unread);
    let ask = Prompt {
        offers: &[],
        chat: None,
        spans: &[],
        parent: None,
        data: None,
        cache: link_model_contract::chat::Cache::Unasked,
        system: "s",
        messages: &kept,
        tools: &[],
        answer: 4096,
        window: 100_000,
        price: None,
        above: Default::default(),
        thinking: Think::default(),
        fast: false,
    };
    let body = responses_body("gpt-6-luna", &ask).into_value();
    assert_eq!(body["store"], false);
    let items = body["input"].as_array().unwrap();
    let text = serde_json::to_string(items).unwrap();
    assert!(
        !text.contains("sig-anthropic") && !text.contains("\"thinking\""),
        "{text}"
    );
    assert!(
        items[0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("test-summary-hotel-lisbon"),
        "the summary isn't the first message: {:?}",
        items[0]
    );
    assert_eq!(items[0]["role"], "user");
    let mut called = Vec::new();
    for item in items {
        match item["type"].as_str() {
            Some("function_call") => {
                assert!(item["arguments"].is_string(), "{item}");
                called.push(item["call_id"].as_str().unwrap().to_string());
            }
            Some("function_call_output") => {
                let id = item["call_id"].as_str().unwrap();
                assert!(
                    called.iter().any(|c| c == id),
                    "answer {id} before its call"
                );
                assert!(item["output"].is_string(), "{item}");
            }
            None => assert!(
                item["role"].is_string() && item["content"].is_array(),
                "not a message: {item}"
            ),
            other => panic!("an item Responses doesn't take: {other:?}"),
        }
    }
    assert_eq!(called, ["call-a", "call-b"]);
}

/// Images and documents go to OpenAI's Responses as its own parts, a
/// tool's in a message after its output, which takes text alone.
#[test]
fn parts_as_responses_takes_them() {
    use crate::event::Kind;
    let part = |file: &str, kind, media: &str, name: Option<&str>| Part {
        kind,
        media: media.into(),
        name: name.map(str::to_string),
        file: file.into(),
        bytes: 0,
    };
    let mut asked = Event::user("Look");
    asked.parts = vec![
        part("parts/a.png", Kind::Image, "image/png", None),
        part(
            "parts/b.pdf",
            Kind::Document,
            "application/pdf",
            Some("b.pdf"),
        ),
    ];
    let mut seen = answered("c1", "a picture");
    seen.parts = vec![part("parts/c.png", Kind::Image, "image/png", None)];
    let events = [asked, called("", &["c1"]), seen];
    let read = |part: &Part| -> anyhow::Result<Vec<u8>> {
        match part.file.as_str() {
            "parts/b.pdf" => Ok(b"%PDF-1.4".to_vec()),
            _ => Ok(b"\x89PNG\r\n\x1a\n".to_vec()),
        }
    };
    let prompt = messages(&events, true, &read);
    let body = responses_body(
        "m",
        &Prompt {
            offers: &[],
            chat: None,
            spans: &[],
            parent: None,
            data: None,
            cache: link_model_contract::chat::Cache::Unasked,
            system: "s",
            messages: &prompt,
            tools: &[],
            answer: 1024,
            window: 1_000_000,
            price: None,
            above: Default::default(),
            thinking: Think::default(),
            fast: false,
        },
    )
    .into_value();
    let input = body["input"].as_array().unwrap();
    let first = input[0]["content"].as_array().unwrap();
    let kinds: Vec<_> = first.iter().map(|p| p["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["input_image", "input_file", "input_text"]);
    assert!(
        first[0]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(first[1]["filename"], "b.pdf");
    assert_eq!(
        first[1]["file_data"],
        "data:application/pdf;base64,JVBERi0xLjQ="
    );
    let after: Vec<_> = input[1..]
        .iter()
        .map(|item| {
            item["type"]
                .as_str()
                .or(item["role"].as_str())
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(
        after,
        ["function_call", "function_call_output", "user"],
        "{input:#?}"
    );
    assert_eq!(input[2]["output"], "a picture");
    assert_eq!(input[3]["content"][0]["type"], "input_image");
}

/// OpenAI's Responses stream: its text as it comes, a call whose
/// arguments arrive in pieces and then whole, and the usage it ends
/// with; a whole answer reads the same.
#[test]
fn responses_are_read_streamed_and_whole() {
    let mut reply = Reply::default();
    for event in [
        json!({"type": "response.created", "response": {"id": "resp_1", "model": "gpt-6.2-sol"}}),
        json!({"type": "response.output_text.delta", "output_index": 0, "delta": "Lo"}),
        json!({"type": "response.output_text.delta", "output_index": 0, "delta": "oking."}),
        json!({"type": "response.output_item.added", "output_index": 1, "item": {
                "type": "function_call", "call_id": "call_a", "name": "memory__search",
                "arguments": ""}}),
        json!({"type": "response.function_call_arguments.delta", "output_index": 1,
                "delta": "{\"query\":"}),
        json!({"type": "response.function_call_arguments.delta", "output_index": 1,
                "delta": "\"x\"}"}),
        json!({"type": "response.output_item.done", "output_index": 1, "item": {
                "type": "function_call", "call_id": "call_a", "name": "memory__search",
                "arguments": "{\"query\":\"x\"}"}}),
        json!({"type": "response.completed", "response": {"id": "resp_1",
                "model": "gpt-6.2-sol", "usage": {"input_tokens": 80,
                "input_tokens_details": {"cached_tokens": 64}, "output_tokens": 11}}}),
    ] {
        reply.take(&event, Api::Responses).unwrap();
    }
    assert_eq!(reply.text, "Looking.");
    assert_eq!(reply.id.as_deref(), Some("resp_1"));
    assert_eq!(reply.model.as_deref(), Some("gpt-6.2-sol"));
    let call = Call {
        id: "call_a".into(),
        name: "memory__search".into(),
        arguments: json!({"query": "x"}),
    };
    assert_eq!(reply.calls(), vec![call.clone()]);
    let tokens = Tokens {
        uncached: Some(16),
        cache_read: Some(64),
        output: Some(11),
        ..Tokens::default()
    };
    assert_eq!(reply.tokens, tokens);

    let mut whole = Reply::default();
    whole.whole(
        &json!({"id": "resp_2", "model": "gpt-6.2-sol", "output": [
            {"type": "reasoning", "summary": []},
            {"type": "message", "role": "assistant", "content": [
                {"type": "output_text", "text": "Looking."}]},
            {"type": "function_call", "call_id": "call_a", "name": "memory__search",
                "arguments": "{\"query\":\"x\"}"}],
            "usage": {"input_tokens": 80, "input_tokens_details": {"cached_tokens": 64},
                "output_tokens": 11}}),
        Api::Responses,
    );
    assert_eq!(whole.text, "Looking.");
    assert_eq!(whole.calls(), vec![call]);
    assert_eq!(whole.tokens, tokens);
}

/// Responses says it failed in its own event and in a failed response:
/// either fails the answer with its words.
#[test]
fn a_failed_response_says_why() {
    for event in [
        json!({"type": "error", "code": "server_error", "message": "it broke"}),
        json!({"type": "response.failed", "response": {"error": {"message": "it broke"}}}),
    ] {
        let failed = Reply::default()
            .take(&event, Api::Responses)
            .unwrap_err()
            .to_string();
        assert_eq!(failed, "the model failed: it broke", "{event}");
    }
}
