use super::*;

/// An answer is finished only once its provider says so: not one a
/// limit cut, or whose stream closed with no last event.
#[test]
fn an_answer_is_finished_when_its_provider_says_so() {
    let call = json!({"type": "content_block_start", "index": 0,
        "content_block": {"type": "tool_use", "id": "c1", "name": "notes__delete"}});
    let anthropic = |why: &str| json!({"type": "message_delta", "delta": {"stop_reason": why}});
    let chat = |why: Option<&str>| {
        json!({"choices": [{"index": 0, "finish_reason": why,
        "delta": {"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "notes__delete"}}]}}]})
    };
    let responses = |kind: &str| json!({"type": kind, "response": {}});
    let item = json!({"type": "response.output_item.added", "output_index": 0,
        "item": {"type": "function_call", "call_id": "c1", "name": "notes__delete"}});
    for (api, events, unfinished) in [
        (
            Api::Anthropic,
            vec![call.clone(), anthropic("max_tokens")],
            true,
        ),
        (Api::Anthropic, vec![call.clone()], true),
        (Api::Anthropic, vec![call, anthropic("tool_use")], false),
        (
            Api::Responses,
            vec![item.clone(), responses("response.incomplete")],
            true,
        ),
        (Api::Responses, vec![item.clone()], true),
        (
            Api::Responses,
            vec![item, responses("response.completed")],
            false,
        ),
        (Api::Chat, vec![chat(Some("length"))], true),
        (Api::Chat, vec![chat(None)], true),
        (Api::Chat, vec![chat(Some("tool_calls"))], false),
    ] {
        let mut reply = Reply::default();
        for event in &events {
            reply.take(event, api).unwrap();
        }
        assert_eq!(reply.calls().len(), 1);
        assert_eq!(reply.unfinished(), unfinished, "{events:?}");
    }
    // Each word for a limit or a failure cuts it; an empty one says
    // nothing.
    for (why, unfinished) in [
        ("refusal", true),
        ("error", true),
        ("insufficient_system_resource", true),
        ("content_filter", true),
        ("", true),
        ("stop", false),
    ] {
        let mut reply = Reply::default();
        reply.take(&chat(Some(why)), Api::Chat).unwrap();
        assert_eq!(reply.unfinished(), unfinished, "{why}");
    }
    // Anthropic's last event ends one with no reason, never one cut.
    for (why, unfinished) in [(None, false), (Some("max_tokens"), true)] {
        let mut reply = Reply::default();
        if let Some(why) = why {
            reply.take(&anthropic(why), Api::Anthropic).unwrap();
        }
        reply
            .take(&json!({"type": "message_stop"}), Api::Anthropic)
            .unwrap();
        assert_eq!(reply.unfinished(), unfinished, "{why:?}");
    }
    // Some runtimes give no reason, only the stream's own end.
    let mut reply = Reply::default();
    reply.take(&chat(None), Api::Chat).unwrap();
    reply.done();
    assert!(!reply.unfinished());
}

/// A server that closes its stream with no last word made its calls
/// whole when their arguments are whole JSON, unless it named a limit.
#[test]
fn a_closed_stream_is_finished_when_its_calls_are_whole() {
    for (api, arguments, ended, unfinished) in [
        (Api::Chat, Some(r#"{"path":"a"}"#), None, false),
        (Api::Chat, Some(r#"{"path":"a"#), None, true),
        (Api::Chat, Some(""), None, true),
        (Api::Chat, Some("{}"), Some("length"), true),
        (Api::Chat, None, None, true),
        (Api::Anthropic, None, None, true),
        (Api::Responses, None, None, true),
    ] {
        let mut reply = Reply::default();
        if let Some(arguments) = arguments {
            let call = json!({"index": 0, "id": "c1",
                "function": {"name": "files__read", "arguments": arguments}});
            let event = json!({"choices": [{"index": 0, "finish_reason": ended,
                "delta": {"tool_calls": [call]}}]});
            reply.take(&event, api).unwrap();
        }
        reply.closed(api);
        assert_eq!(reply.unfinished(), unfinished, "{arguments:?} {ended:?}");
    }
    let mut reply = Reply::default();
    let event = json!({"choices": [{"index": 0, "delta": {"content": "Hi."}}]});
    reply.take(&event, Api::Chat).unwrap();
    reply.closed(Api::Chat);
    assert!(reply.unfinished(), "text that may stop midway");
    // Text before whole calls was finished before them.
    let call = json!({"index": 0, "id": "c1",
        "function": {"name": "files__read", "arguments": "{}"}});
    let event = json!({"choices": [{"index": 0, "delta": {"tool_calls": [call]}}]});
    reply.take(&event, Api::Chat).unwrap();
    reply.closed(Api::Chat);
    assert!(!reply.unfinished());
}

/// A provider's own words for a failure are held to a size.
#[test]
fn a_failures_words_are_held_to_their_most() {
    let event = json!({"error": {"message": "\u{e9}".repeat(1 << 20)}});
    let err = Reply::default().take(&event, Api::Chat).unwrap_err();
    let said = err.to_string();
    assert!(said.len() < 3 << 10, "{} bytes", said.len());
    assert!(
        said.ends_with("more bytes cut]"),
        "{}",
        &said[said.len() - 40..]
    );
}

/// A streamed error event saying its provider is busy is
/// [`Overloaded`]; any other stays the model's failure.
#[test]
fn a_busy_providers_error_event_is_overloaded() {
    for event in [
        json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}),
        json!({"error":{"type":"server_error","message":"The server had an error"}}),
        json!({"type":"response.failed","response":{"error":{"code":"rate_limit_exceeded","message":"slow"}}}),
    ] {
        let api = match event["type"].as_str() {
            Some("response.failed") => Api::Responses,
            _ => Api::Anthropic,
        };
        let err = Reply::default().take(&event, api).unwrap_err();
        assert!(err.is::<Overloaded>(), "{event}: {err}");
    }
    let event = json!({"type":"error","error":{"type":"invalid_request_error","message":"bad"}});
    let err = Reply::default().take(&event, Api::Anthropic).unwrap_err();
    assert!(!err.is::<Overloaded>(), "{err}");
    assert!(err.to_string().contains("the model failed: bad"), "{err}");
}

/// Each piece of thinking is added to what's there: twice the pieces
/// is twice the work, never four times.
#[test]
fn a_piece_of_thinking_copies_none_before_it() {
    for pieces in [1_000, 2_000, 4_000] {
        let mut reply = Reply::default();
        let event = json!({"type": "content_block_delta", "index": 0,
            "delta": {"type": "thinking_delta", "thinking": "twelve bytes"}});
        let (mut copied, mut at) = (0, (0, 0));
        for n in 0..pieces {
            reply.take(&event, Api::Anthropic).unwrap();
            let Value::String(said) = &reply.thinking[&0]["thinking"] else {
                panic!("no thinking")
            };
            // In another place, or grown there, what it held was copied.
            let now = (said.as_ptr() as usize, said.capacity());
            if now != at {
                copied += 12 * n;
                at = now;
            }
        }
        let whole = reply.thinking[&0]["thinking"].as_str().unwrap().len();
        assert_eq!(whole, 12 * pieces);
        assert!(
            copied <= 2 * whole,
            "{pieces} pieces: {copied} bytes copied"
        );
    }
}

/// Anthropic's usage keeps each bucket apart: the prompt past its
/// cache, what it read, what it wrote by lifetime, and the answer,
/// whose thinking it doesn't count apart; and why it stopped.
#[test]
fn anthropics_buckets_are_each_kept_apart() {
    let mut reply = Reply::default();
    let start = json!({"type":"message_start","message":{"id":"m","model":"x","usage":{
        "input_tokens":10,"cache_read_input_tokens":200,"cache_creation_input_tokens":70,
        "cache_creation":{"ephemeral_5m_input_tokens":30,"ephemeral_1h_input_tokens":40},
        "output_tokens":1}}});
    let delta = json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"},
        "usage":{"output_tokens":55}});
    reply.take(&start, Api::Anthropic).unwrap();
    reply.take(&delta, Api::Anthropic).unwrap();
    assert_eq!(
        reply.tokens,
        Tokens {
            uncached: Some(10),
            cache_read: Some(200),
            cache_write: [("5m".into(), 30), ("1h".into(), 40)].into(),
            cache_write_unsaid: None,
            output: Some(55),
            thinking: None,
        }
    );
    assert_eq!(reply.tokens.prompt(), Some(280));
    assert_eq!(
        reply.stop,
        Some(Stop {
            reason: Stopped::Longest,
            said: "max_tokens".into(),
            sequence: None,
        })
    );
    // A total with no lifetime is the one asked, else unsaid.
    let total = json!({"input_tokens":1,"cache_creation_input_tokens":9,"output_tokens":1});
    let mut asked = Reply {
        asked: Some("1h".into()),
        ..Reply::default()
    };
    asked.whole(
        &json!({"usage": total, "stop_reason": "end_turn"}),
        Api::Anthropic,
    );
    assert_eq!(asked.tokens.cache_write, [("1h".into(), 9)].into());
    assert_eq!(asked.stop.unwrap().reason, Stopped::Finished);
    let mut unasked = Reply::default();
    unasked.whole(&json!({"usage": total}), Api::Anthropic);
    assert_eq!(unasked.tokens.cache_write_unsaid, Some(9));
    assert_eq!(unasked.stop, None, "a reason never said is none");
}

/// OpenAI's Responses and Chat Completions count the cache's reads
/// among the prompt and the reasoning among the answer: each is taken
/// out, kept apart, and a bucket they never report stays unknown.
#[test]
fn openais_reads_and_reasoning_are_taken_out_of_their_totals() {
    let mut responses = Reply::default();
    let done = json!({"type":"response.incomplete","response":{"model":"m",
        "status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},
        "usage":{"input_tokens":1000,"input_tokens_details":{"cached_tokens":600},
        "output_tokens":300,"output_tokens_details":{"reasoning_tokens":200}}}});
    responses.take(&done, Api::Responses).unwrap();
    assert_eq!(
        responses.tokens,
        Tokens {
            uncached: Some(400),
            cache_read: Some(600),
            output: Some(100),
            thinking: Some(200),
            ..Tokens::default()
        }
    );
    assert_eq!(responses.stop.unwrap().reason, Stopped::Longest);
    let mut chat = Reply::default();
    let last = json!({"id":"c","model":"m","choices":[{"delta":{},"finish_reason":"tool_calls"}],
        "usage":{"prompt_tokens":1000,"completion_tokens":300,"total_tokens":1300,
        "prompt_tokens_details":{"cached_tokens":500,"cache_write_tokens":100},
        "completion_tokens_details":{"reasoning_tokens":120},"cost":0.01}});
    chat.take(&last, Api::Chat).unwrap();
    assert_eq!(
        chat.tokens,
        Tokens {
            uncached: Some(400),
            cache_read: Some(500),
            cache_write_unsaid: Some(100),
            output: Some(180),
            thinking: Some(120),
            ..Tokens::default()
        }
    );
    assert_eq!(chat.stop.as_ref().unwrap().reason, Stopped::Tools);
    assert_eq!(chat.stop.unwrap().said, "tool_calls");
    // Thinking counted in the total alone, as Gemini's is.
    let mut gemini = Reply::default();
    gemini.whole(
        &json!({"choices":[{"message":{"content":"hi"},"finish_reason":"stop"}],
            "usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":40}}),
        Api::Chat,
    );
    assert_eq!(
        (gemini.tokens.output, gemini.tokens.thinking),
        (Some(5), Some(25))
    );
    assert_eq!(gemini.tokens.cache_read, None, "never reported, unknown");
    // A runtime that reports nothing reports no bucket.
    let mut local = Reply::default();
    local.whole(
        &json!({"choices":[{"message":{"content":"hi"}}]}),
        Api::Chat,
    );
    assert!(!local.tokens.reported());
}

/// A stream that fails after its usage came keeps that usage on its
/// failure, whatever the failure is.
#[test]
fn a_failed_attempt_keeps_the_usage_that_came_before_it() {
    let mut reply = Reply::default();
    let start =
        json!({"type":"message_start","message":{"usage":{"input_tokens":12,"output_tokens":1}}});
    reply.take(&start, Api::Anthropic).unwrap();
    let busy = json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}});
    let err = reply.take(&busy, Api::Anthropic).unwrap_err();
    let err = stopped(false, Failure::Overloaded, err, &reply.tokens);
    assert!(err.is::<Overloaded>(), "still overloaded: {err}");
    assert_eq!(used(&err).and_then(|t| t.uncached), Some(12));
    let plain = stopped(false, Failure::Unreached, anyhow!("dropped"), &reply.tokens);
    assert_eq!(plain.to_string(), "dropped", "said as it was");
    assert_eq!(used(&plain).and_then(|t| t.uncached), Some(12));
    let cut = stopped(true, Failure::Unreached, anyhow!("dropped"), &reply.tokens);
    assert!(cut.is::<CutShort>());
    assert_eq!(used(&cut).and_then(|t| t.output), Some(1));
    let none = stopped(false, Failure::Unreached, anyhow!("x"), &Tokens::default());
    assert_eq!(used(&none), None, "nothing reported, nothing kept");
}

/// Responses' reasoning items and OpenRouter's reasoning details are
/// the answer's thinking, exactly as returned, streamed or whole: a
/// streamed detail's pieces joined by its index.
#[test]
fn reasoning_is_kept_as_its_provider_returned_it() {
    let item = json!({"type":"reasoning","id":"rs_1","encrypted_content":"gAAA",
        "summary":[{"type":"summary_text","text":"Weighing."}]});
    let mut streamed = Reply::default();
    let added = json!({"type":"response.output_item.added","output_index":0,
        "item":{"type":"reasoning","id":"rs_1","summary":[]}});
    let done = json!({"type":"response.output_item.done","output_index":0,"item":item});
    streamed.take(&added, Api::Responses).unwrap();
    streamed.take(&done, Api::Responses).unwrap();
    assert_eq!(streamed.thought(), vec![item.clone()]);
    let mut whole = Reply::default();
    whole.whole(
        &json!({"output":[item,{"type":"message","content":[{"type":"output_text","text":"hi"}]}]}),
        Api::Responses,
    );
    assert_eq!((whole.thought(), whole.text.as_str()), (vec![item], "hi"));

    let piece = |text: &str, more: Value| {
        let mut detail = json!({"type":"reasoning.text","index":0,"format":"f","text":text});
        detail
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        json!({"choices":[{"delta":{"reasoning":text,"reasoning_details":[detail]}}]})
    };
    let mut chat = Reply::default();
    chat.take(&piece("Weigh", json!({})), Api::Chat).unwrap();
    chat.take(&piece("ing.", json!({"signature":"sig"})), Api::Chat)
        .unwrap();
    let encrypted = json!({"type":"reasoning.encrypted","index":1,"data":"opaque"});
    let last = json!({"choices":[{"delta":{"reasoning_details":[encrypted]}}]});
    chat.take(&last, Api::Chat).unwrap();
    assert_eq!(
        chat.thought(),
        vec![
            json!({"type":"reasoning.text","index":0,"format":"f","text":"Weighing.",
                "signature":"sig"}),
            encrypted,
        ]
    );
    let mut whole = Reply::default();
    let details = json!([{"type":"reasoning.summary","summary":"Weighed."}]);
    whole.whole(
        &json!({"choices":[{"message":{"content":"hi","reasoning":"x","reasoning_details":details}}]}),
        Api::Chat,
    );
    assert_eq!(json!(whole.thought()), details);
    // Reasoning text alone is the one detail OpenRouter takes back.
    let mut plain = Reply::default();
    for text in ["Hm", "m."] {
        let event = json!({"choices":[{"delta":{"reasoning_content":text}}]});
        plain.take(&event, Api::Chat).unwrap();
    }
    assert_eq!(
        plain.thought(),
        vec![json!({"type":"reasoning.text","text":"Hmm."})]
    );
}

/// Thinking a provider counts past its answer, with its own count of it
/// or none, is counted whole: the buckets add up to its total.
#[test]
fn a_providers_total_is_never_counted_short() {
    for details in [
        json!(null),
        json!({"reasoning_tokens": 40}),
        json!({"reasoning_tokens": 0}),
    ] {
        let usage = json!({"prompt_tokens": 9, "completion_tokens": 3, "total_tokens": 52,
            "completion_tokens_details": details});
        let mut reply = Reply::default();
        reply.openai_usage(&usage);
        let said = reply.tokens;
        let counted = said.output.unwrap_or(0) + said.thinking.unwrap_or(0);
        assert_eq!(counted, 43, "{usage}");
    }
}

/// An answer a provider counts in its total alone is counted.
#[test]
fn an_answer_counted_in_the_total_alone_is_counted() {
    let mut reply = Reply::default();
    reply.openai_usage(&json!({"prompt_tokens": 9, "total_tokens": 52}));
    assert_eq!(reply.tokens.answer(), Some(43));
}

/// Counts no provider could mean add to the most there is.
#[test]
fn writes_to_the_cache_add_to_the_most_there_is() {
    let mut reply = Reply::default();
    reply.anthropic_usage(&json!({"input_tokens": 1, "cache_creation": {
        "ephemeral_5m_input_tokens": u64::MAX, "ephemeral_1h_input_tokens": 5}}));
    assert_eq!(reply.tokens.written(), Some(u64::MAX));
}

/// A cost under nothing is none a provider charged.
#[test]
fn a_cost_under_nothing_is_none() {
    for (said, read) in [(-1.0, None), (0.0, Some(0.0)), (0.5, Some(0.5))] {
        let mut reply = Reply::default();
        reply.openai_usage(&json!({"prompt_tokens": 9, "cost": said}));
        assert_eq!(reply.cost, read, "{said}");
    }
}

/// Anthropic says how long its writes are kept as an answer starts, and
/// only their total as it ends: the total is the same writes, so each
/// lifetime stays as it was, whether or not the request named one.
#[test]
fn writes_said_by_lifetime_stay_so_once_their_total_is_said_again() {
    let start = json!({"type":"message_start","message":{"id":"m","model":"x","usage":{
        "input_tokens":10,"cache_read_input_tokens":200,"cache_creation_input_tokens":70,
        "cache_creation":{"ephemeral_5m_input_tokens":70,"ephemeral_1h_input_tokens":0},
        "output_tokens":1}}});
    let end = json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},
        "usage":{"input_tokens":10,"cache_read_input_tokens":200,
            "cache_creation_input_tokens":70,"output_tokens":55}});
    for asked in [None, Some("5m".to_string())] {
        let mut reply = Reply {
            asked: asked.clone(),
            ..Reply::default()
        };
        reply.take(&start, Api::Anthropic).unwrap();
        reply.take(&end, Api::Anthropic).unwrap();
        let written = reply.tokens.cache_write.get("5m");
        assert_eq!(
            (written, reply.tokens.cache_write_unsaid),
            (Some(&70), None),
            "{asked:?}"
        );
    }
}

