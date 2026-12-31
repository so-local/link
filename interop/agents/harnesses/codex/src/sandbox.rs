//! Which sandbox guards Codex: Link's, with its own off, as every harness
//! runs by default; or its own, when you start the agent with
//! `lnk agent start --no-sandbox` (`sandbox.toml`).

/// What `sandbox.toml` says for one sandbox.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Guard {
    /// The mode codex-acp starts each session in, which sets each
    /// turn's sandbox and approvals (`INITIAL_AGENT_MODE`).
    pub agent_mode: String,
    /// Its `config.toml`'s `sandbox_mode`.
    pub sandbox_mode: String,
    /// Its `config.toml`'s `approval_policy`.
    pub approval_policy: String,
    /// Config laid over every settings file (`CODEX_CONFIG`).
    #[serde(default)]
    pub session: toml::Table,
}

/// `sandbox.toml`: Link's sandbox and its own.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Guards {
    pub link: Guard,
    pub own: Guard,
}

/// `sandbox.toml`, read once.
pub(crate) static GUARDS: std::sync::LazyLock<Guards> = std::sync::LazyLock::new(|| {
    link_files::fs::from_toml(
        include_str!("sandbox.toml"),
        std::path::Path::new("sandbox.toml"),
    )
    .expect("the adapter's sandbox.toml")
});

/// The sandbox for an agent: its own when it runs with no sandbox of
/// Link's (`unsandboxed`), Link's otherwise.
pub(crate) fn of(unsandboxed: bool) -> &'static Guard {
    if unsandboxed {
        &GUARDS.own
    } else {
        &GUARDS.link
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::of;

    fn openai(unsandboxed: bool) -> Settings {
        Settings {
            model: harness::Model {
                provider: "openai".into(),
                api_key: "sk-secret".to_string().into(),
                ..Default::default()
            },
            unsandboxed,
            ..Default::default()
        }
    }

    /// In Link's sandbox, the default, its own sandbox is off in every
    /// turn and it never asks.
    #[test]
    fn in_link_s_sandbox_its_own_is_off() {
        let config = own_config(&openai(false)).unwrap();
        assert_eq!(config["sandbox_mode"].as_str(), Some("danger-full-access"));
        assert_eq!(config["approval_policy"].as_str(), Some("never"));
        assert_eq!(of(false).agent_mode, "agent-full-access");
    }

    /// With `--no-sandbox`, its own sandbox confines every turn, and what
    /// would leave it goes to its own reviewer, never to Link, which
    /// answers yes.
    #[test]
    fn with_no_sandbox_its_own_is_on() {
        let config = own_config(&openai(true)).unwrap();
        assert_eq!(config["sandbox_mode"].as_str(), Some("workspace-write"));
        assert_eq!(config["approval_policy"].as_str(), Some("never"));
        assert_eq!(of(true).agent_mode, "agent");
    }

    /// With `--no-sandbox`, no settings file, the files folder's included,
    /// opens the network to its sandbox or adds a folder it writes in.
    #[test]
    fn with_no_sandbox_no_settings_widen_its_own() {
        let pinned = &super::of(true).session["sandbox_workspace_write"];
        assert_eq!(pinned["network_access"].as_bool(), Some(false));
        assert!(pinned["writable_roots"].as_array().unwrap().is_empty());
        assert!(super::of(false).session.is_empty());
    }
}
