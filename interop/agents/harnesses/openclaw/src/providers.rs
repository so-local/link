//! The model's providers: the one the model is on, the ones Link set
//! and unsets, and Ollama's and a hosted model's entries.

use super::*;
use link_harness_contract::models::{Facts, Thinks};

/// The providers OpenClaw reaches a model from, which its contract names.
/// Of the runtimes on this machine it reaches Ollama's alone.
pub(super) const REACHED: [&str; 4] = ["ollama", "anthropic", "openai", "openrouter"];

/// Each provider entry Link manages, and what it is for `model`: a
/// local Ollama model registered with its address, so OpenClaw knows it
/// without live discovery (doctor checks its tools then); a hosted model
/// with an address (Link's proxy, which adds its key) pointed there,
/// speaking its own API. None: removed.
pub(super) fn providers(
    model: &harness::Model,
    facts: Option<&Facts>,
) -> Vec<(&'static str, Option<serde_json::Value>)> {
    REACHED
        .into_iter()
        .map(|name| {
            let entry = match name {
                _ if model.provider != name => None,
                "ollama" => ollama_provider(model),
                _ => hosted_provider(model, facts),
            };
            (name, entry)
        })
        .collect()
}

/// Where `configure` keeps the providers whose entries it set, beside
/// OpenClaw's state, to unset only those when they're no longer the
/// model's.
pub(super) const PROVIDERS_SET: &str = "link-providers.json";

/// The providers whose entries Link set, in [`PROVIDERS_SET`].
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    providers: Vec<String>,
}

link_files::specification!(Set, include_str!("providers.schema.toml"));

/// The providers set, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Set>()
}

/// The most bytes an image may hold, by the model `configure` set in
/// `config`, OpenClaw's own. OpenClaw saves a larger one to a file first,
/// and any for a model it takes to read text only, as it does each of
/// Ollama's: with its file helper on its fallbacks, that fails.
pub(super) fn image_most(config: &serde_json::Value) -> usize {
    let model = config["agents"]["defaults"]["model"]["primary"].as_str();
    let sees = model
        .and_then(|id| id.split_once('/'))
        .is_some_and(|(provider, name)| harness::images::seen_by(provider, name));
    if sees { INLINE_IMAGE_MOST } else { 0 }
}

/// OpenClaw's own limit on an image it passes on as it came.
const INLINE_IMAGE_MOST: usize = 2_000_000;

