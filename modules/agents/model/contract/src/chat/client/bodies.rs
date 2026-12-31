//! What's sent to the model: each provider's address and request body,
//! with the images and documents it takes.

use super::view::{Json, list, number, object, owned, text, value};
use super::*;

/// `{base}/v1/messages`: Anthropic's clients add `/v1` to their base.
pub fn anthropic_url(model: &Model) -> String {
    let base = model
        .base_url
        .as_deref()
        .unwrap_or("https://api.anthropic.com")
        .trim_end_matches('/');
    format!("{base}/v1/messages")
}

/// `{base}/chat/completions`: a hosted provider's base holds its `/v1`
/// (the proxy's too), a runtime's here doesn't.
pub fn openai_url(model: &Model) -> anyhow::Result<String> {
    Ok(format!("{}/chat/completions", openai_base(model)?))
}

/// `{base}/responses`: OpenAI's Responses API, the only one its current
/// models take tools through.
pub fn responses_url(model: &Model) -> anyhow::Result<String> {
    Ok(format!("{}/responses", openai_base(model)?))
}

/// The API `provider` is asked on: Anthropic's Messages, OpenAI's
/// Responses, and Chat Completions for every other, which OpenRouter and
/// the runtimes here speak.
pub fn api(provider: &str) -> Api {
    match provider {
        "anthropic" => Api::Anthropic,
        "openai" => Api::Responses,
        _ => Api::Chat,
    }
}

/// Where the provider lists its models, `/v1/models` on every one, as
/// Link's proxy passes it: Anthropic's a thousand at once, its most.
pub fn models_url(model: &Model) -> anyhow::Result<String> {
    Ok(match model.provider.as_str() {
        "anthropic" => anthropic_url(model).replace("/v1/messages", "/v1/models?limit=1000"),
        _ => format!("{}/models", openai_base(model)?),
    })
}

/// A provider's address up to and with its `/v1`.
pub fn openai_base(model: &Model) -> anyhow::Result<String> {
    Ok(match (&model.base_url, model.provider.as_str()) {
        (Some(base), "ollama" | "local") => format!("{}/v1", base.trim_end_matches('/')),
        (Some(base), _) => base.trim_end_matches('/').to_string(),
        (None, "openai") => "https://api.openai.com/v1".into(),
        (None, "openrouter") => "https://openrouter.ai/api/v1".into(),
        (None, other) => match crate::models::providers::declared(other) {
            Some(declared) => declared.base_url.clone(),
            None => bail!("no address for the model's provider, {other}"),
        },
    })
}

/// Whether Anthropic's request for `name` asks for its faster service:
/// the prompt asks, and the model offers it.
pub fn anthropic_fast(name: &str, prompt: &Prompt) -> bool {
    prompt.fast && super::super::offers_fast("anthropic", name)
}

/// The body `provider`'s API is sent for `prompt`, asking `name`, its
/// hosts held to the owner's `data` rule where it routes to several.
pub fn provider_body<'a>(
    provider: &str,
    name: &'a str,
    prompt: &Prompt<'a>,
    data: crate::policy::Data,
) -> Json<'a> {
    match api(provider) {
        Api::Anthropic => anthropic_body(name, prompt),
        Api::Responses => responses_body(name, prompt),
        _ => openai_body(name, provider, prompt, data),
    }
}

/// Whether Anthropic is asked to drop thinking sent back that no longer
/// follows what it followed (a compacted chat, a changed tool or
/// instruction), which its current models refuse the whole request for.
fn drops_unbound(name: &str, prompt: &Prompt) -> bool {
    prompt.thinking.thinks == Thinks::Adaptive
        && prompt
            .messages
            .iter()
            .any(|m| thought(m, "anthropic", name).next().is_some())
}

/// Whether the last calls answered in `prompt` go back without thinking,
/// as where another model made them.
fn calls_unthought(name: &str, prompt: &Prompt) -> bool {
    let last = prompt.messages.iter().rev().find(|m| m.role == "assistant");
    let answered = prompt
        .messages
        .last()
        .is_some_and(|m| !m.answers.is_empty());
    answered
        && last
            .is_some_and(|m| !m.calls.is_empty() && thought(m, "anthropic", name).next().is_none())
}

