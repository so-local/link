//! `lnk-deepseek native <home>`: DeepSeek Harness set up to run a home
//! outside Link, as `lnk agent migrate --to deepseek` writes it. Link's
//! patch layer (its sandbox and approvals off, its tools, the model behind
//! Link's proxy) goes, and the model a patch of the home's own, reached at
//! its provider with its key in `dsh`'s store. DeepSeek Harness runs as a
//! program a person starts, with no service, from the `dsh` npm installed.

use std::path::{Path, PathBuf};

use link_format::{Done, Out, Report, WithinExt, sentence};
use link_harness_contract::harness::{self, traces::NativeInstall};
use serde_json::{Value, json};

use super::{KEY_ENV, VERSION, credentials, write_private};

/// What of a harness home under Link stays Link's: its endpoint's key and
/// its own hidden state.
pub(super) const LEAVE: &[&str] = &[".deepseek/link.env", ".deepseek/.lnk"];

/// The patch the home keeps of the agent's model, which `dsh` reads with
/// `--patch`.
pub(super) const MODEL_PATCH: &str = "model.patch.yml";

/// `native <home> [--profile <name>] [--check]`.
pub(super) fn native(
    out: &mut Out,
    home: &Path,
    profile: Option<&str>,
    check: bool,
) -> Result<Done, Report> {
    let program = on_path("dsh");
    let refused = match (&program, profile) {
        (_, Some(_)) => Some(
            "DeepSeek Harness is installed already at ~/.deepseek: Link writes DeepSeek Harness's \
             own install only where there's none"
                .to_string(),
        ),
        (None, None) => Some(format!(
            "DeepSeek Harness's own dsh isn't installed: install it with npm first, as \
             npm install --global @deepseek-ai/dsh@{VERSION}"
        )),
        (Some(_), None) => None,
    };
    if check {
        let answer = NativeInstall {
            program: program
                .as_ref()
                .map_or_else(|| "dsh".into(), |p| p.display().to_string()),
            reused: program.is_some(),
            service: None,
            refused,
            // It runs no service, wherever it runs.
            start: Some(format!(
                "DSH_HOME={} dsh --patch {}",
                link_settings::folders::tilde(&home.join("home")),
                link_settings::folders::tilde(&home.join(MODEL_PATCH))
            )),
        };
        let line = serde_json::to_string(&answer).within("writing its answer")?;
        out.data(format!("{line}\n").as_bytes());
        return Ok(Done::shown());
    }
    if let Some(why) = &refused {
        return Err(Report::error(sentence!(
            "DeepSeek Harness can't run {} yet.",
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
    Ok(Done::shown())
}

/// Home `home` (`~/.deepseek`) set up as DeepSeek Harness runs on its own,
/// reaching `model` at its provider with its key.
pub(super) fn set_up(home: &Path, model: Option<&harness::Model>) -> Result<(), Report> {
    own_skills(home).within("keeping the agent's skills")?;
    for link in ["link.patch.yml", "link-tools.json"] {
        let _ = std::fs::remove_file(home.join(link));
    }
    let Some(model) = model else {
        return Ok(());
    };
    let Some(name) = model.named() else {
        return Ok(());
    };
    let (api, base_url) = super::route(model)?;
    let patch = Value::Array(vec![
        json!({"id": "llm-pi-ai", "config": {"providers": {"link": {
            "apiKeyEnv": KEY_ENV,
            "api": api,
            "baseURL": base_url,
            "models": [{"id": name}],
        }}}}),
        json!({"id": "acp", "config": {"provider": "link", "model": name}}),
    ]);
    let text = serde_json::to_string_pretty(&patch).within("writing the model's patch")?;
    write_private(&home.join(MODEL_PATCH), &format!("{text}\n"))
        .within("writing the model's patch")?;
    let store = home.join("home/.credentials.yaml");
    std::fs::create_dir_all(home.join("home")).within("making dsh's home")?;
    write_private(&store, &credentials(&model.api_key)).within("writing the model's key")?;
    Ok(())
}

/// The skills Link's patch layer had `dsh` scan from a folder of Link's,
/// outside home `home`, copied into the home's own skills folder, which
/// `dsh` scans on its own.
fn own_skills(home: &Path) -> anyhow::Result<()> {
    let Ok(text) = std::fs::read_to_string(home.join("link.patch.yml")) else {
        return Ok(());
    };
    let rows: Value = serde_norway::from_str(&text).unwrap_or(Value::Null);
    let to = home.join("home").join(&crate::state::LAYOUT.skills);
    for row in rows.as_array().into_iter().flatten() {
        let dirs = row
            .pointer("/config/customSkillDirs")
            .and_then(Value::as_array);
        for dir in dirs.into_iter().flatten().filter_map(Value::as_str) {
            let from = PathBuf::from(dir);
            if !from.starts_with(home) {
                link_harness_contract::harness::identity::own_skills(&from, &to)?;
            }
        }
    }
    Ok(())
}

/// The program named `name` on this user's `PATH`, if any.
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_set_up_for_link_reaches_the_model_itself() {
        let home = link_test_kit::TempDir::new("deepseek-native");
        std::fs::write(home.join("link.patch.yml"), "[]").unwrap();
        std::fs::write(home.join("link-tools.json"), "{}").unwrap();
        let model = harness::Model {
            provider: "anthropic".into(),
            name: Some("claude-haiku-5-5".into()),
            api_key: link_secretive::Secret::new("sk-ant-test".to_string()),
            ..Default::default()
        };
        set_up(&home, Some(&model)).unwrap();
        assert!(!home.join("link.patch.yml").exists() && !home.join("link-tools.json").exists());
        let patch: Value =
            serde_json::from_slice(&std::fs::read(home.join(MODEL_PATCH)).unwrap()).unwrap();
        assert_eq!(
            patch[0]["config"]["providers"]["link"]["baseURL"],
            "https://api.anthropic.com"
        );
        assert_eq!(patch[1]["config"]["model"], "claude-haiku-5-5");
        let store = std::fs::read_to_string(home.join("home/.credentials.yaml")).unwrap();
        assert!(store.contains("sk-ant-test"));
    }
}
