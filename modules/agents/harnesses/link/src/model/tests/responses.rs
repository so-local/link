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
            ..said(event::SUMMARY, "qa-summary-hotel-lisbon")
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
        chat: None,
        spans: &[],
        parent: None,
        cache: None,
        system: "s",
        messages: &kept,
        tools: &[],
        no_calls: false,
        answer: 4096,
        window: 100_000,
        price: None,
        above: Default::default(),
        thinking: Think::default(),
        fast: false,
    };
    let body = responses_body("gpt-6-luna", &ask);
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
            .contains("qa-summary-hotel-lisbon"),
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
