//! A hosted provider stood in for: its models answered on this machine
//! by the stand-in model (`link-model-stand-in`), with no key, no network
//! and nothing spent, whatever model is named. A person switches a
//! provider to it and back with `lnk model provider set <provider> --kind
//! stand-in` (or `hosted`), kept in `~/Link/Safe/Models/models.toml` as
//! a `[[provider]]` of its name and kind. Every agent and harness keeps
//! its model's ID, so nothing in its specification changes.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use link_format::WithinExt;
use serde::Deserialize;

pub use crate::declared::{HostedProvider, Provider, ProviderKind};

#[derive(Default, Deserialize)]
struct File {
    #[serde(default)]
    provider: Vec<Provider>,
}

/// The providers' settings in the models file at `path`, `[[provider]]`
/// each: none when it's missing.
pub fn read(path: &Path) -> anyhow::Result<Vec<Provider>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).within(format!("reading {}", path.display())),
    };
    let file: File = toml::from_str(&text).within(format!("reading {}", path.display()))?;
    Ok(file.provider)
}

/// Whether `provider` is stood in for, as this person's models file
/// says. A file that can't be read is said, and nothing is stood in. Where
/// the file is can't be told while the map of Link's folders is damaged,
/// and there's no good one to go on with: an error, never that the real
/// provider is the one to ask.
pub fn stood_in(provider: &str) -> anyhow::Result<bool> {
    let path = link_files::layout::Home::Models
        .last_path()
        .within("finding which providers are stood in for")?;
    Ok(stood_in_at(&path, provider))
}

/// [`stood_in`], with the models file at `path`: read once, and again
/// only once the file changes (its modification time or size), so a
/// request reads no file, and `lnk model provider set` holds from the
/// next request on.
pub fn stood_in_at(path: &Path, provider: &str) -> bool {
    let stamp = std::fs::metadata(path).and_then(|m| Ok((m.modified()?, m.len())));
    let stamp = match stamp {
        Ok(stamp) => Some(stamp),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => {
            link_format::aside_failed(&format!("read when {} changed", path.display()), &err);
            None
        }
    };
    let mut read = READ
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let kept = read.get(path).filter(|kept| kept.stamp == stamp);
    let names = match kept {
        Some(kept) => &kept.names,
        None => {
            let names = match self::read(path) {
                Ok(settings) => (settings.iter())
                    .filter(|s| s.kind == ProviderKind::StandIn)
                    .map(|s| link_actions::value::Words::word(s.name).to_string())
                    .collect(),
                Err(err) => {
                    link_format::aside_failed("read which providers are stood in for", &err);
                    Vec::new()
                }
            };
            let kept = Kept { stamp, names };
            &read
                .entry(path.to_path_buf())
                .insert_entry(kept)
                .into_mut()
                .names
        }
    };
    names.iter().any(|name| name == provider)
}

/// The models files read, each with the stamp it had and the providers
/// it stands in for.
static READ: std::sync::LazyLock<std::sync::Mutex<BTreeMap<std::path::PathBuf, Kept>>> =
    std::sync::LazyLock::new(Default::default);

struct Kept {
    stamp: Option<(std::time::SystemTime, u64)>,
    names: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Constants {
    placeholder: BTreeMap<String, String>,
}

fn constants() -> &'static Constants {
    static READ: OnceLock<Constants> = OnceLock::new();
    READ.get_or_init(|| toml::from_str(include_str!("stand_in.toml")).expect("stand_in.toml"))
}

/// What a stood-in `provider`'s key is: a placeholder of its prefix,
/// never sent anywhere. None for a provider Link reaches no key of.
pub fn placeholder(provider: &str) -> Option<&'static str> {
    constants().placeholder.get(provider).map(String::as_str)
}

/// The script a provider stood in for answers by: the stand-in's own,
/// with the cues a person types declared (`stand_in_script.toml`).
pub fn script() -> link_model_stand_in::Script {
    link_model_stand_in::toml_script(include_str!("stand_in_script.toml"))
        .expect("stand_in_script.toml")
}

