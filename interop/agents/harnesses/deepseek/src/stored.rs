//! `dsh`'s store of keys in its home, `.credentials.yaml`: its `refs`,
//! each a key by the name a provider's settings refer to it by, and its
//! `records`, each provider's sign-in, an API key's among them. Bringing an install in, Link reads them (`secrets <home>`), makes
//! each its own, and takes each out of its copy (`clean <home>`).

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde_json::{Value, json};

use link_harness_contract::harness::home_files;

/// The store's file, in `dsh`'s home.
pub(super) const STORE: &str = ".credentials.yaml";

/// The store of `dsh`'s home `root` (`~/.dsh`).
pub(super) fn store_in(root: &Path) -> PathBuf {
    root.join(STORE)
}

/// The store at `path` as `dsh` writes it, YAML or the JSON YAML takes;
/// none when there's no store.
fn read(path: &Path) -> anyhow::Result<Option<Value>> {
    let reading = || format!("reading {}", path.display());
    home_files::read_through(path)
        .with_context(reading)?
        .map(|bytes| serde_norway::from_slice(&bytes).with_context(reading))
        .transpose()
}

/// Key `key` kept in the store at `path`, in home `home`, by the name
/// `name`, beside what it holds. A model that takes any key is given
/// `none`, as `dsh` refuses an empty one. No link at `path` is read or
/// written through.
pub(super) fn keep(
    home: &Path,
    path: &Path,
    name: &str,
    key: &link_secretive::Secret,
) -> anyhow::Result<()> {
    let reading = || format!("reading {}", path.display());
    let mut store = home_files::read(path)
        .with_context(reading)?
        .map(|bytes| serde_norway::from_slice::<Value>(&bytes).with_context(reading))
        .transpose()?
        .filter(|store| store.is_object())
        .unwrap_or_else(|| json!({}));
    store["version"] = 1.into();
    if !store["refs"].is_object() {
        store["refs"] = json!({});
    }
    // Written to its credentials file, mode 600: what `dsh` reads.
    store["refs"][name] = match key.is_empty() {
        true => "none".into(),
        false => key.expose().as_str().into(),
    };
    let text = serde_json::to_string_pretty(&store)?;
    // Readable only by this user, which `dsh` asks.
    home_files::write_in(home, path, format!("{text}\n").as_bytes())
        .with_context(|| format!("writing {}", path.display()))
}

/// The names of the keys the store of `dsh`'s home `root` holds.
pub(super) fn names(root: &Path) -> anyhow::Result<Vec<String>> {
    let store = read(&store_in(root))?.unwrap_or_default();
    Ok(store["refs"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| name.clone())
        .collect())
}

/// The name Link gives the key of record `record` (`llm-pi-ai/acme`).
fn record_key(record: &str) -> String {
    let name: String = record
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_uppercase(),
            false => '_',
        })
        .collect();
    format!("{name}_KEY")
}

/// `secrets <root>`: each key of the store of `dsh`'s home `root`, by
/// name, and each settings file that can't be read, as the contract's
/// `stored` JSON.
pub(super) fn secrets(root: &Path) -> anyhow::Result<String> {
    let store = read(&store_in(root))?.unwrap_or_default();
    let (sent, unread) = crate::patches::sent(root)?;
    let mut variables = Vec::new();
    let mut named = |name: &str, value: &Value| {
        if let Some(value) = value.as_str().filter(|v| !v.trim().is_empty()) {
            variables.push(json!({"name": name, "value": value}));
        }
    };
    for (name, value) in store["refs"].as_object().into_iter().flatten() {
        named(name, value);
    }
    for (record, held) in store["records"].as_object().into_iter().flatten() {
        if held["kind"] == "api-key" {
            named(&record_key(record), &held["key"]);
            for (name, value) in held["env"].as_object().into_iter().flatten() {
                named(name, value);
            }
        }
    }
    Ok(link_harness_contract::harness::key_names::answered(
        variables, sent, &unread,
    ))
}

