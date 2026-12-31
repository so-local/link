use std::time::Duration;

use serde_json::{Value, json};

use super::*;

fn ask(stand_in: &StandIn, path: &str, body: Value) -> (Answer, String) {
    let answer = stand_in.answer(&Request::post(path, &body));
    let text = String::from_utf8(answer.body()).unwrap();
    (answer, text)
}

fn whole(stand_in: &StandIn, path: &str, body: Value) -> Value {
    let (answer, text) = ask(stand_in, path, body);
    assert_eq!(answer.status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

/// A stand-in whose script declares the call, results and holds cues,
/// `otherwise` saying `said`.
fn cued(said: &str) -> StandIn {
    StandIn::from_toml(&format!(
        "otherwise = \"{said}\"\n[cues]\ncall = \"cue-call\"\nresults = \"cue-results\"\nholds = \"cue-holds\""
    ))
    .unwrap()
}

fn hello() -> Value {
    json!([{"role": "user", "content": "hi"}])
}

#[test]
fn it_answers_each_format_whole() {
    let stand_in = StandIn::default();
    let messages = whole(&stand_in, "/v1/messages", json!({"messages": hello()}));
    assert_eq!(messages["content"][0]["text"], "ok");
    assert_eq!(messages["stop_reason"], "end_turn");
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert_eq!(chat["choices"][0]["message"]["content"], "ok");
    let responses = whole(&stand_in, "/v1/responses", json!({"input": "hi"}));
    assert_eq!(responses["output"][0]["content"][0]["text"], "ok");
    let ollama = whole(
        &stand_in,
        "/api/chat",
        json!({"messages": hello(), "stream": false}),
    );
    assert_eq!(ollama["message"]["content"], "ok");
    assert_eq!(stand_in.inferences().len(), 4);
}

#[test]
fn it_answers_each_format_streamed() {
    let stand_in = StandIn::new(Script {
        otherwise: "test-ok".into(),
        pieces: 2,
        ..Script::default()
    })
    .unwrap();
    let streamed = json!({"messages": hello(), "stream": true});
    let (answer, text) = ask(&stand_in, "/v1/messages", streamed.clone());
    assert_eq!(answer.content_type, "text/event-stream");
    assert!(
        text.contains(r#""text":"test""#) && text.contains(r#""text":"-ok""#),
        "{text}"
    );
    assert!(text.ends_with("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"));
    let (_, text) = ask(&stand_in, "/v1/chat/completions", streamed);
    assert!(text.contains(r#"{"content":"test"}"#), "{text}");
    assert!(text.ends_with("data: [DONE]\n\n"));
    let (_, text) = ask(
        &stand_in,
        "/v1/responses",
        json!({"input": "hi", "stream": true}),
    );
    assert!(text.contains("response.output_text.delta"), "{text}");
    assert!(text.contains("response.completed"), "{text}");
    let (answer, text) = ask(&stand_in, "/api/chat", json!({"messages": hello()}));
    assert_eq!(answer.content_type, "application/x-ndjson");
    assert!(
        text.lines().last().unwrap().contains(r#""done":true"#),
        "{text}"
    );
}

#[test]
fn a_call_line_calls_each_tool_it_names_then_answers() {
    let stand_in = cued("said-ok");
    let tools = json!([{"type": "function", "function": {"name": "notepad__remember"}},
        {"type": "function", "function": {"name": "file_write"}}]);
    let asked = json!({"role": "user",
        "content": "Do this.\n> cue-call remember {\"text\": \"tea\"}\ncue-call write {\"path\": \"a\"}"});
    let first = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": [asked], "tools": tools}),
    );
    let calls = &first["choices"][0]["message"]["tool_calls"];
    assert_eq!(calls[0]["function"]["name"], "notepad__remember");
    assert_eq!(calls[0]["function"]["arguments"], r#"{"text":"tea"}"#);
    assert_eq!(calls[1]["function"]["name"], "file_write");
    assert_ne!(calls[0]["id"], calls[1]["id"]);
    let then = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": [asked, {"role": "assistant", "tool_calls": calls},
            {"role": "tool", "content": "done"}], "tools": tools}),
    );
    assert_eq!(then["choices"][0]["message"]["content"], "said-ok");
}

/// A results line says back what its cued calls returned, in each
/// format, so a caller with only the answer reads what a tool gave.
#[test]
fn a_results_line_says_what_its_calls_returned() {
    let stand_in = cued("ok");
    let cue = "Read it.\ncue-call read {\"file_path\": \"a.md\"}\ncue-results";
    let asked = json!({"role": "user", "content": cue});
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": [asked, {"role": "assistant", "tool_calls": []},
            {"role": "tool", "content": "word-1"}, {"role": "tool", "content": [{"type": "text", "text": "word-2"}]}]}),
    );
    assert_eq!(chat["choices"][0]["message"]["content"], "word-1\nword-2");
    let messages = whole(
        &stand_in,
        "/v1/messages",
        json!({"messages": [asked, {"role": "assistant", "content": []},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": "word-3"}]}]}),
    );
    assert_eq!(messages["content"][0]["text"], "word-3");
    let responses = whole(
        &stand_in,
        "/v1/responses",
        json!({"input": [asked, {"type": "function_call_output", "output": "word-4"}]}),
    );
    assert_eq!(responses["output"][0]["content"][0]["text"], "word-4");
    // Without the line, the turn after the results says `otherwise`; with
    // no `results` cue in the script, the line is only words.
    let plain = json!({"role": "user", "content": "cue-call read {}"});
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": [plain, {"role": "tool", "content": "word-1"}]}),
    );
    assert_eq!(chat["choices"][0]["message"]["content"], "ok");
    let off = StandIn::from_toml("[cues]\ncall = \"cue-call\"").unwrap();
    let chat = whole(
        &off,
        "/v1/chat/completions",
        json!({"messages": [asked, {"role": "tool", "content": "word-1"}]}),
    );
    assert_eq!(chat["choices"][0]["message"]["content"], "ok");
}

/// A holds line says whether the instructions hold its text, in each
/// format's place for them.
#[test]
fn a_holds_line_says_whether_the_instructions_hold_its_text() {
    let stand_in = cued("ok");
    let asked = |text: &str| json!({"role": "user", "content": format!("Look.\ncue-holds {text}")});
    let chat = |text: &str| {
        whole(
            &stand_in,
            "/v1/chat/completions",
            json!({"messages": [{"role": "system", "content": "Skills: test-word says W-1."}, asked(text)]}),
        )["choices"][0]["message"]["content"]
            .clone()
    };
    assert_eq!(chat("W-1"), "holds W-1");
    // The owner's own words never count as the instructions'.
    assert_eq!(chat("W-2"), "lacks W-2");
    let messages = whole(
        &stand_in,
        "/v1/messages",
        json!({"system": [{"type": "text", "text": "End with T-1."}], "messages": [asked("T-1")]}),
    );
    assert_eq!(messages["content"][0]["text"], "holds T-1");
    let responses = whole(
        &stand_in,
        "/v1/responses",
        json!({"instructions": "End with T-2.", "input": [asked("T-2")]}),
    );
    assert_eq!(responses["output"][0]["content"][0]["text"], "holds T-2");
    let off = StandIn::default();
    let chat = whole(
        &off,
        "/v1/chat/completions",
        json!({"messages": [asked("W-1")]}),
    );
    assert_eq!(chat["choices"][0]["message"]["content"], "ok");
}

#[test]
fn anthropic_calls_are_tool_use_blocks() {
    let stand_in = cued("ok");
    let body = json!({"messages": [{"role": "user", "content": "cue-call search {\"q\": 1}"}],
        "tools": [{"name": "web_search"}]});
    let answer = whole(&stand_in, "/v1/messages", body);
    assert_eq!(answer["stop_reason"], "tool_use");
    assert_eq!(answer["content"][0]["name"], "web_search");
    assert_eq!(answer["content"][0]["input"], json!({"q": 1}));
}

#[test]
fn a_cue_whose_arguments_arent_json_says_so() {
    let stand_in = cued("ok");
    let body = json!({"messages": [{"role": "user", "content": "cue-call search {q"}],
        "tools": [{"name": "web_search"}]});
    let answer = whole(&stand_in, "/v1/messages", body);
    let said = answer["content"][0]["text"].as_str().unwrap();
    assert!(
        said.starts_with("cue-call search: its arguments aren't JSON"),
        "{said}"
    );
}

/// A script that declares no cues has none: a person's message holding
/// what reads as a cue elsewhere is only words, answered `otherwise`.
#[test]
fn a_script_with_no_cues_hears_none() {
    let stand_in = StandIn::default();
    let tools = json!([{"name": "web_search"}]);
    for words in [
        "test-call search {\"q\": 1}",
        "test-holds ok",
        "cue-call search {}",
        "cue-holds ok",
    ] {
        let body = json!({"messages": [{"role": "user", "content": words}], "tools": tools});
        let answer = whole(&stand_in, "/v1/messages", body);
        assert_eq!(answer["stop_reason"], "end_turn", "{words}: {answer}");
        assert_eq!(answer["content"][0]["text"], "ok", "{words}: {answer}");
    }
    for words in ["test-results", "cue-results"] {
        let asked = json!({"role": "user", "content": words});
        let chat = whole(
            &stand_in,
            "/v1/chat/completions",
            json!({"messages": [asked, {"role": "tool", "content": "word-1"}]}),
        );
        assert_eq!(chat["choices"][0]["message"]["content"], "ok", "{words}");
    }
}

#[test]
fn a_rule_calls_its_tool_then_says_its_answer() {
    let stand_in = StandIn::from_toml(
        r#"
        [[rules]]
        when = "todo.txt"
        tool = "write|edit"
        arguments = { path = "todo.txt" }
        say = "Saved."
        no_tool = "I can't write files."
        "#,
    )
    .unwrap();
    let asked = json!({"role": "user", "content": "Save todo.txt"});
    let with = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": [asked], "tools": [{"function": {"name": "file_write"}}]}),
    );
    assert_eq!(
        with["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
        "file_write"
    );
    let without = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": [asked]}),
    );
    assert_eq!(
        without["choices"][0]["message"]["content"],
        "I can't write files."
    );
}

