//! What Link sets of OpenClaw's own memory search (`memory.search`): the
//! agent's `memory` folder, searched beside its workspace, and words alone
//! unless its owner chose what embeds. OpenClaw's own default sends every
//! note to OpenAI, with the owner's key.

use std::path::{Path, PathBuf};

use link_harness_contract::harness::home_files::Kept;
use serde_json::{Value, json};

/// The folder Link had it search, in OpenClaw's home.
pub(super) const NOTES_SET: &str = "link-notes.json";

/// [`NOTES_SET`].
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Searched {
    notes: PathBuf,
}

link_files::specification!(Searched, include_str!("searching.schema.toml"));

/// The folder searched, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Searched>()
}

/// The folder Link had it search before, as `record` says.
fn before(record: &Path) -> anyhow::Result<Option<PathBuf>> {
    let kept = link_harness_contract::harness::home_files::settings(record, |text| {
        serde_json::from_str::<Value>(text)
    })?;
    Ok(kept.and_then(|kept| kept["notes"].as_str().map(PathBuf::from)))
}

/// `memory.search`'s settings over what `config` says now: `notes` among
/// the folders searched, the one `record` says Link named before gone, and
/// each of the owner's kept. Words alone, unless the owner names a
/// provider, or a model or address of OpenAI's, its default.
pub(super) fn section(config: &Value, notes: &Path, record: &Path) -> anyhow::Result<Value> {
    let search = &config["memory"]["search"];
    let mut paths = search["extraPaths"].as_array().cloned().unwrap_or_default();
    if let Some(before) = before(record)? {
        paths.retain(|path| *path != json!(before));
    }
    if !paths.contains(&json!(notes)) {
        paths.push(json!(notes));
    }
    let mut section = json!({ "extraPaths": paths });
    let chosen = ["provider", "model", "remote"];
    if chosen.iter().all(|key| search[key].is_null()) {
        section["provider"] = "none".into();
    }
    Ok(section)
}

/// Records that Link had it search `notes`.
pub(super) fn record(record: &Kept, notes: &Path) -> anyhow::Result<()> {
    let set = Searched {
        notes: notes.to_path_buf(),
    };
    Ok(record.write(&link_files::saved::print_json(&set)?)?)
}

/// Link's folder taken out of `config`, for a home leaving Link, and its
/// record in `home` with it. Words alone stays: its owner turns meaning on.
pub(super) fn leave(config: &mut Value, home: &Path) -> anyhow::Result<()> {
    let record = home.join(NOTES_SET);
    if let Some(before) = before(&record)?
        && let Some(paths) = config
            .pointer_mut("/memory/search/extraPaths")
            .and_then(Value::as_array_mut)
    {
        paths.retain(|path| *path != json!(before));
    }
    link_format::aside_unless_missing(&record, std::fs::remove_file(&record));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No note goes to a provider its owner didn't choose, the folder of an
    /// agent renamed goes, and the owner's own stay.
    #[test]
    fn it_searches_words_alone_until_its_owner_chooses_a_provider() {
        let home = link_test_kit::TempDir::new("openclaw-searching");
        let file = home.join(NOTES_SET);
        let old = Path::new("/agents/old/memory");
        let new = Path::new("/agents/new/memory");
        let set = section(&json!({}), old, &file).unwrap();
        assert_eq!(set, json!({"extraPaths": [old], "provider": "none"}));
        record(&Kept::theirs(&file), old).unwrap();
        let config = json!({"memory": {"search": {
            "provider": "openai", "extraPaths": ["/srv/theirs", old],
        }}});
        assert_eq!(
            section(&config, new, &file).unwrap(),
            json!({"extraPaths": ["/srv/theirs", new]})
        );
        for chosen in [json!({"model": "m"}), json!({"remote": {"baseUrl": "u"}})] {
            let config = json!({"memory": {"search": chosen}});
            let set = section(&config, new, &file).unwrap();
            assert!(set.get("provider").is_none(), "{set}");
        }
        let mut config = config;
        leave(&mut config, &home).unwrap();
        assert_eq!(
            config["memory"]["search"]["extraPaths"],
            json!(["/srv/theirs"])
        );
        assert!(!file.exists());
    }
}
