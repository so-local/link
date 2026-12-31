//! The models a request names, wherever it names them, held to those its
//! key's route may be asked for.

use link_model_contract::route::models::Models;
use serde_json::{Map, Value};

/// Where a request names its models: its own, OpenRouter's fallbacks and
/// Anthropic's. Each is one or a list, by its name or with it in `model`.
pub(super) const NAMES: [&str; 3] = ["model", "models", "fallbacks"];

/// Every model `request` names, or why one can't be read: a name that isn't
/// text, or a field that a provider could read as another one of them.
pub(super) fn named(request: &Map<String, Value>) -> Result<Vec<&str>, String> {
    let other = |key: &&String| {
        NAMES
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name) && key != name)
    };
    if let Some(field) = request.keys().find(other) {
        let field = super::shapes::plain(field);
        return Err(format!("{field} isn't how the request names a model"));
    }
    let mut names = Vec::new();
    for field in NAMES {
        let named = match request.get(field) {
            None | Some(Value::Null) => continue,
            Some(Value::Array(models)) if field != "model" => models.as_slice(),
            Some(one) => std::slice::from_ref(one),
        };
        for model in named {
            let name = model.get("model").unwrap_or(model).as_str();
            names.push(name.ok_or_else(|| format!("a model in {field} whose name isn't text"))?);
        }
    }
    Ok(names)
}

/// Holds `request`, to `provider`, to `models`. One that names none is made
/// to name its agent's own, where its provider would otherwise pick.
pub(in crate::bridge) fn held(
    models: Option<&Models>,
    provider: &str,
    request: &mut Value,
) -> Result<(), String> {
    let Some(request) = request.as_object_mut() else {
        return Err("a request body that isn't a JSON object".into());
    };
    let names = named(request)?;
    let allowed = |name: &&&str| models.is_none_or(|models| lists(models, provider, name));
    if let Some(name) = names.iter().find(|name| !allowed(name)) {
        return Err(outside(name));
    }
    let picks = provider == "openrouter" || models.is_some_and(|models| models.allow.is_some());
    if !names.is_empty() || !picks {
        return Ok(());
    }
    let own = models.map(|models| models.own.as_str());
    let Some(own) = own.filter(|own| !own.is_empty()) else {
        return Err("the request names no model: name one in its model field".into());
    };
    request.insert("model".into(), own.into());
    Ok(())
}

/// OpenRouter's own tools that pick a model by themselves where a request
/// doesn't name one in each of these.
const TOOLS_PICK: [(&str, &[&str]); 2] =
    [("fusion", &["analysis_models"]), ("advisor", &["model"])];

/// Its plugins that do.
const PLUGINS_PICK: [(&str, &[&str]); 1] = [("fusion", &["analysis_models", "model"])];

/// What in a tool says nothing of the models its provider runs.
const SAYS_NOTHING: [&str; 4] = ["function", "headers", "input_examples", "input_schema"];

/// Where a request and what's in it hold tools: an input item's, and what a
/// message changes of them, too.
const HOLDS_TOOLS: [&str; 7] = [
    "add",
    "deferred_tools",
    "definition",
    "replace",
    "tool",
    "tool_changes",
    "tools",
];