/// The betas Anthropic's request for `name` is asked under, as its
/// header lists them.
pub fn anthropic_betas(name: &str, prompt: &Prompt) -> Option<String> {
    let betas = [
        (anthropic_fast(name, prompt), super::super::FAST_BETA),
        (drops_unbound(name, prompt), super::super::BINDING_BETA),
    ];
    let asked: Vec<&str> = betas
        .iter()
        .filter(|(asks, _)| *asks)
        .map(|(_, b)| *b)
        .collect();
    (!asked.is_empty()).then(|| asked.join(","))
}

/// The system prompt and the last message marked for the cache, unless
/// the prompt asks for no cache: the next request reads everything before
/// its own new parts from it. The tools come before the system prompt, so
/// its mark covers them too.
pub fn anthropic_body<'a>(name: &'a str, prompt: &Prompt<'a>) -> Json<'a> {
    let mut body = anthropic_rest(name, prompt);
    let messages = (0..prompt.messages.len()).map(|i| anthropic_message(name, prompt, i));
    body.set("messages", list(messages));
    body
}

/// Message `i` of `prompt` as Anthropic's body holds it: the last marked
/// for the cache.
pub fn anthropic_message<'a>(name: &str, prompt: &Prompt<'a>, i: usize) -> Json<'a> {
    let last = prompt.messages.len().saturating_sub(1);
    let m = &prompt.messages[i];
    let mut blocks: Vec<Json> = m
        .answers
        .iter()
        .map(|a| {
            let content = list(
                [object([
                    ("type", text("text")),
                    ("text", text(or_nothing(&a.text))),
                ])]
                .into_iter()
                .chain(a.parts.iter().map(anthropic_part)),
            );
            object([
                ("type", text("tool_result")),
                ("tool_use_id", text(&a.call)),
                ("is_error", Json::Bool(a.failed)),
                ("content", content),
            ])
        })
        .collect();
    blocks.extend(thought(m, "anthropic", name).map(value));
    // Its images and documents before its text.
    blocks.extend(m.parts.iter().map(anthropic_part));
    if !m.text.is_empty() || (m.answers.is_empty() && m.calls.is_empty() && m.parts.is_empty()) {
        blocks.push(object([
            ("type", text("text")),
            ("text", text(or_nothing(&m.text))),
        ]));
    }
    blocks.extend(m.calls.iter().map(|c| {
        let input = match &c.arguments {
            Value::Object(_) => value(&c.arguments),
            _ => object([]),
        };
        object([
            ("type", text("tool_use")),
            ("id", text(&c.id)),
            ("name", text(&c.name)),
            ("input", input),
        ])
    }));
    if i == last
        && let Some(block) = blocks.last_mut()
        && let Some(mark) = cache_control(prompt.cache)
    {
        block.set("cache_control", mark);
    }
    object([("role", text(&m.role)), ("content", Json::List(blocks))])
}

/// Anthropic's body for `prompt` with its messages left out, their list
/// empty. It still reads them: whether thinking goes back in them says
/// what the rest asks of it.
pub fn anthropic_rest<'a>(name: &'a str, prompt: &Prompt<'a>) -> Json<'a> {
    let mut body = object([
        ("model", text(name)),
        ("max_tokens", number(prompt.answer)),
        ("stream", Json::Bool(true)),
        ("messages", Json::List(Vec::new())),
    ]);
    if !prompt.system.is_empty() {
        let mut system = object([("type", text("text")), ("text", text(prompt.system))]);
        if let Some(mark) = cache_control(prompt.cache) {
            system.set("cache_control", mark);
        }
        body.set("system", list([system]));
    }
    if !prompt.tools.is_empty() {
        body.set(
            "tools",
            list(prompt.tools.iter().map(|t| {
                object([
                    ("name", text(&t.name)),
                    ("description", text(&t.description)),
                    ("input_schema", value(&t.schema)),
                ])
            })),
        );
    }
    let think = prompt.thinking;
    match (think.thinks, think.level) {
        // Off, as far as the model can be: at the least effort, and
        // omitted unless thinking goes back, which only a model that
        // thinks whatever it's told gave.
        (Thinks::Adaptive, level) => {
            let mut asked = object([("type", text("adaptive"))]);
            if drops_unbound(name, prompt) {
                asked.set(
                    "block_binding",
                    object([("prefix_mismatch_behavior", text("drop_block"))]),
                );
            }
            if level != Thinking::Off || drops_unbound(name, prompt) {
                body.set("thinking", asked);
            }
            let effort = match level {
                Thinking::Off => "low",
                level => level.word(),
            };
            body.set("output_config", object([("effort", text(effort))]));
        }
        // Its budget under the answer's, as the provider requires. A turn
        // whose calls go back without the thinking before them is refused
        // with it on, so it goes on without.
        (Thinks::Budget, level) if level != Thinking::Off && !calls_unthought(name, prompt) => {
            let budget = think.budget.min(prompt.answer.saturating_sub(1));
            if budget >= 1024 {
                body.set(
                    "thinking",
                    object([("type", text("enabled")), ("budget_tokens", number(budget))]),
                );
            }
        }
        _ => {}
    }
    if anthropic_fast(name, prompt) {
        body.set("speed", text("fast"));
    }
    body
}

