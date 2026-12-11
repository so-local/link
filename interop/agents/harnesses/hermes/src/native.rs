//! `lnk-hermes native <home>`: Hermes set up to run a home outside Link,
//! as `lnk agent migrate --to hermes` writes it. The home Link copied
//! was set up for its sandbox: the model behind Link's proxy, ACP's
//! toolset, its own cron off and Link's tools as MCP servers. Each is
//! put back as Hermes runs on its own, the model's key in its `.env`.
//! Then its own program is installed unless one that reads the home is
//! there, and its gateway service turned on for the home.

use std::path::{Path, PathBuf};

use link_format::{Done, Out, Report, WithinExt};
use link_harness_contract::harness::{self, traces::Kind, traces::NativeInstall};

use super::configuring::{
    ACP_TOOLSET, CRON_TOOLSET, MODEL_URL, hermes_provider, mcp_servers, model_url,
};
use super::{COMMIT, INSTALLER, TRACES};

/// What of a harness home under Link stays Link's: its endpoint's key,
/// its threads and imports, Link's own hidden state, and the copies of its settings
/// Hermes backed up while Link ran it, which hold Link's, and its
/// gateway's lock and state of that run. The original
/// install keeps its own.
pub(super) const LEAVE: &[&str] = &[
    ".hermes/link.env",
    ".hermes/link-threads.json",
    // Which session each conversation from elsewhere became: Link's
    // record, for a switch back.
    ".hermes/link-imports.json",
    ".hermes/.lnk",
    ".hermes/backups",
    // Its gateway's lock and state, of the run under Link, which a run
    // outside makes again.
    ".hermes/gateway.lock",
    ".hermes/gateway_state.json",
];

/// `native <home> [--profile <name>] [--check]`.
pub(super) fn native(
    out: &mut Out,
    home: &Path,
    profile: Option<&str>,
    check: bool,
) -> Result<Done, Report> {
    let folder = link_files::home_dir();
    let program = place(Kind::Program, &folder).within("finding where Hermes's program goes")?;
    let reused = program.is_file();
    // Its gateway's service where the user has a manager to run it; else
    // the gateway run by hand.
    let manager = link_service::user_manager();
    let installed = |service: Option<PathBuf>| NativeInstall {
        program: program.display().to_string(),
        reused,
        service: service.map(|s| s.display().to_string()),
        refused: None,
        start: (!manager).then(|| by_hand(home, &program)),
    };
    if check {
        return answer(
            out,
            &installed(service_of(&folder, profile).filter(|_| manager)),
        );
    }
    let mut input = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut input)
        .within("reading the model on stdin")?;
    let model: Option<harness::Model> =
        serde_json::from_str(&input).within("reading the model on stdin")?;
    set_up(home, model.as_ref())?;
    if !reused {
        let staging = link_files::private_temp_dir("hermes-native")
            .within("making a folder for its installer")?;
        harness::run_installer_in(
            &staging,
            &INSTALLER,
            &[
                "--non-interactive".as_ref(),
                "--commit".as_ref(),
                COMMIT.as_ref(),
            ],
            &[],
        )
        .within("installing Hermes's own program")?;
    }
    if manager {
        harness::run_quiet(
            link_secretive::process::command(&program)
                .env("HERMES_HOME", home)
                .args(["gateway", "install"]),
        )
        .within("turning Hermes's gateway service on")?;
    }
    Ok(Done::shown())
}

/// How a person runs home `home`'s gateway with Hermes's `program`, where
/// no service manager of theirs runs it.
fn by_hand(home: &Path, program: &Path) -> String {
    format!(
        "HERMES_HOME={} {} gateway run",
        link_settings::folders::tilde(home),
        link_settings::folders::tilde(program)
    )
}

