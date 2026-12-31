//! Every provider's body for a conversation holding every kind of thing
//! a prompt carries, each written as bytes: the same bytes its JSON tree
//! writes, so a request is written straight from the prompt with nothing
//! lost or reordered.

use super::super::view::Json;
use super::*;
use crate::chat::{Cache, Message, Think, Tool};
use crate::models::Thinks;

/// A part of `kind` and media type `media`, named `name`.
fn part(kind: Kind, media: &str, name: Option<&str>, bytes: &[u8]) -> Media {
    Media {
        kind,
        media: media.into(),
        name: name.map(str::to_string),
        bytes: bytes.to_vec(),
    }
}

/// A conversation with text, calls, answers that failed and didn't,
/// images, documents, voice notes, thinking blocks, empty texts and text
/// JSON must escape.
fn conversation() -> Vec<Message> {
    let image = part(
        Kind::Image,
        "image/png",
        Some("photo.png"),
        b"\x89PNG\r\n\x1a\n",
    );
    let pdf = part(Kind::Document, "application/pdf", None, b"%PDF-1.7");
    let text = part(
        Kind::Document,
        "text/plain",
        Some("notes.txt"),
        b"line one\nline two",
    );
    let voice = part(Kind::Voice, "audio/ogg", Some("memo.ogg"), b"OggS");
    vec![
        Message {
            role: "user".into(),
            text: "Find \"Albuquerque\" \\ and\ttabs \u{1F600} </script>".into(),
            parts: vec![image.clone(), text.clone(), voice],
            ..Message::default()
        },
        Message {
            role: "assistant".into(),
            text: "Looking.".into(),
            thinking: vec![
                serde_json::json!({"type": "thinking", "thinking": "hm", "signature": "s"}),
            ],
            calls: vec![
                Call {
                    id: "c1".into(),
                    name: "memory__search".into(),
                    arguments: serde_json::json!({"query": "Albuquerque", "most": 3}),
                },
                Call {
                    id: "c2".into(),
                    name: "file".into(),
                    arguments: serde_json::json!("not an object"),
                },
            ],
            ..Message::default()
        },
        Message {
            role: "user".into(),
            answers: vec![
                Answer {
                    call: "c1".into(),
                    text: "one".into(),
                    failed: false,
                    parts: vec![pdf.clone()],
                },
                Answer {
                    call: "c2".into(),
                    text: String::new(),
                    failed: true,
                    parts: Vec::new(),
                },
            ],
            ..Message::default()
        },
        Message {
            role: "assistant".into(),
            calls: vec![Call {
                id: "c3".into(),
                name: "file".into(),
                arguments: serde_json::json!({}),
            }],
            ..Message::default()
        },
        Message {
            role: "user".into(),
            answers: vec![Answer {
                call: "c3".into(),
                text: "two".into(),
                failed: false,
                parts: vec![image],
            }],
            text: "And now?".into(),
            parts: vec![pdf, text],
            ..Message::default()
        },
        Message {
            role: "assistant".into(),
            text: String::new(),
            ..Message::default()
        },
        Message {
            role: "user".into(),
            ..Message::default()
        },
    ]
}

/// Each prompt a case asks with: the plain one, and one changed by each
/// of a prompt's choices.
fn prompts<'a>(messages: &'a [Message], tools: &'a [Tool]) -> Vec<(&'static str, Prompt<'a>)> {
    let plain = Prompt {
        offers: &[],
        system: "You are \"terse\".",
        messages,
        tools,
        answer: 8192,
        window: 200_000,
        price: None,
        above: &[],
        thinking: Think::default(),
        fast: false,
        chat: None,
        spans: &[],
        parent: None,
        data: None,
        cache: Cache::Unasked,
    };
    let think = |thinks, level, budget| Think {
        thinks,
        level,
        budget,
    };
    vec![
        ("plain", Prompt { ..plain }),
        (
            "no cache",
            Prompt {
                cache: Cache::Off,
                ..plain
            },
        ),
        (
            "no tools",
            Prompt {
                tools: &[],
                ..plain
            },
        ),
        (
            "no system",
            Prompt {
                system: "",
                ..plain
            },
        ),
        (
            "no messages",
            Prompt {
                messages: &[],
                ..plain
            },
        ),
        ("no answer", Prompt { answer: 0, ..plain }),
        (
            "an hour",
            Prompt {
                cache: Cache::Lasts("1h"),
                ..plain
            },
        ),
        (
            "fast",
            Prompt {
                fast: true,
                ..plain
            },
        ),
        (
            "adaptive off",
            Prompt {
                thinking: think(Thinks::Adaptive, Thinking::Off, 0),
                ..plain
            },
        ),
        (
            "adaptive high",
            Prompt {
                thinking: think(Thinks::Adaptive, Thinking::High, 0),
                ..plain
            },
        ),
        (
            "budget",
            Prompt {
                thinking: think(Thinks::Budget, Thinking::Medium, 4096),
                ..plain
            },
        ),
        (
            "budget small",
            Prompt {
                thinking: think(Thinks::Budget, Thinking::Low, 100),
                ..plain
            },
        ),
        (
            "effort off",
            Prompt {
                thinking: think(Thinks::Effort, Thinking::Off, 0),
                ..plain
            },
        ),
        (
            "effort low",
            Prompt {
                thinking: think(Thinks::Effort, Thinking::Low, 0),
                ..plain
            },
        ),
    ]
}

