//! The logins Hermes keeps itself, told from the keys Link hands it by
//! each entry's kind: Hermes also writes `auth.json` for a key it only
//! read from its environment, so the file being there says nothing.

use std::path::Path;

use link_format::WithinExt;
use link_harness_contract::harness::logins::Logins;
use serde_json::Value;

/// `logins <home>`, of Hermes's own home `root` (`~/.hermes`).
pub(super) fn logins(root: &Path) -> anyhow::Result<Logins> {
    let mut names = Vec::new();
    let path = root.join("auth.json");
    if let Some(store) = object_at(&path)? {
        signed_in(&store, &mut names)
            .and_then(|()| pooled(&store, &mut names))
            .within(format!("reading {}", path.display()))?;
    }
    // Its sign-in with Claude, in a file of its own.
    let path = root.join(".anthropic_oauth.json");
    if let Some(login) = object_at(&path)?
        && holds(&login["accessToken"])
    {
        names.push("anthropic".to_string());
    }
    Logins::of(names).within(format!("reading {}", root.join("auth.json").display()))
}

/// The object the file at `path` holds, or none when it's missing. What
/// it holds is never in an error: it's its tokens.
fn object_at(path: &Path) -> anyhow::Result<Option<Value>> {
    match std::fs::metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        // Never one that would be waited on: its agent can write here.
        Ok(meta) if !meta.is_file() => anyhow::bail!("{} isn't a file", path.display()),
        _ => {}
    }
    let bytes = std::fs::read(path).within(format!("reading {}", path.display()))?;
    let value: Value =
        serde_json::from_slice(&bytes).within(format!("reading {}", path.display()))?;
    anyhow::ensure!(value.is_object(), "{} isn't an object", path.display());
    Ok(Some(value))
}

/// The entries of `of`, an object that may be left out.
fn entries<'a>(
    of: &'a Value,
    what: &str,
) -> anyhow::Result<impl Iterator<Item = (&'a String, &'a Value)>> {
    anyhow::ensure!(of.is_null() || of.is_object(), "its {what} isn't an object");
    Ok(of.as_object().into_iter().flatten())
}

/// Whether `secret` is there.
fn holds(secret: &Value) -> bool {
    secret.as_str().is_some_and(|s| !s.trim().is_empty())
}

/// Each provider `store` keeps a sign-in's tokens for (`providers`).
fn signed_in(store: &Value, names: &mut Vec<String>) -> anyhow::Result<()> {
    for (provider, state) in entries(&store["providers"], "providers")? {
        // The account Hermes makes itself for its connectors, which sends
        // prompts only once its trial is claimed.
        let guest = state["auth_method"] == "anonymous";
        if guest && state["welcome_claim"] != true {
            continue;
        }
        let kept = ["access_token", "refresh_token", "agent_key", "api_key"];
        if guest
            || kept
                .iter()
                .any(|key| holds(&state[key]) || holds(&state["tokens"][key]))
        {
            names.push(known(provider));
        }
    }
    Ok(())
}

/// Each provider with an entry of its own in `store`'s pool of keys. One
/// from its environment or its `config.yaml`, where Link hands it keys,
/// says so in its `source`.
fn pooled(store: &Value, names: &mut Vec<String>) -> anyhow::Result<()> {
    for (provider, rows) in entries(&store["credential_pool"], "credential_pool")? {
        let rows = rows
            .as_array()
            .within("a provider in its credential_pool isn't a list")?;
        for row in rows {
            let source = row["source"]
                .as_str()
                .within("an entry of its credential_pool names no source")?;
            let handed = source.starts_with("env:")
                || source.starts_with("config:")
                || source == "model_config";
            if !handed {
                names.push(known(provider));
            }
        }
    }
    Ok(())
}