/// The stand-in that answers every stood-in provider's models, this
/// process's one.
pub fn model() -> &'static link_model_stand_in::StandIn {
    static MODEL: OnceLock<link_model_stand_in::StandIn> = OnceLock::new();
    MODEL.get_or_init(|| {
        let model = link_model_stand_in::StandIn::new(script()).expect("stand_in_script.toml");
        // Keeps nothing it's asked: a person's prompts stay theirs.
        model.lean();
        model
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_map_never_has_the_real_provider_asked() {
        let map = link_files::layout::Hidden::Map.path();
        link_files::write_private(&map, b"{{{").unwrap();
        stood_in("anthropic").unwrap_err();
        // One that keeps running goes on with where the file was.
        link_files::write_private(&map, b"schema = 1\n").unwrap();
        let models = link_files::layout::Home::Models.path();
        let text = b"[[provider]]\nname = \"anthropic\"\nkind = \"stand-in\"\n";
        link_files::write_private(&models, text).unwrap();
        link_format::daemon::keeps_running();
        assert!(stood_in("anthropic").unwrap());
        link_files::write_private(&map, b"{{{").unwrap();
        assert!(stood_in("anthropic").unwrap());
    }

    #[test]
    fn a_provider_is_stood_in_only_as_its_file_says() {
        let dir = link_test_kit::TempDir::new("stand-in-providers");
        let path = dir.join("models.toml");
        assert!(
            !stood_in_at(&path, "anthropic"),
            "no file, nothing stood in"
        );
        std::fs::write(
            &path,
            "[[runtime]]\nname = \"x\"\nbase_url = \"http://localhost:5000\"\n\
             [[provider]]\nname = \"anthropic\"\nkind = \"stand-in\"\n\
             [[provider]]\nname = \"openai\"\nkind = \"hosted\"\n",
        )
        .unwrap();
        assert!(stood_in_at(&path, "anthropic"));
        assert!(!stood_in_at(&path, "openai"));
        assert!(!stood_in_at(&path, "openrouter"));
        // Each provider's own prefix, as a key's provider is read from it.
        assert!(placeholder("anthropic").unwrap().starts_with("sk-ant-"));
        assert!(placeholder("openrouter").unwrap().starts_with("sk-or-"));
        let openai = placeholder("openai").unwrap();
        assert!(
            openai.starts_with("sk-")
                && !openai.starts_with("sk-ant-")
                && !openai.starts_with("sk-or-")
        );
        assert_eq!(placeholder("local"), None);
    }

    /// The stood-in model hears only its script's own cues: a line that
    /// begins with any other word is the owner's words.
    #[test]
    fn the_stood_in_model_hears_only_its_scripts_cues() {
        let said = |text: &str| {
            let body = serde_json::json!({
                "messages": [{"role": "user", "content": text}],
                "tools": [{"name": "web_search"}],
            });
            let answer = model().answer(&link_model_stand_in::Request::post("/v1/messages", &body));
            let answer: serde_json::Value = serde_json::from_slice(&answer.body()).unwrap();
            answer["content"][0].clone()
        };
        assert_eq!(said("stand-in-call search {}")["name"], "web_search");
        assert_eq!(said("stand-in-holds W-1")["text"], "lacks W-1");
        for words in ["test-call search {}", "test-holds W-1", "call search {}"] {
            assert_eq!(said(words)["text"], "ok", "{words}");
        }
    }

    /// Cued, the stood-in model fails as a provider does, and answers
    /// slowly as a model at work does.
    #[test]
    fn the_stood_in_model_fails_and_slows_when_cued() {
        let asked = |text: &str| {
            let body = serde_json::json!({
                "stream": true,
                "messages": [{"role": "user", "content": text}],
            });
            model().answer(&link_model_stand_in::Request::post("/v1/messages", &body))
        };
        let refused = asked("Hello\nstand-in-status 503 overloaded");
        assert_eq!(refused.status, 503);
        let slow = asked("Hello\nstand-in-slow 30");
        assert_eq!(slow.status, 200);
        assert_eq!(slow.gap, std::time::Duration::from_secs(30));
    }
}