/// OpenAI's Responses says what it wrote to its cache, which costs more
/// than the rest of the prompt, among `input_tokens` as its reads are:
/// each is taken out of it and kept apart, so each has its own price.
#[test]
fn responses_writes_to_the_cache_are_taken_out_of_the_prompt() {
    let mut reply = Reply::default();
    let done = json!({"type":"response.completed","response":{"status":"completed","usage":{
        "input_tokens":10_000,"output_tokens":600,"total_tokens":10_600,
        "input_tokens_details":{"cached_tokens":5_000,"cache_write_tokens":4_000},
        "output_tokens_details":{"reasoning_tokens":400}}}});
    reply.take(&done, Api::Responses).unwrap();
    let tokens = &reply.tokens;
    assert_eq!(
        (tokens.uncached, tokens.cache_read, tokens.written()),
        (Some(1_000), Some(5_000), Some(4_000))
    );
    let price = crate::Price {
        input: 0.1,
        output: 0.5,
        cached: Some(0.01),
        thinking: None,
    };
    let offers = [crate::Offer {
        lasts: "30m".into(),
        write: 1.25,
    }];
    // 1000 x $0.10 + 5000 x $0.01 + 4000 x $0.125 + 600 x $0.50, a
    // million each.
    let cost = price.of(tokens, &offers).unwrap();
    assert!((cost - 0.00095).abs() < 1e-12, "{cost}");
}