#[test]
fn it_echoes_a_mark_and_replies_exactly() {
    let stand_in = StandIn::new(Script {
        echo: Some(r"\[bench [^\]]*\]".into()),
        ..Script::default()
    })
    .unwrap();
    let chat = |content: &str| {
        whole(
            &stand_in,
            "/v1/chat/completions",
            json!({"messages": [{"role": "user", "content": content}]}),
        )["choices"][0]["message"]["content"]
            .clone()
    };
    assert_eq!(
        chat("[bench mini 3] What did we plan?"),
        "ok [bench mini 3]"
    );
    assert_eq!(chat("Reply with exactly: yes."), "yes");
    assert_eq!(chat("Reply with exactly BEFORE_RETURN."), "BEFORE_RETURN");
}

#[test]
fn it_recalls_a_word_told_earlier() {
    let stand_in = StandIn::default();
    let said = |messages: Value| {
        whole(&stand_in, "/v1/messages", json!({"messages": messages}))["content"][0]["text"]
            .clone()
    };
    assert_eq!(
        said(json!([{"role": "user", "content": "What was the word?"}])),
        "I wasn't told that."
    );
    assert_eq!(
        said(json!([{"role": "user", "content": "Remember the word kumquat."}])),
        "kumquat"
    );
    assert_eq!(
        said(
            json!([{"role": "user", "content": "Remember the word kumquat."},
            {"role": "assistant", "content": "kumquat"},
            {"role": "user", "content": "What was the word?"}])
        ),
        "kumquat"
    );
}

