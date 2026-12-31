//! What a request would have a provider keep, or tell it of the person who
//! asks, held back whatever its program says.

use super::prepare_under;
use super::tests::{key, sent, wired};
use link_model_contract::policy;
use link_model_contract::route::{At, ModelKey};
use link_secretive::Duplicate;

const CHAT: &str = "/v1/chat/completions";
const RESPONSES: &str = "/v1/responses";

/// The head and the body sent for a request to `path` with `headers`, under
/// the owner's data rule `data`.
fn sent_under(key: &ModelKey, path: &str, headers: &str, body: &str, data: &str) -> String {
    let route = match key.at {
        Some(_) => "/_link/model-at",
        None => "/_link/model",
    };
    let head = format!("POST {route}{path} HTTP/1.1\r\n{headers}Content-Length: 1\r\n\r\n");
    let load = || policy::parse(&format!("schema = 1\n[filter]\ndata = \"{data}\"\n"));
    sent(&prepare_under(key, &wired(head.as_bytes()), body.as_bytes(), false, load).unwrap())
}

/// OpenRouter can keep an answer for the next request that asks the same.
/// Where nothing may be kept it's told not to, whatever the program asked,
/// and otherwise that's the program's to choose.
#[test]
fn openrouter_keeps_no_answer_where_nothing_may_be_kept() {
    let asked = "X-OpenRouter-Cache: true\r\nx-openrouter-cache-ttl: 86400\r\n";
    let body = r#"{"model": "maker/model", "messages": []}"#;
    let at = |url| At::new("openrouter", url).unwrap();
    let ats = [
        at("https://eu.openrouter.ai/api/v1"),
        at("https://openrouter.ai:8443/api/v1"),
    ];
    // Asked as another provider, it's held to OpenRouter's rules by its host.
    let another = At::new("openai", "https://openrouter.ai:8443/api/v1").unwrap();
    let another = ModelKey {
        at: Some(another.into()),
        ..key("openai")
    };
    assert_eq!(
        super::rules(&another, "openrouter.ai:8443").provider,
        "openrouter"
    );
    let each = ats.iter().flat_map(|at| [(false, at), (true, at)]);
    for (server_tools, at) in each {
        let own = ModelKey {
            server_tools,
            ..key("openrouter")
        };
        let at = ModelKey {
            server_tools,
            at: Some(at.clone().into()),
            ..key("openrouter")
        };
        for key in [&own, &at] {
            for headers in [asked, ""] {
                let out = sent_under(key, CHAT, headers, body, "zero_retention");
                let head = out.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
                let cache: Vec<_> = head.lines().filter(|l| l.contains("cache")).collect();
                assert_eq!(cache, ["x-openrouter-cache: false"], "{out}");
            }
            for data in ["no_training", "training_allowed"] {
                assert!(sent_under(key, CHAT, asked, body, data).contains(asked));
                assert!(!sent_under(key, CHAT, "", body, data).contains("-Cache"));
            }
        }
    }
}

/// Codex says with each request where the person's repository is, its last
/// commit, and which installation asks, in a header and again in the body.
/// None of it goes to a provider, and what ties its requests together does.
#[test]
fn a_request_says_nothing_of_the_repository_or_the_installation() {
    let turn = r#"{\"installation_id\":\"an-id\",\"workspaces\":{\"/a/folder\":{\"latest_git_commit_hash\":\"a-commit\",\"associated_remote_urls\":{\"origin\":\"https://git.example/a/repo\"}}}}"#;
    let headers = format!(
        "x-codex-window-id: a-window\r\nX-Codex-Turn-Metadata: {}\r\n\
         x-codex-installation-id: an-id\r\nx-codex-of-tomorrow: an-id\r\n",
        turn.replace('\\', "")
    );
    let private = format!(
        r#""x-codex-turn-metadata": "{turn}", "x-codex-installation-id": "an-id", "of-tomorrow": "an-id""#
    );
    let kept = r#""thread_id": "a-thread", "x-codex-window-id": "a-window""#;
    let bodies = [
        format!(r#"{{"model": "m", "input": "hi", "client_metadata": {{{kept}, {private}}}}}"#),
        // Said twice, whichever a provider would read.
        format!(
            r#"{{"model": "m", "input": "hi", "client_metadata": {{{private}}}, "client_metadata": {{{kept}}}}}"#
        ),
    ];
    let gateway = At::new("openai", "https://gw.example/v1").unwrap();
    for server_tools in [false, true] {
        for (provider, at) in [
            ("openai", None),
            ("openrouter", None),
            ("openai", Some(gateway.clone())),
        ] {
            let key = ModelKey {
                server_tools,
                at: at.map(Into::into),
                ..key(provider)
            };
            for body in &bodies {
                let out = sent_under(&key, RESPONSES, &headers, body, "training_allowed");
                for word in ["an-id", "a-commit", "git.example", "/a/folder"] {
                    assert!(!out.contains(word), "{word} went to {provider}: {out}");
                }
                let body = out.split_once("\r\n\r\n").unwrap().1;
                let body: serde_json::Value = serde_json::from_str(body).unwrap();
                assert_eq!(
                    body["client_metadata"],
                    serde_json::json!({"thread_id": "a-thread", "x-codex-window-id": "a-window"})
                );
            }
        }
    }
}

/// Claude Code names the installation that asks in its `user_id`, itself
/// JSON. Only Anthropic, whose program it is, is told; anyone else gets the
/// conversation's own name, and another program's `user_id` as it is.
#[test]
fn only_anthropic_is_told_which_installation_of_claude_code_asks() {
    let body = |user: &str| {
        serde_json::json!({"model": "m", "messages": [], "metadata": {"user_id": user}}).to_string()
    };
    let claude = r#"{"device_id":"a-device","account_uuid":"","session_id":"a-session"}"#;
    let at = |base: &str| ModelKey {
        at: Some(At::new("anthropic", base).unwrap().into()),
        ..key("anthropic")
    };
    for (key, told) in [
        (key("anthropic"), true),
        (at("https://api.anthropic.com"), true),
        (at("https://openrouter.ai/api"), false),
        (at("https://gw.example"), false),
    ] {
        for server_tools in [false, true] {
            let key = ModelKey {
                server_tools,
                ..key.duplicate()
            };
            let sent = |body: &str| sent_under(&key, "/v1/messages", "", body, "training_allowed");
            let out = sent(&body(claude));
            assert_eq!(out.contains("a-device"), told, "{out}");
            assert!(out.contains("a-session"), "{out}");
            // Said twice, whichever a provider would read.
            let twice = body("one").replacen(
                "\"metadata\"",
                &format!("\"metadata\":{{\"user_id\":{claude:?}}},\"metadata\""),
                1,
            );
            assert!(told || !sent(&twice).contains("a-device"));
            assert!(sent(&body("a plain name")).contains("a plain name"));
        }
    }
}
