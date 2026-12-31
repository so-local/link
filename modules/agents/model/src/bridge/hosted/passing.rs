//! What of a request passes with a provider's own tools off: the fields,
//! blocks, tools and files that are declared, and nothing else.

use super::tests::{key, sent, wired};
use super::{Prepared, prepare};
use link_model_contract::route::{At, ModelKey};
use serde_json::{Value, json};

const CHAT: &str = "/v1/chat/completions";
const RESPONSES: &str = "/v1/responses";
const MESSAGES: &str = "/v1/messages";

fn asked_at(key: &ModelKey, path: &str, body: &Value, listed: bool) -> Result<Prepared, String> {
    let route = match key.at {
        Some(_) => "/_link/model-at",
        None => "/_link/model",
    };
    let head = format!("POST {route}{path} HTTP/1.1\r\nContent-Length: 1\r\n\r\n");
    let body = serde_json::to_vec(body).unwrap();
    prepare(key, &wired(head.as_bytes()), &body, listed)
}

fn asked(provider: &str, path: &str, body: &Value) -> Result<Prepared, String> {
    asked_at(&key(provider), path, body, false)
}

fn read_sent(prepared: &Prepared) -> Value {
    serde_json::from_str(sent(prepared).split_once("\r\n\r\n").unwrap().1).unwrap()
}

/// What `provider` is sent for `body`, without what Link adds to every
/// request to OpenRouter.
fn passed(provider: &str, path: &str, body: &Value) -> Value {
    let prepared = asked(provider, path, body).unwrap_or_else(|why| panic!("{body}: {why}"));
    let mut sent = read_sent(&prepared);
    if provider == "openrouter" {
        let sent = sent.as_object_mut().unwrap();
        sent.remove("provider");
        if body.get("plugins").is_none() {
            sent.remove("plugins");
        }
    }
    sent
}

/// A key for OpenRouter's own address, with the API of `provider`.
fn at_openrouter(provider: &str) -> ModelKey {
    let base = match provider {
        "anthropic" => "https://openrouter.ai/api",
        _ => "https://openrouter.ai/api/v1",
    };
    ModelKey {
        at: Some(At::new(provider, base).unwrap().into()),
        ..key(provider)
    }
}

/// A summary of a conversation carries the tools it changed: the
/// provider's own are taken out there too.
#[test]
fn a_summary_brings_no_tool_of_the_providers() {
    let added = |definition: Value| {
        json!({"type": "tool_addition",
            "tool": {"type": "tool_definition", "definition": definition}})
    };
    let own = json!({"name": "read", "input_schema": {"type": "object"}});
    let web = json!({"type": "web_search_20260209", "name": "web_search"});
    let summary = |changes: Value| {
        json!({"model": "m", "messages": [
            {"role": "user", "content": [
                {"type": "compaction", "content": "So far", "tool_changes": changes}]},
        ]})
    };
    for path in [MESSAGES, "/v1/messages/count_tokens"] {
        assert_eq!(
            passed(
                "anthropic",
                path,
                &summary(json!([added(web.clone()), added(own.clone())]))
            ),
            summary(json!([added(own.clone())])),
            "{path}"
        );
    }
}

/// A block or a field no shape names is dropped wherever it is, and what
/// is around it stays.
#[test]
fn what_no_shape_names_is_dropped() {
    let text = json!({"type": "text", "text": "hi"});
    let said =
        |blocks: Value| json!({"model": "m", "messages": [{"role": "user", "content": blocks}]});
    let tomorrow = json!({"type": "a_block_of_tomorrow", "tools": [{"type": "web_search"}]});
    let mut odd = text.clone();
    odd["a_field_of_tomorrow"] = json!({"url": "https://x.example/"});
    for (provider, path) in [
        ("anthropic", MESSAGES),
        ("openai", CHAT),
        ("openrouter", CHAT),
    ] {
        assert_eq!(
            passed(provider, path, &said(json!([tomorrow, odd]))),
            said(json!([text])),
            "{provider}"
        );
    }
    let result = |inside: Value| {
        said(json!([{"type": "tool_result", "tool_use_id": "t", "content": inside}]))
    };
    assert_eq!(
        passed("anthropic", MESSAGES, &result(json!([tomorrow, text]))),
        result(json!([text]))
    );
    let input = |items: Value| json!({"model": "m", "input": items});
    let message = |content: Value| json!({"role": "user", "content": content});
    let words = json!({"type": "input_text", "text": "hi"});
    for provider in ["openai", "openrouter"] {
        assert_eq!(
            passed(
                provider,
                RESPONSES,
                &input(json!([tomorrow, message(json!([tomorrow, words]))]))
            ),
            input(json!([message(json!([words]))])),
            "{provider}"
        );
    }
}

