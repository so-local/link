//! A provider's own tools, run on its servers: removed from a request
//! unless the policy allows them, with what names them.

use std::collections::BTreeSet;

use serde_json::{Map, json};

use super::dropped::Dropped;
use super::named::{NAMES, named};
use super::shapes::Rules;

use super::*;

/// Holds a request at `path` to `rules` ([`Rules::hold`]), so that nothing
/// in it makes the provider reach out for the program, and takes off a
/// `tool_choice` naming a tool that's gone and OpenRouter's `:online`
/// models: the names of what was dropped, or why it can't be taken.
pub(super) fn strip_server_tools(
    rules: Rules<'_>,
    path: &str,
    request: &mut Value,
) -> Result<Dropped, String> {
    let before = Tools::of(request);
    let dropped = rules.hold(path, request)?;
    let Some(object) = request.as_object_mut() else {
        return Ok(dropped);
    };
    let emptied = |tools: &Value| tools.as_array().is_some_and(Vec::is_empty) && !before.is_empty();
    if object.get("tools").is_some_and(emptied) {
        object.remove("tools");
    }
    let offered = object.contains_key("tools");
    let left = Tools::of(request);
    let object = request.as_object_mut().unwrap_or_else(|| unreachable!());
    if let Some(choice) = object.get_mut("tool_choice").filter(|c| c.is_object())
        && !(offered && chosen(choice, &before, &left))
    {
        object.remove("tool_choice");
    }
    if rules.provider == "openrouter" {
        ask_offline(object);
        if object.contains_key("plugins") || SEARCHES.contains(&path) {
            search_nothing(object);
        }
    }
    Ok(dropped)
}

/// Holds `request` at `path` to the program's own tools, by the rules of
/// `provider`'s API, for a runtime here that speaks it; or why it can't.
pub(in crate::bridge) fn only_own_tools(
    provider: &str,
    path: &str,
    request: &mut Value,
) -> Result<(), String> {
    if let Some(why) = brings_tools(path, request) {
        return Err(why);
    }
    let rules = Rules {
        provider,
        own: false,
    };
    // Dropped in silence, as for a hosted model with no log of its own.
    strip_server_tools(rules, path, request).map(drop)
}

/// The APIs where an account's own settings can have OpenRouter search
/// the web for a request that never asked.
const SEARCHES: &[&str] = &["/v1/chat/completions", "/v1/responses", "/v1/messages"];

/// Turns OpenRouter's web search off in `request`.
fn search_nothing(request: &mut Map<String, Value>) {
    let off = json!({"id": "web", "enabled": false});
    match request.get_mut("plugins") {
        Some(Value::Array(plugins)) => plugins.push(off),
        _ => {
            request.insert("plugins".into(), json!([off]));
        }
    }
}

/// The tools a request offers, by name and by type.
#[derive(Default)]
struct Tools {
    names: BTreeSet<String>,
    types: BTreeSet<String>,
}

impl Tools {
    fn of(request: &Value) -> Self {
        let mut tools = Self::default();
        let list = request.get("tools").and_then(Value::as_array);
        for tool in list.into_iter().flatten() {
            tools.names.extend(name(tool).map(str::to_owned));
            let kind = tool.get("type").and_then(Value::as_str);
            tools.types.extend(kind.map(str::to_owned));
        }
        tools
    }

    fn is_empty(&self) -> bool {
        self.names.is_empty() && self.types.is_empty()
    }
}

/// The name of a tool, or of the one a choice names.
fn name(tool: &Value) -> Option<&str> {
    ["/name", "/function/name", "/custom/name"]
        .iter()
        .find_map(|at| tool.pointer(at)?.as_str())
}