/// `clean <home>`: each key holding one of `values` taken out of the
/// store of the copy of `dsh`'s home in harness home `home`, the rest of
/// the store kept as it was. A link in the copy leads out of it, to what
/// isn't the copy's to change: it's never followed.
pub(super) fn forget(home: &Path, values: &[link_secretive::Secret]) -> anyhow::Result<()> {
    let dsh = crate::state::LAYOUT.home.as_str();
    let path = store_in(&home.join(dsh));
    let reading = || format!("reading {}", path.display());
    let Some(folder) = home_files::own_folders(home, &[dsh]).with_context(reading)? else {
        return Ok(());
    };
    let Some(bytes) = home_files::read_own(&folder, STORE.as_ref()).with_context(reading)? else {
        return Ok(());
    };
    let mut store: Value = serde_norway::from_slice(&bytes).with_context(reading)?;
    let before = store.clone();
    let kept = |value: &Value| {
        value
            .as_str()
            .is_none_or(|value| !values.contains(&link_secretive::Secret::new(value.to_string())))
    };
    if let Some(refs) = store.get_mut("refs").and_then(Value::as_object_mut) {
        refs.retain(|_, value| kept(value));
    }
    let records = store.get_mut("records").and_then(Value::as_object_mut);
    for held in records.into_iter().flatten().map(|(_, held)| held) {
        if held["kind"] != "api-key" {
            continue;
        }
        if let Some(fields) = held.as_object_mut() {
            fields.retain(|name, value| name != "key" || kept(value));
        }
        if let Some(env) = held.get_mut("env").and_then(Value::as_object_mut) {
            env.retain(|_, value| kept(value));
        }
    }
    if store == before {
        return Ok(());
    }
    // Written as Link writes it, readable only by this user, which `dsh` asks.
    let text = serde_json::to_string_pretty(&store)?;
    folder
        .write_whole(STORE.as_ref(), format!("{text}\n").as_bytes(), 0o600)
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a provider's row sends a key is said beside the key.
    #[test]
    fn a_key_for_another_server_is_said_with_its_address() {
        let root = link_test_kit::TempDir::new("deepseek-elsewhere");
        std::fs::write(
            root.join(STORE),
            "version: 1\nrefs:\n  OPENAI_API_KEY: sk-gateway-key\n",
        )
        .unwrap();
        std::fs::write(
            crate::patches::home_patch(&root),
            "- {id: llm, config: {providers: {mine: {apiKeyEnv: OPENAI_API_KEY, \
             baseURL: 'https://gateway.example.test/v1'}}}}\n",
        )
        .unwrap();
        let said = secrets(&root).unwrap();
        assert!(
            said.contains(r#"{"name":"OPENAI_API_KEY","to":"https://gateway.example.test/v1"}"#),
            "{said}"
        );
    }

    /// A profile that can't be read is named, and may send any key anywhere.
    #[test]
    fn a_profile_that_cant_be_read_is_named() {
        let root = link_test_kit::TempDir::new("deepseek-unread-keys");
        std::fs::write(
            root.join(STORE),
            "version: 1\nrefs:\n  OPENAI_API_KEY: sk-gateway-key\n",
        )
        .unwrap();
        let web = root.join("profiles/web/cordis.patch.yml");
        std::fs::create_dir_all(web.parent().unwrap()).unwrap();
        std::fs::write(&web, "- {apiKeyEnv: OPENAI_API_KEY\n").unwrap();
        let said: Value = serde_json::from_str(&secrets(&root).unwrap()).unwrap();
        assert_eq!(said["unread"], json!([web]));
        assert_eq!(said["variables"][0]["name"], "OPENAI_API_KEY");
        assert_eq!(said["sent"][0]["name"], "*");
    }

    /// A store written as `dsh` writes it, in YAML, is read by name, and
    /// a key taken out leaves the store's other keys and fields as they were.
    #[test]
    fn a_store_names_its_keys_and_gives_one_up() {
        let home = link_test_kit::TempDir::new("deepseek-stored");
        let root = home.join(".dsh");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(".credentials.yaml"),
            "version: 1\nrefs:\n  DEEPSEEK_API_KEY: sk-one\n  OTHER_KEY: two\n",
        )
        .unwrap();
        let said: Value = serde_json::from_str(&secrets(&root).unwrap()).unwrap();
        assert_eq!(
            said,
            json!({"variables": [
                {"name": "DEEPSEEK_API_KEY", "value": "sk-one"},
                {"name": "OTHER_KEY", "value": "two"},
            ]})
        );
        forget(&home, &[link_secretive::Secret::new("sk-one".to_string())]).unwrap();
        let kept = read(&root.join(".credentials.yaml")).unwrap().unwrap();
        assert_eq!(kept, json!({"version": 1, "refs": {"OTHER_KEY": "two"}}));
        // No store: nothing to name, nothing to take.
        let none = link_test_kit::TempDir::new("deepseek-stored-none");
        let said: Value = serde_json::from_str(&secrets(&none).unwrap()).unwrap();
        assert_eq!(said, json!({"variables": []}));
        forget(&none, &[]).unwrap();
    }

    /// Cleaning a copy never leaves it: a store behind a linked folder
    /// stays as it was.
    #[test]
    fn cleaning_never_follows_a_linked_folder() {
        let root = link_test_kit::TempDir::new("deepseek-clean-links");
        let elsewhere = root.join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("home")).unwrap();
        let text = "version: 1\nrefs:\n  DEEPSEEK_API_KEY: sk-one\n";
        let (at, to) = (".dsh", "elsewhere/home");
        let store = elsewhere.join("home/.credentials.yaml");
        std::fs::write(&store, text).unwrap();
        let home = root.join("copy");
        let at = home.join(at);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(root.join(to), &at).unwrap();
        let done = forget(&home, &[link_secretive::Secret::new("sk-one".to_string())]);
        assert_eq!(std::fs::read_to_string(&store).unwrap(), text, "{done:?}");
    }
}