/// Anthropic's mark that the prompt up to it is cached: kept as long as
/// `cache` names (`"1h"`, its `ttl`), else as long as Anthropic keeps one
/// unasked. None where the prompt asks for no cache.
fn cache_control(cache: Cache<&str>) -> Option<Json<'_>> {
    match cache {
        Cache::Lasts(ttl) => Some(object([("type", text("ephemeral")), ("ttl", text(ttl))])),
        Cache::Unasked => Some(object([("type", text("ephemeral"))])),
        Cache::Off => None,
    }
}

/// A part as Anthropic takes it: an image or a PDF a block of its own, in
/// base64; a text document its text, under its name; an image larger
/// than Anthropic takes, a line saying so.
fn anthropic_part(part: &Media) -> Json<'_> {
    if part.is_text() {
        return object([("type", text("text")), ("text", owned(text_document(part)))]);
    }
    let data = part.encoded();
    let source = |data: String| {
        object([
            ("type", text("base64")),
            ("media_type", text(&part.media)),
            ("data", owned(data)),
        ])
    };
    match part.kind {
        Kind::Image if data.len() > ANTHROPIC_IMAGE_MAX => object([
            ("type", text("text")),
            (
                "text",
                owned(format!(
                    "{} was left out: Anthropic takes images of at most {} MiB in base64",
                    part.named(),
                    ANTHROPIC_IMAGE_MAX >> 20
                )),
            ),
        ]),
        Kind::Image => object([("type", text("image")), ("source", source(data))]),
        Kind::Document => object([("type", text("document")), ("source", source(data))]),
        Kind::Voice => object([("type", text("text")), ("text", owned(heard(part)))]),
    }
}

/// A voice note, which no model is sent: its words are its message's.
fn heard(part: &Media) -> String {
    format!("{}: heard, its words in the message", part.named())
}

/// A text document as every model reads it: its text, under its name.
fn text_document(part: &Media) -> String {
    format!("{}\n{}", part.named(), String::from_utf8_lossy(&part.bytes))
}

/// A part in an OpenAI-shaped request: an image as an `image_url`, a PDF
/// as a `file`, each a `data:` URL, to a provider that `takes` them
/// (OpenAI, OpenRouter); a text document as its text, to any; else a
/// line saying it was left out.
fn openai_part(part: &Media, takes: bool) -> Json<'_> {
    let said = |words: String| object([("type", text("text")), ("text", owned(words))]);
    match (part.kind, takes) {
        _ if part.is_text() => said(text_document(part)),
        (Kind::Voice, _) => said(heard(part)),
        (Kind::Image, true) => object([
            ("type", text("image_url")),
            ("image_url", object([("url", owned(part.data_url()))])),
        ]),
        (Kind::Document, true) => object([
            ("type", text("file")),
            (
                "file",
                object([
                    ("filename", owned(document_name(part))),
                    ("file_data", owned(part.data_url())),
                ]),
            ),
        ]),
        (kind, false) => said(format!(
            "{} was left out: this model takes no {}s through Link yet",
            part.named(),
            kind.word()
        )),
    }
}

/// A document's file name, its own or one by its type.
fn document_name(part: &Media) -> String {
    part.name
        .clone()
        .unwrap_or_else(|| format!("document.{}", part.extension()))
}

/// Text a provider takes: never empty.
fn or_nothing(text: &str) -> &str {
    match text.is_empty() {
        true => "(nothing)",
        false => text,
    }
}

