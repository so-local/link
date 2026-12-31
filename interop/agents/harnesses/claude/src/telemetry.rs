//! Claude Code's telemetry, off: the variables its `settings.json` sets
//! to turn each kind off, and the hosts only its telemetry reaches, which
//! the adapter never grants (`telemetry.toml`).

use std::collections::BTreeMap;

/// What `telemetry.toml` says.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Telemetry {
    /// Hosts only its telemetry reaches, which the adapter never grants:
    /// only its tests read them.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "only the tests read them: nothing grants them")
    )]
    pub hosts: Vec<String>,
    /// Variables in its `settings.json`'s `env`, each turning one off.
    pub env: BTreeMap<String, String>,
}

/// `telemetry.toml`, read once.
pub(crate) static TELEMETRY: std::sync::LazyLock<Telemetry> = std::sync::LazyLock::new(|| {
    link_files::fs::from_toml(
        include_str!("telemetry.toml"),
        std::path::Path::new("telemetry.toml"),
    )
    .expect("the adapter's telemetry.toml")
});

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::TELEMETRY;

    fn anthropic() -> Settings {
        Settings {
            model: harness::Model {
                provider: "anthropic".into(),
                api_key: "sk-ant-api03-secret".to_string().into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Every switch it has is set in the settings it writes, over an owner's
    /// own settings that turned them on.
    #[test]
    fn its_settings_turn_off_every_telemetry_switch() {
        assert!(!TELEMETRY.env.is_empty());
        let dir = link_test_kit::TempDir::new("claude-telemetry");
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"env": {"DISABLE_TELEMETRY": "0", "CLAUDE_CODE_ENABLE_TELEMETRY": "1"}}"#,
        )
        .unwrap();
        let (own, _) = own_settings(&anthropic()).unwrap();
        merge_json(&Kept::in_home(&dir, &path), own).unwrap();
        let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for (name, value) in &TELEMETRY.env {
            assert_eq!(file["env"][name], json!(value), "{name}");
        }
        for name in [
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "DISABLE_TELEMETRY",
            "DISABLE_ERROR_REPORTING",
            "DISABLE_AUTOUPDATER",
        ] {
            assert!(TELEMETRY.env.contains_key(name), "{name}");
        }
    }

    /// No host only its telemetry reaches is among those the adapter grants.
    #[test]
    fn no_telemetry_host_is_granted() {
        assert!(!TELEMETRY.hosts.is_empty());
        let granted: Vec<String> = HOSTS.iter().map(|h| h.to_string()).collect();
        for host in &TELEMETRY.hosts {
            link_sandbox_contract::net::check_host(host).unwrap();
            assert!(!granted.iter().any(|g| g == "*"), "{granted:?}");
            assert!(
                !link_sandbox_contract::net::host_allowed(host, &granted),
                "{host} in {granted:?}"
            );
        }
    }
}
