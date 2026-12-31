//! A tool's server runs outside every sandbox, as you, so nothing it runs
//! may be where an agent writes: its program, a script its arguments name,
//! a folder it loads modules from, or a link on the way to one. Checked as
//! it's added and as it starts, since a folder can be granted afterwards.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;
use link_secretive::Secret;

/// Where Link keeps its copy of a script of tool `name`'s, in `dir`, Link's
/// sandbox settings, which no sandbox writes.
pub fn copies(dir: &Path, name: &str) -> PathBuf {
    dir.join("tool-copies").join(name)
}

/// The variables whose folders a program loads code from.
const LOADS: &[&str] = &[
    "PYTHONPATH",
    "PYTHONHOME",
    "NODE_PATH",
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
];

/// What of a tool's command an agent could change.
pub struct Written {
    /// As the command or its environment names it.
    pub named: PathBuf,
    /// The argument naming it, the program's being 0; none for a variable's.
    pub argument: Option<usize>,
    /// The folder an agent writes that it lies in or leads through.
    pub folder: PathBuf,
}

/// The first thing, outside the folders `accepted`, that a tool running `argv` with `env` would run that an agent
/// could change. Unreadable settings are an error: nothing runs unsure.
pub fn written(
    argv: &[String],
    env: &BTreeMap<String, Secret>,
    accepted: &[PathBuf],
) -> anyhow::Result<Option<Written>> {
    // Yours, never the one the tool is told (`--env HOME=`).
    let mut folders = folders(&link_files::try_home_dir()?)?;
    folders.retain(|folder| !accepted.contains(folder));
    written_in(argv, env, &folders)
}

/// Whether `tool` runs or names something in `folder`, one you never
/// accepted for it.
pub fn runs_in(tool: &super::Tool, folder: &Path) -> anyhow::Result<bool> {
    let folder = link_sandbox_confine::resolve(folder);
    Ok(!tool.accepted.contains(&folder) && written_in(&tool.argv, &tool.env, &[folder])?.is_some())
}

/// [`written`], of what's written in `folders`.
fn written_in(
    argv: &[String],
    env: &BTreeMap<String, Secret>,
    folders: &[PathBuf],
) -> anyhow::Result<Option<Written>> {
    let Some(program) = argv.first() else {
        return Ok(None);
    };
    // The program: found on PATH as it's run, each folder looked in first.
    let mut looked: Vec<(PathBuf, Option<usize>)> = Vec::new();
    if program.contains('/') {
        looked.push((program.into(), Some(0)));
    } else if let Some(path) = env.get("PATH") {
        for folder in std::env::split_paths(path.expose()) {
            let at = folder.join(program);
            looked.push((at.clone(), Some(0)));
            if at.exists() {
                break;
            }
        }
    }
    // Link's own programs read what their arguments name and run none of it.
    let ours = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == "lnk" || name.starts_with("lnk-"));
    if !ours {
        for (i, argument) in argv.iter().enumerate().skip(1) {
            let value = match argument.split_once('=') {
                Some((flag, value)) if flag.starts_with('-') => value,
                _ => argument,
            };
            if value.starts_with('/') {
                looked.push((value.into(), Some(i)));
            } else if value.contains('/') && !value.contains("://") {
                // The server runs in `/`.
                looked.push((Path::new("/").join(value), Some(i)));
            }
        }
        for name in LOADS {
            if let Some(value) = env.get(*name) {
                looked.extend(std::env::split_paths(value.expose()).map(|path| (path, None)));
            }
        }
    }
    for (named, argument) in looked {
        // Where it leads, every link and folder on the way among it. One not
        // there yet is where it would be made.
        let way = link_sandbox_confine::way(&named)
            .with_context(|| format!("where {} leads can't be told", named.display()))?;
        let places = way.links.iter().chain(&way.passed).chain([&way.end]);
        for place in places {
            if let Some(folder) = folders.iter().find(|folder| place.starts_with(folder)) {
                return Ok(Some(Written {
                    named,
                    argument,
                    folder: folder.clone(),
                }));
            }
        }
    }
    // A folder an agent writes named inside one: `sh -c`, `-I/…`,
    // `NODE_OPTIONS`. After the paths, which a copy can stand in for.
    if !ours {
        let arguments = argv.iter().enumerate().skip(1);
        let arguments = arguments.map(|(i, value)| (value.as_str(), Some(i)));
        let variables = env
            .iter()
            .filter(|(name, _)| !["HOME", "PATH"].contains(&name.as_str()))
            .map(|(_, value)| (value.expose().as_str(), None::<usize>));
        for (text, argument) in arguments.chain(variables) {
            if let Some(folder) = folders.iter().find(|folder| names(text, folder)) {
                return Ok(Some(Written {
                    named: folder.clone(),
                    argument,
                    folder: folder.clone(),
                }));
            }
        }
    }
    Ok(None)
}

