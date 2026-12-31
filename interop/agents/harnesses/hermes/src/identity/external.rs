//! The skills folders Hermes reads besides its own (`skills.external_dirs`
//! in its `config.yaml`): one or a list, as Hermes's
//! `get_external_skills_dirs` reads them. Link's own is one of them, and
//! the rest are the person's.

use std::path::{Path, PathBuf};

use link_harness_contract::harness::{self, identity};
use serde_norway::Value;

/// The settings `text`, a `config.yaml`, holds: an error for one that isn't
/// a mapping, which Hermes takes nothing from.
pub(crate) fn settings(text: &str) -> anyhow::Result<Value> {
    match serde_norway::from_str(text)? {
        Value::Null => Ok(Value::Mapping(Default::default())),
        config @ Value::Mapping(_) => Ok(config),
        _ => anyhow::bail!("it isn't settings by name"),
    }
}

/// Whether `named`, as `external_dirs` has it, is a folder Link gave
/// Hermes, in whichever home.
pub(crate) fn is_links(named: &str) -> bool {
    Path::new(named).ends_with(identity::skills_relative())
}

/// Adds folder `dir` to those `config` names, each of the person's as they
/// wrote it. Whether it wasn't there.
pub(super) fn add(config: &mut Value, dir: &str) -> anyhow::Result<bool> {
    let nothing = |value: &Value| match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Sequence(list) => list.is_empty(),
        _ => false,
    };
    let skills = &mut config["skills"];
    if nothing(skills) {
        *skills = Value::Mapping(Default::default());
    }
    anyhow::ensure!(skills.is_mapping(), "its skills aren't settings by name");
    let dirs = &mut skills["external_dirs"];
    if nothing(dirs) {
        *dirs = Value::Sequence(Vec::new());
    } else if dirs.is_string() {
        *dirs = Value::Sequence(vec![dirs.clone()]);
    }
    let Some(dirs) = dirs.as_sequence_mut() else {
        anyhow::bail!("its skills.external_dirs is neither a folder nor a list of them");
    };
    let dir = Value::from(dir);
    let new = !dirs.contains(&dir);
    if new {
        dirs.push(dir);
    }
    Ok(new)
}

/// The person's folders `config` names, each where Hermes in `home` looks
/// for it, but Hermes's own.
pub(super) fn folders(home: &Path, config: &Value) -> anyhow::Result<Vec<PathBuf>> {
    let hermes = home.join(".hermes");
    let named = match &config["skills"]["external_dirs"] {
        Value::Sequence(list) => list.as_slice(),
        one @ Value::String(_) => std::slice::from_ref(one),
        _ => &[],
    };
    let own = resolved(hermes.join("skills"));
    let mut folders = Vec::new();
    for entry in named {
        let text = match entry {
            Value::String(text) => text.clone(),
            other => serde_norway::to_string(other)?,
        };
        let text = text.trim();
        if text.is_empty() || is_links(text) {
            continue;
        }
        let folder = resolved(hermes.join(at_home(home, &expanded(home, text)?)));
        if folder != own && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    Ok(folders)
}

/// `folder` with its links and `..` followed, as Hermes does: as it is
/// where it can't be read, for its reader to name.
fn resolved(folder: PathBuf) -> PathBuf {
    std::fs::canonicalize(&folder).unwrap_or(folder)
}

/// `path` with a leading `~` as home `home`.
fn at_home(home: &Path, path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
    }
}

/// `text` with each `$NAME` and `${NAME}` in it as Hermes's environment has
/// it: its home's, and what its `.env` sets. One neither has stays as it's
/// written, as Hermes leaves it.
fn expanded(home: &Path, text: &str) -> anyhow::Result<String> {
    let (mut done, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('$') {
        done.push_str(&rest[..at]);
        rest = &rest[at..];
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let (name, len) = match rest[1..].strip_prefix('{') {
            Some(braced) => match braced.find('}') {
                Some(end) => (&braced[..end], end + 3),
                None => ("", 1),
            },
            None => {
                let end = rest[1..].find(|c| !word(c)).unwrap_or(rest.len() - 1);
                (&rest[1..=end], end + 1)
            }
        };
        let value = match name {
            "" => None,
            "HOME" => Some(home.display().to_string()),
            "HERMES_HOME" => Some(home.join(".hermes").display().to_string()),
            name => harness::read_env_file(&home.join(".hermes/.env"), name)?,
        };
        done.push_str(value.as_deref().unwrap_or(&rest[..len]));
        rest = &rest[len..];
    }
    Ok(done + rest)
}
