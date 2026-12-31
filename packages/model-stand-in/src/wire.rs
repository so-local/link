//! How the stand-in says it: an answer in each format, whole or streamed
//! (Anthropic's Messages, OpenAI's Chat Completions and Responses, and
//! Ollama's chat).

use serde_json::{Value, json};

use crate::deciding::{Call, Said, pieces_of};
use crate::{Piece, Priced, Script, Usage};

/// An answer's body, and its content type.
pub type Body = (Vec<Piece>, &'static str);

fn piece(bytes: Vec<u8>) -> Piece {
    Piece { bytes, text: false }
}

fn text(bytes: Vec<u8>) -> Piece {
    Piece { bytes, text: true }
}

fn whole(value: &Value) -> Body {
    (
        vec![piece(value.to_string().into_bytes())],
        "application/json",
    )
}

/// A call's own ID: the message count it answers and its place.
fn call_id(body: &Value, field: &str, i: usize) -> String {
    let n = body[field].as_array().map_or(0, Vec::len);
    format!("call_{n}_{i}")
}

/// What an answer says it took: the prompt's tokens, the answer's and,
/// of the prompt's, those cached; what it cost; and whether it says so.
#[derive(Clone, Copy)]
pub struct Counts {
    pub input: usize,
    pub output: usize,
    pub cached: usize,
    pub cost: Option<f64>,
    pub reported: bool,
}

impl Counts {
    /// Its usage, in Chat Completions' words with its cost: none where it
    /// reports none.
    pub fn reported(&self) -> Option<Value> {
        self.reported.then(|| {
            let mut usage = json!({"prompt_tokens": self.input,
                "completion_tokens": self.output, "total_tokens": self.input + self.output,
                "prompt_tokens_details": {"cached_tokens": self.cached}});
            if let Some(cost) = self.cost {
                usage["cost"] = cost.into();
            }
            usage
        })
    }
}

/// What `usage` says an answer took, its request `raw` bytes long: a
/// token each four bytes of it, and five of answer, where it says none,
/// or all `fill` tokens a filled answer may have.
pub fn counts(usage: &Usage, raw: usize, fill: Option<u64>) -> Counts {
    let input = usage.input.map_or((raw / 4).max(1), |n| n as usize);
    let output = (fill.or(usage.output)).map_or(5, |n| n as usize);
    let cached = match (usage.cached, usage.cached_per) {
        (Some(cached), _) => cached as usize,
        (None, Some(per)) => input / per as usize,
        (None, None) => 0,
    };
    Counts {
        input,
        output,
        cached,
        cost: (usage.costs).then(|| usage.cost.unwrap_or(input as f64 * usage.price)),
        reported: usage.reported,
    }
}

/// A Chat Completions stream's `events`, each sent as it is, then
/// `[DONE]`.
pub fn events(events: &[Value]) -> crate::Answer {
    let mut pieces: Vec<Piece> = (events.iter())
        .map(|e| text(format!("data: {e}\n\n").into_bytes()))
        .collect();
    pieces.push(piece(b"data: [DONE]\n\n".to_vec()));
    crate::Answer {
        content_type: "text/event-stream",
        pieces,
        ..crate::Answer::json(200, &Value::Null)
    }
}

/// A model with its prices, as OpenRouter lists one.
pub fn priced(model: &Priced) -> Value {
    let mut pricing = json!({"prompt": model.prompt, "completion": model.completion});
    for (key, price) in [
        ("request", &model.request),
        ("image", &model.image),
        ("web_search", &model.web_search),
    ] {
        if let Some(price) = price {
            pricing[key] = price.as_str().into();
        }
    }
    let mut listed = json!({"id": model.id, "type": "model", "object": "model",
        "context_length": model.window, "context_window": model.window, "pricing": pricing});
    if let Some(most) = model.most {
        listed["top_provider"] = json!({"max_completion_tokens": most});
    }
    listed
}

/// What `said` says in words, and the calls it makes: none for text.
fn parts(said: &Said) -> (&str, &[Call]) {
    match said {
        Said::Text(text) => (text, &[]),
        Said::Calls { before, calls } => (before, calls),
    }
}

fn model<'a>(body: &'a Value, script: &'a Script) -> &'a str {
    body["model"]
        .as_str()
        .or(script.models.first().map(String::as_str))
        .unwrap_or(crate::MODEL)
}

pub fn anthropic(
    script: &Script,
    body: &Value,
    said: &Said,
    counts: &Counts,
    stream: bool,
) -> Body {
    let model = model(body, script);
    let Counts {
        input,
        output,
        cached,
        ..
    } = *counts;
    let usage = json!({"input_tokens": input, "output_tokens": 0,
        "cache_read_input_tokens": cached, "cache_creation_input_tokens": 0});
    let mut message = json!({"id": "msg_stand_in", "type": "message", "role": "assistant",
        "model": model, "content": [], "stop_reason": null, "usage": usage});
    let (words, calls) = parts(said);
    let stop = match calls.is_empty() {
        true => "end_turn",
        false => "tool_use",
    };
    // Its words first, where it says any, then its calls.
    let worded = !words.is_empty() || calls.is_empty();
    let uses: Vec<Value> = (calls.iter().enumerate())
        .map(|(i, Call { name, arguments, id })| {
            json!({"type": "tool_use", "id": id.clone().unwrap_or_else(|| call_id(body, "messages", i)), "name": name, "input": arguments})
        })
        .collect();
    if !stream {
        let text = worded.then(|| json!({"type": "text", "text": words}));
        message["content"] = text.into_iter().chain(uses).collect();
        message["stop_reason"] = stop.into();
        message["usage"]["output_tokens"] = output.into();
        return whole(&message);
    }
    let event = |name: &str, data: Value| format!("event: {name}\ndata: {data}\n\n").into_bytes();
    let mut out = vec![piece(event(
        "message_start",
        json!({"type": "message_start", "message": message}),
    ))];
    if worded {
        out.push(piece(event(
            "content_block_start",
            json!({"type": "content_block_start", "index": 0,
                "content_block": {"type": "text", "text": ""}}),
        )));
        for part in pieces_of(words, script.pieces as usize) {
            out.push(text(event(
                "content_block_delta",
                json!({"type": "content_block_delta", "index": 0,
                    "delta": {"type": "text_delta", "text": part}}),
            )));
        }
        out.push(piece(event(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": 0}),
        )));
    }
    for (i, (block, call)) in uses.iter().zip(calls).enumerate() {
        let index = i + usize::from(worded);
        let mut start = block.clone();
        start["input"] = json!({});
        out.push(piece(event(
            "content_block_start",
            json!({"type": "content_block_start", "index": index, "content_block": start}),
        )));
        out.push(piece(event(
            "content_block_delta",
            json!({"type": "content_block_delta", "index": index,
                "delta": {"type": "input_json_delta", "partial_json": call.arguments.to_string()}}),
        )));
        out.push(piece(event(
            "content_block_stop",
            json!({"type": "content_block_stop", "index": index}),
        )));
    }
    out.push(piece(event(
        "message_delta",
        json!({"type": "message_delta", "delta": {"stop_reason": stop},
            "usage": {"output_tokens": output}}),
    )));
    out.push(piece(event(
        "message_stop",
        json!({"type": "message_stop"}),
    )));
    (out, "text/event-stream")
}

pub fn chat(script: &Script, body: &Value, said: &Said, counts: &Counts, stream: bool) -> Body {
    let model = model(body, script);
    // What it took and cost, as a router reports it (`cost`, US
    // dollars), where it reports it.
    let usage = counts.reported();
    let (words, made) = parts(said);
    let calls: Vec<Value> = (made.iter().enumerate())
        .map(|(i, Call { name, arguments, id })| {
            json!({"id": id.clone().unwrap_or_else(|| call_id(body, "messages", i)), "type": "function",
                "function": {"name": name, "arguments": arguments.to_string()}})
        })
        .collect();
    let finish = match calls.is_empty() {
        true => "stop",
        false => "tool_calls",
    };
    if !stream {
        let content = match words.is_empty() && !calls.is_empty() {
            true => Value::Null,
            false => Value::from(words),
        };
        let mut message = json!({"role": "assistant", "content": content});
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        let mut answer = json!({"id": "chatcmpl-stand-in", "object": "chat.completion",
            "model": model, "choices": [{"index": 0, "message": message, "finish_reason": finish}]});
        if let Some(usage) = &usage {
            answer["usage"] = usage.clone();
        }
        return whole(&answer);
    }
    let chunk = |delta: Value, finish: Value| {
        let data = json!({"id": "chatcmpl-stand-in", "object": "chat.completion.chunk",
            "model": model, "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]});
        format!("data: {data}\n\n").into_bytes()
    };
    let mut out = vec![piece(chunk(
        json!({"role": "assistant", "content": ""}),
        Value::Null,
    ))];
    for part in pieces_of(words, script.pieces as usize) {
        out.push(text(chunk(json!({"content": part}), Value::Null)));
    }
    if !calls.is_empty() {
        let indexed: Vec<Value> = (calls.into_iter().enumerate())
            .map(|(i, mut call)| {
                call["index"] = i.into();
                call
            })
            .collect();
        out.push(piece(chunk(json!({"tool_calls": indexed}), Value::Null)));
    }
    out.push(piece(chunk(json!({}), finish.into())));
    // Its counts always, as a provider sends them when asked (`include_usage`).
    if let Some(usage) = usage {
        let counts = json!({"id": "chatcmpl-stand-in", "object": "chat.completion.chunk",
            "model": model, "choices": [], "usage": usage});
        out.push(piece(format!("data: {counts}\n\n").into_bytes()));
    }
    out.push(piece(b"data: [DONE]\n\n".to_vec()));
    (out, "text/event-stream")
}

pub fn responses(
    script: &Script,
    body: &Value,
    said: &Said,
    counts: &Counts,
    stream: bool,
) -> Body {
    let model = model(body, script);
    let Counts {
        input: prompt,
        output,
        cached,
        ..
    } = *counts;
    let usage = json!({"input_tokens": prompt, "output_tokens": output,
        "total_tokens": prompt + output, "input_tokens_details": {"cached_tokens": cached}});
    let (words, calls) = parts(said);
    let worded = !words.is_empty() || calls.is_empty();
    let message = worded.then(|| {
        json!({"type": "message", "id": "msg_stand_in",
            "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": words, "annotations": []}]})
    });
    let items: Vec<Value> = (message.into_iter())
        .chain(calls.iter().enumerate().map(
            |(
                i,
                Call {
                    name,
                    arguments,
                    id,
                },
            )| {
                json!({"type": "function_call", "id": format!("fc_{i}"),
                "call_id": id.clone().unwrap_or_else(|| call_id(body, "input", i)), "name": name,
                "arguments": arguments.to_string(), "status": "completed"})
            },
        ))
        .collect();
    let done = json!({"id": "resp_stand_in", "object": "response", "model": model,
        "status": "completed", "output": items, "usage": usage});
    if !stream {
        return whole(&done);
    }
    let event = |data: Value| {
        format!(
            "event: {}\ndata: {data}\n\n",
            data["type"].as_str().unwrap_or_default()
        )
        .into_bytes()
    };
    let mut created = done.clone();
    created["status"] = "in_progress".into();
    created["output"] = json!([]);
    let mut out = vec![piece(event(
        json!({"type": "response.created", "response": created}),
    ))];
    for (index, item) in items.iter().enumerate() {
        if item["type"] == "message" {
            let mut added = item.clone();
            added["content"] = json!([]);
            added["status"] = "in_progress".into();
            out.push(piece(event(
                json!({"type": "response.output_item.added", "output_index": index, "item": added}),
            )));
            for part in pieces_of(words, script.pieces as usize) {
                out.push(text(event(
                    json!({"type": "response.output_text.delta", "output_index": index,
                        "content_index": 0, "item_id": "msg_stand_in", "delta": part}),
                )));
            }
        } else {
            out.push(piece(event(
                json!({"type": "response.output_item.added", "output_index": index, "item": item}),
            )));
        }
        out.push(piece(event(
            json!({"type": "response.output_item.done", "output_index": index, "item": item}),
        )));
    }
    out.push(piece(event(
        json!({"type": "response.completed", "response": done}),
    )));
    (out, "text/event-stream")
}

/// Ollama's `/api/chat`: a line of JSON a piece, the last `done` with its
/// counts; a tool's call with its arguments as an object.
pub fn ollama(script: &Script, body: &Value, said: &Said, counts: &Counts, stream: bool) -> Body {
    let model = model(body, script);
    let Counts {
        input: prompt,
        output,
        ..
    } = *counts;
    let line = |message: Value, done: bool| {
        let mut one = json!({"model": model, "created_at": "2026-01-01T00:00:00Z",
            "message": message, "done": done});
        if done {
            one["done_reason"] = "stop".into();
            one["prompt_eval_count"] = prompt.into();
            one["eval_count"] = output.into();
        }
        format!("{one}\n").into_bytes()
    };
    let message = |content: &str| json!({"role": "assistant", "content": content});
    let mut out = Vec::new();
    match said {
        Said::Calls { before, calls } => {
            let mut call = message(before);
            call["tool_calls"] = calls
                .iter()
                .map(|c| json!({"function": {"name": c.name, "arguments": c.arguments}}))
                .collect();
            if stream {
                out.push(piece(line(call, false)));
                out.push(piece(line(message(""), true)));
            } else {
                out.push(piece(line(call, true)));
            }
        }
        Said::Text(said) if stream => {
            for part in pieces_of(said, script.pieces as usize) {
                out.push(text(line(message(&part), false)));
            }
            out.push(piece(line(message(""), true)));
        }
        Said::Text(said) => out.push(piece(line(message(said), true))),
    }
    let kind = match stream {
        true => "application/x-ndjson",
        false => "application/json",
    };
    (out, kind)
}
