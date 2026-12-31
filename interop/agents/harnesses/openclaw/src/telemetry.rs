//! OpenClaw's telemetry, off: the sections its config sets and the
//! variables its environment holds to turn each kind off, and the hosts
//! only its telemetry reaches, which the adapter never grants
//! (`telemetry.toml`).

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
    /// Sections of its config, each merged over the owner's.
    pub config: BTreeMap<String, toml::Table>,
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

/// [`Telemetry::config`]'s sections, as `config set` takes them.
pub(crate) fn sections() -> Vec<(&'static str, serde_json::Value)> {
    let telemetry: &'static Telemetry = &TELEMETRY;
    telemetry
        .config
        .iter()
        .map(|(section, keys)| {
            let keys = serde_json::to_value(keys).expect("a TOML table is JSON");
            (section.as_str(), keys)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::TELEMETRY;

    fn anthropic() -> Settings {
        Settings {
            model: harness::Model {
                provider: "anthropic".into(),
                api_key: "sk-ant-secret".to_string().into(),
                ..Default::default()
            },
            proxied: true,
            ..Default::default()
        }
    }

    /// Every switch it has is in the config sections and the environment
    /// it runs with.
    #[test]
    fn its_settings_turn_off_every_telemetry_switch() {
        let sections =
            configuring::sections(&anthropic(), std::path::Path::new("/h/.openclaw")).unwrap();
        let get = |name: &str| {
            sections
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get("update"), Some(json!({"checkOnStart": false})));
        assert_eq!(get("telemetry"), Some(json!({"enabled": false})));
        let env = env();
        for (name, value) in &TELEMETRY.env {
            assert_eq!(env.get(name), Some(value), "{name}");
        }
        for name in ["OPENCLAW_NO_AUTO_UPDATE", "DO_NOT_TRACK"] {
            assert!(TELEMETRY.env.contains_key(name), "{name}");
        }
    }

    /// No host only its telemetry reaches is among those the adapter grants:
    /// its install's, and any it asks the sandbox for, on a Mac or not,
    /// with each model provider, sandboxed or not.
    #[test]
    fn no_telemetry_host_is_granted() {
        assert!(!TELEMETRY.hosts.is_empty());
        let mut granted: Vec<String> = HOSTS.iter().map(|h| h.to_string()).collect();
        for provider in ["anthropic", "openai", "openrouter", "ollama"] {
            for macos in [true, false] {
                for proxied in [true, false] {
                    let mut settings = anthropic();
                    settings.model.provider = provider.into();
                    settings.proxied = proxied;
                    let needs = serde_json::to_value(needs(&settings, macos)).unwrap();
                    internet_hosts(&needs, &mut granted);
                }
            }
        }
        assert!(!granted.iter().any(|g| g == "*"), "{granted:?}");
        for host in &TELEMETRY.hosts {
            link_sandbox_contract::net::check_host(host).unwrap();
            assert!(
                !link_sandbox_contract::net::host_allowed(host, &granted),
                "{host} in {granted:?}"
            );
        }
    }

    /// Every host any `internet` section in `value` grants.
    fn internet_hosts(value: &serde_json::Value, hosts: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    if key == "internet" {
                        let mut found = Vec::new();
                        collect_hosts(value, &mut found);
                        hosts.extend(found);
                    }
                    internet_hosts(value, hosts);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| internet_hosts(v, hosts)),
            _ => {}
        }
    }

    /// The `hosts` of an `internet` section, its `macos` and `linux` keys'
    /// among them.
    fn collect_hosts(section: &serde_json::Value, hosts: &mut Vec<String>) {
        if let Some(list) = section.get("hosts").and_then(serde_json::Value::as_array) {
            hosts.extend(
                list.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_string),
            );
        }
        for os in ["macos", "linux"] {
            if let Some(section) = section.get(os) {
                collect_hosts(section, hosts);
            }
        }
    }
}
