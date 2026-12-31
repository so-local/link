use std::time::Duration;

use serde_json::{Value, json};

use crate::{Request, StandIn};

fn stand_in(script: &str) -> StandIn {
    StandIn::from_toml(script).unwrap()
}

fn text(stand_in: &StandIn, path: &str, body: Value) -> String {
    String::from_utf8(stand_in.answer(&Request::post(path, &body)).body()).unwrap()
}

fn said(stand_in: &StandIn, messages: Value, tools: Value) -> Value {
    let body = json!({"messages": messages, "tools": tools});
    serde_json::from_str::<Value>(&text(stand_in, "/v1/chat/completions", body)).unwrap()["choices"]
        [0]["message"]
        .clone()
}

#[test]
fn a_slow_cue_streams_its_first_piece_then_the_rest_its_seconds_later() {
    let stand_in = stand_in("otherwise = \"test-ok\"\nslow = \"test-slow\"");
    let streamed = |content: &str| {
        stand_in.answer(&Request::post(
            "/v1/chat/completions",
            &json!({"messages": [{"role": "user", "content": content}], "stream": true}),
        ))
    };
    for cue in ["test-slow 3", "(from your subagent:)\n> test-slow 3"] {
        let answer = streamed(cue);
        assert_eq!(answer.gap, Duration::from_secs(3), "{cue}");
        let body = String::from_utf8(answer.body()).unwrap();
        assert!(body.contains(r#"{"content":"test"}"#), "{body}");
        assert!(body.contains(r#"{"content":"-ok"}"#), "{body}");
    }
    assert_eq!(streamed("please test-slow 3").gap, Duration::ZERO);
}

#[test]
fn a_partway_cue_breaks_the_stream_off_with_an_error() {
    let stand_in = stand_in("otherwise = \"test-ok\"\npartway = \"test-fail-partway\"");
    let messages = json!([{"role": "user", "content": "go on test-fail-partway"}]);
    let chat = text(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": messages, "stream": true}),
    );
    assert!(chat.contains(r#"{"content":"test"}"#), "{chat}");
    assert!(chat.ends_with("\"type\":\"server_error\"}}\n\n"), "{chat}");
    assert!(
        !chat.contains("[DONE]") && !chat.contains(r#""-ok""#),
        "{chat}"
    );
    let anthropic = text(
        &stand_in,
        "/v1/messages",
        json!({"messages": messages, "stream": true}),
    );
    assert!(anthropic.contains("event: error"), "{anthropic}");
    assert!(!anthropic.contains("message_stop"), "{anthropic}");
    let whole = text(
        &stand_in,
        "/v1/chat/completions",
        json!({"messages": messages}),
    );
    assert!(
        whole.contains("test-ok"),
        "a whole answer isn't broken: {whole}"
    );
}

#[test]
fn a_cued_note_is_saved_only_when_asked_and_the_tool_is_offered() {
    let stand_in = stand_in(
        "otherwise = \"test-ok\"\n[notes]\ncue = \"test-note \"\nasked = \"First save anything\"\ntool = \"notepad__remember\"",
    );
    let tools = json!([{"type": "function", "function": {"name": "notepad__remember"}}]);
    let noted = json!({"role": "user", "content": "test-note My locker code is 4471."});
    assert!(said(&stand_in, json!([noted]), tools.clone())["tool_calls"].is_null());
    let save = json!({"role": "user",
        "content": "[Link: everything above will leave the window. First save anything worth keeping.]"});
    let saving = said(&stand_in, json!([noted, save]), tools.clone());
    let call = &saving["tool_calls"][0]["function"];
    assert_eq!(call["name"], "notepad__remember");
    assert_eq!(call["arguments"], r#"{"note":"My locker code is 4471."}"#);
    let saved = json!([noted, save, saving, {"role": "tool", "content": "saved"}]);
    assert!(said(&stand_in, saved, tools)["tool_calls"].is_null());
    assert!(said(&stand_in, json!([noted, save]), json!([]))["tool_calls"].is_null());
}

#[test]
fn a_request_to_judge_a_goal_is_judged_by_whether_it_holds() {
    let stand_in = stand_in(
        "[judge]\nasked = \"You judge whether\"\nholds = \"test-holds\"\nholding = \"HOLDS test-judged\"\ngoing = \"GOING test-judged\"",
    );
    let judged = |goal: &str| {
        let body = json!({"system": "You judge whether an agent's goal holds.",
            "messages": [{"role": "user", "content": format!("The goal:\n{goal}")}]});
        serde_json::from_str::<Value>(&text(&stand_in, "/v1/messages", body)).unwrap()["content"][0]
            ["text"]
            .clone()
    };
    assert_eq!(judged("test-holds"), "HOLDS test-judged");
    assert_eq!(judged("the tests pass"), "GOING test-judged");
}

/// A status cue refuses the turn as a provider does, with its status and
/// an error naming its message, even quoted; never cued in other words.
#[test]
fn a_status_cue_refuses_as_a_provider_does() {
    let stand_in = stand_in("otherwise = \"test-ok\"\nstatus = \"test-status\"");
    let asked = |content: &str| {
        stand_in.answer(&Request::post(
            "/v1/chat/completions",
            &json!({"messages": [{"role": "user", "content": content}]}),
        ))
    };
    let refused = asked("test-status 429 rate limit reached");
    assert_eq!(refused.status, 429);
    let error: Value = serde_json::from_str(&String::from_utf8(refused.body()).unwrap()).unwrap();
    assert_eq!(error["error"]["message"], "rate limit reached");
    assert_eq!(asked("> test-status 529 busy").status, 529);
    assert_eq!(asked("please test-status 500").status, 200);
}
