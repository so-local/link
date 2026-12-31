//! `dsh`'s own settings: a patch list in each profile
//! (`profiles/<name>/cordis.patch.yml`) and one for every profile
//! (`cordis.patch.yml`). Link reads what a person set there, so it
//! reaches the profile Link runs, and writes rows of its own only
//! between its two marks, which it takes out again.

use link_harness_contract::harness::home_files;
use link_harness_contract::harness::traces::Sent;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde_json::{Map, Value, json};

/// The patch file's name, in a profile's folder and in `dsh`'s home.
const FILE: &str = "cordis.patch.yml";

/// The profile Link runs (`dsh --profile acp`).
const RUN: &str = "acp";

/// The profiles `dsh` ships that reach its store of keys and hold chats.
const SHIPPED: [&str; 2] = ["web", RUN];

/// The profile whose one-shot jobs take keys from their environment, not
/// from the store, so it keeps the model it had.
const ONE_SHOT: &str = "headless";

const BEGIN: &str = "# Local Link wrote these rows: the model the agent ran on";
const END: &str = "# End of Local Link's rows";

const CLIENT: &str = "@deepseek-ai/dsh-mcp-client";
const MANAGED: &str = "@deepseek-ai/dsh-mcp-manager/server";

/// The fields of an MCP server `dsh`'s client takes.
const SERVER: [&str; 9] = [
    "serverName",
    "transport",
    "command",
    "args",
    "env",
    "cwd",
    "url",
    "headers",
    "toolCallTimeoutMs",
];

/// The patch over every profile of `dsh`'s home `dsh`.
pub(super) fn home_patch(dsh: &Path) -> PathBuf {
    dsh.join(FILE)
}

fn profile_patch(dsh: &Path, profile: &str) -> PathBuf {
    dsh.join("profiles").join(profile).join(FILE)
}

/// The names of the profiles in `dsh`'s home, in order.
fn profiles(dsh: &Path) -> anyhow::Result<Vec<String>> {
    let folder = dsh.join("profiles");
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).with_context(|| format!("reading {}", folder.display())),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && let Ok(name) = entry.file_name().into_string()
            && name != "node_modules"
        {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// The text of patch file `path` in `dsh`'s home, never through a link
/// out of it, nor waiting on a pipe there.
fn text(dsh: &Path, path: &Path) -> anyhow::Result<Option<String>> {
    home_files::read_text_in(dsh, path).with_context(|| format!("reading {}", path.display()))
}

/// YAML as JSON, a `!!js` expression as `dsh`'s loader holds one.
fn plain(value: serde_norway::Value) -> anyhow::Result<Value> {
    use serde_norway::Value as Yaml;
    Ok(match value {
        Yaml::Tagged(tagged) => json!({"__jsExpr": plain(tagged.value)?}),
        Yaml::Sequence(items) => Value::Array(
            items
                .into_iter()
                .map(plain)
                .collect::<anyhow::Result<_>>()?,
        ),
        Yaml::Mapping(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| {
                    let key = key.as_str().context("a key that isn't text")?.to_string();
                    Ok((key, plain(value)?))
                })
                .collect::<anyhow::Result<Map<_, _>>>()?,
        ),
        other => serde_json::to_value(other)?,
    })
}

/// The rows of patch list `text`; none when it holds none.
fn parse(text: &str, path: &Path) -> anyhow::Result<Vec<Value>> {
    let read = || -> anyhow::Result<Vec<Value>> {
        // The reader drops a `!!` tag, and `!!js` is `dsh`'s expression.
        let text = text.replace(" !!js ", " !js ");
        Ok(match plain(serde_norway::from_str(&text)?)? {
            Value::Null => Vec::new(),
            Value::Array(rows) => rows,
            _ => anyhow::bail!("not a list of patches"),
        })
    };
    read().with_context(|| format!("reading {}", path.display()))
}

fn rows(dsh: &Path, path: &Path) -> anyhow::Result<Vec<Value>> {
    text(dsh, path)?.map_or_else(|| Ok(Vec::new()), |text| parse(&text, path))
}

/// The rows of patch file `path`. One of a profile Link doesn't run that
/// can't be read is said and left out: the agent still starts.
fn seen(dsh: &Path, path: &Path, run: bool) -> anyhow::Result<Vec<Value>> {
    match rows(dsh, path) {
        Err(err) if !run => {
            left_out(&err);
            Ok(Vec::new())
        }
        read => read,
    }
}

/// Says a profile's settings were left out, and why.
fn left_out(err: &anyhow::Error) {
    link_format::aside(link_format::Note(link_format::sentence!(
        "A dsh profile's settings were left out ({}).",
        link_format::Foreign::new(&format!("{err:#}"))
    )));
}

