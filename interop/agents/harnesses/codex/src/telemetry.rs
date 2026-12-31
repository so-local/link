//! Codex's telemetry, off: the keys its `config.toml` sets to turn each
//! kind off, and the hosts only its telemetry reaches, which the adapter
//! never grants (`telemetry.toml`).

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
    /// Keys of its `config.toml`, each replaced whole.
    pub config: toml::Table,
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

    fn openai() -> Settings {
        Settings {
            model: harness::Model {
                provider: "openai".into(),
                api_key: "sk-proj-secret".to_string().into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Every switch it has is set in the config it writes, each replacing
    /// whatever an owner's own config held.
    #[test]
    fn its_config_turns_off_every_telemetry_switch() {
        let config = own_config(&openai()).unwrap();
        for (key, value) in &TELEMETRY.config {
            assert_eq!(config.get(key), Some(value), "{key}");
        }
        let off = |path: &[&str]| {
            let mut value = &toml::Value::Table(config.clone());
            for key in path {
                value = &value[*key];
            }
            value.clone()
        };
        assert_eq!(off(&["check_for_update_on_startup"]), false.into());
        assert_eq!(off(&["analytics", "enabled"]), false.into());
        assert_eq!(off(&["feedback", "enabled"]), false.into());
        for exporter in ["exporter", "trace_exporter", "metrics_exporter"] {
            assert_eq!(off(&["otel", exporter]), "none".into(), "{exporter}");
        }
    }

    /// No host only its telemetry reaches is among those the adapter grants.
    #[test]
    fn no_telemetry_host_is_granted() {
        assert!(!TELEMETRY.hosts.is_empty());
        let granted: Vec<String> = HOSTS.iter().map(|h| h.to_string()).collect();
        assert!(!granted.iter().any(|g| g == "*"), "{granted:?}");
        for host in &TELEMETRY.hosts {
            link_sandbox_contract::net::check_host(host).unwrap();
            assert!(
                !link_sandbox_contract::net::host_allowed(host, &granted),
                "{host} in {granted:?}"
            );
        }
    }
}
