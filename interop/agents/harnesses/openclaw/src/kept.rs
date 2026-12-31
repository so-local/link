//! The secrets an install keeps in its secret store and in its settings,
//! beside its `.env` and its auth profiles: each named as a `.env` would
//! name it, so Link makes each its own and takes it out of the copy.

use std::path::{Path, PathBuf};

use anyhow::Context;
use link_harness_contract::harness::key_names::{on_this_machine, variable_name};
use serde_json::Value;

const DATABASE: &str = "state/openclaw.sqlite";

/// Each channel token OpenClaw's settings may hold, by the variable a
/// `.env` names it by, which OpenClaw reads it from too.
const CHANNEL_TOKENS: &[(&str, &str, &str)] = &[
    ("telegram", "botToken", "TELEGRAM_BOT_TOKEN"),
    ("discord", "token", "DISCORD_BOT_TOKEN"),
    ("slack", "botToken", "SLACK_BOT_TOKEN"),
    ("slack", "appToken", "SLACK_APP_TOKEN"),
];

/// A value this short is no secret, and taking it out of every file of
/// the copy would take much else with it.
const SHORTEST: usize = 8;

/// Each secret of OpenClaw home `root`, an original, by name: the settings'
/// channel tokens and model providers' keys, resolved where they refer to
/// the store, a file or a token file, its `env` keys, any other field of the
/// settings named as a secret, then every secret its store keeps. A reference to the environment is the `.env`'s to say, and
/// one only a program answers can't be read.
#[cfg(test)]
fn secrets(root: &Path) -> anyhow::Result<Named> {
    Ok(found(root)?.0)
}

/// The name `gateway.auth.token` would go by.
const OWN_GATEWAY_TOKEN: &str = "GATEWAY_AUTH_TOKEN";

/// Each secret, its name and value.
type Named = Vec<(String, String)>;

/// [`secrets`], and the names of those that are a tool's or a server's own,
/// by the field that holds them.
pub(crate) fn found(root: &Path) -> anyhow::Result<(Named, Vec<String>)> {
    let store = store(root)?;
    let mut found: Vec<(String, String)> = Vec::new();
    let mut add = |name: String, value: String| {
        if value.len() >= SHORTEST && !found.iter().any(|(_, v)| *v == value) {
            found.push((name, value));
        }
    };
    let config = config(root)?;
    let held = |value: &Value| resolve(value, &store, &config);
    for (channel, key, variable) in CHANNEL_TOKENS {
        let section = &config["channels"][channel];
        if let Some(value) = held(&section[*key]) {
            add(variable.to_string(), value);
        }
        if *channel == "telegram"
            && let Some(file) = section["tokenFile"].as_str()
            && let Some(text) = read_secrets_file(Path::new(file))
        {
            add(variable.to_string(), text.trim().to_string());
        }
        for (account, settings) in section["accounts"].as_object().into_iter().flatten() {
            if let Some(value) = held(&settings[*key]) {
                add(format!("{variable}_{}", upper(account)), value);
            }
        }
    }
    let providers = config["models"]["providers"].as_object();
    for (provider, entry) in providers.into_iter().flatten() {
        // A server on this machine takes a placeholder, which its entry
        // needs to stay.
        if !on_this_machine(entry["baseUrl"].as_str().unwrap_or_default())
            && let Some(value) = held(&entry["apiKey"])
        {
            let name = format!("{}_API_KEY", upper(provider));
            add(name, value);
        }
    }
    let env = [&config["env"], &config["env"]["vars"]];
    for (name, value) in env.iter().filter_map(|e| e.as_object()).flatten() {
        if secretish(name)
            && let Some(value) = held(value)
        {
            add(name.clone(), value);
        }
    }
    // Then any other it writes: a tool's, a skill's, a server's. Its
    // providers and `env` are named above, by what Link knows them as.
    let mut written = Vec::new();
    for (key, value) in config.as_object().into_iter().flatten() {
        if key != "models" && key != "env" {
            walk(value, &upper(key), &mut written);
        }
    }
    for (provider, entry) in providers.into_iter().flatten() {
        let path = format!("MODELS_PROVIDERS_{}_HEADERS", upper(provider));
        walk(&entry["headers"], &path, &mut written);
    }
    let mut tools = Vec::new();
    for (name, value) in written {
        // The gateway's own token is the install's, made for itself: Link's
        // gateway has one of its own, which takes its place in the copy. It
        // is nothing its owner would lose.
        if name == OWN_GATEWAY_TOKEN {
            continue;
        }
        if let Some(value) = held(value) {
            tools.push(name.clone());
            add(name, value);
        }
    }
    for (name, value, kind) in &store {
        // A protected entry is a secret; one the agent reads is a plain
        // setting unless its name says otherwise.
        if kind == "secret" || secretish(name) {
            add(name.clone(), value.clone());
        }
    }
    Ok((found, tools))
}