/// `text` without the rows between Link's marks: none where an opening
/// one has no closing one, as whose the rows after it are isn't known.
fn unmarked(text: &str) -> Option<String> {
    let mut inside = false;
    let mut kept = String::new();
    for line in text.split_inclusive('\n') {
        match (line.trim_end(), inside) {
            (BEGIN, true) => return None,
            (BEGIN, false) => inside = true,
            (END, true) => inside = false,
            // What stands for no rows, written where Link's were the only ones.
            ("[] # no rows", _) | (_, true) => {}
            (_, false) => kept.push_str(line),
        }
    }
    (!inside).then_some(kept)
}

/// Link's rows of patch file `path` replaced with `rows`, the rest as
/// its owner wrote it. A file Link's closing mark is gone from is said and
/// left as it is.
fn mark(dsh: &Path, path: &Path, rows: &[Value]) -> anyhow::Result<()> {
    let old = text(dsh, path)?;
    if old.is_none() && rows.is_empty() {
        return Ok(());
    }
    let had = old.unwrap_or_default();
    let Some(mut kept) = unmarked(&had) else {
        link_format::aside(link_format::Note(link_format::sentence!(
            "Local Link left {} as it is: the line that ends the rows Local Link wrote there is gone.",
            link_format::Path::new(path)
        )));
        return Ok(());
    };
    if rows.is_empty() && kept == had {
        return Ok(());
    }
    let theirs = parse(&kept, path)?;
    if !rows.is_empty() {
        // A list written `[...]` takes no item after it: written again, one
        // a line, its comments kept.
        let flow = kept
            .lines()
            .map(str::trim_start)
            .find(|line| !line.is_empty() && !line.starts_with('#'))
            .is_some_and(|line| line.starts_with('['));
        if flow {
            kept = kept
                .lines()
                .filter(|line| line.trim_start().starts_with('#'))
                .map(|line| format!("{line}\n"))
                .collect();
            for row in &theirs {
                kept += &format!("- {}\n", serde_json::to_string(row)?);
            }
        }
        if !kept.is_empty() && !kept.ends_with('\n') {
            kept.push('\n');
        }
        kept += &format!("{BEGIN}\n");
        for row in rows {
            kept += &format!("- {}\n", serde_json::to_string(row)?);
        }
        kept += &format!("{END}\n");
    } else if theirs.is_empty() {
        kept += "[] # no rows\n";
    }
    home_files::write_in(dsh, path, kept.as_bytes())
        .with_context(|| format!("writing {}", path.display()))
}

/// Where `dsh`'s settings send keys, and each patch file that can't be
/// read.
pub(super) fn sent(dsh: &Path) -> anyhow::Result<(Vec<Sent>, Vec<PathBuf>)> {
    let mut files = vec![home_patch(dsh)];
    files.extend(profiles(dsh)?.iter().map(|name| profile_patch(dsh, name)));
    let mut sent = Vec::new();
    let mut unread = Vec::new();
    for file in files {
        match rows(dsh, &file) {
            Ok(rows) => {
                for row in rows {
                    link_harness_contract::harness::key_names::pairs(&row, &mut sent);
                }
            }
            Err(err) => {
                link_format::aside_failed("read where a dsh profile sends keys", &err);
                unread.push(file);
            }
        }
    }
    Ok((sent, unread))
}

/// Each patch file `dsh` couldn't run by, as it can't be read (every
/// profile's, and the one of the profile Link runs), set aside in home
/// `home`, which is leaving Link.
pub(super) fn set_aside_unread(home: &Path) -> anyhow::Result<()> {
    let dsh = &home.join(".dsh");
    for path in [home_patch(dsh), profile_patch(dsh, RUN)] {
        home_files::set_aside_unread(home, &path, |text| parse(text, &path))?;
    }
    Ok(())
}

/// Every row Link wrote into `dsh`'s settings, taken out. A profile Link
/// doesn't run that can't be read is said and left as it is.
pub(super) fn unwrite(dsh: &Path) -> anyhow::Result<()> {
    mark(dsh, &home_patch(dsh), &[])?;
    for name in profiles(dsh)? {
        match mark(dsh, &profile_patch(dsh, &name), &[]) {
            Err(err) if name != RUN => left_out(&err),
            marked => marked?,
        }
    }
    Ok(())
}

/// The row of a provider of its own, `link`, beside a person's.
pub(super) fn provider_row(mut config: Value) -> Value {
    config["provider"] = "link".into();
    json!({"insert": [{
        "id": "llm-pi-ai-link",
        "name": "@deepseek-ai/dsh-llm-pi-ai/provider",
        "config": config,
    }]})
}

/// The rows of `rows` a patch inserts, groups' own included.
fn inserted(rows: &[Value]) -> impl Iterator<Item = &Value> {
    rows.iter()
        .flat_map(|row| row["insert"].as_array().into_iter().flatten())
}

