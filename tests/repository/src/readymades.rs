//! Every readymade agent starts blank: its Home holds only headings and
//! empty fields, so the agent never takes an example for its owner's own
//! data. A CSV holds its header and no row; a Markdown file holds no list
//! item, no table row below a header and separator, and no `key: value`
//! line with a value; a TOML file holds only empty strings, zeros, `false`
//! and empty lists. Reference data a skill reads sits beside the skill,
//! and a Home's guides (`readymades.toml`) describe its files. Each
//! readymade agent's tools are the ones `readymades.toml` pins, and each
//! archive folder carries the workspace's license files, unchanged. Each
//! names one of the jobs its folder's `agents.toml` lists and a picture drawn as
//! its `[picture]` says.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// `readymades.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    /// The archives' folder, from the workspace's root.
    pub archives: String,
    /// Each agent's folder in an archive.
    pub agents: String,
    /// The agent's Home, in its folder.
    pub home: String,
    /// A Home's guides, by file name.
    pub guides: Vec<String>,
    /// Each agent's settings folder in an archive.
    pub settings: String,
    /// The workspace's license files, from its root, each copied into
    /// every archive folder.
    pub licenses: Vec<String>,
    /// The file in the archives' folder that lists the jobs an
    /// `archive.toml` may name.
    pub jobs: String,
    /// What a readymade's picture holds.
    pub picture: Picture,
    /// Each readymade agent's tools, by its name.
    pub tools: BTreeMap<String, Tools>,
}

/// What a readymade's picture holds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Picture {
    /// The SVG's view box.
    pub view_box: String,
    /// The only elements it may hold.
    pub elements: Vec<String>,
    /// Its largest size, in bytes.
    pub max_bytes: usize,
}

/// The listing fields of an `archive.toml` this check reads.
#[derive(Debug, Deserialize)]
struct Listing {
    #[serde(default)]
    job: String,
    #[serde(default)]
    needs: Vec<String>,
    picture: Option<String>,
}

/// Every readymade archive under the workspace's `root` whose job isn't
/// one `rules` (a `readymades.toml`) lists, that names no need or no
/// picture, or whose picture isn't drawn as its `[picture]` says: none
/// when each is listed as local.link shows it.
pub fn listing_problems(root: &Path, rules: &Path) -> Vec<String> {
    let rules = match read_rules(rules) {
        Ok(rules) => rules,
        Err(err) => return vec![err],
    };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Jobs {
        jobs: Vec<String>,
        #[serde(default)]
        order: Vec<String>,
    }
    let jobs_file = root.join(&rules.archives).join(&rules.jobs);
    let jobs: Jobs = match std::fs::read_to_string(&jobs_file)
        .map_err(|err| err.to_string())
        .and_then(|text| toml::from_str(&text).map_err(|err| err.to_string()))
    {
        Ok(jobs) => jobs,
        Err(err) => return vec![format!("{} isn't read: {err}", jobs_file.display())],
    };
    let mut found = Vec::new();
    let archives = folders(&root.join(&rules.archives));
    for name in &jobs.order {
        if !archives
            .iter()
            .any(|a| a.file_name().is_some_and(|f| f == name.as_str()))
        {
            found.push(format!(
                "{} orders {name}, which isn't an archive here",
                rules.jobs
            ));
        }
    }
    for archive in archives {
        let manifest = archive.join("archive.toml");
        if !manifest.is_file() {
            continue;
        }
        let name = archive
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let listing: Listing = match std::fs::read_to_string(&manifest)
            .map_err(|err| err.to_string())
            .and_then(|text| toml::from_str(&text).map_err(|err| err.to_string()))
        {
            Ok(listing) => listing,
            Err(err) => {
                found.push(format!("{name}: archive.toml isn't read: {err}"));
                continue;
            }
        };
        if !jobs.jobs.contains(&listing.job) {
            found.push(format!(
                "{name}: its job {:?} isn't one {} lists, {:?}",
                listing.job, rules.jobs, jobs.jobs
            ));
        }
        if listing.needs.is_empty() {
            found.push(format!("{name}: archive.toml names no `needs`"));
        }
        let Some(picture) = listing.picture else {
            found.push(format!("{name}: archive.toml names no `picture`"));
            continue;
        };
        match std::fs::read_to_string(archive.join(&picture)) {
            Ok(svg) => found.extend(
                drawing(&svg, &rules.picture)
                    .into_iter()
                    .map(|problem| format!("{name}: {picture} {problem}")),
            ),
            Err(err) => found.push(format!("{name}: {picture} isn't read: {err}")),
        }
    }
    found
}

/// What in `svg` breaks `rules`: none when it is drawn as they say.
pub fn drawing(svg: &str, rules: &Picture) -> Vec<String> {
    let mut found = Vec::new();
    if svg.len() > rules.max_bytes {
        found.push(format!("is {} bytes, over {}", svg.len(), rules.max_bytes));
    }
    if !svg.contains(&format!("viewBox=\"{}\"", rules.view_box)) {
        found.push(format!("has no viewBox=\"{}\"", rules.view_box));
    }
    let mut rest = svg;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('!') {
            continue;
        }
        let tag: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if !rules.elements.contains(&tag) {
            found.push(format!(
                "holds a <{tag}>, where a picture holds only {:?}",
                rules.elements
            ));
        }
    }
    let closed = svg.trim_end().ends_with("</svg>");
    if !svg.trim_start().starts_with("<svg") || !closed {
        found.push("isn't one <svg> element".into());
    }
    found
}