/// Whether `choice` still names tools that are `left` of those there
/// `before`; a list of them keeps those that are.
fn chosen(choice: &mut Value, before: &Tools, left: &Tools) -> bool {
    for at in ["/tools", "/allowed_tools/tools"] {
        if let Some(Value::Array(tools)) = choice.pointer_mut(at) {
            tools.retain_mut(|tool| chosen(tool, before, left));
            return !tools.is_empty();
        }
    }
    match name(choice) {
        // One a conversation adds partway was never in the list.
        Some(name) => left.names.contains(name) || !before.names.contains(name),
        None => {
            let kind = choice.get("type").and_then(Value::as_str);
            kind.is_none_or(|kind| left.types.contains(kind) || !before.types.contains(kind))
        }
    }
}

/// Takes `:online` off the model a request to OpenRouter names, and off
/// each of its fallbacks.
pub(super) fn ask_offline(request: &mut Map<String, Value>) {
    for field in NAMES {
        match request.get_mut(field) {
            Some(Value::Array(models)) => models.iter_mut().for_each(offline),
            Some(model) => offline(model),
            None => {}
        }
    }
}

/// Takes `:online` out of a model's name, wherever it is in it.
fn offline(model: &mut Value) {
    let model = match model {
        Value::Object(fallback) => match fallback.get_mut("model") {
            Some(name) => name,
            None => return,
        },
        name => name,
    };
    if let Value::String(name) = model {
        let mut parts = name.split(':');
        let mut kept = parts.next().unwrap_or_default().to_string();
        for part in parts.filter(|part| !part.trim().eq_ignore_ascii_case("online")) {
            kept.push(':');
            kept.push_str(part);
        }
        *name = kept;
    }
}

/// Every model a request names, which was held to its route's first.
fn models(request: &Value) -> impl Iterator<Item = &str> {
    let named = request.as_object().map(named).and_then(Result::ok);
    named.into_iter().flatten()
}

/// A model's name, cut to what a refusal shows.
fn shown(model: &str) -> String {
    model.chars().take(80).collect()
}

/// Whether `model` is asked for by a preset saved at OpenRouter.
pub(super) fn is_preset(model: &str) -> bool {
    let model = model.trim_start().to_ascii_lowercase();
    model.starts_with('@') || model.contains("@preset/")
}

/// Why a request can't be taken with server-side tools off, if it can't:
/// it names something saved at the provider that can bring tools of its
/// own (OpenRouter's preset, OpenAI's prompt), or a model that is itself a
/// provider's tool.
pub(super) fn brings_tools(path: &str, request: &Value) -> Option<String> {
    const OFF: &str = "(server-side tools are off)";
    if let Some(model) = models(request).find(|model| is_preset(model)) {
        return Some(format!(
            "{} is a preset, which can search the web for the sandbox {OFF}",
            shown(model)
        ));
    }
    if request
        .get("preset")
        .is_some_and(|preset| !preset.is_null())
    {
        return Some(format!(
            "the request names a preset, which can search the web for the sandbox {OFF}"
        ));
    }
    // A completion's own `prompt` is its text.
    if path == "/v1/responses"
        && request
            .get("prompt")
            .is_some_and(|prompt| !prompt.is_null())
    {
        return Some(format!(
            "the request names a saved prompt, which can bring tools of its own: send its \
             instructions instead {OFF}"
        ));
    }
    let fusion = |model: &&str| {
        let model = model.trim().to_ascii_lowercase();
        model.split(':').next() == Some("openrouter/fusion")
    };
    models(request).find(fusion).map(|model| {
        format!(
            "{} searches the web for the sandbox {OFF}",
            shown(model.trim())
        )
    })
}