/// A shell OpenRouter would run on its own servers goes to none of them,
/// and OpenAI keeps only one that says it's the program's.
#[test]
fn a_shell_is_the_programs_own_or_dropped() {
    let read = json!({"type": "function", "name": "read"});
    let local = json!({"type": "shell", "environment": {"type": "local"}});
    let asks = |tools: Value| json!({"model": "a/b", "input": "hi", "tools": tools});
    let shells = asks(json!([
        read, {"type": "shell"}, {"type": "shell", "environment": null}, {"type": "local_shell"},
        {"type": "shell", "environment": {"type": "container_auto"}}, local,
    ]));
    assert_eq!(
        passed("openai", RESPONSES, &shells)["tools"],
        json!([read, {"type": "local_shell"}, local])
    );
    assert_eq!(
        passed("openrouter", RESPONSES, &shells),
        asks(json!([read]))
    );
    let prepared = asked_at(&at_openrouter("openai"), RESPONSES, &shells, false).unwrap();
    assert_eq!(read_sent(&prepared)["tools"], json!([read]));
}

/// OpenRouter is OpenRouter however it's reached: at an address with
/// another API's key, its own rules hold.
#[test]
fn openrouter_at_an_address_keeps_its_rules() {
    for (provider, path) in [
        ("openai", CHAT),
        ("openai", RESPONSES),
        ("anthropic", MESSAGES),
    ] {
        let key = at_openrouter(provider);
        let searches = json!({"model": "perplexity/sonar"});
        let why = asked_at(&key, path, &searches, true).expect_err(path);
        assert!(why.contains("searches the web"), "{why}");
        let plain = json!({"model": "a/b", "plugins": [{"id": "fusion"}]});
        let sent = read_sent(&asked_at(&key, path, &plain, true).expect(path));
        assert_eq!(
            sent["provider"],
            json!({"data_collection": "deny"}),
            "{path}"
        );
        assert_eq!(sent["plugins"][0]["id"], "web", "{path}");
        assert_eq!(sent["plugins"][0]["enabled"], false, "{path}");
    }
}

/// Where a file's address may be, only the file itself passes, whatever
/// way an address is written.
#[test]
fn only_a_file_itself_passes_where_its_address_may_be() {
    let image = |url: &Value| {
        json!({"model": "a/b", "messages": [{"role": "user", "content": [
            {"type": "image_url", "image_url": {"url": url}}]}]})
    };
    for written in [
        "\u{1}https://x.example/",
        "https:/x.example",
        "https:x.example",
        "ht\ntps://x.example/",
        "//x.example/",
        "//host/",
        "gs://bucket/a.png",
        "file:///etc/passwd",
        "\\\\host\\a",
        " data:image/png;base64,AAAA",
    ] {
        for provider in ["openai", "openrouter"] {
            let why = asked(provider, CHAT, &image(&json!(written))).expect_err(written);
            assert!(why.contains("would fetch"), "{written:?}: {why}");
        }
        let lists = json!({"model": "a/b", "messages": [],
            "image_config": {"super_resolution_references": ["AAAA", written]}});
        let why = asked("openrouter", CHAT, &lists).expect_err(written);
        assert!(why.contains("would fetch"), "{written:?}: {why}");
    }
    // An MP3's own first bytes are written `//`.
    let sound = format!("//uQ{}", "A".repeat(4096));
    for inline in [
        "data:image/png;base64,AAAA",
        "DATA:image/png;base64,AAAA",
        "/9j/4AAQ",
        "",
        &sound,
    ] {
        let body = image(&json!(inline));
        assert_eq!(passed("openai", CHAT, &body), body, "{inline:.20}");
    }
}

/// A body that isn't an object says nothing that can be checked.
#[test]
fn a_body_that_is_a_list_is_refused() {
    let body = json!([{"model": "a/b", "tools": [{"type": "web_search"}]}]);
    for (provider, path) in [
        ("anthropic", MESSAGES),
        ("openai", RESPONSES),
        ("openrouter", CHAT),
    ] {
        let why = asked(provider, path, &body).expect_err(provider);
        assert!(why.contains("isn't a JSON object"), "{provider}: {why}");
    }
}