/// A readymade agent's tools, as its archive holds them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    /// Those its spec turns on (`[behavior.tool.<name>] enabled = true`).
    pub enabled: Vec<String>,
    /// The programs its sandbox file allows (`[commands] allow`).
    pub commands: Vec<String>,
    /// The tools its sandbox file names (`[tools] names`).
    pub named: Vec<String>,
    /// Whether its spec selects a memory engine (`memory = "<engine>"`),
    /// which searches its files and its past conversations, a teammate's
    /// among them.
    #[serde(default)]
    pub memory: bool,
}

/// `rules` (a `readymades.toml`), read.
fn read_rules(rules: &Path) -> Result<Rules, String> {
    std::fs::read_to_string(rules)
        .map_err(|err| err.to_string())
        .and_then(|text| toml::from_str(&text).map_err(|err| err.to_string()))
        .map_err(|err| format!("{} isn't read: {err}", rules.display()))
}

/// Every readymade agent under the workspace's `root` whose tools aren't
/// the ones `rules` (a `readymades.toml`) pins, and every pinned agent
/// that isn't there: none when each holds what it says.
pub fn tool_problems(root: &Path, rules: &Path) -> Vec<String> {
    let rules = match read_rules(rules) {
        Ok(rules) => rules,
        Err(err) => return vec![err],
    };
    let archives = root.join(&rules.archives);
    let mut found = Vec::new();
    let mut seen = Vec::new();
    for archive in folders(&archives) {
        if !archive.join("archive.toml").is_file() {
            continue;
        }
        for folder in folders(&archive.join(&rules.settings)) {
            let name = folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let Some(pinned) = rules.tools.get(&name) else {
                found.push(format!(
                    "{name}: its tools aren't pinned in readymades.toml"
                ));
                continue;
            };
            seen.push(name.clone());
            match shipped(&folder) {
                Ok(tools) => {
                    for (what, ships, says) in [
                        ("its spec turns on", &tools.enabled, &pinned.enabled),
                        ("its sandbox file allows", &tools.commands, &pinned.commands),
                        ("its sandbox file names", &tools.named, &pinned.named),
                    ] {
                        let mut says = says.clone();
                        says.sort();
                        if *ships != says {
                            found.push(format!(
                                "{name}: {what} {ships:?}, where readymades.toml pins {says:?}"
                            ));
                        }
                    }
                    if tools.memory != pinned.memory {
                        found.push(format!(
                            "{name}: its spec's memory is {}, where readymades.toml pins {}",
                            tools.memory, pinned.memory
                        ));
                    }
                }
                Err(err) => found.push(format!("{name}: {err}")),
            }
        }
    }
    for name in rules.tools.keys().filter(|name| !seen.contains(name)) {
        found.push(format!(
            "{name}: pinned in readymades.toml, and no readymade has it"
        ));
    }
    found
}

/// Every readymade archive folder under the workspace's `root` that
/// lacks one of the license files `rules` (a `readymades.toml`) names, or
/// holds one that isn't the workspace's own: none when each carries them.
pub fn license_problems(root: &Path, rules: &Path) -> Vec<String> {
    let rules = match read_rules(rules) {
        Ok(rules) => rules,
        Err(err) => return vec![err],
    };
    let mut found = Vec::new();
    for license in &rules.licenses {
        let Ok(own) = std::fs::read(root.join(license)) else {
            found.push(format!("{license} isn't at the workspace's root"));
            continue;
        };
        for archive in folders(&root.join(&rules.archives)) {
            if !archive.join("archive.toml").is_file() {
                continue;
            }
            let copy = archive.join(license);
            match std::fs::read(&copy) {
                Ok(bytes) if bytes == own => {}
                Ok(_) => found.push(format!(
                    "{} isn't the workspace's {license}: copy it again",
                    copy.display()
                )),
                Err(_) => found.push(format!(
                    "{} is missing: copy the workspace's {license} there",
                    copy.display()
                )),
            }
        }
    }
    found
}

/// The tools the agent whose settings are in `folder` comes with, each
/// list sorted.
fn shipped(folder: &Path) -> Result<Tools, String> {
    let read = |file: &str| -> Result<toml::Table, String> {
        let path = folder.join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|err| format!("{file}: {err}")),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(toml::Table::new()),
            Err(err) => Err(format!("{file}: {err}")),
        }
    };
    let spec = read("agent.toml")?;
    let sandbox = read("sandbox.toml")?;
    let mut enabled: Vec<String> = spec
        .get("behavior")
        .and_then(|b| b.get("tool"))
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
        .filter(|(_, tool)| tool.get("enabled").and_then(toml::Value::as_bool) == Some(true))
        .map(|(name, _)| name.clone())
        .collect();
    enabled.sort();
    let strings = |table: &str, key: &str| -> Vec<String> {
        let mut found: Vec<String> = sandbox
            .get(table)
            .and_then(|t| t.get(key))
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        found.sort();
        found
    };
    Ok(Tools {
        enabled,
        commands: strings("commands", "allow"),
        named: strings("tools", "names"),
        memory: spec.contains_key("memory"),
    })
}