/// Server `config` as `dsh`'s client takes it: what's set of its fields.
fn server(config: &Value) -> Option<Value> {
    let empty = |v: &Value| match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    let fields: Map<String, Value> = SERVER
        .iter()
        .filter(|key| !empty(&config[**key]))
        .map(|key| (key.to_string(), config[*key].clone()))
        .collect();
    fields
        .contains_key("serverName")
        .then_some(Value::Object(fields))
}

/// An MCP client row for each server a person set up that the profile
/// Link runs wouldn't load: another profile's, and any of `dsh`'s server
/// manager, which that profile has none of.
pub(super) fn mcp_rows(dsh: &Path) -> anyhow::Result<Vec<Value>> {
    let run = profile_patch(dsh, RUN);
    let loaded = [run.clone(), home_patch(dsh)];
    let mut all = vec![run, home_patch(dsh)];
    all.extend(
        profiles(dsh)?
            .iter()
            .filter(|name| *name != RUN)
            .map(|name| profile_patch(dsh, name)),
    );
    let mut names = std::collections::BTreeSet::new();
    let mut servers = Vec::new();
    for path in all {
        let rows = seen(dsh, &path, loaded.contains(&path))?;
        let off: Vec<&str> = rows
            .iter()
            .filter(|row| row["disabled"] == true)
            .filter_map(|row| row["id"].as_str())
            .collect();
        let managed = rows
            .iter()
            .filter(|row| row["id"] == "mcp-manager")
            .flat_map(|row| row["config"]["servers"].as_object().into_iter().flatten())
            .filter(|(_, config)| config["enabled"] != false)
            .map(|(name, config)| {
                let mut config = config.clone();
                config["serverName"] = name.as_str().into();
                (false, config)
            });
        let rowed = inserted(&rows)
            .filter(|row| row["disabled"] != true)
            .filter(|row| row["id"].as_str().is_none_or(|id| !off.contains(&id)))
            .filter_map(|row| match row["name"].as_str() {
                Some(CLIENT) => Some((loaded.contains(&path), row["config"].clone())),
                Some(MANAGED) => Some((false, row["config"].clone())),
                _ => None,
            });
        for (there, config) in managed.chain(rowed) {
            let Some(config) = server(&config) else {
                continue;
            };
            let name = config["serverName"].to_string();
            if names.insert(name) && !there {
                servers.push(config);
            }
        }
    }
    Ok(servers
        .into_iter()
        .enumerate()
        .map(|(at, config)| {
            json!({"insert": [{"id": format!("link-mcp-{at}"), "name": CLIENT, "config": config}]})
        })
        .collect())
}

/// The config of `dsh`'s skill folders: what a person set for the profile
/// Link runs, their folders from every profile, then `ours`.
pub(super) fn skills_config(dsh: &Path, ours: &Path) -> anyhow::Result<Value> {
    let mut config = Map::new();
    let mut dirs: Vec<Value> = Vec::new();
    let mut paths: Vec<PathBuf> = profiles(dsh)?
        .iter()
        .filter(|name| *name != RUN)
        .map(|name| profile_patch(dsh, name))
        .collect();
    // Last, so what's set for every profile and for this one wins.
    paths.extend([profile_patch(dsh, RUN), home_patch(dsh)]);
    for path in paths {
        let own = path == profile_patch(dsh, RUN) || path == home_patch(dsh);
        for row in seen(dsh, &path, own)? {
            if row["id"] != "skill-filesystem" {
                continue;
            }
            for (key, value) in row["config"].as_object().into_iter().flatten() {
                if key == "customSkillDirs" {
                    dirs.extend(value.as_array().into_iter().flatten().cloned());
                } else if own {
                    config.insert(key.clone(), value.clone());
                }
            }
        }
    }
    let ours = json!(ours);
    dirs.retain(|dir| *dir != ours);
    let mut seen = Vec::new();
    dirs.retain(|dir| {
        let new = !seen.contains(dir);
        seen.push(dir.clone());
        new
    });
    dirs.push(ours);
    config.insert("customSkillDirs".into(), Value::Array(dirs));
    Ok(Value::Object(config))
}

/// The provider the last of `rows` naming a model selects.
fn selected(rows: &[Value], profile: Option<&str>) -> Option<String> {
    rows.iter()
        .filter(|row| {
            row["id"] == "agent-default-model" || (profile == Some(RUN) && row["id"] == RUN)
        })
        .filter_map(|row| row["config"]["provider"].as_str())
        .next_back()
        .map(str::to_string)
}

