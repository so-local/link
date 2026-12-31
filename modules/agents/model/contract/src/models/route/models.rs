//! The models a key's route may be asked for: its agent's own, and those
//! its owner's list allows.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    /// The agent's own model there, which a request that names none is for.
    pub own: String,
    /// The only models it may ask for, its own among them. None: any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<Vec<String>>,
    /// The model that hears its voice notes, allowed for that alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hears: Option<String>,
}

impl Models {
    /// Whether `provider` may be asked for `model`, by the name it's
    /// allowed under or another of that same model's.
    pub fn allows(&self, provider: &str, model: &str) -> bool {
        self.allow
            .as_ref()
            .is_none_or(|allow| lists(allow, provider, model))
    }
}

/// `model` without the name of `provider`, who serves it, as its bridge is
/// asked for it.
pub fn bare<'a>(provider: &str, model: &'a str) -> &'a str {
    let model = model.trim();
    let Some((served, rest)) = model.split_once('/') else {
        return model;
    };
    // A runtime here goes by either name.
    let here = |name: &str| {
        ["local", "ollama"]
            .iter()
            .any(|own| own.eq_ignore_ascii_case(name))
    };
    match served.eq_ignore_ascii_case(provider) || here(served) && here(provider) {
        // OpenRouter's own models are routers, each a model of its own.
        true if provider != "openrouter" || rest.contains('/') => rest,
        _ => model,
    }
}

/// Whether `allow`, a specification's list, names `provider`'s `model`,
/// under any of that model's names.
pub fn lists(allow: &[String], provider: &str, model: &str) -> bool {
    let asked = plain(provider, model);
    let undated = undated(&asked);
    allow.iter().any(|name| {
        let name = plain(provider, name);
        name == asked || name == undated || Some(name.as_str()) == variant_of(provider, &asked)
    })
}

/// `model`'s name as every spelling of it reads: its case, a dot for a
/// dash, its own provider's name before it and Ollama's `:latest` make no
/// difference.
fn plain(provider: &str, model: &str) -> String {
    let mut model = bare(provider, model).to_ascii_lowercase().replace('.', "-");
    if let Some(tagged) = model.strip_suffix(":latest") {
        model.truncate(tagged.len());
    }
    model
}

/// `model` without the date or `latest` that names a release of it.
fn undated(model: &str) -> &str {
    if let Some(name) = model.strip_suffix("-latest") {
        return name;
    }
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    for (length, dashes) in [(9, &[0][..]), (11, &[0, 5, 8][..])] {
        let Some(at) = model.len().checked_sub(length) else {
            continue;
        };
        let Some((name, date)) = model.split_at_checked(at) else {
            continue;
        };
        let dated = dashes.iter().all(|at| date.as_bytes()[*at] == b'-')
            && digits(&date.replace('-', ""))
            && date.matches('-').count() == dashes.len();
        if dated && !name.is_empty() {
            return name;
        }
    }
    model
}

/// The model `asked` is a variant of at OpenRouter (`:nitro`, `:floor`),
/// which only says which of its hosts answers.
fn variant_of<'a>(provider: &str, asked: &'a str) -> Option<&'a str> {
    (provider == "openrouter").then(|| asked.split(':').next())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(names: &[&str]) -> Models {
        Models {
            own: names[0].into(),
            allow: Some(names.iter().map(|name| (*name).into()).collect()),
            hears: None,
        }
    }

    /// A model is allowed under each of its own names, and none of
    /// another's.
    #[test]
    fn a_model_is_allowed_by_any_of_its_names() {
        let haiku = only(&["claude-haiku-5-5"]);
        for name in [
            "claude-haiku-5-5",
            "Claude-Haiku-5-5",
            "anthropic/claude-haiku-5-5",
            "claude-haiku-5-5-20261001",
            "claude-haiku-5-5-latest",
        ] {
            assert!(haiku.allows("anthropic", name), "{name}");
        }
        for name in [
            "claude-opus-5-5",
            "claude-haiku-5-5-fast",
            "claude-haiku-5-5-2026100",
            "claude-haiku-5",
            "openai/claude-haiku-5-5",
            "",
        ] {
            assert!(!haiku.allows("anthropic", name), "{name}");
        }
        assert!(only(&["model-1-5"]).allows("anthropic", "model-1.5"));
        assert!(only(&["gpt-5.5"]).allows("openai", "gpt-5.5-2026-04-01"));
        assert!(!only(&["gpt-5.5"]).allows("openai", "gpt-5.5:nitro"));
    }

    /// A router picks among models its owner's list leaves out, so it's
    /// allowed only by its own name.
    #[test]
    fn a_router_is_allowed_only_by_name() {
        let model = only(&["maker/model-1.5"]);
        assert!(model.allows("openrouter", "maker/model-1.5:nitro"));
        assert!(!model.allows("openrouter", "openrouter/auto"));
        assert!(!model.allows("openrouter", "auto"));
        assert!(only(&["openrouter/auto"]).allows("openrouter", "openrouter/auto"));
    }

    #[test]
    fn a_runtimes_newest_is_the_model_itself() {
        assert!(only(&["qwen3"]).allows("local", "qwen3:latest"));
        assert!(only(&["qwen3:latest"]).allows("local", "qwen3"));
        assert!(!only(&["qwen3"]).allows("local", "qwen3:8b"));
    }

    /// A list may name a model with who serves it, as `model.default` does,
    /// and a runtime here goes by either of its names.
    #[test]
    fn a_list_names_who_serves_a_model() {
        let routed = only(&["openrouter/maker/model-1.5"]);
        assert!(routed.allows("openrouter", "maker/model-1.5"));
        assert!(only(&["maker/model-1.5"]).allows("openrouter", "openrouter/maker/model-1.5"));
        assert!(!routed.allows("openrouter", "maker/other"));
        for (listed, served) in [("local/qwen3", "ollama"), ("ollama/qwen3", "local")] {
            assert!(only(&[listed]).allows(served, "qwen3"), "{listed}");
            assert!(!only(&[listed]).allows(served, "other"), "{listed}");
        }
    }

    #[test]
    fn no_list_allows_any() {
        assert!(Models::default().allows("openai", "anything"));
    }
}
