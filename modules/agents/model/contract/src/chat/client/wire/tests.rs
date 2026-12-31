//! Each wire's pieces are the bytes its client sends: the body with its
//! messages left out, and each message's bytes, in order, in their list.

use super::*;
use crate::chat::{Cache, Message, Think};
use crate::models::Thinks;

fn said(role: &str, text: &str) -> Message {
    Message {
        role: role.into(),
        text: text.into(),
        ..Message::default()
    }
}

/// The body `wire` sends for `prompt`, whole, as its client writes it.
fn sent(wire: &Wire, prompt: &Prompt<'_>) -> Vec<u8> {
    match wire {
        Wire::Provider { provider, name } => {
            serde_json::to_vec(&provider_body(provider, name, prompt, Data::NoTraining)).unwrap()
        }
        Wire::Namespace { name } => serde_json::to_vec(&Named {
            prompt,
            name: name.as_deref(),
        })
        .unwrap(),
    }
}

#[test]
fn a_wires_pieces_are_the_bytes_its_body_sends() {
    let messages = [
        said("user", "Find \"it\"."),
        Message {
            calls: vec![Call {
                id: "c1".into(),
                name: "file".into(),
                arguments: serde_json::json!({"path": "a"}),
            }],
            thinking: vec![
                serde_json::json!({"type": "reasoning.text", "text": "hm"}),
                serde_json::json!({"type": "thinking", "thinking": "hm", "signature": "s"}),
            ],
            ..said("assistant", "Looking.")
        },
        Message {
            answers: vec![Answer {
                call: "c1".into(),
                text: "found".into(),
                failed: false,
                parts: Vec::new(),
            }],
            ..said("user", "")
        },
        said("assistant", "Found."),
    ];
    let prompt = Prompt {
        offers: &[],
        system: "Be brief.",
        messages: &messages,
        tools: &[],
        answer: 1000,
        window: 10_000,
        price: None,
        above: &[],
        thinking: Think::default(),
        fast: false,
        chat: None,
        spans: &[],
        parent: None,
        data: None,
        cache: Cache::Lasts("1h"),
    };
    pieces_are_the_body(&prompt);
    // A model asked to adapt its thinking is told what to do with thinking
    // sent back, which the messages alone hold.
    for level in [Thinking::Off, Thinking::High] {
        pieces_are_the_body(&Prompt {
            thinking: Think {
                thinks: Thinks::Adaptive,
                level,
                budget: 0,
            },
            ..prompt
        });
    }
}

fn pieces_are_the_body(prompt: &Prompt<'_>) {
    let wires = ["anthropic", "openai", "openrouter", "local"]
        .map(|provider| Wire::Provider {
            provider: provider.into(),
            name: "m".into(),
        })
        .into_iter()
        .chain([Wire::Namespace { name: None }, Wire::default()]);
    for wire in wires {
        let body = sent(&wire, prompt);
        let mut rest = Vec::new();
        wire.rest(prompt, &mut rest).unwrap();
        let pieces: Vec<Vec<u8>> = (0..prompt.messages.len())
            .map(|i| {
                let mut bytes = Vec::new();
                wire.message(prompt, i, &mut bytes).unwrap();
                bytes
            })
            .collect();
        // Each message's bytes stand in the body, in order.
        let mut from = 0;
        for piece in pieces.iter().filter(|piece| !piece.is_empty()) {
            let at = body[from..]
                .windows(piece.len())
                .position(|bytes| bytes == piece.as_slice())
                .unwrap_or_else(|| panic!("{wire:?}: a message's bytes aren't in its body"));
            from += at + piece.len();
        }
        // And the body is the rest with them in its list: as many bytes,
        // and the same body read back.
        let joined: Vec<u8> = pieces
            .iter()
            .filter(|piece| !piece.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(&b","[..]);
        let lead = !serde_json::from_slice::<Value>(&rest).unwrap()["messages"]
            .as_array()
            .is_none_or(Vec::is_empty);
        let commas = usize::from(lead);
        assert_eq!(body.len(), rest.len() + joined.len() + commas, "{wire:?}");
    }
}