/// OpenRouter's search, which an account can turn on for every request, is
/// turned off in each, and the one plugin that only picks a model stays.
#[test]
fn openrouter_is_told_to_search_nothing() {
    let off = json!({"id": "web", "enabled": false});
    let sent = |body: &Value, path: &str| read_sent(&asked("openrouter", path, body).unwrap());
    for path in [CHAT, RESPONSES] {
        assert_eq!(
            sent(&json!({"model": "a/b"}), path)["plugins"],
            json!([off]),
            "{path}"
        );
    }
    let picks = json!({"id": "pareto-router", "min_coding_score": 0.5});
    let mut more = picks.clone();
    more["a_field_of_tomorrow"] = json!(1);
    let body = json!({"model": "openrouter/pareto-code", "messages": [], "plugins": [
        more, {"id": "web"}, {"id": "web", "enabled": true}, {"id": "fusion"}, {"id": "file-parser"}]});
    assert_eq!(sent(&body, CHAT)["plugins"], json!([picks, off]));
}

/// The tools a harness runs itself, and a clock that only tells the time.
#[test]
fn what_the_program_runs_itself_stays() {
    let tools = json!([{"type": "computer"}, {"type": "clock"},
        {"type": "computer_use_preview", "display_width": 9, "display_height": 9, "environment": "linux"},
        {"type": "apply_patch"}]);
    let body = json!({"model": "a/b", "input": "hi", "tools": tools});
    for provider in ["openai", "openrouter"] {
        assert_eq!(passed(provider, RESPONSES, &body), body, "{provider}");
    }
    let body = json!({"model": "m", "messages": [], "tools": [
        {"type": "browser_toolset_20260801", "configs": {"zoom": {"enabled": false}}},
        {"type": "computer_toolset_20260801"},
        {"type": "wait_20261101", "name": "wait", "max_wait_seconds": 60},
        {"type": "computer_20251124", "name": "computer", "display_width_px": 9, "display_height_px": 9},
    ]});
    assert_eq!(passed("anthropic", MESSAGES, &body), body);
}

/// `body` with `field` added is sent as `body` is.
fn dropped(provider: &str, path: &str, body: &Value, field: &str, value: Value) {
    let mut with = body.clone();
    with[field] = value;
    assert_eq!(
        passed(provider, path, &with),
        passed(provider, path, body),
        "{provider} {path} {field}"
    );
}

/// A body Link can't read is refused, whatever its key allows, and one said
/// to be as it is passes without the saying.
#[test]
fn a_compressed_body_is_refused() {
    let body = br#"{"model": "m", "messages": []}"#;
    for server_tools in [false, true] {
        let key = ModelKey {
            server_tools,
            ..key("openai")
        };
        let asked = |coding: &str| {
            let head = format!(
                "POST /_link/model{CHAT} HTTP/1.1\r\nContent-Encoding: {coding}\r\nContent-Length: 1\r\n\r\n"
            );
            prepare(&key, &wired(head.as_bytes()), body, false)
        };
        for coding in ["gzip", "zstd", "identity, br"] {
            let Err(why) = asked(coding) else {
                panic!("{coding} passed");
            };
            assert!(why.contains("compressed"), "{why}");
        }
        let plain = sent(&asked("identity").unwrap()).to_ascii_lowercase();
        assert!(!plain.contains("content-encoding"), "{plain}");
    }
}

/// Two lengths that differ would have two readers end the body in two places.
#[test]
fn two_lengths_that_differ_are_refused() {
    let asked = |second: &str| {
        let head = format!(
            "POST /_link/model{CHAT} HTTP/1.1\r\nContent-Length: 30\r\nContent-Length: {second}\r\n\r\n"
        );
        let body = br#"{"model": "m", "messages": []}"#;
        prepare(&key("openai"), &wired(head.as_bytes()), body, false)
    };
    assert!(asked("30").is_ok());
    let Err(why) = asked("31") else {
        panic!("two lengths passed");
    };
    assert_eq!(why, "two lengths");
}

/// Only a header someone has looked at reaches the provider: one that picks
/// who pays, or a gateway's own route, is dropped and named.
#[test]
fn a_header_no_list_names_is_dropped() {
    let gateway = At::new("openai", "https://gw.example/v1").unwrap();
    let own = ModelKey {
        at: Some(gateway.into()),
        ..key("openai")
    };
    for (key, path, kept, dropped) in [
        (
            key("openai"),
            CHAT,
            "X-Stainless-Lang",
            "OpenAI-Organization",
        ),
        (key("openai"), CHAT, "Accept", "OpenAI-Project"),
        (
            key("anthropic"),
            MESSAGES,
            "anthropic-beta",
            "anthropic-workspace-id",
        ),
        (key("openrouter"), CHAT, "HTTP-Referer", "X-Of-Tomorrow"),
        (
            key("openrouter"),
            RESPONSES,
            "x-openai-internal-codex-responses-lite",
            "x-codex-turn-metadata",
        ),
        (own, CHAT, "User-Agent", "x-portkey-provider"),
        (
            at_openrouter("anthropic"),
            MESSAGES,
            "anthropic-version",
            "OpenAI-Project",
        ),
    ] {
        let route = match key.at {
            Some(_) => "/_link/model-at",
            None => "/_link/model",
        };
        let head = format!(
            "POST {route}{path} HTTP/1.1\r\n{kept}: one\r\n{dropped}: two\r\nContent-Length: 1\r\n\r\n"
        );
        let body = br#"{"model": "m", "messages": []}"#;
        let made = prepare(&key, &wired(head.as_bytes()), body, false).unwrap();
        let out = sent(&made);
        assert!(out.contains(&format!("\r\n{kept}: one\r\n")), "{out}");
        assert!(!out.contains(dropped), "{out}");
        let named = format!("headers.{}", dropped.to_ascii_lowercase());
        assert!(made.dropped.names().contains(&named.as_str()), "{named}");
    }
}