/// Each field under `value`, at `path`, whose name says it holds a secret.
fn walk<'a>(value: &'a Value, path: &str, found: &mut Vec<(String, &'a Value)>) {
    for (key, value) in value.as_object().into_iter().flatten() {
        // `apiKey` is `API_KEY`, as a variable is written.
        let mut name = String::new();
        let mut small = false;
        for c in key.chars() {
            if small && c.is_ascii_uppercase() {
                name.push('_');
            }
            small = c.is_ascii_lowercase();
            name.push(match c.is_ascii_alphanumeric() {
                true => c.to_ascii_uppercase(),
                false => '_',
            });
        }
        let path = format!("{path}_{name}");
        // Not every `…Key` is one (a session's is a route); a variable's
        // `_KEY`, written as variables are, is.
        let secret = [
            "API_KEY",
            "APIKEY",
            "API_KEYS",
            "ACCESS_KEY",
            "PRIVATE_KEY",
            "ENCRYPT_KEY",
            "SIGNING_KEY",
            "TOKEN",
            "SECRET",
            "PASSWORD",
            "AUTHORIZATION",
            "COOKIE",
        ]
        .iter()
        .any(|end| name.ends_with(end));
        match secret || (*key == name && secretish(&name)) {
            // A list of them: one each, told apart by its place.
            true if value.is_array() => {
                for (at, item) in value.as_array().into_iter().flatten().enumerate() {
                    found.push((format!("{path}_{}", at + 1), item));
                }
            }
            true => found.push((path, value)),
            false => walk(value, &path, found),
        }
    }
    for (at, item) in value.as_array().into_iter().flatten().enumerate() {
        walk(item, &format!("{path}_{}", at + 1), found);
    }
}

fn upper(name: &str) -> String {
    name.to_ascii_uppercase().replace('-', "_")
}

fn secretish(name: &str) -> bool {
    ["_KEY", "_TOKEN", "_SECRET", "_PASSWORD"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// The settings, or none where an install has no settings file.
pub(crate) fn config(root: &Path) -> anyhow::Result<Value> {
    let path = root.join("openclaw.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
    };
    crate::json5::parse(&text).with_context(|| format!("reading {}", path.display()))
}

/// The text of secrets or token file `path`; none where it can't be read,
/// which is said.
fn read_secrets_file(path: &Path) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(err) => {
            unread(path, &err.to_string());
            None
        }
    }
}

/// Says a key kept in file `path` isn't named: it couldn't be read.
fn unread(path: &Path, why: &str) {
    link_format::aside_failed(
        &format!("read the key OpenClaw keeps in {}", path.display()),
        &why,
    );
}

/// The secret a setting `value` holds: written there, or in the store or a
/// secrets file it refers to.
fn resolve(value: &Value, store: &[(String, String, String)], config: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        // `${NAME}`, or a variable's bare name, is the `.env`'s to say.
        return (!text.starts_with("${") && !variable_name(text)).then(|| text.to_string());
    }
    let id = value["id"].as_str()?;
    match value["source"].as_str()? {
        "store" => store
            .iter()
            .find(|(name, ..)| name == id)
            .map(|(_, value, _)| value.clone()),
        "file" => {
            let provider = value["provider"].as_str().unwrap_or("default");
            let provider = &config["secrets"]["providers"][provider];
            let path = provider["path"].as_str()?;
            let path = match path.strip_prefix("~/") {
                Some(rest) => link_files::home_dir().join(rest),
                None => PathBuf::from(path),
            };
            let text = read_secrets_file(&path)?;
            match provider["mode"].as_str() {
                Some("singleValue") => Some(text.trim().to_string()),
                _ => match serde_json::from_str::<Value>(&text) {
                    Ok(held) => held.pointer(id)?.as_str().map(str::to_owned),
                    Err(err) => {
                        unread(&path, &err.to_string());
                        None
                    }
                },
            }
        }
        _ => None,
    }
}