/// A tool's answer as text: its own, or that it failed and why.
fn answered(a: &Answer) -> Json<'_> {
    match a.failed {
        true => owned(format!("It failed: {}", a.text)),
        false => text(&a.text),
    }
}

/// A call's arguments as the text OpenAI's APIs take: its object, or an
/// empty one.
fn arguments(c: &Call) -> Json<'_> {
    match &c.arguments {
        Value::Object(_) => owned(c.arguments.to_string()),
        _ => text("{}"),
    }
}

pub fn openai_body<'a>(
    name: &'a str,
    provider: &str,
    prompt: &Prompt<'a>,
    data: crate::policy::Data,
) -> Json<'a> {
    let mut body = openai_rest(name, provider, prompt, data);
    if let Some(Json::List(all)) = body.get_mut("messages") {
        for m in prompt.messages {
            openai_items(m, provider, name, all);
        }
    }
    body
}

/// The items `m` is in a Chat Completions body for `provider`'s `name`,
/// added to `all`.
pub fn openai_items<'a>(m: &'a Message, provider: &str, name: &str, all: &mut Vec<Json<'a>>) {
    // Only it takes images and documents through Link here.
    let takes = provider == "openrouter";
    for a in &m.answers {
        all.push(object([
            ("role", text("tool")),
            ("tool_call_id", text(&a.call)),
            ("content", answered(a)),
        ]));
    }
    if m.calls.is_empty() {
        // A tool's message takes text only: its answer's images and
        // documents go in the message after, before its own.
        let parts: Vec<Json> = m
            .answers
            .iter()
            .flat_map(|a| &a.parts)
            .chain(&m.parts)
            .map(|part| openai_part(part, takes))
            .collect();
        if !parts.is_empty() {
            all.push(object([
                ("role", text(&m.role)),
                ("content", openai_content(parts, &m.text, takes)),
            ]));
        } else if !m.text.is_empty() || m.answers.is_empty() {
            let mut message = object([("role", text(&m.role)), ("content", text(&m.text))]);
            reasoned(&mut message, m, provider, name);
            all.push(message);
        }
        return;
    }
    let calls = list(m.calls.iter().map(|c| {
        object([
            ("id", text(&c.id)),
            ("type", text("function")),
            (
                "function",
                object([("name", text(&c.name)), ("arguments", arguments(c))]),
            ),
        ])
    }));
    let said = match m.text.is_empty() {
        true => Json::Null,
        false => text(&m.text),
    };
    let mut message = object([
        ("role", text(&m.role)),
        ("content", said),
        ("tool_calls", calls),
    ]);
    reasoned(&mut message, m, provider, name);
    all.push(message);
}

/// A Chat Completions body for `prompt` with its messages left out: its
/// list holding only the instructions, where there are any.
pub fn openai_rest<'a>(
    name: &'a str,
    provider: &str,
    prompt: &Prompt<'a>,
    data: crate::policy::Data,
) -> Json<'a> {
    let mut all = Vec::new();
    if !prompt.system.is_empty() {
        all.push(object([
            ("role", text("system")),
            ("content", text(prompt.system)),
        ]));
    }
    let mut body = object([
        ("model", text(name)),
        ("messages", Json::List(all)),
        ("stream", Json::Bool(true)),
        (
            "stream_options",
            object([("include_usage", Json::Bool(true))]),
        ),
    ]);
    if !prompt.tools.is_empty() {
        body.set(
            "tools",
            list(prompt.tools.iter().map(|t| {
                object([
                    ("type", text("function")),
                    (
                        "function",
                        object([
                            ("name", text(&t.name)),
                            ("description", text(&t.description)),
                            ("parameters", value(&t.schema)),
                        ]),
                    ),
                ])
            })),
        );
    }
    // The longest answer.
    if prompt.answer > 0 {
        body.set("max_tokens", number(prompt.answer));
    }
    if provider == "openrouter" {
        // Its cost in the usage.
        body.set("usage", object([("include", Json::Bool(true))]));
        // Only the hosts that keep the owner's data rule see the prompt.
        if let Some(provider) = super::privacy::provider(data) {
            body.set("provider", Json::Value(std::borrow::Cow::Owned(provider)));
        }
    }
    if prompt.thinking.thinks == Thinks::Effort {
        let effort = match prompt.thinking.level {
            Thinking::Off => "minimal",
            level => level.word(),
        };
        match provider {
            "openrouter" => body.set("reasoning", object([("effort", text(effort))])),
            _ => body.set("reasoning_effort", text(effort)),
        }
    }
    body
}