/// Every case's body as its tree and as the bytes the client sends.
fn bodies() -> Vec<(String, Value, Vec<u8>)> {
    let messages = conversation();
    let tools = [
        Tool {
            name: "memory__search".into(),
            description: "Search".into(),
            schema: serde_json::json!({"type": "object", "properties": {"query": {"type": "string"}}}),
        },
        Tool {
            name: "file".into(),
            description: "Files".into(),
            schema: serde_json::json!({"type": "object"}),
        },
    ];
    let mut all = Vec::new();
    for (case, prompt) in prompts(&messages, &tools) {
        for name in ["claude-opus-5-5", "m"] {
            let mut add = |api: &str, body: Json| {
                let bytes = serde_json::to_vec(&body).unwrap();
                all.push((format!("{api} {name} {case}"), body.into_value(), bytes));
            };
            add("anthropic", anthropic_body(name, &prompt));
            add("responses", responses_body(name, &prompt));
            for provider in ["openrouter", "local", "ollama"] {
                add(
                    provider,
                    openai_body(name, provider, &prompt, crate::policy::Data::NoTraining),
                );
            }
        }
    }
    all
}

/// Each body's bytes are its tree's, its keys sorted: a body writes them
/// sorted in every build, while a tree keeps them in the order they were
/// set where a dependency turns on serde_json's `preserve_order`.
#[test]
fn every_body_is_written_as_its_tree_writes_it() {
    let bodies = bodies();
    assert_eq!(bodies.len(), 14 * 2 * 5);
    for (case, tree, bytes) in &bodies {
        assert_eq!(
            String::from_utf8_lossy(bytes),
            serde_json::to_string(&super::super::view::value(tree)).unwrap(),
            "{case}"
        );
    }
}