/// Each entry of the secret store: its name, value and kind.
fn store(root: &Path) -> anyhow::Result<Vec<(String, String, String)>> {
    let database = root.join(DATABASE);
    if !database.is_file() {
        return Ok(Vec::new());
    }
    crate::key_stores::with_copy(&database, |db| {
        let held: bool = db.query_row(
            "SELECT count(*) > 0 FROM sqlite_master
             WHERE type = 'table' AND name = 'secret_store_entries'",
            [],
            |row| row.get(0),
        )?;
        if !held {
            return Ok(Vec::new());
        }
        let mut query = db.prepare(
            "SELECT name, value, kind FROM secret_store_entries
             WHERE deleted_at_ms IS NULL ORDER BY name",
        )?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.collect::<Result<Vec<_>, _>>()
            .context("reading OpenClaw's secret store")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each key a provider's settings hold is named by the provider.
    #[test]
    fn a_provider_s_key_is_named_by_the_provider() {
        let home = link_test_kit::TempDir::new("openclaw-elsewhere");
        let config = serde_json::json!({
            "models": {"providers": {
                "openai": {"baseUrl": "https://litellm.example.test/v1", "apiKey": "sk-litellm-1234"},
                "openrouter": {"baseUrl": "https://openrouter.ai/api/v1", "apiKey": "sk-or-1234567"},
                "groq": {"baseUrl": "https://gateway.example.test", "apiKey": "${GROQ_API_KEY}"},
            }},
            "env": {"vars": {
                "ANTHROPIC_API_KEY": "sk-proxy-anthropic",
                "ANTHROPIC_BASE_URL": "http://proxy.example.test:4000",
                "GROQ_API_KEY": "gsk-gateway-1234",
            }},
        });
        std::fs::write(home.join("openclaw.json"), config.to_string()).unwrap();
        let mut names: Vec<_> = secrets(&home)
            .unwrap()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "ANTHROPIC_API_KEY",
                "GROQ_API_KEY",
                "OPENAI_API_KEY",
                "OPENROUTER_API_KEY",
            ]
        );
    }

    /// A server's header, a provider's, an encryption key and each key of a
    /// list are secrets too, each by a name of its own.
    #[test]
    fn a_secret_in_a_header_or_a_list_is_named() {
        let home = link_test_kit::TempDir::new("openclaw-headers");
        let config = serde_json::json!({
            "models": {"providers": {"acme": {"headers": {"X-Api-Key": "acme-header-key"}}}},
            "mcp": {"servers": {"x": {"headers": {"Authorization": "Bearer mcp-token-1"}}}},
            "channels": {"feishu": {"encryptKey": "feishu-encrypt-1"}},
            "tools": {"web": {"apiKeys": ["first-key-000", "second-key-000"]}},
            "agents": {"list": [
                {"memorySearch": {"remote": {"apiKey": "memory-key-one"}}},
                {"memorySearch": {"remote": {"apiKey": "memory-key-two"}}},
            ]},
        });
        std::fs::write(home.join("openclaw.json"), config.to_string()).unwrap();
        let found = secrets(&home).unwrap();
        let mut names: Vec<_> = found.iter().map(|(name, _)| name.clone()).collect();
        names.sort();
        assert_eq!(found.len(), 7, "{names:?}");
        names.dedup();
        assert_eq!(names.len(), 7, "{names:?}");
    }

    /// A secret written anywhere in the settings is named, so the copy
    /// keeps none; what only sounds like one is not.
    #[test]
    fn a_secret_anywhere_in_its_settings_is_named() {
        let home = link_test_kit::TempDir::new("openclaw-anywhere");
        let config = serde_json::json!({
            "tools": {"web": {"search": {"apiKey": "search-key-1"}}},
            "skills": {"entries": {"a-skill": {"apiKey": "skill-key-12"}}},
            // Its gateway's own token is no secret of its owner's; a
            // password they chose is.
            "gateway": {"auth": {"token": "gateway-token", "password": "a chosen word"}},
            "channels": {"matrix": {"accessToken": "matrix-token"}},
            "mcp": {"servers": {"x": {"env": {"X_TOKEN": "server-token"}}}},
            "hooks": {"defaultSessionKey": "hook:ingress"},
            "agents": {"defaults": {"maxTokens": "not-a-secret"}},
        });
        std::fs::write(home.join("openclaw.json"), config.to_string()).unwrap();
        let mut names: Vec<_> = secrets(&home)
            .unwrap()
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "CHANNELS_MATRIX_ACCESS_TOKEN",
                "GATEWAY_AUTH_PASSWORD",
                "MCP_SERVERS_X_ENV_X_TOKEN",
                "SKILLS_ENTRIES_A_SKILL_API_KEY",
                "TOOLS_WEB_SEARCH_API_KEY",
            ]
        );
    }
}