/// OpenAI's Responses request, kept by no one but Link (`store` false):
/// each turn sends the whole conversation, a call and its answer as
/// items of their own. OpenAI's current models take tools only here,
/// and think at least a little: off asks for the least, `low`.
pub fn responses_body<'a>(name: &'a str, prompt: &Prompt<'a>) -> Json<'a> {
    let mut body = responses_rest(name, prompt);
    if let Some(Json::List(input)) = body.get_mut("input") {
        for m in prompt.messages {
            responses_items(m, name, input);
        }
    }
    body
}

/// The items `m` is in a Responses body for `name`, added to `input`.
pub fn responses_items<'a>(m: &'a Message, name: &str, input: &mut Vec<Json<'a>>) {
    for a in &m.answers {
        input.push(object([
            ("type", text("function_call_output")),
            ("call_id", text(&a.call)),
            ("output", answered(a)),
        ]));
    }
    // Its reasoning before what it said, as Responses returned it.
    input.extend(thought(m, "openai", name).map(value));
    // An answer's output takes text only: its images and documents
    // go in the message after it, before the message's own.
    let parts: Vec<&Media> = m
        .answers
        .iter()
        .flat_map(|a| &a.parts)
        .chain(&m.parts)
        .collect();
    if !parts.is_empty() || !m.text.is_empty() || (m.answers.is_empty() && m.calls.is_empty()) {
        input.push(responses_message(&m.role, &parts, &m.text));
    }
    for c in &m.calls {
        input.push(object([
            ("type", text("function_call")),
            ("call_id", text(&c.id)),
            ("name", text(&c.name)),
            ("arguments", arguments(c)),
        ]));
    }
}

/// A Responses body for `prompt` with its messages left out, its input
/// empty.
pub fn responses_rest<'a>(name: &'a str, prompt: &Prompt<'a>) -> Json<'a> {
    let mut body = object([
        ("model", text(name)),
        ("input", Json::List(Vec::new())),
        ("stream", Json::Bool(true)),
        ("store", Json::Bool(false)),
    ]);
    if !prompt.system.is_empty() {
        body.set("instructions", text(prompt.system));
    }
    if !prompt.tools.is_empty() {
        // Not strict: a tool's schema is the tool's own, which OpenAI's
        // strict mode would refuse unless every property were required.
        body.set(
            "tools",
            list(prompt.tools.iter().map(|t| {
                object([
                    ("type", text("function")),
                    ("name", text(&t.name)),
                    ("description", text(&t.description)),
                    ("parameters", value(&t.schema)),
                    ("strict", Json::Bool(false)),
                ])
            })),
        );
    }
    if prompt.answer > 0 {
        body.set("max_output_tokens", number(prompt.answer));
    }
    if prompt.thinking.thinks == Thinks::Effort {
        let effort = match prompt.thinking.level {
            Thinking::Off => "low",
            level => level.word(),
        };
        body.set("reasoning", object([("effort", text(effort))]));
        // Kept by no one but Link, its reasoning comes back encrypted, to
        // be sent again with the turn it's part of.
        body.set("include", list([text("reasoning.encrypted_content")]));
    }
    if prompt.fast && super::super::offers_fast("openai", name) {
        body.set("service_tier", text("priority"));
    }
    body
}

/// Whose shape a thinking value is in, by its `type`: each provider is
/// sent back only its own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Returned {
    /// Anthropic's `thinking` and `redacted_thinking` blocks.
    Anthropic,
    /// Responses' `reasoning` items.
    Responses,
    /// OpenRouter's `reasoning.text`, `reasoning.summary` and
    /// `reasoning.encrypted` details.
    OpenRouter,
}

impl Returned {
    fn of(thinking: &Value) -> Option<Self> {
        match thinking["type"].as_str()? {
            "thinking" | "redacted_thinking" => Some(Self::Anthropic),
            "reasoning" => Some(Self::Responses),
            kind if kind.starts_with("reasoning.") => Some(Self::OpenRouter),
            _ => None,
        }
    }

