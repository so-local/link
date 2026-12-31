//! `lnk-deepseek native <home>`: DeepSeek Harness set up to run a home
//! outside Link, as `lnk agent migrate --to deepseek` writes it. Link's
//! patch layer (its sandbox and approvals off, its tools, the model behind
//! Link's proxy) goes, and the model becomes a provider every profile of
//! the home knows, reached at its API with its key in `dsh`'s store, so
//! the chats held under Link go on. DeepSeek Harness runs as a program a
//! person starts, with no service, from the `dsh` npm installed.

use std::path::{Path, PathBuf};

use link_format::{Done, Out, Report, WithinExt, sentence};
use link_harness_contract::harness::{self, traces::NativeInstall};
use serde_json::{Value, json};

use super::{KEY_ENV, VERSION, patches, stored};

/// What of a harness home under Link stays Link's: its endpoint's key,
/// which session is which of its chats, and its own hidden state.
pub(super) const LEAVE: &[&str] = &[".dsh/link.env", ".dsh/threads.json", ".dsh/.lnk"];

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
            "DeepSeek Harness is installed already at ~/.dsh: Link writes DeepSeek Harness's \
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
                "DSH_HOME={} dsh web",
                link_settings::folders::tilde(home)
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

/// Home `home` (`~/.dsh`) set up as DeepSeek Harness runs on its own,
/// reaching `model` at its provider with its key.
pub(super) fn set_up(home: &Path, model: Option<&harness::Model>) -> Result<(), Report> {
    own_skills(home).within("keeping the agent's skills")?;
    for link in ["link.patch.yml", "link-guard.mjs", "link-tools.json"] {
        link_format::aside_unless_missing(
            AsRef::<std::path::Path>::as_ref(&home.join(link)),
            std::fs::remove_file(home.join(link)),
        );
    }
    let Some(model) = model else {
        return Ok(());
    };
    let Some(name) = model.named() else {
        return Ok(());
    };
    let (api, base_url) = super::route(model)?;
    let store = stored::store_in(home);
    stored::keep(home, &store, KEY_ENV, &model.api_key).within("writing the model's key")?;
    let keys = stored::names(home).within("reading dsh's keys")?;
    let provider = patches::provider_row(json!({
        "apiKeyEnv": KEY_ENV,
        "api": api,
        "baseURL": base_url,
        "models": [{"id": name}],
    }));
    patches::keep_model(home, provider, &name, &keys).within("writing the model's settings")?;
    Ok(())
}

/// The skills Link's patch layer had `dsh` scan from a folder of Link's,
/// outside home `home`, copied into the home's own skills folder, which
/// `dsh` scans on its own.
fn own_skills(home: &Path) -> anyhow::Result<()> {
    let patch = home.join("link.patch.yml");
    let Some(rows) =
        harness::home_files::settings(&patch, |text| serde_norway::from_str::<Value>(text))?
    else {
        return Ok(());
    };
    let to = home.join(&crate::state::LAYOUT.skills);
    let ours = link_harness_contract::harness::identity::skills_relative();
    for row in rows.as_array().into_iter().flatten() {
        let dirs = row
            .pointer("/config/customSkillDirs")
            .and_then(Value::as_array);
        for dir in dirs.into_iter().flatten().filter_map(Value::as_str) {
            let from = PathBuf::from(dir);
            // Theirs stay where they are: only Link's copies are brought.
            if from.ends_with(&ours) {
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

    fn model() -> harness::Model {
        harness::Model {
            provider: "anthropic".into(),
            name: Some("claude-haiku-5-5".into()),
            api_key: link_secretive::Secret::new("sk-ant-test".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn a_home_set_up_for_link_reaches_the_model_itself() {
        let home = link_test_kit::TempDir::new("deepseek-native");
        std::fs::write(home.join("link.patch.yml"), "[]").unwrap();
        std::fs::write(home.join("link-tools.json"), "{}").unwrap();
        std::fs::write(home.join("link-guard.mjs"), "").unwrap();
        set_up(&home, Some(&model())).unwrap();
        for link in ["link.patch.yml", "link-guard.mjs", "link-tools.json"] {
            assert!(!home.join(link).exists(), "{link}");
        }
        let store = std::fs::read_to_string(home.join(stored::STORE)).unwrap();
        assert!(store.contains("sk-ant-test"));
    }

    /// A model's key is never written through a link.
    #[test]
    fn a_key_is_never_written_through_a_link() {
        let root = link_test_kit::TempDir::new("deepseek-native-link");
        let (home, elsewhere) = (root.join("home"), root.join("elsewhere"));
        std::fs::create_dir(&home).unwrap();
        std::fs::write(&elsewhere, "").unwrap();
        std::os::unix::fs::symlink(&elsewhere, home.join(stored::STORE)).unwrap();
        assert!(set_up(&home, Some(&model())).is_err());
        assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "");
    }
}
