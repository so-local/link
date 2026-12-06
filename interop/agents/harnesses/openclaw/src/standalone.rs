//! `lnk-openclaw native <home>`: OpenClaw set up to run a home outside
//! Link, as `lnk agent migrate --to openclaw` writes it. The home Link
//! copied was set up for its sandbox: providers behind Link's proxy, its
//! own cron off and its cron tool denied, and Link's tools as MCP
//! servers. Each is put back as OpenClaw runs on its own, the model's key
//! in its `.env`. Then its own program is installed unless one that
//! reads the home is there, and its gateway service turned on.

use std::path::{Path, PathBuf};

use link_format::{Done, Out, Report, WithinExt, sentence};
use link_harness_contract::harness::{self, traces::Kind, traces::NativeInstall};
use serde_json::{Value, json};

use super::configuring::{TOOLS_RECORD, write_mcp_servers};
use super::providers::{MODEL_URL, PROVIDERS_SET};
use super::{INSTALLER, TRACES, VERSION};

/// What of a harness home under Link stays Link's: its own hidden state.
pub(super) const LEAVE: &[&str] = &[".openclaw/.lnk"];

/// OpenClaw's own tool that sets a schedule on its cron, which Link
/// denies while its scheduler fires the agent's schedules.
const NATIVE_CRON_TOOL: &str = "cron";

/// `native <home> [--profile <name>] [--check]`.
pub(super) fn native(
    out: &mut Out,
    home: &Path,
    profile: Option<&str>,
    check: bool,
) -> Result<Done, Report> {
    let folder = link_files::home_dir();
    let program = place(Kind::Program, &folder).within("finding where OpenClaw's program goes")?;
    let reused = program.is_file();
    // Its agents share one settings file, which Link doesn't merge an
    // agent into.
    let refused = profile.map(|_| {
        format!(
            "OpenClaw is installed already at {}: Link writes OpenClaw's own install only where \
             there's none",
            place(Kind::Home, &folder).unwrap_or_default().display()
        )
    });
    if check {
        let answer = NativeInstall {
            program: program.display().to_string(),
            reused,
            service: place(Kind::Service, &folder).map(|s| s.display().to_string()),
            refused,
        };
        let line = serde_json::to_string(&answer).within("writing its answer")?;
        out.data(format!("{line}\n").as_bytes());
        return Ok(Done::shown());
    }
    if let Some(why) = &refused {
        return Err(Report::error(sentence!(
            "OpenClaw can't run {} yet.",
            home.display().to_string()
        ))
        .why(link_format::Sentence::adopt(why)));
    }
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)
        .within("reading the model on stdin")?;
    let model: Option<harness::Model> =
        serde_json::from_str(&input).within("reading the model on stdin")?;
    set_up(home, model.as_ref())?;
    if !reused {
        let staging = link_files::private_temp_dir("openclaw-native")
            .within("making a folder for its installer")?;
        harness::run_installer_in(
            &staging,
            &INSTALLER,
            &["--version".as_ref(), VERSION.as_ref()],
            &[],
        )
        .within("installing OpenClaw's own program")?;
    }
    harness::run_quiet(link_secretive::process::command(&program).args(["gateway", "install"]))
        .within("turning OpenClaw's gateway service on")?;
    Ok(Done::shown())
}