    /// The shape `provider` takes thinking back in, where it takes any.
    fn to(provider: &str) -> Option<Self> {
        match provider {
            "anthropic" => Some(Self::Anthropic),
            "openai" => Some(Self::Responses),
            "openrouter" => Some(Self::OpenRouter),
            _ => None,
        }
    }
}

/// Whether `provider` takes a model's thinking back.
pub fn takes_back(provider: &str) -> bool {
    Returned::to(provider).is_some()
}

/// The blocks of `thinking` that `provider` takes back, in order.
pub fn taken_back<'a>(thinking: &'a [Value], provider: &str) -> impl Iterator<Item = &'a Value> {
    let shape = Returned::to(provider);
    thinking
        .iter()
        .filter(move |thinking| shape.is_some() && Returned::of(thinking) == shape)
}

/// `m`'s thinking that goes back to `provider`'s `name`, in order: what
/// that model thought itself, and none another did.
pub fn thought<'a>(m: &'a Message, provider: &str, name: &str) -> impl Iterator<Item = &'a Value> {
    let theirs = m.thought_by.as_ref().is_none_or(|by| {
        by.provider == provider && by.model.as_deref().is_none_or(|model| model == name)
    });
    taken_back(&m.thinking, provider).filter(move |_| theirs)
}

/// `message`, the model's own in a Chat Completions request, with its
/// reasoning details where its provider takes them back (OpenRouter's).
fn reasoned<'a>(message: &mut Json<'a>, m: &'a Message, provider: &str, name: &str) {
    if provider != "openrouter" {
        return;
    }
    let details: Vec<Json> = thought(m, provider, name).map(value).collect();
    if !details.is_empty() {
        message.set("reasoning_details", Json::List(details));
    }
}

/// A message as a Responses input item: the model's own as its text,
/// anyone else's as its parts, then its text. The model's message takes
/// no images or documents, so its parts go as the lines saying what
/// they were.
fn responses_message<'a>(role: &'a str, parts: &[&'a Media], said: &'a str) -> Json<'a> {
    if role == "assistant" {
        let lines: Vec<String> = parts
            .iter()
            .map(|part| match part.is_text() {
                true => text_document(part),
                false => format!("{} ({})", part.named(), part.kind.word()),
            })
            .chain((!said.is_empty()).then(|| said.to_string()))
            .collect();
        let lines = lines.join("\n\n");
        return object([
            ("role", text(role)),
            (
                "content",
                list([object([
                    ("type", text("output_text")),
                    ("text", owned(or_nothing(&lines).to_string())),
                ])]),
            ),
        ]);
    }
    let mut content: Vec<Json> = parts.iter().map(|part| responses_part(part)).collect();
    if !said.is_empty() || content.is_empty() {
        content.push(object([
            ("type", text("input_text")),
            ("text", text(or_nothing(said))),
        ]));
    }
    object([("role", text(role)), ("content", Json::List(content))])
}

/// A part as Responses takes it: an image an `input_image`, a PDF an
/// `input_file`, each a `data:` URL; a text document its text, under its
/// name.
fn responses_part(part: &Media) -> Json<'_> {
    let said = |words: String| object([("type", text("input_text")), ("text", owned(words))]);
    match part.kind {
        _ if part.is_text() => said(text_document(part)),
        Kind::Voice => said(heard(part)),
        Kind::Image => object([
            ("type", text("input_image")),
            ("image_url", owned(part.data_url())),
        ]),
        Kind::Document => object([
            ("type", text("input_file")),
            ("filename", owned(document_name(part))),
            ("file_data", owned(part.data_url())),
        ]),
    }
}

/// A message's `parts`, then its `text`: a list of them for a provider
/// that `takes` images and documents, else all as text, which any
/// runtime takes.
fn openai_content<'a>(parts: Vec<Json<'a>>, said: &'a str, takes: bool) -> Json<'a> {
    let said = (!said.is_empty()).then(|| object([("type", text("text")), ("text", text(said))]));
    let all = parts.into_iter().chain(said);
    match takes {
        true => list(all),
        false => owned(
            all.filter_map(|part| part.get("text").and_then(Json::as_str).map(str::to_string))
                .collect::<Vec<_>>()
                .join("\n\n"),
        ),
    }
}

#[cfg(test)]
#[path = "bodies/tests.rs"]
mod tests;