/// Each provider is sent back the thinking it returned, as it returned
/// it, and none of another's: Anthropic its blocks, Responses its
/// reasoning items before what the answer said, OpenRouter its reasoning
/// details on the answer's message. Responses asks for its reasoning
/// encrypted, since no one but Link keeps it.
#[test]
fn each_provider_is_sent_back_its_own_thinking() {
    let block = serde_json::json!({"type": "thinking", "thinking": "hm", "signature": "s"});
    let item = serde_json::json!({"type": "reasoning", "id": "rs_1", "summary": [],
        "encrypted_content": "gAAA"});
    let detail = serde_json::json!({"type": "reasoning.text", "text": "hm", "signature": "s"});
    let messages = [
        Message {
            role: "user".into(),
            text: "Go.".into(),
            ..Message::default()
        },
        Message {
            role: "assistant".into(),
            text: "Went.".into(),
            thinking: vec![block.clone(), item.clone(), detail.clone()],
            ..Message::default()
        },
    ];
    let prompt = Prompt {
        thinking: Think {
            thinks: Thinks::Effort,
            level: Thinking::Low,
            budget: 0,
        },
        ..prompts(&messages, &[]).remove(0).1
    };
    let anthropic = anthropic_body("m", &prompt).into_value();
    assert_eq!(anthropic["messages"][1]["content"][0], block);
    assert_eq!(
        anthropic["messages"][1]["content"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let responses = responses_body("m", &prompt).into_value();
    assert_eq!(responses["input"][1], item);
    assert_eq!(responses["input"][2]["role"], "assistant");
    assert_eq!(responses["input"].as_array().unwrap().len(), 3);
    assert_eq!(
        responses["include"],
        serde_json::json!(["reasoning.encrypted_content"])
    );
    let openrouter =
        openai_body("m", "openrouter", &prompt, crate::policy::Data::NoTraining).into_value();
    assert_eq!(
        openrouter["messages"][2]["reasoning_details"],
        serde_json::json!([detail])
    );
    let local = openai_body("m", "local", &prompt, crate::policy::Data::NoTraining).into_value();
    assert!(local["messages"][2].get("reasoning_details").is_none());
}

#[test]
fn only_openrouter_is_asked_for_hosts_that_keep_the_data_rule() {
    use crate::policy::Data;
    let (messages, tools) = (conversation(), Vec::new());
    let (_, prompt) = prompts(&messages, &tools).remove(0);
    let said = |provider: &str, rule| {
        openai_body("m", provider, &prompt, rule).into_value()["provider"].clone()
    };
    assert_eq!(
        said("openrouter", Data::NoTraining),
        serde_json::json!({"data_collection": "deny"})
    );
    assert_eq!(
        said("openrouter", Data::ZeroRetention),
        serde_json::json!({"data_collection": "deny", "zdr": true})
    );
    // Another provider has no such field: its terms are Link's to read.
    assert_eq!(said("local", Data::ZeroRetention), Value::Null);
    assert_eq!(said("openrouter", Data::TrainingAllowed), Value::Null);
}

/// Claude's current models refuse a request whose thinking sent back no
/// longer follows what it followed: a compacted chat, a tool added, an
/// instruction edited. Link asks for such a block to be dropped, so the
/// turn goes on, and asks nothing where no thinking goes back.
#[test]
fn thinking_sent_back_that_no_longer_fits_is_dropped_not_refused() {
    let thought = conversation();
    let fresh = [Message {
        role: "user".into(),
        text: "hi".into(),
        ..Message::default()
    }];
    let dropped = serde_json::json!({"type": "adaptive",
        "block_binding": {"prefix_mismatch_behavior": "drop_block"}});
    let case = |messages, name: &str| {
        let all: Vec<(&str, Prompt)> = prompts(messages, &[]);
        all.into_iter().find(|(case, _)| *case == name).unwrap().1
    };
    for level in ["adaptive off", "adaptive high"] {
        let prompt = case(&thought, level);
        let body = anthropic_body("claude-sonnet-5-6", &prompt).into_value();
        assert_eq!(body["thinking"], dropped, "{level}");
        assert_eq!(
            anthropic_betas("claude-sonnet-5-6", &prompt).as_deref(),
            Some("thinking-binding-controls-2026-08-01"),
            "{level}"
        );
    }
    let body = |name| anthropic_body("m", &case(&fresh, name)).into_value();
    assert!(body("adaptive off").get("thinking").is_none());
    assert_eq!(
        body("adaptive high")["thinking"],
        serde_json::json!({"type": "adaptive"})
    );
    assert_eq!(anthropic_betas("m", &case(&fresh, "adaptive high")), None);
    // Another provider's thinking never goes back, so nothing is asked.
    let mut others = conversation();
    others[1].thinking = vec![serde_json::json!({"type": "reasoning.text", "text": "hm"})];
    let prompt = case(&others, "adaptive off");
    assert!(
        anthropic_body("m", &prompt)
            .into_value()
            .get("thinking")
            .is_none()
    );
    assert_eq!(anthropic_betas("m", &prompt), None);
    // Both betas a request needs, in one header.
    let both = Prompt {
        fast: true,
        ..case(&thought, "adaptive high")
    };
    assert_eq!(
        anthropic_betas("claude-opus-5-5", &both).as_deref(),
        Some("fast-mode-2026-02-01,thinking-binding-controls-2026-08-01")
    );
}

/// A model that thinks by a budget goes on without where the calls just
/// answered were another model's, whose thinking it isn't sent.
#[test]
fn a_budget_to_think_by_is_left_out_after_anothers_calls() {
    let mut messages = conversation();
    let calling = messages
        .iter()
        .position(|m| !m.calls.is_empty() && !m.thinking.is_empty())
        .unwrap();
    messages.truncate(calling + 1);
    let answers = messages[calling].calls.iter().map(|call| Answer {
        call: call.id.clone(),
        text: "Found.".into(),
        failed: false,
        parts: Vec::new(),
    });
    let answers = answers.collect();
    messages.push(Message {
        role: "user".into(),
        answers,
        ..Message::default()
    });
    for (model, thinks) in [("m", true), ("another", false)] {
        messages[calling].thought_by = Some(crate::chat::ThoughtBy {
            provider: "anthropic".into(),
            model: Some(model.into()),
        });
        let prompt = Prompt {
            system: "",
            messages: &messages,
            tools: &[],
            answer: 8192,
            window: 100_000,
            price: None,
            above: &[],
            offers: &[],
            thinking: Think {
                thinks: Thinks::Budget,
                level: Thinking::High,
                budget: 2048,
            },
            fast: false,
            chat: None,
            spans: &[],
            parent: None,
            cache: Cache::Unasked,
            data: None,
        };
        let body = anthropic_body("m", &prompt).into_value();
        assert_eq!(body.get("thinking").is_some(), thinks, "{model}");
    }
}
