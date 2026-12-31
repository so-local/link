//! Every lock file matches the manifests it locks, so a build never
//! rewrites it and what's installed is what's declared. A Cargo
//! workspace's `Cargo.lock` is asked of Cargo itself, offline and locked
//! (`locks.toml` says how). An npm `package-lock.json` is read whole, with
//! no network: every package it holds is reachable from the root or a
//! workspace, every package a record requires is in it, and each
//! workspace's record says what its `package.json` declares.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use link_test_kit::deadline::Deadline;

/// `locks.toml`: how the check asks Cargo, and what an npm record's
/// requiring fields are.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locks {
    /// Cargo's arguments that resolve from the lock alone and refuse to
    /// write it.
    pub cargo: Vec<String>,
    /// What Cargo says when the lock would change.
    pub stale: String,
    /// What Cargo says when a locked crate isn't downloaded here.
    pub offline: Vec<String>,
    /// How long one workspace's question may take, before scaling.
    pub seconds: u64,
    /// The fields that name what a package requires.
    pub requires: Vec<String>,
}

impl Locks {
    /// The check's own `locks.toml`.
    pub fn read() -> Locks {
        toml::from_str(include_str!("../locks.toml")).expect("locks.toml")
    }
}

/// What Cargo answered about one workspace's lock.
#[derive(Debug, PartialEq, Eq)]
pub enum Cargo {
    /// The lock matches the manifests.
    Fresh,
    /// The lock doesn't match: Cargo would rewrite it, as it said.
    Stale(String),
    /// Cargo can't tell here, a locked crate not downloaded, as it said.
    Unknown(String),
}

/// Whether `root`'s `Cargo.lock` matches its manifests, by Cargo's own
/// resolution, offline, ended by the check's deadline.
pub fn cargo(root: &Path, locks: &Locks) -> Cargo {
    let deadline = Deadline::new(
        &format!("cargo's lock check of {}", root.display()),
        Duration::from_secs(locks.seconds),
    );
    let output = deadline.output(link_test_kit::cargo().args(&locks.cargo).current_dir(root));
    if output.status.success() {
        return Cargo::Fresh;
    }
    let said = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if said.contains(&locks.stale) {
        return Cargo::Stale(said);
    }
    if locks.offline.iter().any(|word| said.contains(word)) {
        return Cargo::Unknown(said);
    }
    // Any other failure is the workspace's: its manifests don't resolve.
    Cargo::Stale(said)
}

/// One record of a `package-lock.json`'s `packages`.
#[derive(serde::Deserialize)]
struct Record {
    #[serde(default)]
    link: bool,
    resolved: Option<String>,
    #[serde(flatten)]
    fields: BTreeMap<String, serde_json::Value>,
}

/// What's wrong with the `package-lock.json` in `folder`, by its path from
/// `folder`, none when it matches the `package.json` files it locks.
pub fn npm(folder: &Path, locks: &Locks) -> Vec<String> {
    let lock_file = folder.join("package-lock.json");
    let text = match std::fs::read_to_string(&lock_file) {
        Ok(text) => text,
        Err(err) => return vec![format!("{}: {err}", lock_file.display())],
    };
    let (records, duplicated) = match parse(&text) {
        Ok(parsed) => parsed,
        Err(err) => return vec![format!("package-lock.json: {err}")],
    };
    let mut problems: Vec<String> = duplicated
        .into_iter()
        .map(|key| format!("package-lock.json: \"{key}\" is recorded twice: regenerate the lock"))
        .collect();
    let workspaces: Vec<&String> = records.keys().filter(|key| !in_node_modules(key)).collect();
    problems.extend(declared(folder, &records, &workspaces, locks));
    let mut reached = BTreeSet::new();
    let mut next: Vec<String> = workspaces.iter().map(|key| (*key).clone()).collect();
    next.extend(
        records
            .iter()
            .filter(|(_, record)| record.link)
            .map(|(key, _)| key.clone()),
    );
    while let Some(key) = next.pop() {
        if !reached.insert(key.clone()) {
            continue;
        }
        let record = &records[&key];
        if record.link {
            match record.resolved.as_deref() {
                Some(target) if records.contains_key(target) => next.push(target.to_string()),
                target => problems.push(format!(
                    "package-lock.json: \"{key}\" links to {target:?}, which it doesn't record"
                )),
            }
            continue;
        }
        for field in &locks.requires {
            for name in names(record, field) {
                match resolve(&records, &key, &name) {
                    Some(found) => next.push(found),
                    None if field == "optionalDependencies" || optional_peer(record, &name) => {}
                    None => problems.push(format!(
                        "package-lock.json: \"{}\" requires {name} ({field}), which the lock \
                         doesn't hold: run npm install",
                        shown(&key)
                    )),
                }
            }
        }
    }
    for key in records.keys().filter(|key| !reached.contains(*key)) {
        problems.push(format!(
            "package-lock.json: \"{key}\" is required by nothing: run npm install, which prunes it"
        ));
    }
    problems
}