/// Home `home`'s settings put back as Hermes runs on its own, reaching
/// `model` at its provider with its key.
pub(super) fn set_up(home: &Path, model: Option<&harness::Model>) -> anyhow::Result<()> {
    use serde_norway::{Mapping, Value};
    // What it remembered from elsewhere, labelled so under Link: its own.
    for file in ["memories/MEMORY.md", "memories/USER.md"] {
        let at = home.join(file);
        if let Ok(text) = std::fs::read_to_string(&at) {
            let own = super::identity::owned(&text);
            if own != text {
                link_files::write_private(&at, own.as_bytes())
                    .within(format!("writing {}", at.display()))?;
            }
        }
    }
    let path = home.join("config.yaml");
    // Link's tools, listed in link-tools.json, go with the list.
    let tools = home.join("link-tools.json");
    let gone = harness::tools_gone(&tools, &Default::default())?;
    mcp_servers(&path, &Default::default(), &gone)?;
    let _ = std::fs::remove_file(&tools);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut config: Value = match text.trim() {
        "" => Mapping::new().into(),
        _ => serde_norway::from_str(&text).within(format!("reading {}", path.display()))?,
    };
    let root = config
        .as_mapping_mut()
        .within(format!("reading {} as a mapping", path.display()))?;
    // The skills Link had it read from a folder of Link's: its own.
    if let Some(dirs) = root
        .get_mut("skills")
        .and_then(Value::as_mapping_mut)
        .and_then(|skills| skills.get_mut("external_dirs"))
        .and_then(Value::as_sequence_mut)
    {
        let mut kept = Vec::new();
        for dir in dirs.drain(..) {
            match dir.as_str().map(PathBuf::from) {
                Some(from) if !from.starts_with(home) => {
                    link_harness_contract::harness::identity::own_skills(
                        &from,
                        &home.join("skills"),
                    )
                    .within(format!("copying the skills in {}", from.display()))?;
                }
                _ => kept.push(dir),
            }
        }
        *dirs = kept;
    }
    // ACP's toolset was Link's choice; its own cron is its own again.
    if let Some(platforms) = root
        .get_mut("platform_toolsets")
        .and_then(Value::as_mapping_mut)
        && platforms.get("acp") == Some(&vec![Value::from(ACP_TOOLSET)].into())
    {
        platforms.remove("acp");
    }
    if let Some(disabled) = root
        .get_mut("agent")
        .and_then(Value::as_mapping_mut)
        .and_then(|a| a.get_mut("disabled_toolsets"))
        .and_then(Value::as_sequence_mut)
    {
        disabled.retain(|t| t != &Value::from(CRON_TOOLSET));
    }
    let mut env: Vec<(&str, Option<String>)> = vec![(MODEL_URL, None)];
    if let Some(model) = model {
        if !root.get("model").is_some_and(Value::is_mapping) {
            root.insert("model".into(), Mapping::new().into());
        }
        let section = root
            .get_mut("model")
            .and_then(Value::as_mapping_mut)
            .expect("made a mapping above");
        // A model running here is reached at its own address; a hosted
        // one at its provider's, no proxy between.
        let url = model.is_local().then(|| model_url(model)).flatten();
        let provider = match url {
            Some(_) => "custom".to_string(),
            None => hermes_provider(&model.provider),
        };
        section.insert("provider".into(), provider.into());
        match &url {
            Some(url) => section.insert("base_url".into(), url.as_str().into()),
            None => section.remove("base_url"),
        };
        if let Some(name) = &model.name {
            section.insert("default".into(), name.as_str().into());
        }
        if let Some(var) = model.key_env() {
            env.push((var, Some(model.api_key.expose_owned())));
        }
    }
    link_files::write_private(&path, serde_norway::to_string(&config)?.as_bytes())?;
    let env: Vec<(&str, Option<&str>)> = env.iter().map(|(k, v)| (*k, v.as_deref())).collect();
    harness::merge_env_file(&home.join(".env"), &env)?;
    Ok(())
}

/// Where Hermes keeps its trace of kind `kind`, here, in home folder
/// `folder`: the first of its kind for this machine's system.
fn place(kind: Kind, folder: &Path) -> Option<PathBuf> {
    // Its programs and services name no user ID.
    TRACES
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| t.at(folder, ""))
        .find(|p| !cfg!(target_os = "macos") || !p.to_string_lossy().contains("systemd"))
}

/// The service a home runs from: the install's own, else the one its
/// gateway installed for profile `profile`, named for it.
fn service_of(folder: &Path, profile: Option<&str>) -> Option<PathBuf> {
    let own = place(Kind::Service, folder)?;
    let Some(profile) = profile else {
        return Some(own);
    };
    let dir = own.parent()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains("hermes") && n.contains(profile))
        })
}

fn answer(out: &mut Out, value: &NativeInstall) -> Result<Done, Report> {
    let line = serde_json::to_string(value).within("writing its answer")?;
    out.data(format!("{line}\n").as_bytes());
    Ok(Done::shown())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_set_up_for_link_runs_on_its_own() {
        let home = link_test_kit::TempDir::new("hermes-native");
        std::fs::write(
            home.join("config.yaml"),
            "model:\n  provider: anthropic\n  base_url: ${LNK_HERMES_MODEL_URL}\n  default: claude\n\
             platform_toolsets:\n  acp:\n  - hermes-api-server\n  cli:\n  - hermes-cli\n\
             agent:\n  disabled_toolsets:\n  - cronjob\n  - web\n\
             mcp_servers:\n  memory:\n    url: http://127.0.0.1:1/_link/url/secret/mcp/memory\n  mine:\n    command: mine\n",
        )
        .unwrap();
        let added: std::collections::BTreeMap<String, String> =
            [("memory".to_string(), "http://127.0.0.1:1/x".to_string())].into();
        harness::tools_gone(&home.join("link-tools.json"), &added).unwrap();
        std::fs::write(
            home.join(".env"),
            "LNK_HERMES_MODEL_URL=http://127.0.0.1:1/secret\n",
        )
        .unwrap();
        let model = harness::Model {
            provider: "anthropic".into(),
            name: Some("claude".into()),
            api_key: link_secretive::Secret::new("sk-ant-test".to_string()),
            ..Default::default()
        };
        set_up(&home, Some(&model)).unwrap();
        let config: serde_norway::Value =
            serde_norway::from_str(&std::fs::read_to_string(home.join("config.yaml")).unwrap())
                .unwrap();
        assert_eq!(config["model"]["provider"].as_str(), Some("anthropic"));
        assert!(config["model"].get("base_url").is_none());
        assert!(config["platform_toolsets"].get("acp").is_none());
        assert_eq!(
            config["platform_toolsets"]["cli"][0].as_str(),
            Some("hermes-cli")
        );
        assert_eq!(
            config["agent"]["disabled_toolsets"],
            serde_norway::Value::from(vec![serde_norway::Value::from("web")])
        );
        assert!(config["mcp_servers"].get("memory").is_none(), "{config:?}");
        assert!(config["mcp_servers"].get("mine").is_some());
        let env = std::fs::read_to_string(home.join(".env")).unwrap();
        assert!(!env.contains("LNK_HERMES_MODEL_URL"), "{env}");
        assert_eq!(
            harness::read_env_file(&home.join(".env"), "ANTHROPIC_API_KEY").as_deref(),
            Some("sk-ant-test")
        );
        assert!(!home.join("link-tools.json").exists());
    }
}