/// An address that takes no key is sent none, and what the program holds in
/// its place stays here.
#[test]
fn an_address_that_takes_no_key_is_sent_none() {
    for provider in ["openai", "anthropic"] {
        let base = match provider {
            "anthropic" => "https://gw.example",
            _ => "https://gw.example/v1",
        };
        let key = ModelKey {
            key: Default::default(),
            at: Some(At::new(provider, base).unwrap().into()),
            ..key(provider)
        };
        let path = match provider {
            "anthropic" => MESSAGES,
            _ => CHAT,
        };
        let out =
            sent(&asked_at(&key, path, &json!({"model": "m", "messages": []}), false).unwrap());
        let head = out.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
        assert!(
            !head.contains("authorization") && !head.contains("x-api-key"),
            "{head}"
        );
        assert!(!head.contains("link-wire"), "{head}");
    }
}

/// Every API a request's body goes to has its list, and no other does.
#[test]
fn every_api_has_its_fields() {
    let lists = |provider, path| {
        let own = false;
        super::Rules { provider, own }.part(path, "model").is_some()
    };
    for name in ["anthropic", "openai", "openrouter"] {
        for (method, path) in super::provider(name).unwrap().allowed {
            assert_eq!(lists(name, path), *method == "POST", "{name} {path}");
        }
    }
    assert!(!lists("anthropic", "/v1/files"));
}

/// Only a field someone has looked at passes: one that brings the
/// provider's own tools, or that no list names, is dropped.
#[test]
fn a_field_no_list_names_is_dropped() {
    let chat = json!({"model": "maker/model", "messages": []});
    let responses = json!({"model": "maker/model", "input": "hi"});
    let messages = json!({"model": "a-model", "messages": [], "max_tokens": 9});
    for (field, value) in [
        ("deferred_tools", json!([{"type": "openrouter:web_search"}])),
        ("stop_server_tools_when", json!([])),
        ("trace", json!({"trace_id": "t"})),
        ("a_field_of_tomorrow", json!(true)),
    ] {
        dropped("openrouter", CHAT, &chat, field, value.clone());
        dropped("openrouter", RESPONSES, &responses, field, value);
    }
    for (provider, path, body) in [
        ("anthropic", MESSAGES, &messages),
        ("anthropic", "/v1/messages/count_tokens", &messages),
        ("openai", CHAT, &chat),
        ("openai", RESPONSES, &responses),
        ("openai", "/v1/embeddings", &responses),
        ("openrouter", "/v1/completions", &chat),
        ("openrouter", "/v1/embeddings", &responses),
    ] {
        dropped(provider, path, body, "a_field_of_tomorrow", json!({}));
        dropped(provider, path, body, "mcp_servers", json!([]));
    }
    dropped("openai", RESPONSES, &responses, "conversation", json!("c"));
    dropped("openai", RESPONSES, &responses, "background", json!(true));
    // One provider's field isn't another's.
    dropped("openai", CHAT, &chat, "provider", json!({}));
}

