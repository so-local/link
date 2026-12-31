//! Hermes's telemetry, off: the keys its `config.yaml` sets and the
//! variables its `.env` holds to turn each kind off, and the hosts only
//! that telemetry reaches, which the adapter never grants
//! (`telemetry.toml`).

use link_harness_contract::harness::home_files::Kept;
use std::collections::BTreeMap;
use std::path::Path;

use link_format::WithinExt;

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
    /// Keys of its `config.yaml`, each a section and its keys.
    pub config: BTreeMap<String, toml::Table>,
    /// Variables in its `.env`, each turning one off.
    pub env: BTreeMap<String, String>,
}

/// `telemetry.toml`, read once.
pub(crate) static TELEMETRY: std::sync::LazyLock<Telemetry> = std::sync::LazyLock::new(|| {
    link_files::fs::from_toml(include_str!("telemetry.toml"), Path::new("telemetry.toml"))
        .expect("the adapter's telemetry.toml")
});

/// Sets each of [`Telemetry::config`]'s keys in its `config.yaml`,
/// `file`, keeping the rest.
pub(crate) fn write_config(file: &Kept) -> anyhow::Result<()> {
    use serde_norway::{Mapping, Value};
    let mut config: Value = file
        .settings(|text| serde_norway::from_str(text))?
        .unwrap_or_else(|| Mapping::new().into());
    let root = config
        .as_mapping_mut()
        .within(format!("reading {} as a mapping", file.path().display()))?;
    for (section, keys) in &TELEMETRY.config {
        let name = Value::from(section.as_str());
        if !root.get(&name).is_some_and(Value::is_mapping) {
            root.insert(name.clone(), Mapping::new().into());
        }
        let mapping = root
            .get_mut(&name)
            .and_then(Value::as_mapping_mut)
            .expect("made a mapping above");
        for (key, value) in keys {
            mapping.insert(key.as_str().into(), serde_norway::to_value(value)?);
        }
    }
    file.write(serde_norway::to_string(&config)?.as_bytes())?;
    Ok(())
}

/// Sets each of [`Telemetry::env`]'s variables in its `.env`, `file`.
pub(crate) fn write_env(file: &Kept) -> anyhow::Result<()> {
    let env: Vec<(&str, Option<&str>)> = TELEMETRY
        .env
        .iter()
        .map(|(name, value)| (name.as_str(), Some(value.as_str())))
        .collect();
    link_harness_contract::harness::merge_env_file(file, &env)
        .within(format!("writing {}", file.path().display()))
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{TELEMETRY, write_config, write_env};

    /// Every switch it has is set in the `config.yaml` and `.env` it
    /// writes, over an owner's own that turned them on, the rest kept.
    #[test]
    fn its_settings_turn_off_every_telemetry_switch() {
        let home = link_test_kit::TempDir::new("hermes-telemetry");
        let config = home.path().join("config.yaml");
        std::fs::write(
            &config,
            "updates:\n  check: true\n  channel: main\ncomputer_use:\n  cua_telemetry: true\n\
             telemetry:\n  shared_metrics:\n    enabled: true\n    send: true\nplugins:\n  enabled: [mine]\n",
        )
        .unwrap();
        write_config(&Kept::theirs(&config)).unwrap();
        write_config(&Kept::theirs(&config)).unwrap();
        let written: serde_norway::Value =
            serde_norway::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(
            written["updates"]["check"],
            serde_norway::Value::from(false)
        );
        assert_eq!(
            written["updates"]["channel"],
            serde_norway::Value::from("main")
        );
        assert_eq!(
            written["computer_use"]["cua_telemetry"],
            serde_norway::Value::from(false)
        );
        for key in ["enabled", "send"] {
            assert_eq!(
                written["telemetry"]["shared_metrics"][key],
                serde_norway::Value::from(false)
            );
        }
        assert_eq!(
            written["plugins"]["auto_apply"],
            serde_norway::Value::from(false)
        );
        assert_eq!(written["plugins"]["enabled"][0], "mine");
        let env = home.path().join(".env");
        std::fs::write(&env, "DO_NOT_TRACK=0\nMINE=1\n").unwrap();
        write_env(&Kept::theirs(&env)).unwrap();
        for (name, value) in &TELEMETRY.env {
            assert_eq!(
                harness::read_env_file(&env, name).unwrap().as_deref(),
                Some(value.as_str()),
                "{name}"
            );
        }
        assert_eq!(
            harness::read_env_file(&env, "MINE").unwrap().as_deref(),
            Some("1")
        );
        for name in ["DO_NOT_TRACK", "CUA_DRIVER_RS_TELEMETRY_ENABLED"] {
            assert!(TELEMETRY.env.contains_key(name), "{name}");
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