/// Hermes's `provider` by the name Link knows it by: it names some for
/// how they sign in, and one of the owner's `custom:<name>`.
fn known(provider: &str) -> String {
    let provider = provider.to_ascii_lowercase();
    let provider = provider.strip_prefix("custom:").unwrap_or(&provider);
    match provider {
        "openai-codex" => "openai",
        other => other.strip_suffix("-oauth").unwrap_or(other),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What `logins` says of a home holding `files`.
    fn said(files: &[(&str, &str)]) -> anyhow::Result<Vec<String>> {
        let home = link_test_kit::TempDir::new("hermes-logins");
        for (name, text) in files {
            std::fs::write(home.join(name), text).unwrap();
        }
        Ok(logins(&home)?
            .providers
            .iter()
            .map(|p| p.as_str().to_string())
            .collect())
    }

    /// Hermes's row for a key in its environment, as it saves one: the
    /// variable it came from and a digest, never the key.
    fn handed(variable: &str) -> Value {
        json!({"id": "a1", "source": format!("env:{variable}"), "auth_type": "api_key",
               "label": variable, "secret_fingerprint": "sha256:00"})
    }

    /// The key Link hands it, in its environment or its `config.yaml`, is
    /// no login of its own, though Hermes writes `auth.json` for it.
    #[test]
    fn a_key_link_handed_it_is_no_login() {
        assert!(said(&[]).unwrap().is_empty());
        let store = json!({"version": 1, "providers": {}, "active_provider": null,
        "credential_pool": {
            "anthropic": [handed("ANTHROPIC_API_KEY")],
            "openrouter": [handed("OPENROUTER_API_KEY")],
            "custom:link": [{"source": "config:link", "auth_type": "api_key"},
                            {"source": "model_config", "auth_type": "api_key"}],
            "openai-codex": [],
        }});
        assert!(
            said(&[("auth.json", &store.to_string())])
                .unwrap()
                .is_empty()
        );
    }

    /// Each sign-in, and each key added with `hermes auth add`, by the
    /// provider's own name, and nothing of the account it's for.
    #[test]
    fn a_sign_in_or_a_key_added_to_hermes_names_its_provider() {
        let store = json!({"version": 1, "active_provider": "nous",
        "providers": {
            "nous": {"access_token": "SECRET", "label": "me@example.com"},
            "openai-codex": {"tokens": {"access_token": "SECRET"}},
            "xai-oauth": {"tokens": {"access_token": ""}},
        },
        "credential_pool": {
            "anthropic": [handed("ANTHROPIC_API_KEY"),
                {"source": "manual:hermes_pkce", "auth_type": "oauth", "access_token": "SECRET"}],
            "custom:mine": [{"source": "manual", "auth_type": "api_key", "access_token": "SECRET"}],
            "minimax-oauth": [{"source": "oauth", "auth_type": "oauth"}],
        }})
        .to_string();
        assert_eq!(
            said(&[("auth.json", &store)]).unwrap(),
            ["anthropic", "mine", "minimax", "nous", "openai"]
        );
        // Its sign-in with Claude has a file of its own.
        assert_eq!(
            said(&[(".anthropic_oauth.json", r#"{"accessToken": "SECRET"}"#)]).unwrap(),
            ["anthropic"]
        );
        assert!(
            said(&[(".anthropic_oauth.json", r#"{"accessToken": ""}"#)])
                .unwrap()
                .is_empty()
        );
    }

    /// The account Hermes makes itself for its connectors sends no
    /// prompt, unless its trial was claimed.
    #[test]
    fn a_guest_account_counts_once_it_carries_prompts() {
        let store = |claimed: bool| {
            json!({"providers": {"nous": {"auth_method": "anonymous", "access_token": "SECRET",
                                          "welcome_claim": claimed}}})
            .to_string()
        };
        assert!(said(&[("auth.json", &store(false))]).unwrap().is_empty());
        assert_eq!(said(&[("auth.json", &store(true))]).unwrap(), ["nous"]);
    }

    /// A store it can't read is an error, never none, and none of what it
    /// holds is said.
    #[test]
    fn a_store_it_cannot_read_is_an_error() {
        for text in [
            "SECRET",
            "[]",
            "",
            r#"{"providers": ["SECRET"]}"#,
            r#"{"credential_pool": {"anthropic": "SECRET"}}"#,
            r#"{"credential_pool": {"anthropic": ["SECRET"]}}"#,
            r#"{"credential_pool": {"me@example.com": [{"source": "manual"}]}}"#,
        ] {
            let err = format!("{:#}", said(&[("auth.json", text)]).unwrap_err());
            assert!(err.contains("auth.json"), "{err}");
            assert!(!err.contains("SECRET") && !err.contains("me@"), "{err}");
        }
    }
}
