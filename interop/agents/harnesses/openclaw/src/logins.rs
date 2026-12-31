//! The logins OpenClaw keeps itself, in its auth profiles: those its
//! `configure` leaves, since a hosted model's key there is taken out at
//! each start and Link hands its own in the environment.

use std::path::Path;

use link_format::WithinExt;
use link_harness_contract::harness::logins::Logins;
use serde_json::Value;

/// `logins <home>`, of OpenClaw's own home `root` (`~/.openclaw`).
pub(super) fn logins(root: &Path) -> anyhow::Result<Logins> {
    let mut names = Vec::new();
    for (place, store) in crate::configuring::profile_stores(root)? {
        let reading = || format!("reading the auth profiles in {}", place.display());
        profiled(&store, &mut names).within(reading())?;
    }
    Logins::of(names).within("reading its auth profiles")
}

/// Each provider `store` holds a login for. No error says what it holds.
fn profiled(store: &Value, names: &mut Vec<String>) -> anyhow::Result<()> {
    let profiles = store["profiles"]
        .as_object()
        .within("it has no profiles by name")?;
    for profile in profiles.values() {
        let kept = match profile["type"].as_str() {
            Some("oauth") => true,
            Some("api_key") => holds(&profile["key"], &profile["keyRef"]),
            Some("token") => holds(&profile["token"], &profile["tokenRef"]),
            _ => anyhow::bail!("a profile is of no kind known here"),
        };
        if kept {
            let provider = profile["provider"]
                .as_str()
                .within("a profile names no provider")?;
            names.push(known(provider));
        }
    }
    Ok(())
}

/// Whether a profile holds `secret`, or its `reference` names a place of
/// its own to read it from. One naming a variable reads its environment,
/// where only Link puts a key.
fn holds(secret: &Value, reference: &Value) -> bool {
    secret.as_str().is_some_and(|s| !s.trim().is_empty())
        || (reference.is_object() && reference["source"] != "env")
}

/// OpenClaw's `provider` by the name Link knows it by.
fn known(provider: &str) -> String {
    let provider = provider.to_ascii_lowercase();
    match provider.as_str() {
        "openai-codex" => "openai".to_string(),
        "claude-cli" => "anthropic".to_string(),
        "minimax-portal" => "minimax".to_string(),
        _ => provider,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn said(text: &str) -> anyhow::Result<Vec<String>> {
        let home = link_test_kit::TempDir::new("openclaw-logins");
        let agent = home.join("agents/main/agent");
        std::fs::create_dir_all(&agent).unwrap();
        std::fs::write(agent.join("auth-profiles.json"), text).unwrap();
        names(&home)
    }

    fn names(root: &Path) -> anyhow::Result<Vec<String>> {
        Ok(logins(root)?
            .providers
            .iter()
            .map(|p| p.as_str().to_string())
            .collect())
    }

    /// A sign-in, a saved token and a saved key each name their provider,
    /// by the name Link knows it by, and nothing of the account.
    #[test]
    fn a_profile_of_its_own_names_its_provider() {
        let profiles = json!({"version": 1, "profiles": {
            "openai:me@example.com": {"type": "oauth", "provider": "openai-codex",
                "access": "SECRET", "email": "me@example.com"},
            "anthropic:default": {"type": "token", "provider": "anthropic", "token": "SECRET"},
            "google:default": {"type": "api_key", "provider": "google", "key": "SECRET"},
        }});
        assert_eq!(
            said(&profiles.to_string()).unwrap(),
            ["anthropic", "google", "openai"]
        );
    }

    /// A profile that only names a variable of its environment holds no
    /// login: what's there, Link put there. Nor does an empty one.
    #[test]
    fn a_profile_naming_a_variable_or_nothing_is_no_login() {
        let profiles = json!({"version": 1, "profiles": {
            "openai:default": {"type": "api_key", "provider": "openai",
                "keyRef": {"source": "env", "provider": "default", "id": "OPENAI_API_KEY"}},
            "anthropic:default": {"type": "token", "provider": "anthropic", "token": " "},
        }});
        assert!(said(&profiles.to_string()).unwrap().is_empty());
        let elsewhere = json!({"version": 1, "profiles": {
            "openai:default": {"type": "api_key", "provider": "openai",
                "keyRef": {"source": "file", "provider": "default", "id": "/k"}},
        }});
        assert_eq!(said(&elsewhere.to_string()).unwrap(), ["openai"]);
        assert!(
            names(&link_test_kit::TempDir::new("openclaw-none"))
                .unwrap()
                .is_empty()
        );
    }

    /// Its database's store too, which one it can't read makes an error.
    #[test]
    fn its_database_is_read_and_one_unreadable_is_an_error() {
        let home = link_test_kit::TempDir::new("openclaw-logins-db");
        std::fs::create_dir_all(home.join("state")).unwrap();
        let db = rusqlite::Connection::open(home.join("state/openclaw.sqlite")).unwrap();
        db.execute_batch(
            r#"CREATE TABLE config_machine_state (state_key TEXT PRIMARY KEY,
                 value_json TEXT NOT NULL, updated_at INTEGER NOT NULL);
               INSERT INTO config_machine_state VALUES ('authProfiles.store',
                 '{"version":1,"profiles":{"a":{"type":"oauth","provider":"anthropic"}}}', 1);"#,
        )
        .unwrap();
        assert_eq!(names(&home).unwrap(), ["anthropic"]);
        db.execute("UPDATE config_machine_state SET value_json = 'SECRET'", [])
            .unwrap();
        let err = format!("{:#}", names(&home).unwrap_err());
        assert!(
            err.contains("openclaw.sqlite") && !err.contains("SECRET"),
            "{err}"
        );
    }

    #[test]
    fn a_store_it_cannot_read_is_an_error() {
        for text in [
            "SECRET",
            "[]",
            r#"{"profiles": "SECRET"}"#,
            r#"{"profiles": {"SECRET": {"type": "oauth"}}}"#,
            r#"{"profiles": {"a": {"type": "SECRET", "provider": "openai"}}}"#,
            r#"{"profiles": {"a": {"type": "oauth", "provider": "me@example.com"}}}"#,
        ] {
            let err = format!("{:#}", said(text).unwrap_err());
            assert!(!err.contains("SECRET") && !err.contains("me@"), "{err}");
        }
    }
}