/// Of `providers` without an entry now, those whose entries Link may
/// have set before, as `record` lists them: without a record (an install
/// configured before there was one), all of them. Until
/// [`record_providers`] says what this configure left, `record` lists
/// those and the ones with an entry now, so a configure that stops
/// halfway forgets none.
pub(super) fn providers_gone(
    record: &Kept,
    providers: &[(&'static str, Option<serde_json::Value>)],
) -> anyhow::Result<Vec<&'static str>> {
    let read = record
        .read()
        .map_err(anyhow::Error::from)
        .and_then(|bytes| {
            bytes
                .map(|bytes| link_files::saved::parse_json::<Set>(&bytes))
                .transpose()
        });
    let before: Option<Vec<String>> = match read {
        Ok(set) => set.map(|set| set.providers),
        // As without a record: each may be one Link set.
        Err(err) => {
            link_format::aside_failed("read the providers Link set before", &err);
            None
        }
    };
    let gone: Vec<&'static str> = providers
        .iter()
        .filter(|(_, entry)| entry.is_none())
        .map(|(name, _)| *name)
        .filter(|name| {
            before
                .as_ref()
                .is_none_or(|before| before.iter().any(|b| b == name))
        })
        .collect();
    record_providers(record, providers, &gone)?;
    Ok(gone)
}

/// Records the providers with an entry now, and `kept`, those still to
/// unset.
pub(super) fn record_providers(
    record: &Kept,
    providers: &[(&'static str, Option<serde_json::Value>)],
    kept: &[&str],
) -> anyhow::Result<()> {
    let set = Set {
        providers: providers
            .iter()
            .filter(|(name, entry)| entry.is_some() || kept.contains(name))
            .map(|(name, _)| name.to_string())
            .collect(),
    };
    Ok(record.write(&link_files::saved::print_json(&set)?)?)
}

/// The variable in OpenClaw's `.env` holding the model's address
/// (`Model.base_url`), which a model on this machine reaches through
/// Link's proxy with the proxy's secret in it.
pub(super) const MODEL_URL: &str = "LNK_OPENCLAW_MODEL_URL";

/// The model's address in a provider's entry: the variable holding it,
/// which OpenClaw reads (`${VAR}` in a config value), so the address
/// never is on the command line of `openclaw config set`.
const MODEL_URL_VAR: &str = "${LNK_OPENCLAW_MODEL_URL}";

/// The provider entry for a local Ollama model.
fn ollama_provider(model: &harness::Model) -> Option<serde_json::Value> {
    model.base_url.as_ref()?;
    let name = model.name.as_deref()?;
    Some(json!({
        "baseUrl": MODEL_URL_VAR,
        "apiKey": "ollama-local",
        "api": "ollama",
        // The same window on both sides: OpenClaw budgets its prompt to
        // it, and asks Ollama for it (`num_ctx`), whose own default (a few
        // thousand tokens) is smaller than OpenClaw's instructions alone.
        "models": [{
            "id": name,
            "name": name,
            "contextWindow": OLLAMA_CONTEXT,
            "params": {"num_ctx": OLLAMA_CONTEXT},
        }],
    }))
}

/// The context window a local Ollama model runs with: room for OpenClaw's
/// instructions and a conversation, in what a Mac with 16 GB can hold.
const OLLAMA_CONTEXT: u32 = 32_768;

/// OpenClaw names models `<provider>/<model>` (`ollama/qwen3:8b`).
/// A hosted model's provider at another address (Link's proxy): the
/// address, and the API to speak there. OpenClaw takes a provider with a
/// `baseUrl` but no `api` for an OpenAI-compatible server, so Anthropic's
/// requests would go to `/chat/completions`, which the proxy refuses.
/// OpenAI's is its Responses API, as OpenClaw speaks to OpenAI itself: a
/// reasoning model (`gpt-6.2-sol`) refuses function tools with a
/// reasoning effort over chat completions.
fn hosted_provider(model: &harness::Model, facts: Option<&Facts>) -> Option<serde_json::Value> {
    model.base_url.as_ref().filter(|_| !model.is_local())?;
    let api = match model.provider.as_str() {
        "anthropic" => "anthropic-messages",
        "openai" => "openai-responses",
        _ => "openai-completions",
    };
    let mut entry = json!({"baseUrl": MODEL_URL_VAR, "api": api});
    if let ("openrouter", Some(name)) = (model.provider.as_str(), model.name.as_deref()) {
        entry["models"] = json!([routed(name, facts)]);
    }
    Some(entry)
}

/// OpenRouter's model `name`, with what Link knows of it. OpenClaw reads
/// OpenRouter's own listing for that, which its sandbox can't reach, and
/// otherwise takes a model to read text only and never think.
fn routed(name: &str, facts: Option<&Facts>) -> serde_json::Value {
    let input: &[&str] = match harness::images::seen_by("openrouter", name) {
        true => &["text", "image"],
        false => &["text"],
    };
    let mut model = json!({"id": name, "name": name, "input": input});
    if let Some(window) = facts.and_then(|facts| facts.window) {
        model["contextWindow"] = json!(window);
    }
    if let Some(thinks) = facts.and_then(|facts| facts.thinking) {
        model["reasoning"] = json!(thinks != Thinks::No);
    }
    model
}

pub(super) fn model_id(model: &harness::Model) -> Option<String> {
    Some(format!("{}/{}", model.provider, model.name.as_deref()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_openclaw_takes_to_read_text_only_is_sent_no_image() {
        let most =
            |id: &str| image_most(&json!({"agents": {"defaults": {"model": {"primary": id}}}}));
        assert_eq!(most("anthropic/claude-sonnet-5-6"), INLINE_IMAGE_MOST);
        assert_eq!(most("ollama/qwen3:8b"), 0);
        assert_eq!(image_most(&json!({})), 0);
    }

    #[test]
    fn model_ids() {
        let local = harness::Model {
            provider: "ollama".into(),
            name: Some("qwen3:8b".into()),
            base_url: Some("http://localhost:11434".into()),
            ..Default::default()
        };
        assert_eq!(model_id(&local).as_deref(), Some("ollama/qwen3:8b"));
        assert_eq!(
            ollama_provider(&local).unwrap()["models"],
            json!([{
                "id": "qwen3:8b",
                "name": "qwen3:8b",
                "contextWindow": 32768,
                "params": {"num_ctx": 32768},
            }])
        );
        let hosted = harness::Model {
            provider: "openai".into(),
            ..Default::default()
        };
        assert_eq!(model_id(&hosted), None);
        assert_eq!(hosted_provider(&hosted, None), None);
    }

    /// OpenClaw learns OpenRouter's models from a listing its sandbox can't
    /// reach, and takes one it doesn't know to read text only and never
    /// think: it's told what Link knows.
    #[test]
    fn openclaw_is_told_of_openrouter_s_model() {
        let facts = link_harness_contract::models::Facts {
            window: Some(1_000_000),
            thinking: Some(Thinks::Adaptive),
            ..Default::default()
        };
        let models = |provider: &str, name: &str, facts| {
            let model = harness::Model {
                provider: provider.into(),
                name: Some(name.into()),
                base_url: Some("http://127.0.0.1:40781/_link/model/v1".into()),
                ..Default::default()
            };
            hosted_provider(&model, facts).unwrap()["models"].take()
        };
        let sees = "anthropic/claude-sonnet-5-6";
        assert_eq!(
            models("openrouter", sees, Some(&facts)),
            json!([{"id": sees, "name": sees, "input": ["text", "image"],
                "contextWindow": 1_000_000, "reasoning": true}])
        );
        let unknown = "example/one";
        assert_eq!(
            models("openrouter", unknown, None),
            json!([{"id": unknown, "name": unknown, "input": ["text"]}])
        );
        // OpenClaw ships what it knows of these.
        for provider in ["anthropic", "openai"] {
            assert_eq!(models(provider, "one", Some(&facts)), json!(null));
        }
    }

    #[test]
    fn only_the_models_own_provider_is_kept() {
        let set = |model: &harness::Model| -> Vec<&str> {
            providers(model, None)
                .into_iter()
                .filter_map(|(name, entry)| entry.map(|_| name))
                .collect()
        };
        // Switched from Ollama to OpenAI's default with lan (no proxy):
        // Ollama's entry goes, and none is set.
        let hosted = harness::Model {
            provider: "openai".into(),
            ..Default::default()
        };
        assert!(set(&hosted).is_empty());
        assert_eq!(providers(&hosted, None).len(), 4);
        let local = harness::Model {
            provider: "ollama".into(),
            name: Some("qwen3:8b".into()),
            base_url: Some("http://localhost:11434".into()),
            ..Default::default()
        };
        assert_eq!(set(&local), ["ollama"]);
        let on_wire = harness::Model {
            provider: "anthropic".into(),
            base_url: Some("http://127.0.0.1:40781/_link/model".into()),
            ..Default::default()
        };
        assert_eq!(set(&on_wire), ["anthropic"]);
    }

    /// Only the providers Link set before, and not now, are unset: none
    /// at a configure that changes nothing, where it was three.
    #[test]
    fn only_the_providers_link_set_are_unset() {
        let dir =
            std::env::temp_dir().join(format!("lnk-openclaw-providers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let record = Kept::theirs(dir.join(PROVIDERS_SET));
        // Each unset as it goes.
        let gone = |model: &harness::Model| {
            let providers = providers(model, None);
            let gone = providers_gone(&record, &providers).unwrap();
            record_providers(&record, &providers, &[]).unwrap();
            gone
        };
        let local = harness::Model {
            provider: "ollama".into(),
            name: Some("qwen3:8b".into()),
            base_url: Some("http://localhost:11434".into()),
            ..Default::default()
        };
        let on_wire = harness::Model {
            provider: "anthropic".into(),
            base_url: Some("http://127.0.0.1:40781/_link/model".into()),
            ..Default::default()
        };
        let hosted = harness::Model {
            provider: "openai".into(),
            ..Default::default()
        };
        // No record yet (configured before there was one): all the others.
        assert_eq!(gone(&local), ["anthropic", "openai", "openrouter"]);
        // The same again: nothing to unset.
        assert!(gone(&local).is_empty());
        // Another provider: the one Link set before goes.
        assert_eq!(gone(&on_wire), ["ollama"]);
        assert!(gone(&on_wire).is_empty());
        // A model with no entry of its own: the last one goes, then none.
        assert_eq!(gone(&hosted), ["anthropic"]);
        assert!(gone(&hosted).is_empty());
        assert!(gone(&local).is_empty());
        // A configure that stops before it's done, or an unset that
        // fails, leaves it to the next.
        providers_gone(&record, &providers(&on_wire, None)).unwrap();
        assert_eq!(gone(&hosted), ["ollama", "anthropic"]);
        assert!(
            providers_gone(&record, &providers(&local, None))
                .unwrap()
                .is_empty()
        );
        // Ollama's unset failed: it's kept for the next.
        record_providers(&record, &providers(&hosted, None), &["ollama"]).unwrap();
        assert_eq!(gone(&hosted), ["ollama"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hosted_model_on_the_wire_speaks_its_own_api() {
        let on_wire = |provider: &str, base: &str| harness::Model {
            provider: provider.into(),
            api_key: "sk-ant-api03-link-wire".to_string().into(),
            base_url: Some(base.into()),
            ..Default::default()
        };
        let base = "http://127.0.0.1:40781/_link/model";
        assert_eq!(
            hosted_provider(&on_wire("anthropic", base), None).unwrap(),
            json!({"baseUrl": MODEL_URL_VAR, "api": "anthropic-messages"})
        );
        // OpenAI's over its Responses API, where a reasoning model takes
        // function tools with its reasoning effort (`gpt-6.2-sol` refuses
        // them on `/v1/chat/completions`); OpenRouter's over chat completions.
        for (provider, api) in [
            ("openai", "openai-responses"),
            ("openrouter", "openai-completions"),
        ] {
            let v1 = format!("{base}/v1");
            assert_eq!(
                hosted_provider(&on_wire(provider, &v1), None).unwrap(),
                json!({"baseUrl": MODEL_URL_VAR, "api": api}),
                "{provider}"
            );
        }
    }
}