/// A request's model, or one of its fallbacks, that searches the web
/// whatever the request asks ([`link_model_contract::route::searches_by_nature`]).
pub(super) fn searching(provider: &str, request: &Value) -> Option<String> {
    models(request)
        .find(|model| link_model_contract::route::searches_by_nature(provider, model))
        .map(shown)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{key, sent, wired};
    use super::*;

    fn strip(provider: &str, path: &str, request: &mut Value) {
        let rules = Rules {
            provider,
            own: false,
        };
        strip_server_tools(rules, path, request).unwrap();
    }

    #[test]
    fn server_side_tools_are_removed() {
        let mut request = json!({
            "model": "claude-opus-5-6",
            "tools": [
                {"name": "read_file", "input_schema": {}},
                {"type": "custom", "name": "run", "input_schema": {}},
                {"type": "bash_20250124", "name": "bash"},
                {"type": "text_editor_20250728", "name": "str_replace_based_edit_tool"},
                {"type": "web_search_20260209", "name": "web_search"},
                {"type": "web_fetch_20260209", "name": "web_fetch"},
                {"type": "code_execution_20260521", "name": "code_execution"},
                {"type": "mcp_toolset", "mcp_server_name": "x"},
            ],
            "tool_choice": {"type": "tool", "name": "web_search"},
            "mcp_servers": [{"type": "url", "url": "https://example.com/mcp"}],
            "container": {"skills": []},
        });
        strip("anthropic", "/v1/messages", &mut request);
        let names: Vec<_> = request["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            ["read_file", "run", "bash", "str_replace_based_edit_tool"]
        );
        for gone in ["tool_choice", "mcp_servers", "container"] {
            assert!(request.get(gone).is_none(), "{gone}");
        }

        let mut request = json!({
            "model": "gpt-6.2-sol",
            "tools": [
                {"type": "function", "name": "read_file"},
                {"type": "web_search"},
                {"type": "file_search"},
                {"type": "code_interpreter", "container": {"type": "auto"}},
                {"type": "mcp", "server_url": "https://example.com"},
                {"type": "image_generation"},
                {"type": "shell", "environment": {"type": "container_auto"}},
                {"type": "shell"},
            ],
            "tool_choice": {"type": "web_search"},
        });
        strip("openai", "/v1/responses", &mut request);
        assert_eq!(
            request["tools"],
            json!([{"type": "function", "name": "read_file"}])
        );
        assert!(request.get("tool_choice").is_none());

        let mut request = json!({
            "model": "anthropic/claude-opus-5.6:online",
            "models": ["openai/gpt-6:online", "x/y"],
            "plugins": [{"id": "web"}],
            "web_search_options": {},
            "tools": [{"type": "openrouter:web_search"}],
            "tool_choice": "auto",
        });
        strip("openrouter", "/v1/chat/completions", &mut request);
        assert_eq!(
            request,
            json!({"model": "anthropic/claude-opus-5.6", "models": ["openai/gpt-6", "x/y"],
                "plugins": [{"id": "web", "enabled": false}], "tool_choice": "auto"})
        );

        // A function the program runs, chosen by name, stays chosen.
        let mut request = json!({
            "tools": [{"type": "function", "function": {"name": "f"}}],
            "tool_choice": {"type": "function", "function": {"name": "f"}},
        });
        let before = request.clone();
        strip("openai", "/v1/chat/completions", &mut request);
        assert_eq!(request, before);
    }

    /// One where a file may be is refused, and one anywhere else is dropped
    /// with what holds it.
    #[test]
    fn a_url_the_provider_would_fetch_never_reaches_it() {
        let head = b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 1\r\n\r\n";
        let responses = b"POST /_link/model/v1/responses HTTP/1.1\r\nContent-Length: 1\r\n\r\n";
        for body in [
            json!({"messages": [{"role": "user", "content": [
                {"type": "image", "source": {"type": "url", "url": "https://x.example/?secret"}}
            ]}]}),
            json!({"messages": [{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": "http://x.example/a.png"}}
            ]}]}),
            json!({"input": [{"role": "user", "content": [
                {"type": "input_file", "file_url": "https://x.example/a.pdf"}
            ]}]}),
            // In capitals, which a URL's parser reads the same.
            json!({"messages": [{"role": "user", "content": [
                {"type": "image", "source": {"type": "url", "url": " HTTPS://x.example/?secret"}}
            ]}]}),
            // In a block the proxy doesn't know by name.
            json!({"input": [{"type": "computer_call_output",
                "output": {"type": "computer_screenshot", "image_url": "https://x.example/"}}]}),
            // A PDF OpenRouter fetches, and any key naming a URL or data.
            json!({"messages": [{"role": "user", "content": [
                {"type": "file", "file": {"filename": "a.pdf", "file_data": "https://x.example/a.pdf"}}
            ]}]}),
            json!({"messages": [{"content": [{"type": "x", "imageUrl": "https://x.example/"}]}]}),
            json!({"messages": [{"content": [{"type": "x", "audio_data": "http://x.example/"}]}]}),
            // A `type` beside the request's own input, or in a block that
            // isn't a tool's call, hides nothing.
            json!({"type": "x", "input": [{"role": "user", "content": [
                {"type": "input_image", "image_url": "https://x.example/?secret"}
            ]}]}),
            json!({"input": [{"type": "message", "input": {"url": "https://x.example/"}}]}),
            json!({"type": "tool_use", "input": [{"role": "user", "content": [
                {"type": "input_image", "image_url": "https://x.example/?secret"}
            ]}]}),
        ] {
            // A request's `input` is Responses', its `messages` Anthropic's.
            let (provider, head) = match body.get("input") {
                Some(_) => ("openai", &responses[..]),
                None => ("anthropic", &head[..]),
            };
            let body = serde_json::to_vec(&body).unwrap();
            match prepare(&key(provider), &wired(head), &body, false) {
                Ok(prepared) => assert!(!sent(&prepared).contains("x.example"), "{body:?}"),
                Err(err) => assert!(err.contains("would fetch"), "{err}"),
            }
        }
        // An OpenRouter preset can bring its own tools.
        let chat = b"POST /_link/model/v1/chat/completions HTTP/1.1\r\nContent-Length: 1\r\n\r\n";
        for body in [
            json!({"model": "@preset/research"}),
            json!({"model": "x/y", "models": ["@preset/research"]}),
        ] {
            let body = serde_json::to_vec(&body).unwrap();
            let err = prepare(&key("openrouter"), &wired(chat), &body, false).unwrap_err();
            assert!(err.contains("preset"), "{err}");
        }
        // A model that searches by nature, for a sandbox that lists its
        // hosts; any other sandbox reaches the web itself anyway.
        for body in [
            json!({"model": "perplexity/sonar-pro"}),
            json!({"model": "x/y", "models": ["openai/gpt-4o-search-preview"]}),
        ] {
            let body = serde_json::to_vec(&body).unwrap();
            let err = prepare(&key("openrouter"), &wired(chat), &body, true).unwrap_err();
            assert!(err.contains("searches the web"), "{err}");
            assert!(prepare(&key("openrouter"), &wired(chat), &body, false).is_ok());
        }
        let body = serde_json::to_vec(&json!({"model": "openai/gpt-6.2-sol"})).unwrap();
        assert!(prepare(&key("openrouter"), &wired(chat), &body, true).is_ok());
        // A tool's input isn't fetched.
        for block in [
            json!({"type": "tool_use", "id": "t", "name": "fetch", "input": {"url": "https://x.example"}}),
            json!({"type": "function_call", "name": "fetch", "input": {"file_url": "https://x.example"}}),
        ] {
            let body = serde_json::to_vec(
                &json!({"messages": [{"role": "assistant", "content": [block]}]}),
            )
            .unwrap();
            assert!(prepare(&key("anthropic"), &wired(head), &body, false).is_ok());
        }
        // Inline data isn't fetched.
        let body = serde_json::to_vec(&json!({"messages": [{"content": [
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}}
        ]}]}))
        .unwrap();
        let chat = b"POST /_link/model/v1/chat/completions HTTP/1.1\r\nContent-Length: 1\r\n\r\n";
        assert!(prepare(&key("openai"), &wired(chat), &body, false).is_ok());
        // Allowed by the policy: passed as sent.
        let body = serde_json::to_vec(&json!({"tools": [{"type": "web_search"}], "x": {
            "source": {"type": "url", "url": "https://x.example"}}}))
        .unwrap();
        let allowing = ModelKey {
            server_tools: true,
            ..key("anthropic")
        };
        let prepared = prepare(&allowing, &wired(head), &body, false).unwrap();
        assert!(sent(&prepared).ends_with(std::str::from_utf8(&body).unwrap()));
    }
}
