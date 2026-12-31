//! Which sandbox guards DeepSeek Harness: Link's, with its own off, as
//! every harness runs by default; or its own, when you start the agent
//! with `lnk agent start --no-sandbox` (`sandbox.toml`).

use link_harness_contract::harness::tool_limits;
use serde_json::{Value, json};
use std::path::Path;

/// Link's plugin for `dsh`, which sets each session's sandbox as it
/// starts, and how long it waits for a tool.
pub(crate) const PLUGIN: &str = include_str!("guard.mjs");

/// What `sandbox.toml` says for one sandbox.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Guard {
    /// What `dsh`'s own sandbox lets it write.
    mode: String,
    /// What becomes of a call that needs an approval.
    approval: String,
    /// Whether a chat opens only for the files folder it was kept for.
    #[serde(default)]
    keeps_to_workspace: bool,
}

/// `sandbox.toml`: Link's sandbox and its own.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Guards {
    link: Guard,
    own: Guard,
}

/// `sandbox.toml`, read once.
static GUARDS: std::sync::LazyLock<Guards> = std::sync::LazyLock::new(|| {
    link_files::fs::from_toml(include_str!("sandbox.toml"), Path::new("sandbox.toml"))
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
    /// Its rows of Link's patch, for the workspace `files`: `dsh`'s
    /// default sandbox and approvals, the one preset of them a session can
    /// have, and [`PLUGIN`], at `plugin`, which gives it to each session.
    /// Its ACP waits for that plugin beside what it waits for on its own,
    /// so `dsh` answers nothing, and stops, where the plugin can't load.
    pub(crate) fn rows(&self, files: &str, plugin: &Path) -> [Value; 5] {
        let Self { mode, approval, .. } = self;
        let patience = tool_limits::PATIENCE.as_secs() * 1000;
        let mut guard = json!({"preset": mode, "toolWaitMs": patience});
        if self.keeps_to_workspace {
            guard["workspace"] = json!(files);
        }
        [
            json!({"id": "sandbox-policy", "config": {"mode": mode, "workspaceRoot": files}}),
            json!({"id": "approval", "config": {"policy": approval}}),
            json!({"id": "permission", "config": {
                "presets": {mode: {"sandbox": mode, "approval": approval}},
                "defaultPreset": mode,
            }}),
            json!({"insert": [
                {"id": "link-guard", "name": plugin, "config": guard},
            ]}),
            json!({"id": "acp", "inject": [ACP_STARTUP, GUARD]}),
        ]
    }
}

/// The service `dsh`'s ACP waits for in its own profile, in its pinned
/// release (`dsh-acp-app`'s `cordis.patch.yml`): a row's list takes the
/// place of the one before it.
const ACP_STARTUP: &str = "acpAppStartup";

/// The service [`PLUGIN`] provides once it guards every session.
const GUARD: &str = "linkGuard";

#[cfg(test)]
mod tests {
    use super::*;

    /// `dsh`'s ACP opens no session until Link's plugin guards them: it
    /// waits for the service the plugin provides last.
    #[test]
    fn acp_waits_for_the_guard() {
        for unsandboxed in [false, true] {
            let rows = of(unsandboxed).rows("/files", Path::new("/guard.mjs"));
            let acp = rows.iter().find(|row| row["id"] == "acp");
            let waits = acp.map(|row| &row["inject"]);
            assert_eq!(waits, Some(&json!([ACP_STARTUP, GUARD])));
        }
        let provides = format!("ctx.provide(\"{GUARD}\"");
        let last = PLUGIN.lines().rev().nth(1).unwrap_or_default();
        assert!(last.trim().starts_with(&provides), "{last}");
    }
    /// Behind its own sandbox, a chat opens only for the files folder it
    /// was kept for: that sandbox lets it write whatever folder its log
    /// names. Link's bounds it whatever the log says.
    #[test]
    fn its_own_sandbox_keeps_each_chat_to_the_files_folder() {
        let workspace = |unsandboxed| {
            let rows = of(unsandboxed).rows("/files", Path::new("/guard.mjs"));
            let guard = rows.iter().find_map(|row| row["insert"].get(0).cloned());
            guard.unwrap()["config"].get("workspace").cloned()
        };
        assert_eq!(workspace(true), Some(json!("/files")));
        assert_eq!(workspace(false), None);
    }
}
