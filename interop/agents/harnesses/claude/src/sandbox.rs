//! Which sandbox guards Claude Code: Link's, with its own off, as every
//! harness runs by default; or its own, when you start the agent with
//! `lnk agent start --no-sandbox` (`sandbox.toml`).

use serde_json::{Value, json};

/// What `sandbox.toml` says for one sandbox.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Guard {
    /// Its permission mode (`permissions.defaultMode`).
    pub default_mode: String,
    /// Whether `claude-agent-acp` is told it runs in a sandbox
    /// (`IS_SANDBOX`).
    pub is_sandbox: bool,
    /// Its own sandbox's settings (`sandbox` in its `settings.json`).
    pub sandbox: Value,
    /// What is taken out of that `sandbox` there, by its key's path.
    #[serde(default)]
    pub taken: Vec<String>,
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

impl Guard {
    /// What its `settings.json`'s `sandbox` is given of it: what it says,
    /// and null for each key it takes out.
    pub(crate) fn in_settings(&self) -> Value {
        let mut sandbox = self.sandbox.clone();
        for key in &self.taken {
            *key.split('.').fold(&mut sandbox, |at, part| &mut at[part]) = Value::Null;
        }
        sandbox
    }

    /// Whether `settings`, its `settings.json`, holds a key it takes out.
    pub(crate) fn finds(&self, settings: &Value) -> bool {
        self.taken.iter().any(|key| {
            let at = format!("/sandbox/{}", key.replace('.', "/"));
            settings.pointer(&at).is_some()
        })
    }

    /// What each session is given of it, by `claude-agent-acp`'s own
    /// options for one: the sandbox, and its own scheduled jobs off
    /// ([`crate::OWN_JOBS_OFF`]), in Claude Code's command line tier of
    /// settings, above every settings file of the home and the files, and
    /// whether the mode that never asks may be used at all, whatever mode
    /// a file or the session's own transcript names. Its home, which the
    /// agent can write, never decides either.
    pub(crate) fn session_meta(&self) -> link_connection_contract::acp::Meta {
        let options = json!({
            "settings": {
                "sandbox": self.sandbox,
                "env": {crate::OWN_JOBS_OFF: "1"},
            },
            "allowDangerouslySkipPermissions": self.default_mode == NEVER_ASKS,
        });
        [("claudeCode".to_string(), json!({"options": options}))]
            .into_iter()
            .collect()
    }
}

