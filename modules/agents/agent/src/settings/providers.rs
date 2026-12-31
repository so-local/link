//! Hosted models' providers and their keys: from a key's prefix, and
//! from the provider's own variable or the saved one.

use super::*;

/// The port of a `http://localhost:<port>` (or 127.0.0.1, [::1]) address.
pub fn local_port(url: &str) -> Option<u16> {
    let url = reqwest::Url::parse(url).ok()?;
    let local = matches!(url.host_str()?, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    local.then(|| url.port_or_known_default()).flatten()
}

/// The provider a key belongs to, from its prefix.
pub fn provider_of(key: &str) -> Option<&'static str> {
    if key.starts_with("sk-ant-") {
        Some("anthropic")
    } else if key.starts_with("sk-or-") {
        Some("openrouter")
    } else if key.starts_with("sk-") {
        Some("openai")
    } else {
        None
    }
}

/// The variable provider `provider`'s key is read from.
pub fn key_var(provider: &str) -> Option<&'static str> {
    KEY_VARS
        .iter()
        .find(|(p, _)| *p == provider)
        .map(|(_, var)| *var)
}

/// Hosted provider `provider`'s key, without asking: the stand-in's
/// placeholder where its models answer from the stand-in (`lnk model
/// provider set`), which is never sent anywhere; else its own variable's,
/// else the key saved with a model of that provider. Never another
/// provider's, since a model's name says whom it's sent to.
pub fn key_for_provider(provider: &str, saved: Option<&Model>) -> Option<Secret> {
    use link_model_contract::stand_in;
    let stood_in = match stand_in::stood_in(provider) {
        Ok(stood_in) => stood_in,
        // No key, rather than a real one where its stand-in may answer.
        Err(err) => {
            link_format::aside_failed("find its key", &format!("{err:#}"));
            return None;
        }
    };
    if stood_in && let Some(placeholder) = stand_in::placeholder(provider) {
        return Some(Secret::from(placeholder.to_string()));
    }
    key_for_provider_in(provider, saved, |var| {
        Secret::from_env(var).map(Secret::into_exposed)
    })
}

/// Every hosted model's key already kept on this installation: those saved
/// with each agent's model and fallback, agents in name order.
fn kept_keys() -> Vec<Model> {
    let Ok(names) = super::names() else {
        return Vec::new();
    };
    names
        .iter()
        .filter_map(|name| Settings::load(name).ok())
        .flat_map(|agent| [agent.model, agent.fallback])
        .flatten()
        .filter(|model| !model.api_key.is_empty())
        .collect()
}

/// Hosted provider `provider`'s key already kept on this installation. For
/// a command with no terminal and no variable to answer its question, such
/// as one Link Up runs through its tool. Never another provider's key.
pub fn kept_key_for_provider(provider: &str) -> Option<Secret> {
    kept_keys()
        .iter()
        .find_map(|model| key_for_provider_in(provider, Some(model), |_| None))
}

/// Any hosted key already kept on this installation, the first agent's:
/// what answers "which model" for an agent made with no terminal to ask in.
pub fn kept_key() -> Option<Secret> {
    kept_keys().first().map(|model| model.api_key.duplicate())
}

pub(super) fn key_for_provider_in(
    provider: &str,
    saved: Option<&Model>,
    get: impl Fn(&str) -> Option<String>,
) -> Option<Secret> {
    let from_env = key_var(provider)
        .and_then(&get)
        .map(|key| Secret::from(key.trim().to_string()))
        .filter(|key| !key.is_empty());
    from_env.or_else(|| {
        saved
            .filter(|m| m.provider == provider && !m.api_key.is_empty())
            .map(|m| m.api_key.duplicate())
    })
}

/// Each hosted provider with the variable its own tools read its key
/// from, as the model contract names it.
const KEY_VARS: [(&str, &str); 3] = {
    use link_model_contract::selection::Provider;
    const fn keyed(provider: Provider) -> (&'static str, &'static str) {
        match provider.variable() {
            Some(variable) => (provider.id(), variable),
            None => panic!("a hosted provider names its key's variable"),
        }
    }
    [
        keyed(Provider::Anthropic),
        keyed(Provider::OpenAi),
        keyed(Provider::OpenRouter),
    ]
};

/// The variables a hosted model's key can come from, for what we say.
pub const KEY_VARS_TEXT: &str = "ANTHROPIC_API_KEY, OPENAI_API_KEY or OPENROUTER_API_KEY";

/// Every variable a hosted model's key can come from.
pub fn key_vars() -> impl Iterator<Item = &'static str> {
    KEY_VARS.iter().map(|(_, var)| *var)
}

/// A hosted provider's key, set in that provider's own variable.
pub struct SetKey {
    /// Its provider, such as `anthropic`.
    pub provider: &'static str,
    /// The variable it's set in, such as `ANTHROPIC_API_KEY`.
    pub var: &'static str,
    /// The key.
    pub key: Secret,
}

/// A hosted model's key from its own provider's variable, so a new key
/// renews it; none for a model on this computer.
pub fn key_from_env(model: &Model) -> Option<Secret> {
    key_in(model, env)
}

/// Every hosted provider's key that is set, in the order of [`KEY_VARS`].
/// Several are never an error: who to bill is the person's to choose,
/// when the start asks.
pub fn keys_from_env() -> Vec<SetKey> {
    keys_in(env)
}

fn env(var: &str) -> Option<String> {
    Secret::from_env(var).map(Secret::into_exposed)
}

fn set_in(get: &impl Fn(&str) -> Option<String>, var: &str) -> Option<Secret> {
    get(var)
        .map(|key| Secret::from(key.trim().to_string()))
        .filter(|key| !key.is_empty())
}

pub(super) fn key_in(model: &Model, get: impl Fn(&str) -> Option<String>) -> Option<Secret> {
    KEY_VARS
        .iter()
        .find(|(provider, _)| *provider == model.provider)
        .and_then(|(_, var)| set_in(&get, var))
}

pub(super) fn keys_in(get: impl Fn(&str) -> Option<String>) -> Vec<SetKey> {
    KEY_VARS
        .iter()
        .filter_map(|(provider, var)| set_in(&get, var).map(|key| SetKey { provider, var, key }))
        .collect()
}