/// Home `home`'s settings put back as OpenClaw runs on its own, reaching
/// `model` at its provider with its key.
pub(super) fn set_up(home: &Path, model: Option<&harness::Model>) -> anyhow::Result<()> {
    let path = home.join("openclaw.json");
    let tools = home.join(TOOLS_RECORD);
    let gone = harness::tools_gone(&tools, &Default::default())?;
    write_mcp_servers(&path, &Default::default(), &gone)?;
    let _ = std::fs::remove_file(&tools);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut config: Value = match text.trim() {
        "" => json!({}),
        _ => serde_json::from_str(&text).within(format!("reading {}", path.display()))?,
    };
    // The providers Link set reach its proxy: gone, so OpenClaw's own
    // reach each provider with its key.
    let record = home.join(PROVIDERS_SET);
    let set: Vec<String> = std::fs::read(&record)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|v| v["providers"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    if let Some(providers) = config
        .pointer_mut("/models/providers")
        .and_then(Value::as_object_mut)
    {
        for name in &set {
            providers.remove(name);
        }
    }
    let _ = std::fs::remove_file(&record);
    // Its own cron is its own again, and the gateway on its own port.
    if let Some(cron) = config.get_mut("cron").and_then(Value::as_object_mut) {
        cron.insert("enabled".into(), true.into());
    }
    if let Some(deny) = config
        .pointer_mut("/tools/deny")
        .and_then(Value::as_array_mut)
    {
        deny.retain(|tool| tool != NATIVE_CRON_TOOL);
    }
    if let Some(gateway) = config.get_mut("gateway").and_then(Value::as_object_mut) {
        gateway.remove("port");
    }
    link_files::write_private(&path, serde_json::to_string_pretty(&config)?.as_bytes())?;
    let mut env: Vec<(&str, Option<String>)> = vec![(MODEL_URL, None)];
    if let Some(model) = model
        && let Some(var) = model.key_env()
    {
        env.push((var, Some(model.api_key.expose_owned())));
    }
    let env: Vec<(&str, Option<&str>)> = env.iter().map(|(k, v)| (*k, v.as_deref())).collect();
    harness::merge_env_file(&home.join(".env"), &env)?;
    Ok(())
}

/// Where OpenClaw keeps its trace of kind `kind`, here, in home folder
/// `folder`: the first of its kind for this machine's system.
fn place(kind: Kind, folder: &Path) -> Option<PathBuf> {
    // Its programs and services name no user ID.
    TRACES
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| t.at(folder, ""))
        .find(|p| {
            let systemd = p.to_string_lossy().contains("systemd");
            !matches!(kind, Kind::Service) || systemd != cfg!(target_os = "macos")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_set_up_for_link_runs_on_its_own() {
        let home = link_test_kit::TempDir::new("openclaw-native");
        std::fs::write(
            home.join("openclaw.json"),
            serde_json::to_vec(&json!({
                "gateway": {"mode": "local", "port": 41000},
                "cron": {"enabled": false},
                "tools": {"deny": ["exec", "cron"]},
                "models": {"providers": {"anthropic": {"baseUrl": "${LNK_OPENCLAW_MODEL_URL}"}, "mine": {}}},
                "mcp": {"servers": {"memory": {"url": "http://127.0.0.1:1/x"}, "own": {"command": "own"}}},
            }))
            .unwrap(),
        )
        .unwrap();
        let added: std::collections::BTreeMap<String, String> =
            [("memory".to_string(), "http://127.0.0.1:1/x".to_string())].into();
        harness::tools_gone(&home.join(TOOLS_RECORD), &added).unwrap();
        std::fs::write(
            home.join(PROVIDERS_SET),
            r#"{"schema":1,"providers":["anthropic"]}"#,
        )
        .unwrap();
        let model = harness::Model {
            provider: "anthropic".into(),
            api_key: link_secretive::Secret::new("sk-ant-test".to_string()),
            ..Default::default()
        };
        set_up(&home, Some(&model)).unwrap();
        let config: Value =
            serde_json::from_slice(&std::fs::read(home.join("openclaw.json")).unwrap()).unwrap();
        assert_eq!(config["cron"]["enabled"], true);
        assert_eq!(config["tools"]["deny"], json!(["exec"]));
        assert!(config["gateway"].get("port").is_none());
        assert!(config["models"]["providers"].get("anthropic").is_none());
        assert!(config["models"]["providers"].get("mine").is_some());
        assert!(config["mcp"]["servers"].get("memory").is_none(), "{config}");
        assert!(config["mcp"]["servers"].get("own").is_some());
        assert_eq!(
            harness::read_env_file(&home.join(".env"), "ANTHROPIC_API_KEY").as_deref(),
            Some("sk-ant-test")
        );
        assert!(!home.join(PROVIDERS_SET).exists() && !home.join(TOOLS_RECORD).exists());
    }
}