/// Every field the harnesses send for their own work passes.
#[test]
fn what_a_harness_sends_passes() {
    let tool = json!({"type": "function", "name": "read"});
    for (provider, path, fields) in [
        (
            "anthropic",
            MESSAGES,
            "system metadata max_tokens thinking temperature stop_sequences \
             context_management safeguards fallback_credit_token cache_control output_config \
             speed thread diagnostics stream service_tier top_p top_k",
        ),
        (
            "openai",
            CHAT,
            "stream stream_options store prompt_cache_key prompt_cache_retention \
             max_completion_tokens max_tokens temperature reasoning_effort metadata \
             service_tier response_format parallel_tool_calls verbosity stop",
        ),
        (
            "openai",
            RESPONSES,
            "instructions previous_response_id parallel_tool_calls reasoning store stream \
             stream_options include service_tier prompt_cache_key text client_metadata \
             access_programs max_output_tokens context_management temperature",
        ),
        (
            "openrouter",
            CHAT,
            "stream stream_options store usage session_id reasoning reasoning_effort verbosity \
             max_tokens max_completion_tokens temperature prompt_cache_key metadata \
             service_tier response_format parallel_tool_calls cache_control top_k",
        ),
        (
            "openrouter",
            RESPONSES,
            "instructions previous_response_id parallel_tool_calls reasoning store stream \
             stream_options include service_tier prompt_cache_key text client_metadata \
             access_programs session_id",
        ),
    ] {
        let mut body = json!({"model": "maker/model", "tools": [tool], "tool_choice": "auto"});
        if path == CHAT {
            body["tools"] = json!([{"type": "function", "function": {"name": "read"}}]);
        }
        if provider == "anthropic" {
            body["tools"] = json!([{"name": "read", "input_schema": {}}]);
            body["tool_choice"] = json!({"type": "auto"});
            body["fallbacks"] = json!([{"model": "another"}]);
        }
        body[if path == RESPONSES {
            "input"
        } else {
            "messages"
        }] = json!([]);
        for field in fields.split_whitespace() {
            body[field] = match field {
                "client_metadata" => json!({"session_id": "kept"}),
                _ => json!("kept"),
            };
        }
        let mut passed = passed(provider, path, &body);
        if provider == "openrouter" {
            // Link's own data rule, added to every request there.
            passed.as_object_mut().unwrap().remove("provider");
        }
        assert_eq!(passed, body, "{provider} {path}");
    }
}

/// Something saved at the provider can bring tools the request never
/// shows, so a request naming it is refused.
#[test]
fn what_is_saved_at_the_provider_is_refused() {
    for (body, word) in [
        (json!({"model": "@preset/mine"}), "preset"),
        (json!({"model": "maker/model@preset/mine"}), "preset"),
        (json!({"model": "maker/model@Preset/mine"}), "preset"),
        (
            json!({"model": "a/b", "models": ["maker/model@preset/mine"]}),
            "preset",
        ),
        (
            json!({"model": "a/b", "fallbacks": [{"model": "a/b@preset/mine"}]}),
            "preset",
        ),
        (json!({"model": "a/b", "preset": "mine"}), "preset"),
        (json!({"model": "openrouter/fusion"}), "searches the web"),
        (
            json!({"model": " OpenRouter/Fusion:free"}),
            "searches the web",
        ),
        (
            json!({"model": "a/b", "models": ["openrouter/fusion"]}),
            "searches the web",
        ),
    ] {
        for path in [CHAT, RESPONSES] {
            let err = asked("openrouter", path, &body).expect_err(&body.to_string());
            assert!(err.contains(word), "{body}: {err}");
        }
    }
    for provider in ["openai", "openrouter"] {
        let body = json!({"model": "a/b", "prompt": {"id": "pmpt_1"}, "input": "hi"});
        let err = asked(provider, RESPONSES, &body).unwrap_err();
        assert!(err.contains("saved prompt"), "{err}");
    }
    // A completion's prompt is its text.
    let body = json!({"model": "a/b", "prompt": "Once"});
    let passed = passed("openrouter", "/v1/completions", &body);
    assert_eq!(passed["prompt"], "Once");
}

/// `:online` is taken out wherever it is in a name.
#[test]
fn a_model_is_asked_offline_wherever_its_name_says_online() {
    let body = json!({
        "model": "maker/model:online:nitro",
        "models": ["a/b:Online", "a/b:nitro:online", "a/online", "a/b:onliner"],
        "messages": [],
    });
    let offline = passed("openrouter", CHAT, &body);
    assert_eq!(offline["model"], "maker/model:nitro");
    assert_eq!(
        offline["models"],
        json!(["a/b", "a/b:nitro", "a/online", "a/b:onliner"])
    );
    // OpenRouter at an address of one's own, by another's API.
    let at = link_model_contract::route::At::new("openai", "https://openrouter.ai/api/v1");
    let key = link_model_contract::route::ModelKey {
        at: Some(at.unwrap().into()),
        ..key("openai")
    };
    let head = b"POST /_link/model-at/v1/chat/completions HTTP/1.1\r\nContent-Length: 1\r\n\r\n";
    let body = serde_json::to_vec(&json!({"model": "a/b:online", "messages": []})).unwrap();
    let prepared = prepare(&key, &wired(head), &body, false).unwrap();
    assert_eq!(read_sent(&prepared)["model"], "a/b");
    // `provider.options` goes unread to whoever runs the model.
    let body = json!({"model": "a/b", "messages": [],
        "provider": {"order": ["x"], "options": {"x": {"web_search": true}}}});
    let provider = read_sent(&asked("openrouter", CHAT, &body).unwrap())["provider"].take();
    assert_eq!(provider, json!({"order": ["x"], "data_collection": "deny"}));
}