/// Writes `dsh`'s home `dsh` to reach `provider` (the row of `link`) from
/// every profile, so the chats held with it go on, and to select its
/// `model` wherever a profile selects none it can still reach: `keys` are
/// the names the store holds.
pub(super) fn keep_model(
    dsh: &Path,
    provider: Value,
    model: &str,
    keys: &[String],
) -> anyhow::Result<()> {
    unwrite(dsh)?;
    let home = rows(dsh, &home_patch(dsh))?;
    let mut names = profiles(dsh)?;
    names.extend(SHIPPED.iter().map(|name| name.to_string()));
    names.sort();
    names.dedup();
    let mut every = home.clone();
    let mut read = Vec::new();
    for name in &names {
        match rows(dsh, &profile_patch(dsh, name)) {
            // Said and left as it is, as `unwrite` leaves it.
            Err(err) if name != RUN => left_out(&err),
            mine => {
                let mine = mine?;
                every.extend(mine.iter().cloned());
                read.push((name, mine));
            }
        }
    }
    // The key a provider of theirs is reached with, if it names one.
    let reached = |selected: &str| {
        let key = match selected {
            "deepseek-official" => Some("DEEPSEEK_API_KEY"),
            _ => every
                .iter()
                .find_map(|row| row["config"]["providers"][selected]["apiKeyEnv"].as_str()),
        };
        key.is_none_or(|key| keys.iter().any(|held| held == key))
    };
    let choice = json!({"provider": "link", "model": model});
    let default = json!({"id": "agent-default-model", "config": choice});
    let shared = selected(&home, None);
    for (name, mine) in read.iter().filter(|(name, _)| *name != ONE_SHOT) {
        let theirs = shared.clone().or_else(|| selected(mine, Some(name)));
        if theirs.is_some_and(|theirs| reached(&theirs)) {
            continue;
        }
        let mut written = vec![default.clone()];
        if *name == RUN {
            written.push(json!({"id": RUN, "config": choice}));
        }
        mark(dsh, &profile_patch(dsh, name), &written)?;
    }
    let mut written = vec![provider];
    // Theirs for every profile wins over a profile's own.
    if shared.is_some_and(|shared| !reached(&shared)) {
        written.push(default);
    }
    mark(dsh, &home_patch(dsh), &written)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With Link's closing line gone, nothing after its opening one is
    /// taken for Link's and dropped.
    #[test]
    fn rows_with_no_end_are_kept() {
        let whole = format!("- a\n{BEGIN}\n- ours\n{END}\n- theirs\n");
        assert_eq!(unmarked(&whole).as_deref(), Some("- a\n- theirs\n"));
        let open = format!("- a\n{BEGIN}\n- ours\n- theirs\n");
        assert_eq!(unmarked(&open), None);
        let twice = format!("{open}{BEGIN}\n- ours\n{END}\n");
        assert_eq!(unmarked(&twice), None);
    }

    /// Written again and again, a file whose closing line is gone stays as
    /// its owner has it.
    #[test]
    fn a_file_with_no_closing_line_is_never_written() {
        let home = link_test_kit::TempDir::new("deepseek-open-marks");
        let path = home_patch(&home);
        let open = format!("- {{id: a}}\n{BEGIN}\n- {{id: ours}}\n- {{id: theirs}}\n");
        std::fs::write(&path, &open).unwrap();
        for _ in 0..2 {
            mark(&home, &path, &[json!({"id": "new"})]).unwrap();
            mark(&home, &path, &[]).unwrap();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), open);
    }

    /// A profile Link doesn't run that can't be read stops neither way:
    /// its file stays, and every other is written.
    #[test]
    fn a_profile_that_cant_be_read_is_left_as_it_is() {
        for unread in [&b"- [unclosed\n"[..], b"- {id: \xff}\n"] {
            let home = link_test_kit::TempDir::new("deepseek-unread");
            let web = profile_patch(&home, "web");
            std::fs::create_dir_all(web.parent().unwrap()).unwrap();
            std::fs::write(&web, unread).unwrap();
            keep_model(&home, provider_row(json!({})), "small", &[]).unwrap();
            unwrite(&home).unwrap();
            assert_eq!(std::fs::read(&web).unwrap(), unread);
            assert!(profile_patch(&home, RUN).is_file());
        }
    }

    /// A `profiles` that's a link leads out of `dsh`'s home: nothing is
    /// written there.
    #[test]
    fn profiles_behind_a_link_are_never_written() {
        let home = link_test_kit::TempDir::new("deepseek-linked-profiles");
        let (dsh, elsewhere) = (home.join("dsh"), home.join("elsewhere"));
        std::fs::create_dir_all(&dsh).unwrap();
        std::fs::create_dir_all(elsewhere.join("web")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dsh.join("profiles")).unwrap();
        assert!(keep_model(&dsh, provider_row(json!({})), "deepseek-chat", &[]).is_err());
        assert!(!elsewhere.join("web").join(FILE).exists());
        assert!(!elsewhere.join("acp").exists());
    }
}
