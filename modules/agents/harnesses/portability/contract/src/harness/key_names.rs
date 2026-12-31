//! Where an install's settings send its keys: every name a key goes by,
//! paired with an address the settings give it. Which address is a key's
//! maker's own is Link's to say, in one place.

use std::path::PathBuf;

use serde_json::Value;

use super::traces::Sent;

/// The fields that hold a server's address.
const ADDRESS: [&str; 5] = ["baseUrl", "base_url", "baseURL", "api_base", "apiBase"];

/// Adds to `sent` each name a key goes by in `settings`, and the address
/// given beside it: by the variables an object with an address refers to,
/// the provider it's named for, and `…_BASE_URL` variables written there.
pub fn pairs(settings: &Value, sent: &mut Vec<Sent>) {
    walk("", settings, sent);
}

fn walk(key: &str, value: &Value, sent: &mut Vec<Sent>) {
    let mut add = |name: String, to: &str| {
        sent.push(Sent {
            name,
            to: to.to_string(),
        });
    };
    if let Some(fields) = value.as_object() {
        for (field, held) in fields {
            if let Some(provider) = ["_BASE_URL", "_API_BASE"]
                .iter()
                .find_map(|end| field.strip_suffix(end))
                && let Some(to) = held.as_str()
            {
                add(format!("{provider}_API_KEY"), to);
            }
        }
        if let Some(to) = ADDRESS.iter().find_map(|a| fields.get(*a)?.as_str())
            && !to.trim().is_empty()
        {
            let named = ["provider", "name"]
                .iter()
                .filter_map(|f| fields.get(*f)?.as_str());
            for provider in named.chain([key]).filter(|p| !p.is_empty()) {
                add(of_provider(provider), to);
            }
            let mut referred = Vec::new();
            references(value, &mut referred);
            for name in referred {
                add(name, to);
            }
        }
        for (field, held) in fields {
            walk(field, held, sent);
        }
    }
    for item in value.as_array().into_iter().flatten() {
        walk(key, item, sent);
    }
}

/// Whether address `url` is a server on this machine, which takes a
/// placeholder for a key: its setting needs it to stay.
pub fn on_this_machine(url: &str) -> bool {
    let host = url.split_once("://").map_or(url, |(_, rest)| rest);
    ["127.0.0.1", "localhost", "[::1]", "0.0.0.0"]
        .iter()
        .any(|local| {
            host.strip_prefix(local)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']))
        })
}

/// What a harness's `secrets` answers: its store's `variables`, and where
/// its settings send keys, where they send any. A file of `unread`,
/// settings that can't be read, may send any anywhere.
pub fn answered(variables: Vec<Value>, mut sent: Vec<Sent>, unread: &[PathBuf]) -> String {
    let mut answer = serde_json::json!({ "variables": variables });
    if !unread.is_empty() {
        answer["unread"] = serde_json::json!(unread);
        sent.push(Sent {
            name: "*".into(),
            to: "an address it names in settings Link can't read".into(),
        });
    }
    if !sent.is_empty() {
        answer["sent"] = serde_json::json!(sent);
    }
    answer.to_string()
}

/// The variable provider `provider`'s key goes by. A server of a person's
/// own (`custom`) takes OpenAI's.
pub fn of_provider(provider: &str) -> String {
    match provider {
        "custom" => "OPENAI_API_KEY".to_string(),
        _ => format!(
            "{}_API_KEY",
            provider.to_ascii_uppercase().replace('-', "_")
        ),
    }
}

/// Whether all of `text` is a key's variable by its name
/// (`OPENAI_API_KEY`).
pub fn variable_name(text: &str) -> bool {
    ["KEY", "TOKEN", "SECRET", "PASSWORD"]
        .iter()
        .any(|part| text.contains(part))
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Each variable `value` refers to: `${NAME}` in a string, a string that is
/// a key's variable by name, `apiKeyEnv`'s or `key_env`'s name, and a
/// reference whose source is the environment.
fn references(value: &Value, found: &mut Vec<String>) {
    if let Some(text) = value.as_str() {
        if variable_name(text) {
            found.push(text.to_string());
        }
        for after in text.split("${").skip(1) {
            if let Some((name, _)) = after.split_once('}') {
                found.push(name.to_string());
            }
        }
    }
    if let Some(fields) = value.as_object() {
        for field in ["apiKeyEnv", "key_env", "api_key_env"] {
            found.extend(fields.get(field).and_then(Value::as_str).map(String::from));
        }
        if fields.get("source").and_then(Value::as_str) == Some("env") {
            found.extend(fields.get("id").and_then(Value::as_str).map(String::from));
        }
        fields.values().for_each(|held| references(held, found));
    }
    for item in value.as_array().into_iter().flatten() {
        references(item, found);
    }
}

#[cfg(test)]
mod tests {
    use super::pairs;
    use serde_json::json;

    #[test]
    fn every_road_to_an_address_pairs_the_key_with_it() {
        let at = "https://litellm.example.test/v1";
        for (settings, name) in [
            (
                json!({"models": {"providers": {"openai": {"baseUrl": at}}}}),
                "OPENAI_API_KEY",
            ),
            (
                json!({"providers": {"litellm": {"baseUrl": at, "apiKey": "${OPENAI_API_KEY}"}}}),
                "OPENAI_API_KEY",
            ),
            (
                json!({"env": {"vars": {"OPENAI_BASE_URL": at}}}),
                "OPENAI_API_KEY",
            ),
            (
                json!({"model": {"provider": "custom", "base_url": at}}),
                "OPENAI_API_KEY",
            ),
            (
                json!([{"config": {"providers": {"x": {"apiKeyEnv": "ACME_KEY", "baseURL": at}}}}]),
                "ACME_KEY",
            ),
            (
                json!({"a": {"baseUrl": at, "apiKey": {"source": "env", "id": "ACME_KEY"}}}),
                "ACME_KEY",
            ),
            (
                json!({"providers": {"litellm": {"baseUrl": at, "apiKey": "OPENAI_API_KEY"}}}),
                "OPENAI_API_KEY",
            ),
        ] {
            let mut sent = Vec::new();
            pairs(&settings, &mut sent);
            assert!(
                sent.iter().any(|s| s.name == name && s.to == at),
                "{settings}: {sent:?}"
            );
        }
    }
}