/// Holds the models that the provider's own tools and plugins in `request`
/// run to `models`, wherever the request brings them.
pub(in crate::bridge) fn tools_held(
    models: Option<&Models>,
    provider: &str,
    request: &Value,
) -> Result<(), String> {
    let Some(models) = models.filter(|models| models.allow.is_some()) else {
        return Ok(());
    };
    // Settings saved at the provider can bring tools and models that aren't
    // seen here. A prompt that's text is the request's own.
    let saved = match (request["preset"].is_null(), request["prompt"].is_object()) {
        (false, _) => Some("preset"),
        (true, true) => Some("prompt"),
        (true, false) => None,
    };
    if let Some(field) = saved {
        return Err(format!(
            "the request's {field} names settings saved at the provider, which can run a model \
             that model.allow leaves out: send what they hold instead"
        ));
    }
    let mut tools = Vec::new();
    brought(request, &mut tools);
    for field in ["input", "messages"] {
        for item in many(&request[field]) {
            brought(item, &mut tools);
            many(&item["content"])
                .iter()
                .for_each(|part| brought(part, &mut tools));
        }
    }
    let mut names = Vec::new();
    for tool in tools {
        run_by(tool, &mut names)?;
    }
    for plugin in many(&request["plugins"]) {
        let id = plugin["id"].as_str().unwrap_or("");
        if plugin["enabled"] == false {
            continue;
        }
        // A router's serves that router alone, which the list names or
        // doesn't: beside it runs only the model that judges. One that names
        // no judge uses the router's own, which came with listing the router.
        if id.ends_with("-router") {
            names.push(&plugin["judge_model"]);
            continue;
        }
        names_its_own(id, &PLUGINS_PICK, plugin)?;
        named_in(plugin, &mut names)?;
    }
    for name in names
        .into_iter()
        .flat_map(many)
        .filter(|name| !name.is_null())
    {
        let name = (name.as_str()).ok_or("a tool runs a model whose name isn't text")?;
        if !lists(models, provider, name) {
            return Err(outside(name));
        }
    }
    Ok(())
}

/// Whether `models` lets `provider`'s `name` run. A preset saved there can
/// bring other models, whatever model it's asked with: only its own whole
/// name lists it.
fn lists(models: &Models, provider: &str, name: &str) -> bool {
    let allow = models.allow.as_deref();
    models.allows(provider, name)
        && (!super::tools::is_preset(name)
            || allow.is_none_or(|allow| allow.iter().any(|own| own == name)))
}

/// `value`'s items, or `value` alone.
fn many(value: &Value) -> &[Value] {
    match value {
        Value::Array(all) => all,
        one => std::slice::from_ref(one),
    }
}

/// Each tool that `value` brings, added to `tools`.
fn brought<'a>(value: &'a Value, tools: &mut Vec<&'a Value>) {
    let held = HOLDS_TOOLS.iter().filter_map(|key| value.get(key));
    tools.extend(held.flat_map(many));
}

/// The models that a provider's own `tool` runs, added to `names`, or why
/// it can't run: it would pick one off the list. A program's own runs none.
fn run_by<'a>(tool: &'a Value, names: &mut Vec<&'a Value>) -> Result<(), String> {
    let kind = tool["type"].as_str();
    // One that holds others is no program's, whatever it calls itself.
    let own = HOLDS_TOOLS.iter().all(|key| tool.get(key).is_none())
        && match kind {
            Some(kind) => matches!(kind, "function" | "custom"),
            None => tool.get("input_schema").is_some(),
        };
    if own {
        return Ok(());
    }
    if let Some(kind) = kind.and_then(|kind| kind.strip_prefix("openrouter:")) {
        names_its_own(kind, &TOOLS_PICK, &tool["parameters"])?;
    }
    // A toolset's settings are keyed by its server's tools' names, not by
    // what they say: what else it holds is read.
    let keyed = (kind == Some("mcp_toolset")).then_some("configs");
    let Some(fields) = tool.as_object() else {
        return named_in(tool, names);
    };
    (fields.iter())
        .filter(|(key, _)| Some(key.as_str()) != keyed)
        .try_for_each(|(key, value)| named_at(key, value, names))
}

/// Any model that `value`, of a provider's own tool, names, however deep,
/// and those that the tools in it run, added to `names`.
fn named_in<'a>(value: &'a Value, names: &mut Vec<&'a Value>) -> Result<(), String> {
    match value {
        Value::Array(all) => all.iter().try_for_each(|one| named_in(one, names)),
        Value::Object(fields) => {
            (fields.iter()).try_for_each(|(key, value)| named_at(key, value, names))
        }
        _ => Ok(()),
    }
}

/// [`named_in`], of one field: `value`, under `key`.
fn named_at<'a>(key: &str, value: &'a Value, names: &mut Vec<&'a Value>) -> Result<(), String> {
    if SAYS_NOTHING.contains(&key) {
        return Ok(());
    }
    let lower = key.to_ascii_lowercase();
    if lower.ends_with("model") || lower.ends_with("models") {
        names.push(value);
        return Ok(());
    }
    match HOLDS_TOOLS.contains(&key) {
        true => many(value).iter().try_for_each(|tool| run_by(tool, names)),
        false => named_in(value, names),
    }
}

