//! An agent's folders, as the account keeps them: `agent.agent.show`
//! names its Home, instructions and skills folders by their IDs, and
//! `storage.file.list`, `read` and `write` reach each one, text files
//! alone, each with a revision, a write at a revision that has moved on
//! refused. A folder is kept in `agents/<id>/folders/<collection>/`, and
//! its ID is the collection's first letter then the agent's ID but its
//! first letter, so it names the agent it's in.
//!
//! Fixture control: `others-folders` makes `agent.agent.show` name
//! folders of an agent kept for someone else, each refused as not found,
//! as an account refuses another customer's.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use link_actions::call::Outcome;
use serde_json::{Value, json};

use crate::host::Host;

/// The folders an agent has here, by collection.
const COLLECTIONS: [&str; 3] = ["home", "instructions", "skills"];

/// The agent another customer has, whose folders `others-folders` names.
const OTHERS: &str = "q2r3s4t5v6w7";

impl Host {
    /// `agent.agent.show`: the agent, with its folders' IDs.
    pub(crate) fn shown(&self, args: &Value) -> anyhow::Result<Outcome<Value>> {
        let id = self.agent_of(args)?;
        let whose = match self.dir.join("others-folders").exists() {
            true => OTHERS,
            false => id.as_str(),
        };
        let mut shown = json!({"id": format!("agent:{id}")});
        for collection in COLLECTIONS {
            shown[collection] = format!("folder:{}", folder_id(collection, whose)).into();
        }
        Ok(Outcome::Completed { output: shown })
    }

    /// `storage.file.list`, `read` or `write`, on the folder `args` names.
    pub(crate) fn file(&self, action: &str, args: &Value) -> anyhow::Result<Outcome<Value>> {
        let Some(folder) = self.folder_of(args)? else {
            return Ok(Outcome::Refused {
                reason: "No such folder".into(),
            });
        };
        let output = match action {
            "storage.file.list" => {
                let mut files = Vec::new();
                walk(&folder, &folder, &mut files)?;
                files.sort_by(|a: &Value, b: &Value| a["path"].as_str().cmp(&b["path"].as_str()));
                json!(files)
            }
            "storage.file.read" => {
                let path = path_of(args)?;
                let Ok(text) = std::fs::read_to_string(folder.join(path)) else {
                    return Ok(Outcome::Refused {
                        reason: "No such file".into(),
                    });
                };
                json!({"path": path, "text": text, "revision": revision(&text)})
            }
            _ => {
                let path = path_of(args)?;
                let text = args["text"].as_str().context("no text")?;
                let at = folder.join(path);
                let now = std::fs::read_to_string(&at).ok().map(|t| revision(&t));
                if now.as_deref() != args["revision"].as_str() {
                    return Ok(Outcome::Refused {
                        reason: "The file changed since that revision".into(),
                    });
                }
                std::fs::create_dir_all(at.parent().context("no folder")?)?;
                std::fs::write(&at, text)?;
                json!({"path": path, "size": text.len(), "revision": revision(text)})
            }
        };
        Ok(Outcome::Completed { output })
    }

    /// The folder `args` names, `folder:<id>`, kept for an agent here;
    /// none for one that isn't.
    fn folder_of(&self, args: &Value) -> anyhow::Result<Option<PathBuf>> {
        let id = args["folder"]
            .as_str()
            .and_then(|f| f.strip_prefix("folder:"))
            .context("the call names no folder")?;
        link_machine::machine::check_id(id)?;
        for collection in COLLECTIONS {
            let Some(rest) = id.strip_prefix(&collection[..1]) else {
                continue;
            };
            for entry in std::fs::read_dir(self.dir.join("agents"))?.flatten() {
                let agent = entry.file_name().to_string_lossy().into_owned();
                if agent.get(1..) == Some(rest) {
                    return Ok(Some(entry.path().join("folders").join(collection)));
                }
            }
        }
        Ok(None)
    }
}

/// Collection `collection`'s folder's ID, of agent `agent`.
fn folder_id(collection: &str, agent: &str) -> String {
    format!("{}{}", &collection[..1], &agent[1..])
}

/// The path `args` names, relative and staying in its folder.
fn path_of(args: &Value) -> anyhow::Result<&str> {
    let path = args["path"].as_str().context("no path")?;
    ensure!(
        !path.starts_with('/') && path.split('/').all(|p| !p.is_empty() && p != ".."),
        "not a path in the folder: {path:?}"
    );
    Ok(path)
}

/// A file's revision: its text's hash.
fn revision(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<Value>) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            walk(root, &path, files)?;
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        files.push(json!({
            "path": path.strip_prefix(root)?.to_string_lossy(),
            "size": text.len(),
            "revision": revision(&text),
            "sha256": link_digest::sha256(text.as_bytes()),
        }));
    }
    Ok(())
}
