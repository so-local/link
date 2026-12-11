//! `dsh`'s store of keys in an install's home, `home/.credentials.yaml`:
//! its `refs`, each a key by the name a provider's settings refer to it
//! by. Bringing an install in, Link reads them (`secrets <home>`), makes
//! each its own, and takes each out of its copy (`clean <home>`).

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde_json::{Value, json};

use super::write_private;

/// The store of DeepSeek's home `root` (`~/.deepseek`), as `dsh` reads it
/// with `DSH_HOME` set to the home inside it.
fn store_in(root: &Path) -> PathBuf {
    root.join("home/.credentials.yaml")
}

/// The store at `path` as `dsh` writes it, YAML or the JSON YAML takes;
/// none when there's no store.
fn read(path: &Path) -> anyhow::Result<Option<Value>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("reading {}", path.display())),
    };
    let store: Value =
        serde_norway::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
    Ok(Some(store))
}

/// `secrets <root>`: each key of the store of DeepSeek's home `root`, by
/// name, as the contract's `stored` JSON.
pub(super) fn secrets(root: &Path) -> anyhow::Result<String> {
    let mut variables = Vec::new();
    if let Some(store) = read(&store_in(root))? {
        for (name, value) in store["refs"].as_object().into_iter().flatten() {
            if let Some(value) = value.as_str().filter(|v| !v.trim().is_empty()) {
                variables.push(json!({"name": name, "value": value}));
            }
        }
    }
    Ok(serde_json::to_string(&json!({ "variables": variables }))?)
}

/// `clean <home>`: each key holding one of `values` taken out of the
/// store of the copy of DeepSeek's home in harness home `home`, the rest
/// of the store kept as it was.
pub(super) fn forget(home: &Path, values: &[link_secretive::Secret]) -> anyhow::Result<()> {
    let path = store_in(&home.join(".deepseek"));
    let Some(mut store) = read(&path)? else {
        return Ok(());
    };
    let Some(refs) = store.get_mut("refs").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let before = refs.len();
    refs.retain(|_, value| {
        let Some(value) = value.as_str() else {
            return true;
        };
        let held = link_secretive::Secret::new(value.to_string());
        !values.contains(&held)
    });
    if refs.len() == before {
        return Ok(());
    }
    // Written as Link writes it, readable only by this user, which `dsh` asks.
    let text = serde_json::to_string_pretty(&store)?;
    write_private(&path, &format!("{text}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store written as `dsh` writes it, in YAML, is read by name, and
    /// a key taken out leaves the store's other keys and fields as they were.
    #[test]
    fn a_store_names_its_keys_and_gives_one_up() {
        let home = link_test_kit::TempDir::new("deepseek-stored");
        let root = home.join(".deepseek");
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::write(
            root.join("home/.credentials.yaml"),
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
        let kept = read(&root.join("home/.credentials.yaml")).unwrap().unwrap();
        assert_eq!(kept, json!({"version": 1, "refs": {"OTHER_KEY": "two"}}));
        // No store: nothing to name, nothing to take.
        let none = link_test_kit::TempDir::new("deepseek-stored-none");
        assert_eq!(secrets(&none).unwrap(), r#"{"variables":[]}"#);
        forget(&none, &[]).unwrap();
    }
}