/// The lock's records, and each key recorded more than once (a bad
/// merge's mark: JSON keeps only the last).
fn parse(text: &str) -> Result<(BTreeMap<String, Record>, Vec<String>), String> {
    #[derive(serde::Deserialize)]
    struct Lock {
        #[serde(rename = "lockfileVersion")]
        version: u64,
        packages: Packages,
    }
    struct Packages(Vec<(String, Record)>);
    impl<'de> serde::Deserialize<'de> for Packages {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct Visit;
            impl<'de> serde::de::Visitor<'de> for Visit {
                type Value = Packages;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("a map of package records")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut map: A,
                ) -> Result<Packages, A::Error> {
                    let mut all = Vec::new();
                    while let Some(entry) = map.next_entry()? {
                        all.push(entry);
                    }
                    Ok(Packages(all))
                }
            }
            d.deserialize_map(Visit)
        }
    }
    let lock: Lock = serde_json::from_str(text).map_err(|err| err.to_string())?;
    if lock.version < 2 {
        return Err(format!(
            "lockfileVersion {} has no packages record: regenerate it with npm 7 or later",
            lock.version
        ));
    }
    let mut records = BTreeMap::new();
    let mut duplicated = Vec::new();
    for (key, record) in lock.packages.0 {
        if records.insert(key.clone(), record).is_some() {
            duplicated.push(key);
        }
    }
    Ok((records, duplicated))
}

/// Whether a lock key is an installed package rather than a workspace.
fn in_node_modules(key: &str) -> bool {
    key.starts_with("node_modules/") || key.contains("/node_modules/")
}

/// The names `record`'s `field` requires.
fn names(record: &Record, field: &str) -> Vec<String> {
    record
        .fields
        .get(field)
        .and_then(serde_json::Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

/// Whether `record` marks its peer `name` optional.
fn optional_peer(record: &Record, name: &str) -> bool {
    record
        .fields
        .get("peerDependenciesMeta")
        .and_then(|meta| meta.get(name))
        .and_then(|meta| meta.get("optional"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// Where Node finds `name` from the package recorded at `from`: its own
/// `node_modules`, then each enclosing package's, then the root's.
fn resolve(records: &BTreeMap<String, Record>, from: &str, name: &str) -> Option<String> {
    let mut at = from;
    loop {
        let candidate = if at.is_empty() {
            format!("node_modules/{name}")
        } else {
            format!("{at}/node_modules/{name}")
        };
        if records.contains_key(&candidate) {
            return Some(candidate);
        }
        if at.is_empty() {
            return None;
        }
        at = at.rfind("/node_modules/").map_or("", |end| &at[..end]);
    }
}

/// The root's key, shown.
fn shown(key: &str) -> &str {
    if key.is_empty() { "<root>" } else { key }
}

/// The `package.json` of the workspace recorded at `key`.
fn manifest(folder: &Path, key: &str) -> Result<serde_json::Value, String> {
    let path = folder.join(key).join("package.json");
    let text = std::fs::read_to_string(&path).map_err(|err| {
        format!(
            "package-lock.json: \"{}\" has no package.json to lock: {err}",
            shown(key)
        )
    })?;
    serde_json::from_str(&text).map_err(|err| format!("{}/package.json: {err}", shown(key)))
}

/// Each workspace record whose requirements differ from its
/// `package.json`'s, and each workspace the root's `workspaces` name that
/// the lock doesn't record.
fn declared(
    folder: &Path,
    records: &BTreeMap<String, Record>,
    workspaces: &[&String],
    locks: &Locks,
) -> Vec<String> {
    let mut problems = Vec::new();
    let empty = serde_json::Value::Object(serde_json::Map::new());
    for key in workspaces {
        let manifest = match manifest(folder, key) {
            Ok(manifest) => manifest,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        for field in &locks.requires {
            let wanted = manifest.get(field).unwrap_or(&empty);
            let recorded = records[key.as_str()].fields.get(field).unwrap_or(&empty);
            if wanted != recorded {
                problems.push(format!(
                    "package-lock.json: \"{}\"'s {field} are {recorded}, but its package.json \
                     declares {wanted}: run npm install",
                    shown(key)
                ));
            }
        }
        if key.is_empty() {
            problems.extend(globbed(folder, records, &manifest));
        }
    }
    problems
}

/// Each folder the root `package.json`'s `workspaces` name, holding a
/// `package.json`, that the lock doesn't record.
fn globbed(
    folder: &Path,
    records: &BTreeMap<String, Record>,
    root: &serde_json::Value,
) -> Vec<String> {
    let patterns = root
        .get("workspaces")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str);
    let mut problems = Vec::new();
    for pattern in patterns {
        let found = match expand(folder, pattern) {
            Ok(found) => found,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        for found in found {
            if folder.join(&found).join("package.json").is_file() && !records.contains_key(&found) {
                problems.push(format!(
                    "package-lock.json: the workspace {found} isn't recorded: run npm install"
                ));
            }
        }
    }
    problems
}

/// The folders under `folder` a workspace pattern names, each segment a
/// name or `*`, by their paths from `folder`; never a `node_modules`.
fn expand(folder: &Path, pattern: &str) -> Result<Vec<String>, String> {
    let mut found = vec![String::new()];
    for segment in pattern.trim_end_matches('/').split('/') {
        let mut deeper = Vec::new();
        for at in &found {
            let join = |name: &str| {
                if at.is_empty() {
                    name.to_string()
                } else {
                    format!("{at}/{name}")
                }
            };
            if segment != "*" {
                deeper.push(join(segment));
                continue;
            }
            let here = folder.join(at);
            if !here.is_dir() {
                continue;
            }
            let listing = |err: std::io::Error| format!("listing {}: {err}", here.display());
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&here).map_err(listing)? {
                let entry = entry.map_err(listing)?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if entry.path().is_dir() && name != "node_modules" && !name.starts_with('.') {
                    names.push(name);
                }
            }
            names.sort();
            deeper.extend(names.iter().map(|name| join(name)));
        }
        found = deeper;
    }
    Ok(found)
}