/// Whether `text` names `folder` or a path in it, anywhere.
fn names(text: &str, folder: &Path) -> bool {
    let folder = folder.to_string_lossy();
    text.match_indices(folder.as_ref()).any(|(at, _)| {
        let after = text[at + folder.len()..].chars().next();
        after.is_none_or(|c| !(c.is_alphanumeric() || "-_.".contains(c)))
    })
}

/// One line, as it starts, for what an agent could change that you never
/// said yes to. It starts all the same: what you added keeps running.
pub(super) fn warn(tool: &super::Tool) {
    let said = match written(&tool.argv, &tool.env, &tool.accepted) {
        Ok(None) => return,
        Ok(Some(found)) => format!(
            "tool {name} runs what an agent writes in {}: lnk sandbox tool remove {name} ends it",
            found.folder.display(),
            name = tool.name
        ),
        Err(err) => format!(
            "whether an agent writes what tool {} runs can't be told: {err:#}",
            tool.name
        ),
    };
    link_sandbox_route::bridge::note(&said);
}

/// Every folder an agent or a team on this machine writes, under `home`.
fn folders(home: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let link = home.join("Link");
    let mut folders = vec![
        link.join("Agents"),
        link.join("Teams"),
        home.join(".lnk/data/agents"),
    ];
    let safe = link.join("Safe");
    for settings in [safe.join("Agents"), safe.join("Teams")] {
        for file in settings_files(&settings)? {
            let text = std::fs::read_to_string(&file)
                .with_context(|| format!("reading {}", file.display()))?;
            let value: toml::Table =
                toml::from_str(&text).with_context(|| format!("reading {}", file.display()))?;
            granted(&value, home, &mut folders);
        }
    }
    Ok(folders
        .iter()
        .map(|folder| link_sandbox_confine::resolve(folder))
        .collect())
}

/// Each `.toml` in `folder` and the folders in it.
fn settings_files(folder: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let reading = || format!("reading {}", folder.display());
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).with_context(reading),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.with_context(reading)?.path();
        if path.is_dir() {
            files.extend(settings_files(&path)?);
        } else if path.extension().is_some_and(|ext| ext == "toml") {
            files.push(path);
        }
    }
    Ok(files)
}

/// The folders `settings` names as written, at any depth: a files folder
/// (`files = "…"`) and what a `[files]` table writes. A path from the
/// agent's own folders is under them, which are all taken already.
fn granted(settings: &toml::Table, home: &Path, folders: &mut Vec<PathBuf>) {
    let path = |text: &str| match text.strip_prefix("~") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(text)).filter(|path| path.is_absolute()),
    };
    for (key, value) in settings {
        match value {
            toml::Value::String(text) if key == "files" => folders.extend(path(text)),
            toml::Value::Table(table) => {
                if key == "files" {
                    for written in ["write", "write_dot_files"] {
                        let listed = table.get(written).and_then(toml::Value::as_array);
                        let listed = listed.into_iter().flatten();
                        folders.extend(listed.filter_map(toml::Value::as_str).filter_map(path));
                    }
                }
                granted(table, home, folders);
            }
            _ => {}
        }
    }
}