/// A conversation can add tools partway: the provider's own are taken
/// out there too, and the program's stay.
#[test]
fn tools_added_in_a_conversation_are_the_programs_own() {
    let own = json!({"type": "function", "name": "read"});
    let web = json!({"type": "web_search"});
    let body = json!({"model": "a/b", "input": [
        {"type": "additional_tools", "role": "developer", "tools": [own, web]},
        {"type": "tool_search_output", "call_id": "c", "tools": [web, own]},
        {"type": "configuration_update", "tools": {
            "add": [{"definition": web}, {"definition": own}, web,
                {"reference": {"type": "function", "name": "read"}}]}},
        {"type": "configuration_update", "tools": {"replace": [{"definition": web}]}},
        {"type": "function_call_output", "call_id": "d", "output": "said"},
    ]});
    for provider in ["openai", "openrouter"] {
        assert_eq!(
            passed(provider, RESPONSES, &body)["input"],
            json!([
                {"type": "additional_tools", "role": "developer", "tools": [own]},
                {"type": "tool_search_output", "call_id": "c", "tools": [own]},
                {"type": "configuration_update", "tools": {
                    "add": [{"definition": own},
                        {"reference": {"type": "function", "name": "read"}}]}},
                {"type": "configuration_update", "tools": {"replace": []}},
                {"type": "function_call_output", "call_id": "d", "output": "said"},
            ])
        );
    }
    let added = |definition: Value| {
        json!({"type": "tool_addition",
            "tool": {"type": "tool_definition", "definition": definition}})
    };
    let own = json!({"name": "read", "input_schema": {}});
    let body = json!({"model": "m", "messages": [{"role": "user", "content": [
        added(json!({"type": "web_search_20260209", "name": "web_search"})),
        added(own.clone()),
        {"type": "text", "text": "hi"},
    ]}]});
    assert_eq!(
        passed("anthropic", MESSAGES, &body)["messages"][0]["content"],
        json!([added(own), {"type": "text", "text": "hi"}])
    );
}

/// A harness's tools grouped by name, and its own search among them,
/// are the program's, so they stay with what's inside them checked.
#[test]
fn a_group_of_the_programs_tools_stays() {
    let own = json!({"type": "function", "name": "read"});
    let body = json!({"model": "a/b", "input": "hi", "tools": [
        {"type": "namespace", "name": "files", "tools": [own, {"type": "web_search"}]},
        {"type": "namespace", "name": "web", "tools": [{"type": "web_search"}]},
        {"type": "tool_search", "execution": "client"},
        {"type": "tool_search"},
        {"type": "openrouter:web_fetch"},
    ]});
    assert_eq!(
        passed("openai", RESPONSES, &body)["tools"],
        json!([
            {"type": "namespace", "name": "files", "tools": [own]},
            {"type": "tool_search", "execution": "client"},
        ])
    );
    let body = json!({"model": "a/b", "input": "hi", "tools": {"type": "web_search"}});
    assert!(passed("openai", RESPONSES, &body).get("tools").is_none());
}

/// A request of each harness's own reaches its provider as it was sent,
/// but for the tools its provider would run. Each in `sent.json` is as its
/// pinned version sends it, its words and names replaced: Claude Code's
/// and Codex's recorded from the program, the others' read from its source.
#[test]
fn each_harness_is_sent_as_it_asks() {
    let sent: Vec<Value> = serde_json::from_str(include_str!("sent.json")).unwrap();
    for request in sent {
        let said = |name: &str| request[name].as_str().unwrap();
        let (provider, path) = (said("provider"), said("path"));
        let mut body = request["body"].clone();
        let prepared = asked(provider, path, &body).unwrap();
        assert_eq!(
            json!(prepared.dropped.names()),
            request["dropped"],
            "{request}"
        );
        if let Some(tools) = body["tools"].as_array_mut() {
            tools.retain(|tool| tool["type"] != "web_search");
        }
        if let Some(Value::Object(told)) = body.get_mut("client_metadata") {
            told.retain(|name, _| {
                !matches!(
                    name.as_str(),
                    "x-codex-installation-id" | "x-codex-turn-metadata"
                )
            });
        }
        if provider == "openrouter" {
            let off = json!({"id": "web", "enabled": false});
            match body.get_mut("plugins") {
                Some(plugins) => plugins.as_array_mut().unwrap().push(off),
                None => body["plugins"] = json!([off]),
            }
        }
        assert_eq!(read_sent(&prepared), body, "{}", said("harness"));
    }
}