/// OpenRouter says each piece of its reasoning twice, as text and as the
/// details it takes back: a long thought is held once.
#[test]
fn reasoning_said_twice_is_held_once() {
    let mut reply = Reply::default();
    let piece = json!({"choices":[{"index":0,"delta":{"reasoning":"twelve bytes",
        "reasoning_details":[{"type":"reasoning.text","index":0,"text":"twelve bytes"}]}}]});
    for _ in 0..1_000 {
        reply.take(&piece, Api::Chat).unwrap();
    }
    let details = reply.thinking[&0]["text"].as_str().unwrap().len();
    assert_eq!(details + reply.reasoning.len(), 12_000);
}

/// Anthropic's thinking is counted apart from the rest of its answer, where
/// it says how much there was.
#[test]
fn anthropics_thinking_is_counted_apart() {
    let mut reply = Reply::default();
    reply.anthropic_usage(&json!({"input_tokens": 9, "output_tokens": 1}));
    reply.anthropic_usage(&json!({"output_tokens": 600,
        "output_tokens_details": {"thinking_tokens": 400}}));
    let tokens = &reply.tokens;
    assert_eq!((tokens.output, tokens.thinking), (Some(200), Some(400)));
}

/// Reasoning its provider never takes back is held nowhere.
#[test]
fn reasoning_nobody_takes_back_is_not_held() {
    let mut reply = Reply {
        unreturned: true,
        ..Reply::default()
    };
    let piece = json!({"choices":[{"index":0,"delta":{"content":"Hi.",
        "reasoning_content":"A long thought."}}]});
    reply.take(&piece, Api::Chat).unwrap();
    assert_eq!((reply.text.as_str(), reply.reasoning.as_str()), ("Hi.", ""));
    assert!(reply.thought().is_empty());
}