/// That OpenRouter's `kind`, if it's one of `picks`, names in `settings`
/// each model it would otherwise pick.
fn names_its_own(kind: &str, picks: &[(&str, &[&str])], settings: &Value) -> Result<(), String> {
    let fields = picks.iter().find(|(picks, _)| *picks == kind);
    let left = fields.and_then(|(_, fields)| {
        fields
            .iter()
            .find(|field| many(&settings[**field]).iter().all(Value::is_null))
    });
    match left {
        None => Ok(()),
        Some(field) => Err(format!(
            "OpenRouter's {kind} picks a model by itself, and model.allow lists those this agent \
             may run: name one of them in its {field}"
        )),
    }
}

/// That `model` isn't one its agent may run.
pub(super) fn outside(model: &str) -> String {
    let shown: String = link_format::clean(model).chars().take(80).collect();
    format!(
        "{shown} isn't a model this agent may run: model.allow in its specification lists \
         those, and its owner can add it there"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::prepare;
    use super::super::tests::{key, sent, wired};
    use super::*;

    fn only(names: &[&str]) -> Option<Models> {
        Some(Models {
            own: names[0].into(),
            allow: Some(names.iter().map(|name| (*name).into()).collect()),
            hears: None,
        })
    }

    /// What `provider` is sent for `request`, held to `models`.
    fn asked(provider: &str, models: Option<Models>, request: &str) -> Result<Value, String> {
        let path = match provider {
            "anthropic" => "messages",
            _ => "chat/completions",
        };
        let head = format!(
            "POST /_link/model/v1/{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            request.len()
        );
        let mut key = key(provider);
        key.models = models.map(Box::new);
        let made = prepare(&key, &wired(head.as_bytes()), request.as_bytes(), false)?;
        let sent = sent(&made);
        Ok(serde_json::from_str(sent.split_once("\r\n\r\n").unwrap().1).unwrap())
    }

    /// A model its owner's list leaves out is refused wherever a request
    /// names it, and nothing hides one.
    #[test]
    fn a_model_off_the_list_is_refused_wherever_its_named() {
        for (provider, request) in [
            ("anthropic", json!({"model": "dear"})),
            ("openai", json!({"model": "dear"})),
            (
                "openrouter",
                json!({"model": "a/mine", "models": ["a/mine", "a/dear"]}),
            ),
            ("openrouter", json!({"models": ["a/mine", ["a/dear"]]})),
            ("openrouter", json!({"model": ["a/mine"]})),
            ("openrouter", json!({"model": {"name": "a/dear"}})),
            ("openrouter", json!({"model": "openrouter/auto"})),
            ("openrouter", json!({"model": "a/mine", "Model": "a/dear"})),
            (
                "anthropic",
                json!({"model": "mine", "fallbacks": [{"model": "dear"}]}),
            ),
        ] {
            let models = only(match provider {
                "openrouter" => &["a/mine"],
                _ => &["mine"],
            });
            let refused = asked(provider, models, &request.to_string());
            assert!(refused.is_err(), "{provider} was sent {request}");
        }
        // The last of two is what's read, checked and sent.
        let twice = r#"{"model": "dear", "model": "mine", "messages": []}"#;
        assert_eq!(
            asked("openai", only(&["mine"]), twice).unwrap()["model"],
            "mine"
        );
        let twice = r#"{"model": "mine", "model": "dear", "messages": []}"#;
        assert!(asked("openai", only(&["mine"]), twice).is_err());
    }

    /// A tool of the provider's that the owner lets run is held to the list
    /// for the models it runs, wherever the request brings it, and one that
    /// would pick by itself names one. A program's own tools aren't.
    #[test]
    fn a_tools_own_model_is_held_to_the_list() {
        let asked = |provider: &str, path: &str, models: Option<Models>, brings: &Value| {
            let mut request = brings.clone();
            request["model"] = models
                .as_ref()
                .map_or("a/mine", |models| &models.own)
                .into();
            let request = request.to_string();
            let head = format!(
                "POST /_link/model/v1/{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                request.len()
            );
            let mut key = key(provider);
            key.server_tools = true;
            key.models = models.map(Box::new);
            prepare(&key, &wired(head.as_bytes()), request.as_bytes(), false).map(drop)
        };
        let image = json!({"type": "image_generation", "model": "dear"});
        let fused = |settings: Value| json!({"tools": [{"type": "openrouter:fusion", "parameters": settings}]});
        for (provider, path, brings) in [
            (
                "anthropic",
                "messages",
                json!({"tools": [{"type": "advisor", "model": "dear"}]}),
            ),
            (
                "anthropic",
                "messages",
                json!({"tools": [{"type": "advisor", "model": {"id": "mine"}}]}),
            ),
            (
                "anthropic",
                "messages",
                json!({"messages": [{"role": "user", "content": [
                {"type": "tool_addition", "tool": {"type": "advisor", "model": "dear"}}]}]}),
            ),
            (
                "anthropic",
                "messages",
                json!({"tools": [{"type": "mcp_toolset", "mcp_server_name": "shop",
                "tools": [{"type": "advisor", "model": "dear"}]}]}),
            ),
            ("openai", "responses", json!({"tools": [image]})),
            (
                "openai",
                "responses",
                json!({"input": [{"type": "additional_tools", "tools": [image]}]}),
            ),
            (
                "openai",
                "responses",
                json!({"input": [{"type": "configuration_update",
                "tools": {"add": [{"definition": image}]}}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                fused(json!({"analysis_models": ["a/mine", "a/dear"]})),
            ),
            (
                "openrouter",
                "chat/completions",
                fused(json!({"analysis_models": ["a/mine"], "model": "a/dear"})),
            ),
            ("openrouter", "chat/completions", fused(json!({}))),
            (
                "openrouter",
                "chat/completions",
                json!({"tools": [{"type": "openrouter:advisor"}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "fusion"}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"deferred_tools": [{"type": "openrouter:advisor", "parameters": {"model": "a/dear"}}]}),
            ),
            ("openrouter", "chat/completions", json!({"preset": "mine"})),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "switchyard-router", "judge_model": "a/dear"}]}),
            ),
            (
                "openai",
                "responses",
                json!({"input": [{"type": "configuration_update",
                "tools": {"type": "function", "add": [{"definition": image}]}}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"tools": [{"type": "openrouter:advisor",
                "parameters": {"type": "function", "input_schema": {}, "model": "a/dear"}}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"tools": [{"type": "openrouter:advisor", "enabled": false,
                "parameters": {"enabled": false, "model": "a/dear"}}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"tools": [{"type": "openrouter:subagent", "parameters": {"model": "a/mine",
                "tools": [{"type": "openrouter:advisor", "parameters": {"model": "a/dear"}}]}}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "fusion", "analysis_models": ["a/mine"]}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "fusion", "analysis_models": ["a/mine"], "model": "a/mine",
                "tools": [{"type": "openrouter:advisor"}]}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"models": ["a/mine:nitro@preset/x"]}),
            ),
            (
                "openai",
                "responses",
                json!({"tools": [{"type": "image_generation", "model": "mine",
                "svg": {"model": "dear"}}]}),
            ),
            ("openai", "responses", json!({"prompt": {"id": "pmpt_1"}})),
        ] {
            let list = match provider {
                "openrouter" => only(&["a/mine"]),
                _ => only(&["mine"]),
            };
            let refused = asked(provider, path, list, &brings).unwrap_err();
            assert!(refused.contains("model"), "{refused}");
            asked(provider, path, None, &brings).unwrap();
        }
        let schema = json!({"type": "object", "properties": {"model": {"type": "string"}}});
        for (provider, path, brings) in [
            (
                "anthropic",
                "messages",
                json!({"tools": [{"type": "advisor", "model": "mine"}]}),
            ),
            (
                "anthropic",
                "messages",
                json!({"tools": [{"name": "buy", "input_schema": schema,
                "input_examples": [{"model": "dear"}]}]}),
            ),
            (
                "anthropic",
                "messages",
                json!({"tools": [{"type": "mcp_toolset", "mcp_server_name": "shop",
                "configs": {"list_models": {"enabled": true}}}]}),
            ),
            (
                "anthropic",
                "messages",
                json!({"tools": [{"type": "mcp_toolset", "mcp_server_name": "shop",
                "tools": [{"name": "list_models", "input_schema": schema}],
                "configs": {"list_models": {"enabled": true}}}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "switchyard-router", "algorithm": "capability"}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "switchyard-router", "judge_model": "a/mine"}]}),
            ),
            (
                "openai",
                "responses",
                json!({"tools": [{"type": "image_generation", "model": null},
                {"type": "function", "name": "buy", "parameters": schema}]}),
            ),
            (
                "openrouter",
                "chat/completions",
                fused(json!({"analysis_models": ["a/mine"]})),
            ),
            (
                "openrouter",
                "chat/completions",
                json!({"plugins": [{"id": "web"}, {"id": "fusion", "enabled": false},
                {"id": "auto-router", "pin_model": true, "excluded_models": ["a/dear"]}], "tools": [
                {"type": "openrouter:web_search"},
                {"type": "function", "function": {"name": "buy", "parameters": schema}}]}),
            ),
        ] {
            let list = match provider {
                "openrouter" => only(&["a/mine"]),
                _ => only(&["mine"]),
            };
            asked(provider, path, list, &brings).unwrap();
        }
    }

    /// A voice note is a form, held to the list with the provider's own tools
    /// on as with them off.
    #[test]
    fn a_voice_note_is_held_to_the_list_whatever_tools_run() {
        for (server_tools, model, goes) in [
            (false, "mine", true),
            (true, "mine", true),
            (true, "dear", false),
        ] {
            let form = format!(
                "--b1\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n--b1\r\n\
                 Content-Disposition: form-data; name=\"file\"; filename=\"a.ogg\"\r\n\
                 Content-Type: audio/ogg\r\n\r\nOggS\r\n--b1--\r\n"
            );
            let head = format!(
                "POST /_link/model/v1/audio/transcriptions HTTP/1.1\r\n\
                 Content-Type: multipart/form-data; boundary=b1\r\nContent-Length: {}\r\n\r\n",
                form.len()
            );
            let mut key = key("openai");
            key.server_tools = server_tools;
            key.models = only(&["mine"]).map(Box::new);
            let sent = prepare(&key, &wired(head.as_bytes()), form.as_bytes(), false).map(drop);
            assert_eq!(sent.is_ok(), goes, "{server_tools} {model}: {sent:?}");
        }
    }

    /// Each model on the list still goes, and any does with no list.
    #[test]
    fn a_model_on_the_list_goes_as_its_named() {
        for (models, name) in [
            (only(&["mine", "small-1.5"]), "mine"),
            (only(&["mine", "small-1.5"]), "small-1-5-20260101"),
            (None, "dear"),
            (
                Some(Models {
                    own: "mine".into(),
                    ..Models::default()
                }),
                "dear",
            ),
        ] {
            let request = json!({"model": name, "messages": []}).to_string();
            assert_eq!(asked("openai", models, &request).unwrap()["model"], name);
        }
    }

    /// One that names no model is its agent's own model's, where its
    /// provider would pick one, and refused where that isn't known.
    #[test]
    fn a_request_that_names_no_model_is_for_the_agents_own() {
        let own = Models {
            own: "a/mine".into(),
            ..Models::default()
        };
        for request in [r#"{"messages": []}"#, r#"{"model": null, "models": []}"#] {
            let sent = asked("openrouter", Some(own.clone()), request).unwrap();
            assert_eq!(sent["model"], "a/mine", "{request}");
            let sent = asked("openai", only(&["mine"]), request).unwrap();
            assert_eq!(sent["model"], "mine", "{request}");
            let refused = asked("openrouter", None, request).unwrap_err();
            assert!(refused.contains("model field"), "{refused}");
        }
    }
}