#[test]
fn a_fault_meets_its_count_of_inferences_then_it_answers() {
    let stand_in = StandIn::from_toml(
        r#"
        delay_ms = 7
        fault = { kind = "status", status = 529, count = 2 }
        "#,
    )
    .unwrap();
    let body = json!({"messages": hello()});
    // A list of models never meets it.
    assert_eq!(stand_in.answer(&Request::get("/v1/models")).status, 200);
    assert_eq!(ask(&stand_in, "/v1/messages", body.clone()).0.status, 529);
    assert_eq!(ask(&stand_in, "/v1/messages", body.clone()).0.status, 529);
    let (answer, _) = ask(&stand_in, "/v1/messages", body);
    assert_eq!(answer.status, 200);
    assert_eq!(answer.delay, Duration::from_millis(7));
    stand_in
        .set(toml_script(r#"fault = { kind = "hang", ms = 50 }"#).unwrap())
        .unwrap();
    let (answer, _) = ask(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert_eq!(
        (answer.status, answer.delay),
        (200, Duration::from_millis(50))
    );
}

#[test]
fn a_script_its_declaration_refuses_is_refused() {
    assert!(StandIn::from_toml("pieces = 0").is_err());
    assert!(StandIn::from_toml("echo = \"[\"").is_err());
    assert!(StandIn::from_toml("unknown = 1").is_err());
}

#[test]
fn its_list_names_each_model_and_its_window() {
    let stand_in = StandIn::from_toml(r#"models = ["test-standin", "test-standin-b"]"#).unwrap();
    let list: Value =
        serde_json::from_slice(&stand_in.answer(&Request::get("/v1/models")).body()).unwrap();
    assert_eq!(list["data"][1]["id"], "test-standin-b");
    assert_eq!(list["data"][0]["context_length"], 65536);
    let tags: Value =
        serde_json::from_slice(&stand_in.answer(&Request::get("/api/tags")).body()).unwrap();
    assert_eq!(tags["models"][0]["name"], "test-standin");
}

/// Over HTTP, as a client with only an address reaches it: a request
/// whole and one streamed in chunks, on one kept connection.
#[test]
fn it_answers_over_http() {
    use std::io::{Read, Write};
    let stand_in = StandIn::default();
    let listening = stand_in.listen(0).unwrap();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", listening.port())).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body = json!({"model": "m", "messages": hello(), "stream": true}).to_string();
    write!(
        s,
        "POST /v1/chat/completions?x=1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut got = String::new();
    s.read_to_string(&mut got).unwrap();
    assert!(got.starts_with("HTTP/1.1 200 OK\r\n"), "{got}");
    assert!(got.contains("Transfer-Encoding: chunked"), "{got}");
    assert!(got.contains(r#"{"content":"ok"}"#), "{got}");
    assert!(
        listening.failures().is_empty(),
        "{:?}",
        listening.failures()
    );
    assert_eq!(stand_in.asked()[0].path, "/v1/chat/completions");
}

/// A harness may split the owner's turn into a question and its context:
/// both are read together, and no earlier turn's words, in every format,
/// and a tool's result after it is seen.
#[test]
fn the_owners_turn_is_read_alone_in_every_format() {
    for path in [
        "/v1/chat/completions",
        "/api/chat",
        "/v1/messages",
        "/v1/responses",
    ] {
        let messages = json!([
            {"role": "user", "content": "[bench previous] old question"},
            {"role": "assistant", "content": "ok [bench previous]"},
            {"role": "user", "content": "[bench current] current question"},
            {"role": "user", "content": "Additional runtime context: no active tasks"}
        ]);
        let body = json!({"messages": messages, "input": messages});
        let read = turn::read(path, &body);
        assert!(
            read.text.contains("[bench current]"),
            "{path}: {}",
            read.text
        );
        assert!(!read.text.contains("previous"), "{path}: an earlier turn");
        assert!(!read.answered, "{path}");
        let mut with_result = body.clone();
        let (field, result) = if path.ends_with("/responses") {
            (
                "input",
                json!({"type": "function_call_output", "call_id": "call", "output": "done"}),
            )
        } else if path.ends_with("/messages") {
            (
                "messages",
                json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "call", "content": "done"}]}),
            )
        } else {
            (
                "messages",
                json!({"role": "tool", "tool_call_id": "call", "content": "done"}),
            )
        };
        with_result[field].as_array_mut().unwrap().push(result);
        let read = turn::read(path, &with_result);
        assert!(read.answered, "{path}: lost the tool answer");
        assert!(read.text.contains("[bench current]"), "{path}");
    }
}

/// Over HTTP, a request's headers are kept beside it, and an answer held
/// is kept but sent only once let go.
#[test]
fn it_keeps_headers_and_holds_answers_until_let_go() {
    use std::io::{Read, Write};
    let stand_in = StandIn::new(Script {
        held: ScriptHeld::Whole,
        ..Script::default()
    })
    .unwrap();
    let listening = stand_in.listen(0).unwrap();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", listening.port())).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body = json!({"messages": hello()}).to_string();
    write!(
        s,
        "POST /v1/messages HTTP/1.1\r\nHost: x\r\nX-Api-Key: sk-one\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let kept =
        link_test_kit::wait::eventually("the held request kept", Duration::from_secs(10), || {
            stand_in.inferences().pop()
        });
    assert_eq!(kept.header("x-api-key"), Some("sk-one"));
    assert_eq!(kept.header("X-API-KEY"), Some("sk-one"));
    s.set_nonblocking(true).unwrap();
    let mut early = [0u8; 1];
    assert!(
        s.read(&mut early).is_err(),
        "an answer came while it was held"
    );
    s.set_nonblocking(false).unwrap();
    stand_in.let_go();
    let mut got = String::new();
    s.read_to_string(&mut got).unwrap();
    assert!(got.starts_with("HTTP/1.1 200 OK\r\n"), "{got}");
    assert!(stand_in.answer(&Request::get("/v1/models")).status == 200);
}

/// Answers let go hold again past the first `n` the caller lets go only:
/// one turn's answers go, and the next turn's are held.
#[test]
fn answers_let_go_are_held_again_past_those_let_go_only() {
    use std::io::Read;
    let stand_in = StandIn::new(Script {
        held: ScriptHeld::Whole,
        ..Script::default()
    })
    .unwrap();
    let listening = stand_in.listen(0).unwrap();
    let body = json!({"messages": hello()});
    stand_in.let_go();
    let first = read_all(over_http(listening.port(), "/v1/messages", &body));
    assert!(first.starts_with("HTTP/1.1 200 OK\r\n"), "{first}");
    stand_in.let_go_only(1);
    let mut s = over_http(listening.port(), "/v1/messages", &body);
    link_test_kit::wait::eventually("the second request kept", Duration::from_secs(10), || {
        (stand_in.inferences().len() == 2).then_some(())
    });
    s.set_nonblocking(true).unwrap();
    let mut early = [0u8; 1];
    assert!(s.read(&mut early).is_err(), "the second came though held");
    s.set_nonblocking(false).unwrap();
    stand_in.let_go_up_to(2);
    assert!(read_all(s).starts_with("HTTP/1.1 200 OK\r\n"));
}

/// A script's usage is what each format reports, in its own words; with
/// none, its own count.
#[test]
fn its_usage_is_the_scripts_where_it_says() {
    let counted = StandIn::default();
    let chat = whole(
        &counted,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert_eq!(chat["usage"]["completion_tokens"], 5);
    let stand_in = StandIn::new(Script {
        usage: Usage {
            input: Some(12),
            output: Some(3),
            cached: Some(8),
            ..Usage::default()
        },
        ..Script::default()
    })
    .unwrap();
    let anthropic = whole(&stand_in, "/v1/messages", json!({"messages": hello()}));
    assert_eq!(anthropic["usage"]["input_tokens"], 12);
    assert_eq!(anthropic["usage"]["output_tokens"], 3);
    assert_eq!(anthropic["usage"]["cache_read_input_tokens"], 8);
    let (_, streamed) = ask(
        &stand_in,
        "/v1/messages",
        json!({"messages": hello(), "stream": true}),
    );
    assert!(
        streamed.contains(r#""usage":{"output_tokens":3}"#),
        "{streamed}"
    );
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert_eq!(chat["usage"]["prompt_tokens"], 12);
    assert_eq!(chat["usage"]["completion_tokens"], 3);
    assert_eq!(chat["usage"]["prompt_tokens_details"]["cached_tokens"], 8);
    let (_, streamed) = ask(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello(), "stream": true}),
    );
    assert!(streamed.contains(r#""total_tokens":15"#), "{streamed}");
    let responses = whole(&stand_in, "/v1/responses", json!({"input": "hi"}));
    assert_eq!(responses["usage"]["input_tokens"], 12);
    assert_eq!(
        responses["usage"]["input_tokens_details"]["cached_tokens"],
        8
    );
    let ollama = whole(
        &stand_in,
        "/api/chat",
        json!({"messages": hello(), "stream": false}),
    );
    assert_eq!(ollama["prompt_eval_count"], 12);
    assert_eq!(ollama["eval_count"], 3);
}

/// Over HTTP, `request` sent to the stand-in at `port`, and its whole
/// answer as it came, read until its connection closes.
fn over_http(port: u16, path: &str, body: &Value) -> std::net::TcpStream {
    use std::io::Write;
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body = body.to_string();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    s
}

fn read_all(mut s: std::net::TcpStream) -> String {
    use std::io::Read;
    let mut got = Vec::new();
    // A stream cut short ends without its last chunk: what came is read.
    let _cut = s.read_to_end(&mut got);
    String::from_utf8_lossy(&got).into_owned()
}

/// Each request is answered as its number says, past them as the rest of
/// the script says; `{n}` is its number, `{result}` its last tool result,
/// a call keeps the ID it's given, and events go as they are.
#[test]
fn answers_go_by_the_requests_number() {
    let stand_in = StandIn::new(Script {
        otherwise: "Answer {n}".into(),
        answers: vec![
            declared::Answer {
                calls: vec![declared::Call {
                    name: "memory__search".into(),
                    arguments: Some(json!({"query": "x"})),
                    id: Some("read-1".into()),
                }],
                ..declared::Answer::default()
            },
            declared::Answer {
                say: "Found {result}".into(),
                ..declared::Answer::default()
            },
            declared::Answer {
                events: Some(vec![json!({"choices": [{"delta": {"content": "raw"}}]})]),
                ..declared::Answer::default()
            },
        ],
        ..Script::default()
    })
    .unwrap();
    let chat = |messages: Value| {
        whole(
            &stand_in,
            "/v1/chat/completions",
            json!({"messages": messages}),
        )
    };
    let first = chat(hello());
    assert_eq!(
        first["choices"][0]["message"]["tool_calls"][0]["id"],
        "read-1"
    );
    let answered = json!([{"role": "user", "content": "hi"},
        {"role": "assistant", "tool_calls": [{"id": "read-1"}]},
        {"role": "tool", "tool_call_id": "read-1", "content": "the note"}]);
    assert_eq!(
        chat(answered)["choices"][0]["message"]["content"],
        "Found the note"
    );
    let (answer, raw) = ask(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert_eq!(answer.content_type, "text/event-stream");
    assert_eq!(
        raw,
        "data: {\"choices\":[{\"delta\":{\"content\":\"raw\"}}]}\n\ndata: [DONE]\n\n"
    );
    assert_eq!(
        chat(hello())["choices"][0]["message"]["content"],
        "Answer 4"
    );
}

/// Its usage counts the request's bytes, caches a share, prices its
/// prompt and reports a cost, or reports none; a filled answer writes
/// all the tokens it may.
#[test]
fn usage_counts_prices_and_fills() {
    let stand_in = StandIn::new(Script {
        otherwise: "go go".into(),
        usage: Usage {
            cached_per: Some(5),
            price: 0.000_001,
            ..Usage::default()
        },
        cues: Cues {
            fill: Some("FILL".into()),
            ..Cues::default()
        },
        ..Script::default()
    })
    .unwrap();
    let body = json!({"messages": hello(), "max_tokens": 7});
    let raw = body.to_string().len();
    let chat = whole(&stand_in, "/v1/chat/completions", body);
    let usage = &chat["usage"];
    assert_eq!(usage["prompt_tokens"], raw / 4);
    assert_eq!(usage["prompt_tokens_details"]["cached_tokens"], raw / 4 / 5);
    let cost = usage["cost"].as_f64().unwrap();
    assert!(
        (cost - (raw / 4) as f64 * 0.000_001).abs() < 1e-12,
        "{cost}"
    );
    let kept = stand_in.inferences()[0].usage.clone().unwrap();
    assert_eq!(kept["prompt_tokens"], usage["prompt_tokens"]);
    let filled = whole(
        &stand_in,
        "/v1/messages",
        json!({"messages": [{"role": "user", "content": "FILL it"}], "max_tokens": 3}),
    );
    assert_eq!(filled["content"][0]["text"], "go go go");
    assert_eq!(filled["usage"]["output_tokens"], 3);
    stand_in
        .set(Script {
            usage: Usage {
                cost: Some(0.2),
                ..Usage::default()
            },
            ..Script::default()
        })
        .unwrap();
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert_eq!(chat["usage"]["cost"], 0.2);
    stand_in
        .set(Script {
            usage: Usage {
                costs: false,
                ..Usage::default()
            },
            ..Script::default()
        })
        .unwrap();
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert!(chat["usage"].get("cost").is_none(), "{chat}");
    stand_in
        .set(Script {
            usage: Usage {
                reported: false,
                ..Usage::default()
            },
            ..Script::default()
        })
        .unwrap();
    let chat = whole(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": hello()}),
    );
    assert!(chat.get("usage").is_none(), "{chat}");
    assert_eq!(stand_in.inferences()[4].usage, None);
}

/// Its list names priced models as OpenRouter does, after its own.
#[test]
fn its_list_prices_models_as_openrouter_does() {
    let stand_in = StandIn::new(Script {
        priced: vec![Priced {
            id: "maker/model".into(),
            window: 1000,
            prompt: "0.000001".into(),
            completion: "0.000002".into(),
            request: Some("0.005".into()),
            image: None,
            web_search: None,
            most: Some(64),
        }],
        ..Script::default()
    })
    .unwrap();
    let listed = stand_in.answer(&Request::get("/v1/models"));
    let listed: Value = serde_json::from_slice(&listed.body()).unwrap();
    let priced = &listed["data"][1];
    assert_eq!(listed["data"][0]["id"], "stand-in");
    assert_eq!(priced["id"], "maker/model");
    assert_eq!(priced["context_length"], 1000);
    assert_eq!(
        priced["pricing"],
        json!({"prompt": "0.000001", "completion": "0.000002", "request": "0.005"})
    );
    assert_eq!(priced["top_provider"]["max_completion_tokens"], 64);
}

/// A path no client may ask is answered 404 and kept as a failure.
#[test]
fn a_forbidden_path_asked_is_a_failure() {
    let stand_in = StandIn::new(Script {
        forbidden: vec!["/api/pull".into()],
        ..Script::default()
    })
    .unwrap();
    assert!(stand_in.failures().is_empty());
    let (answer, _) = ask(&stand_in, "/api/pull", json!({"name": "m"}));
    assert_eq!(answer.status, 404);
    assert_eq!(stand_in.failures().len(), 1, "{:?}", stand_in.failures());
}

/// Cue words: a refusal, a late answer, a hold after the first piece, a
/// cut stream and one that never ends.
#[test]
fn cue_words_refuse_hold_cut_and_never_end() {
    let stand_in = StandIn::new(Script {
        otherwise: "abcdef".into(),
        pieces: 3,
        cues: Cues {
            refuse: Some("REFUSE".into()),
            late: Some("LATE".into()),
            hold: Some("HOLD".into()),
            cut: Some("CUT".into()),
            forever: Some("FOREVER".into()),
            ..Cues::default()
        },
        ..Script::default()
    })
    .unwrap();
    let listening = stand_in.listen(0).unwrap();
    let said =
        |word: &str| json!({"messages": [{"role": "user", "content": word}], "stream": true});
    let refused = read_all(over_http(
        listening.port(),
        "/v1/chat/completions",
        &said("REFUSE"),
    ));
    assert!(refused.starts_with("HTTP/1.1 429"), "{refused}");
    assert!(refused.contains("slow down"), "{refused}");
    // Late: nothing of it, its request kept, until let go.
    let late = over_http(listening.port(), "/v1/chat/completions", &said("LATE"));
    let kept = |n: usize| {
        link_test_kit::wait::eventually("the request kept", Duration::from_secs(10), || {
            (stand_in.inferences().len() >= n).then_some(())
        })
    };
    kept(2);
    late.set_nonblocking(true).unwrap();
    assert!(
        std::io::Read::read(&mut &late, &mut [0u8; 1]).is_err(),
        "an answer came while held"
    );
    late.set_nonblocking(false).unwrap();
    stand_in.let_go_one();
    assert!(read_all(late).contains("[DONE]"));
    // Held after its first piece: its head and first piece, then the rest.
    let held = over_http(listening.port(), "/v1/chat/completions", &said("HOLD"));
    let mut first = Vec::new();
    let mut reading = std::io::BufReader::new(&held);
    while !String::from_utf8_lossy(&first).contains("\"ab\"") {
        let mut line = Vec::new();
        std::io::BufRead::read_until(&mut reading, b'\n', &mut line).unwrap();
        first.extend(line);
    }
    stand_in.let_go_up_to(2);
    let mut rest = Vec::new();
    let _ = std::io::Read::read_to_end(&mut reading, &mut rest);
    assert!(String::from_utf8_lossy(&rest).contains("[DONE]"));
    // Cut: two pieces, then the connection closes, its stream unfinished.
    let cut = read_all(over_http(
        listening.port(),
        "/v1/chat/completions",
        &said("CUT"),
    ));
    assert!(cut.contains("\"role\""), "{cut}");
    assert!(
        !cut.contains("[DONE]") && !cut.ends_with("0\r\n\r\n"),
        "{cut}"
    );
    // Forever: its first text again and again, never its end.
    let forever = over_http(listening.port(), "/v1/chat/completions", &said("FOREVER"));
    let mut reading = std::io::BufReader::new(&forever);
    let mut lines = 0;
    while lines < 6 {
        let mut line = String::new();
        std::io::BufRead::read_line(&mut reading, &mut line).unwrap();
        assert!(!line.contains("[DONE]"), "{line}");
        lines += usize::from(line.contains("\"ab\""));
    }
}

/// It hears what its script says in audio, says its window on Link's own
/// route, and keeps when each request came.
#[test]
fn it_hears_audio_and_says_its_window() {
    let stand_in = StandIn::new(Script {
        heard: "buy milk".into(),
        window: 4096,
        shows: true,
        ..Script::default()
    })
    .unwrap();
    let heard = stand_in.answer(&Request {
        method: "POST".into(),
        path: "/v1/audio/transcriptions".into(),
        body: b"--audio--".to_vec(),
    });
    let heard: Value = serde_json::from_slice(&heard.body()).unwrap();
    assert_eq!(heard["text"], "buy milk");
    assert_eq!(stand_in.asked()[0].body, "--audio--");
    let ollama = stand_in.answer(&Request::get("/api/tags"));
    assert_eq!(ollama.status, 200);
    stand_in
        .set(Script {
            ollama: false,
            shows: true,
            window: 4096,
            ..Script::default()
        })
        .unwrap();
    assert_eq!(stand_in.answer(&Request::get("/api/tags")).status, 404);
    let shown = stand_in.answer(&Request::get(SHOW));
    let shown: Value = serde_json::from_slice(&shown.body()).unwrap();
    assert_eq!(shown, json!({"name": "stand-in", "context": 4096}));
    let asked = stand_in.asked();
    assert!(asked[0].at <= asked[1].at);
}