/// Claude Code's mode that runs everything and never asks.
const NEVER_ASKS: &str = "bypassPermissions";

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::of;

    fn anthropic(unsandboxed: bool) -> Settings {
        Settings {
            model: harness::Model {
                provider: "anthropic".into(),
                api_key: "sk-ant-api03-secret".to_string().into(),
                ..Default::default()
            },
            unsandboxed,
            ..Default::default()
        }
    }

    /// In Link's sandbox, the default, its own sandbox is off and it runs
    /// in its mode that never asks, told it's in a sandbox.
    #[test]
    fn in_link_s_sandbox_its_own_is_off() {
        let (own, _) = own_settings(&anthropic(false)).unwrap();
        assert_eq!(own["sandbox"]["enabled"], false);
        assert_eq!(own["permissions"]["defaultMode"], "bypassPermissions");
        assert!(of(false).is_sandbox);
    }

    /// With `--no-sandbox`, its own sandbox is on for every command, with
    /// no way out and nobody asked, in a mode it takes as root, and it
    /// isn't told it's in a sandbox.
    #[test]
    fn with_no_sandbox_its_own_is_on() {
        let (own, _) = own_settings(&anthropic(true)).unwrap();
        let sandbox = &own["sandbox"];
        assert_eq!(sandbox["enabled"], true);
        assert_eq!(sandbox["allowNestedUserNamespaces"], false);
        assert_eq!(sandbox["limits"], "all");
        assert_eq!(sandbox["allowNewRepositories"], false);
        assert_eq!(sandbox["credentials"]["preset"], "standard");
        assert_eq!(sandbox["failIfUnavailable"], true);
        assert_eq!(sandbox["autoAllowBashIfSandboxed"], true);
        assert_eq!(sandbox["allowUnsandboxedCommands"], false);
        assert_eq!(sandbox["network"]["strictAllowlist"], true);
        assert_eq!(own["permissions"]["defaultMode"], "acceptEdits");
        assert!(!of(true).is_sandbox);
    }

    /// The keys of `value`'s objects, each by its path.
    fn leaves(value: &Value, at: &str, into: &mut Vec<String>) {
        for (key, value) in value.as_object().into_iter().flatten() {
            let path = format!("{at}{key}");
            match value.is_object() {
                true => leaves(value, &format!("{path}."), into),
                false => into.push(path),
            }
        }
    }

    /// Every sandbox key Claude Code's pinned release takes is decided once:
    /// said for each session, taken out, its owner's, or an organization's.
    #[test]
    fn every_sandbox_key_is_decided() {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Keys {
            version: String,
            keys: Vec<String>,
            owners: Vec<String>,
            managed: Vec<String>,
        }
        let keys: Keys = link_files::fs::from_toml(
            include_str!("sandbox_keys.toml"),
            std::path::Path::new("sandbox_keys.toml"),
        )
        .unwrap();
        let pin: Value = serde_json::from_str(include_str!("../externals.json")).unwrap();
        assert_eq!(
            pin["claude"]["version"], keys.version,
            "Claude Code's release changed: list its sandbox keys again in sandbox_keys.toml"
        );
        let mut decided = [keys.owners, keys.managed, of(true).taken.clone()].concat();
        leaves(&of(true).sandbox, "", &mut decided);
        decided.sort();
        let mut all = keys.keys;
        all.sort();
        assert_eq!(decided, all);
    }

    /// A start keeps what else its owner lists for its sandbox, however
    /// deep, and leaves no switch of the file's own that loosens it.
    #[test]
    fn a_start_keeps_its_owners_lists_and_no_loosening_switch() {
        let dir = link_test_kit::TempDir::new("claude-sandbox-lists");
        let path = dir.join("settings.json");
        let theirs = json!({"sandbox": {
            "allowAppleEvents": true,
            "excludedCommands": ["docker *"],
            "filesystem": {"disabled": true, "allowWrite": ["/srv/x"]},
            "network": {"allowedDomains": ["a.example"], "httpProxyPort": 1, "socksProxyPort": 2},
        }});
        std::fs::write(&path, theirs.to_string()).unwrap();
        assert!(of(true).finds(&theirs));
        let (own, _) = own_settings(&anthropic(true)).unwrap();
        merge_json(&Kept::in_home(&dir, &path), own).unwrap();
        let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(!of(true).finds(&file));
        let sandbox = &file["sandbox"];
        assert_eq!(sandbox["excludedCommands"], json!(["docker *"]));
        assert_eq!(sandbox["filesystem"]["allowWrite"], json!(["/srv/x"]));
        assert_eq!(sandbox["network"]["allowedDomains"], json!(["a.example"]));
        assert_eq!(sandbox["filesystem"]["disabled"], false);
        assert_eq!(sandbox["allowAppleEvents"], false);
    }

    /// Each session is given its sandbox from outside its home, on and with
    /// no way round it exactly when Link's is off.
    #[test]
    fn each_session_is_given_its_sandbox() {
        for unsandboxed in [false, true] {
            let guard = of(unsandboxed);
            let meta = Value::Object(guard.session_meta());
            let options = &meta["claudeCode"]["options"];
            assert_eq!(options["settings"]["sandbox"], guard.sandbox);
            assert_eq!(options["settings"]["sandbox"]["enabled"], unsandboxed);
            assert_eq!(options["allowDangerouslySkipPermissions"], !unsandboxed);
        }
    }

    /// Its own scheduled jobs are off wherever it reads the switch: its
    /// settings, over an owner's own that turned them on, its process, and
    /// what each session is given, which counts over both.
    #[test]
    fn its_own_scheduled_jobs_are_off() {
        let name = "CLAUDE_CODE_DISABLE_CRON";
        let dir = link_test_kit::TempDir::new("claude-jobs");
        let path = dir.join("settings.json");
        std::fs::write(&path, json!({"env": {name: "0"}}).to_string()).unwrap();
        for unsandboxed in [false, true] {
            let (own, _) = own_settings(&anthropic(unsandboxed)).unwrap();
            merge_json(&Kept::in_home(&dir, &path), own).unwrap();
            let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(file["env"][name], "1");
            let guard = of(unsandboxed);
            let meta = Value::Object(guard.session_meta());
            assert_eq!(meta["claudeCode"]["options"]["settings"]["env"][name], "1");
            let acp = acp_command(guard.is_sandbox);
            let set = acp.get_envs().find(|(key, _)| *key == name);
            assert_eq!(set.and_then(|(_, value)| value), Some("1".as_ref()));
        }
    }

    /// A switch either way turns the other off, over what the file held.
    #[test]
    fn a_switch_turns_the_other_sandbox_off() {
        let dir = link_test_kit::TempDir::new("claude-sandbox");
        let path = dir.join("settings.json");
        let (own, _) = own_settings(&anthropic(true)).unwrap();
        merge_json(&Kept::in_home(&dir, &path), own).unwrap();
        let (own, _) = own_settings(&anthropic(false)).unwrap();
        merge_json(&Kept::in_home(&dir, &path), own).unwrap();
        let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(file["sandbox"]["enabled"], false);
        let (own, _) = own_settings(&anthropic(true)).unwrap();
        merge_json(&Kept::in_home(&dir, &path), own).unwrap();
        let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(file["sandbox"]["enabled"], true);
    }
}