/// The requests of Link Harness and Link Mini, which one builder makes for
/// each API, with one of each thing a prompt holds.
#[test]
fn links_own_requests_pass_whole() {
    use link_model_contract::Thinks;
    use link_model_contract::chat::{self, Answer, Call, Kind, Media, Message, Think, Tool};
    let part = |kind, media: &str, bytes: &[u8]| Media {
        kind,
        media: media.into(),
        name: Some("a".into()),
        bytes: bytes.to_vec(),
    };
    let parts = vec![
        part(Kind::Image, "image/png", b"\x89PNG\r\n\x1a\n"),
        part(Kind::Document, "application/pdf", b"%PDF-1.7"),
        part(Kind::Document, "text/plain", b"line one"),
        part(Kind::Voice, "audio/ogg", b"OggS"),
    ];
    let said = |role: &str| Message {
        role: role.into(),
        text: "words".into(),
        ..Message::default()
    };
    let messages = [
        Message {
            parts: parts.clone(),
            ..said("user")
        },
        Message {
            calls: vec![Call {
                id: "one".into(),
                name: "read".into(),
                arguments: json!({"url": "https://x.example/"}),
            }],
            thinking: vec![json!({"type": "thinking", "thinking": "words", "signature": "s"})],
            ..said("assistant")
        },
        Message {
            answers: vec![Answer {
                call: "one".into(),
                text: "words".into(),
                failed: false,
                parts,
            }],
            ..said("user")
        },
    ];
    let tools = [Tool {
        name: "read".into(),
        description: "words".into(),
        schema: json!({"type": "object"}),
    }];
    for (provider, path, thinks) in [
        ("anthropic", MESSAGES, Thinks::Adaptive),
        ("openai", RESPONSES, Thinks::Effort),
        ("openrouter", CHAT, Thinks::Effort),
    ] {
        let model = chat::client::Model {
            provider: provider.into(),
            name: Some("maker/model".into()),
            ..Default::default()
        };
        let prompt = chat::Prompt {
            system: "words",
            messages: &messages,
            tools: &tools,
            answer: 9,
            window: 99,
            price: None,
            above: &[],
            offers: &[],
            thinking: Think {
                thinks,
                ..Think::default()
            },
            fast: true,
            chat: Some("one"),
            spans: &[],
            parent: None,
            data: None,
            cache: chat::Cache::Unasked,
        };
        let (_, body) = chat::client::Ask::of(&model, &prompt).unwrap();
        let prepared = asked(provider, path, &body.into_value()).unwrap();
        assert!(
            prepared.dropped.names().is_empty(),
            "{provider}: {:?}",
            prepared.dropped
        );
    }
}

/// What servers like vLLM take beyond OpenAI's fields reaches one at an
/// address its owner chose, and never a hosted provider, however its
/// address is written.
#[test]
fn an_owners_server_is_sent_its_own_fields() {
    let body = json!({"model": "m", "messages": [], "enable_thinking": true,
        "chat_template_kwargs": {"enable_thinking": true}, "tool_stream": true,
        "priority": 1, "tags": ["a"]});
    let at = |base: &str| {
        let key = ModelKey {
            at: Some(At::new("openai", base).unwrap().into()),
            ..key("openai")
        };
        read_sent(&asked_at(&key, CHAT, &body, false).unwrap())
    };
    assert_eq!(at("https://models.example/v1"), body);
    let bare = json!({"model": "m", "messages": []});
    assert_eq!(at("https://api.openai.com/v1"), bare);
    assert_eq!(passed("openai", CHAT, &body), bare);
    for base in [
        "https://openrouter.ai/api/v1",
        "https://OpenRouter.ai/api/v1",
    ] {
        let sent = at(base);
        assert_eq!(
            sent["provider"]["data_collection"], "deny",
            "{base}: {sent}"
        );
        assert!(sent.get("chat_template_kwargs").is_none(), "{base}: {sent}");
    }
}

/// A fallback is held to what its request's own model is, given by its name
/// alone or with fields of its own.
#[test]
fn a_fallback_is_checked_as_its_model_is() {
    let ask = |models: Value, listed: bool| {
        let body = json!({"model": "a/b", "max_tokens": 9, "messages": [], "fallbacks": models});
        asked_at(&at_openrouter("anthropic"), MESSAGES, &body, listed)
    };
    let sent = |models: Value| read_sent(&ask(models, false).unwrap())["fallbacks"].clone();
    assert_eq!(
        sent(json!(["a/c:online", {"model": "a/d:online"}])),
        json!(["a/c", {"model": "a/d"}])
    );
    assert_eq!(sent(json!("a/c:online")), "a/c");
    for name in ["@preset/mine", "openrouter/fusion"] {
        for given in [json!(name), json!([name]), json!([{"model": name}])] {
            let why = ask(given.clone(), false).expect_err(name);
            assert!(why.contains(name), "{given}: {why}");
        }
    }
    let why = ask(json!(["perplexity/sonar"]), true).unwrap_err();
    assert!(why.contains("searches the web"), "{why}");
}

