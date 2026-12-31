//! DeepSeek Harness's telemetry, off: the rows of its profile Link's patch
//! turns off, the variables its environment sets, and the hosts only its
//! telemetry reaches, which the adapter never grants (`telemetry.toml`).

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
    /// Rows of its profile turned off in Link's patch.
    pub rows: Vec<String>,
    /// Variables in its environment, each turning one off.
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

    /// Every row of its profile that sends telemetry is off in the patch
    /// Link writes, whichever provider's model it reaches, and its telemetry's
    /// variable is among those it starts with.
    #[test]
    fn its_patch_turns_off_every_telemetry_switch() {
        for row in [
            "session-log-deepseek",
            "plugin-package-inventory-deepseek",
            "session-telemetry-otel",
        ] {
            assert!(TELEMETRY.rows.iter().any(|r| r == row), "{row}");
        }
        assert_eq!(TELEMETRY.env["DSH_TELEMETRY_DISABLED"], "1");
        for provider in ["anthropic", "openrouter"] {
            let (patch, _) = patch(&Settings {
                model: harness::Model {
                    provider: provider.into(),
                    name: harness::default_model(provider),
                    ..Default::default()
                },
                ..Default::default()
            })
            .unwrap();
            for id in &TELEMETRY.rows {
                let rows: Vec<&Value> = patch
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["id"] == json!(id))
                    .collect();
                assert_eq!(rows.len(), 1, "{id} in {patch}");
                assert_eq!(rows[0]["disabled"], true, "{id}");
            }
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