/// Every Home file under the workspace's `root` that holds an entry, by
/// the rules in `rules` (a `readymades.toml`): none when each is blank.
pub fn problems(root: &Path, rules: &Path) -> Vec<String> {
    let rules = match read_rules(rules) {
        Ok(rules) => rules,
        Err(err) => return vec![err],
    };
    let archives = root.join(&rules.archives);
    let mut found = Vec::new();
    let mut homes = 0;
    for archive in folders(&archives) {
        if !archive.join("archive.toml").is_file() {
            continue;
        }
        for agent in folders(&archive.join(&rules.agents)) {
            let home = agent.join(&rules.home);
            if !home.is_dir() {
                continue;
            }
            homes += 1;
            let mut files = Vec::new();
            walk(&home, &mut files);
            for file in files {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                if rules.guides.iter().any(|guide| *guide == name) {
                    continue;
                }
                let shown = file.strip_prefix(&archives).unwrap_or(&file).display();
                match std::fs::read_to_string(&file) {
                    Ok(text) => found.extend(
                        entries(&name, &text)
                            .into_iter()
                            .map(|problem| format!("{shown}:{problem}")),
                    ),
                    Err(err) => found.push(format!("{shown}: isn't read: {err}")),
                }
            }
        }
    }
    if homes == 0 {
        found.push(format!("{}: no readymade Home found", archives.display()));
    }
    found
}

/// The entries in `text`, a Home file named `name`, each as
/// `<line>: <what>`, or `: <what>` for the whole file: none when it is
/// blank.
pub fn entries(name: &str, text: &str) -> Vec<String> {
    match Path::new(name).extension().and_then(|e| e.to_str()) {
        Some("csv") => csv(text),
        Some("md") => markdown(text),
        Some("toml") => toml_values(text),
        _ => vec![": a Home file is Markdown, CSV or TOML, which this check reads".into()],
    }
}

/// Every row below a CSV's header.
fn csv(text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .skip(1)
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(n, _)| format!("{}: a row, where a Home holds only the header", n + 1))
        .collect()
}

/// Every list item, table row and filled `key: value` line.
fn markdown(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    // Table lines seen in a row: the header, then its separator.
    let mut table = 0;
    for (n, line) in text.lines().enumerate() {
        let line = without_comments(line);
        let line = line.trim();
        let at = n + 1;
        if line.starts_with('|') {
            table += 1;
            if table > 2 {
                found.push(format!(
                    "{at}: a table row, where a Home holds only its header"
                ));
            }
            continue;
        }
        table = 0;
        if is_list_item(line) {
            found.push(format!(
                "{at}: a list item, where a Home holds only headings"
            ));
        } else if let Some(key) = filled_key(line) {
            found.push(format!(
                "{at}: `{key}` is filled, where a Home's fields are empty"
            ));
        }
    }
    found
}

/// `line` with its HTML comments taken out.
fn without_comments(line: &str) -> String {
    let mut rest = line;
    let mut kept = String::new();
    while let Some(start) = rest.find("<!--") {
        kept.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return kept,
        }
    }
    kept.push_str(rest);
    kept
}

fn is_list_item(line: &str) -> bool {
    if ["- ", "* ", "+ "].iter().any(|mark| line.starts_with(mark)) {
        return true;
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && (line[digits..].starts_with(". ") || line[digits..].starts_with(") "))
}

/// The key of a `key: value` line with a value: a key is lowercase
/// letters, digits and underscores, starting with a letter.
fn filled_key(line: &str) -> Option<&str> {
    let (key, value) = line.split_once(':')?;
    let is_key = key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    (is_key && !value.trim().is_empty()).then_some(key)
}

/// Every TOML value that isn't empty, by its key path.
fn toml_values(text: &str) -> Vec<String> {
    let table: toml::Table = match toml::from_str(text) {
        Ok(table) => table,
        Err(err) => return vec![format!(": isn't TOML: {err}")],
    };
    let mut found = Vec::new();
    filled(&toml::Value::Table(table), "", &mut found);
    found
}

fn filled(value: &toml::Value, path: &str, found: &mut Vec<String>) {
    let empty = match value {
        toml::Value::Table(table) => {
            for (key, value) in table {
                let path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                filled(value, &path, found);
            }
            return;
        }
        toml::Value::String(text) => text.is_empty(),
        toml::Value::Integer(number) => *number == 0,
        toml::Value::Float(number) => *number == 0.0,
        toml::Value::Boolean(on) => !on,
        toml::Value::Array(items) => items.is_empty(),
        toml::Value::Datetime(_) => false,
    };
    if !empty {
        found.push(format!(
            " `{path}` is filled, where a Home's fields are empty"
        ));
    }
}

fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    for path in folders(dir) {
        walk(&path, found);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    found.extend(files);
}