/// Anthropic's API in OpenAI's shape, which an OpenAI client reaches at
/// Anthropic's own address, has a list of its own.
#[test]
fn anthropic_takes_openais_chat() {
    let key = ModelKey {
        at: Some(
            At::new("openai", "https://api.anthropic.com/v1")
                .unwrap()
                .into(),
        ),
        ..key("openai")
    };
    let body = json!({"model": "m", "max_tokens": 9, "stream": true,
        "messages": [{"role": "user", "content": "hi"}],
        "thinking": {"type": "enabled", "budget_tokens": 2000},
        "tools": [{"type": "function", "function": {"name": "read"}}]});
    let mut more = body.clone();
    more["web_search_options"] = json!({});
    assert_eq!(
        read_sent(&asked_at(&key, CHAT, &more, false).unwrap()),
        body
    );
}

/// What was checked as JSON is said to be JSON, once.
#[test]
fn a_json_body_is_said_to_be_one() {
    for said in [
        "",
        "Content-Type: text/plain\r\n",
        "Content-Type: application/json\r\nContent-Type: text/xml\r\n",
    ] {
        let head =
            format!("POST /_link/model{MESSAGES} HTTP/1.1\r\n{said}Content-Length: 1\r\n\r\n");
        let body = br#"{"model": "m", "messages": []}"#;
        let prepared = prepare(&key("anthropic"), &wired(head.as_bytes()), body, false).unwrap();
        let sent = sent(&prepared).to_lowercase();
        let kinds: Vec<_> = sent
            .lines()
            .filter(|l| l.starts_with("content-type:"))
            .collect();
        assert_eq!(kinds, ["content-type: application/json"], "{said:?}");
    }
}

/// The models' list asks nothing by its body, so it goes without one that a
/// client sends, whatever it holds.
#[test]
fn a_lists_body_is_left_out() {
    for (provider, path) in [
        ("anthropic", "/v1/models"),
        ("openai", "/v1/models/a-model"),
        ("openrouter", "/v1/models"),
    ] {
        for body in ["{}", r#"{"tools": [{"type": "web_search"}]}"#, "not json"] {
            let head = format!(
                "GET /_link/model{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let prepared = prepare(
                &key(provider),
                &wired(head.as_bytes()),
                body.as_bytes(),
                false,
            );
            let prepared = prepared.unwrap_or_else(|why| panic!("{provider} {body}: {why}"));
            let sent = sent(&prepared).to_lowercase();
            assert!(sent.ends_with("\r\n\r\n"), "{sent}");
            assert!(!sent.contains("content-length"), "{sent}");
            assert_eq!(prepared.dropped.names(), ["body"]);
        }
    }
}

/// Of an address's `?query`, only what's listed for its path passes.
#[test]
fn a_query_passes_only_as_listed() {
    let owners = ModelKey {
        at: Some(
            At::new("openai", "https://models.example/v1")
                .unwrap()
                .into(),
        ),
        ..key("openai")
    };
    for (key, path, query, passes, gone) in [
        (
            &key("anthropic"),
            MESSAGES,
            "beta=true",
            "?beta=true",
            &[][..],
        ),
        (
            &key("anthropic"),
            MESSAGES,
            "beta=true&tomorrow=1&b%65ta=1",
            "?beta=true",
            &["query.other", "query.tomorrow"],
        ),
        (
            &key("anthropic"),
            MESSAGES,
            "beta=true;x=1",
            "",
            &["query.beta"],
        ),
        (&key("openai"), CHAT, "beta=true&&", "", &["query.beta"]),
        (&key("openai"), CHAT, "", "", &[]),
        (
            &owners,
            CHAT,
            "api-version=2026-01-01&x=1",
            "?api-version=2026-01-01",
            &["query.x"],
        ),
    ] {
        let prepared = asked_at(
            key,
            &format!("{path}?{query}"),
            &json!({"model": "m", "messages": []}),
            false,
        )
        .unwrap();
        let line = sent(&prepared).lines().next().unwrap().to_owned();
        assert_eq!(line, format!("POST {path}{passes} HTTP/1.1"), "{query}");
        assert_eq!(prepared.dropped.names(), gone, "{query}");
    }
}
