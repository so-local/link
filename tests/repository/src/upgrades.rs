//! What each lock file could upgrade to, sorted by the rules of
//! `upgrades.toml`: security fixes first, at the smallest fixing release;
//! updates within a major version, at the newest release that has
//! settled; and the major versions, held. Every direct dependency of a
//! workspace's manifests is read from crates.io or npm's registry with its
//! release dates, and every locked version from OSV. The report changes
//! nothing: it ends with the commands that apply its settled updates.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use crate::Locks;
use crate::trust::{answer, client};

/// The rules, one copy for every workspace that runs the report.
const RULES: &str = include_str!("../upgrades.toml");

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Rules {
    schema: u32,
    settle_days: i64,
    #[serde(default)]
    set: Vec<Set>,
    /// Packages that stay where they are locked, each with why.
    #[serde(default)]
    held: BTreeMap<String, String>,
}

/// Packages that move together.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    name: String,
    within: Option<String>,
    packages: Vec<String>,
    moves: String,
    why: String,
}

impl Set {
    fn holds(&self, name: &str) -> bool {
        self.packages.iter().any(|p| match p.strip_suffix('*') {
            Some(prefix) => name.starts_with(prefix),
            None => p == name,
        })
    }
}

/// A version as `major.minor.patch`, and whether it is a prerelease.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    parts: (u64, u64, u64),
    pre: bool,
}

impl Version {
    fn parse(text: &str) -> Option<Version> {
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((core, _)) => (core, true),
            None => (text, false),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let parts = (parts.next()??, parts.next()??, parts.next()??);
        Some(Version { parts, pre })
    }

    /// The versions a caret range accepts share this: the leftmost part
    /// that isn't zero.
    fn series(self) -> (u64, u64, u64) {
        match self.parts {
            (0, 0, patch) => (0, 0, patch),
            (0, minor, _) => (0, minor, 0),
            (major, _, _) => (major, 0, 0),
        }
    }
}

/// A release on its registry: its version and the day it came out.
struct Release {
    version: Version,
    text: String,
    day: String,
}

/// Where a package is published, as OSV names it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Ecosystem {
    Crates,
    Npm,
}

impl Ecosystem {
    fn name(self) -> &'static str {
        match self {
            Ecosystem::Crates => "crates.io",
            Ecosystem::Npm => "npm",
        }
    }
}

/// A dependency a manifest names, at the version its lock holds.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Direct {
    ecosystem: Ecosystem,
    name: String,
    locked: String,
    /// The lock file, and for npm the workspace folder that names it.
    lock: String,
    workspace: String,
    /// Whether the manifest pins this one version, so moving it edits the
    /// manifest.
    pinned: bool,
    /// The names this manifest depends on, for a set's `within`.
    beside: BTreeSet<String>,
}

/// Prints the report for `locks` as of `today` (`YYYY-MM-DD`), and fails
/// after it when a registry or OSV didn't answer.
pub fn upgrades(locks: Locks, today: &str) {
    let rules: Rules = toml::from_str(RULES).expect("upgrades.toml");
    assert_eq!(rules.schema, 1, "upgrades.toml: schema 1 is the one read");
    let settled_by = days_before(today, rules.settle_days);
    let mut unread = Vec::new();
    let client = client();

    let mut direct = cargo_direct(locks.cargo);
    let mut locked: BTreeSet<(Ecosystem, String, String, String)> = crate::locked(locks.cargo)
        .into_iter()
        .filter(|c| c.from_crates_io())
        .map(|c| {
            (
                Ecosystem::Crates,
                c.name,
                c.version,
                "Cargo.lock".to_string(),
            )
        })
        .collect();
    if let Some(npm) = locks.npm {
        direct.extend(npm_direct(npm));
        for (file, package) in crate::npm_locked(npm) {
            if package.from_npm() {
                locked.insert((Ecosystem::Npm, package.name, package.version, file));
            }
        }
        for (file, name, version) in pnpm_locked(npm) {
            locked.insert((Ecosystem::Npm, name, version, file));
        }
    }

    let mut out = String::new();
    let accepted = crate::listed(locks.cargo, "advisories");
    writeln!(out, "# Upgrades as of {today}\n").expect("a string");
    writeln!(out, "Settled means released on or before {settled_by}.\n").expect("a string");
    writeln!(out, "## Security Fixes\n").expect("a string");
    match security(&client, &locked, &accepted) {
        Ok(lines) if lines.is_empty() => out.push_str("None.\n"),
        Ok(lines) => lines.iter().for_each(|l| out.push_str(l)),
        Err(e) => unread.push(e),
    }

    let mut releases: BTreeMap<(Ecosystem, String), Vec<Release>> = BTreeMap::new();
    for d in &direct {
        let key = (d.ecosystem, d.name.clone());
        if releases.contains_key(&key) {
            continue;
        }
        match published(&client, d.ecosystem, &d.name) {
            Ok(found) => {
                releases.insert(key, found);
            }
            Err(e) => unread.push(e),
        }
    }

    let (mut settled, mut waiting, mut majors, mut sets, mut held) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut exact: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for d in &direct {
        let (Some(found), Some(locked_at)) = (
            releases.get(&(d.ecosystem, d.name.clone())),
            Version::parse(&d.locked),
        ) else {
            continue;
        };
        let place = format!("{} ({})", d.workspace, d.lock);
        let newer = found
            .iter()
            .filter(|r| !r.version.pre && r.version > locked_at);
        let same: Vec<&Release> = newer
            .clone()
            .filter(|r| r.version.series() == locked_at.series())
            .collect();
        let best = same
            .iter()
            .filter(|r| r.day.as_str() <= settled_by.as_str())
            .max_by_key(|r| r.version);
        let newest = same.iter().max_by_key(|r| r.version);
        let major = newer
            .filter(|r| r.version.series() != locked_at.series())
            .max_by_key(|r| r.version);
        if let Some(why) = rules.held.get(&d.name) {
            if newest.is_some() || major.is_some() {
                held.push(format!("- `{}` {} in {place}: {why}\n", d.name, d.locked));
            }
            continue;
        }
        let set = rules
            .set
            .iter()
            .find(|s| s.holds(&d.name) && s.within.as_ref().is_none_or(|w| d.beside.contains(w)));
        if let Some(set) = set {
            if newest.is_some() || major.is_some() {
                let at =
                    |r: Option<&Release>| r.map_or("none newer".to_string(), |r| r.text.clone());
                sets.push(format!(
                    "- `{}` {} (newest in its major {}, newest major {}) in {place}: moves with {}, {}\n",
                    d.name,
                    d.locked,
                    at(newest.copied()),
                    at(major),
                    set.name,
                    set.moves
                ));
            }
            continue;
        }
        if let Some(best) = best {
            settled.push(format!(
                "- `{}` {} -> {} (out {}) in {place}\n",
                d.name, d.locked, best.text, best.day
            ));
            if d.pinned {
                exact
                    .entry((d.lock.clone(), d.workspace.clone()))
                    .or_default()
                    .push(format!("{}@{}", d.name, best.text));
            }
        }
        if let Some(newest) = newest.filter(|n| best.is_none_or(|b| n.version > b.version)) {
            waiting.push(format!(
                "- `{}` {} -> {} (out {}, settles after {}) in {place}\n",
                d.name,
                d.locked,
                newest.text,
                newest.day,
                days_before(&newest.day, -rules.settle_days)
            ));
        }
        if let Some(major) = major {
            let state = if major.day.as_str() <= settled_by.as_str() {
                "settled"
            } else {
                "not settled"
            };
            majors.push(format!(
                "- `{}` {} -> {} (out {}, {state}) in {place}\n",
                d.name, d.locked, major.text, major.day
            ));
        }
    }
    for (title, lines) in [
        ("Settled Updates Within a Major Version", &settled),
        ("Updates Not Yet Settled", &waiting),
        ("Major Versions, Held", &majors),
        ("Sets That Move Together", &sets),
        ("Held Where They Are", &held),
    ] {
        writeln!(out, "\n## {title}\n").expect("a string");
        if lines.is_empty() {
            out.push_str("None.\n");
        }
        lines.iter().for_each(|l| out.push_str(l));
    }
    if !rules.set.is_empty() {
        out.push('\n');
        for set in &rules.set {
            writeln!(out, "{} moves together: {}.", set.name, set.why).expect("a string");
        }
    }

    writeln!(out, "\n## Commands for the Settled Updates\n").expect("a string");
    writeln!(
        out,
        "Run each in the folder it names, once the user approves the list. Cargo's \
         age filter is unstable, so it is enabled for this one command. It refuses a \
         lock that already holds a release too new or yanked: then run it with \
         `--dry-run` and `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow`, and apply \
         each line it doesn't mark too new with `cargo update -p <name>@<from> \
         --precise <to>`. `npm update` can move a package locked newer than the day \
         down, and refuses a pinned one newer: update only the advisories' packages \
         there. Cargo's filter moves one down too. Compare each lock with the base, and \
         restore each package that moved down unless its newer release was yanked.\n"
    )
    .expect("a string");
    writeln!(
        out,
        "- `{}`: `RUSTC_BOOTSTRAP=1 cargo -Z min-publish-age update --config 'registry.global-min-publish-age=\"{} days\"'`",
        std::fs::canonicalize(locks.cargo)
            .unwrap_or_else(|e| panic!("{}: {e}", locks.cargo.display()))
            .display(),
        rules.settle_days
    )
    .expect("a string");
    let locks_seen: BTreeSet<&String> = direct
        .iter()
        .filter(|d| d.ecosystem == Ecosystem::Npm)
        .map(|d| &d.lock)
        .collect();
    for lock in locks_seen {
        let folder = Path::new(lock).parent().map(Path::display);
        let folder = folder.map(|f| f.to_string()).unwrap_or_default();
        if lock.ends_with("pnpm-lock.yaml") {
            writeln!(
                out,
                "- `{folder}`: `pnpm update --config.minimum-release-age={}`",
                rules.settle_days * 24 * 60
            )
            .expect("a string");
            continue;
        }
        for ((at, workspace), specs) in &exact {
            if at == lock {
                let flag = if workspace.is_empty() || workspace == "." {
                    String::new()
                } else {
                    format!(" --workspace {workspace}")
                };
                writeln!(
                    out,
                    "- `{folder}`: `npm install --save-exact --before={settled_by}T23:59:59Z{flag} {}`",
                    specs.join(" ")
                )
                .expect("a string");
            }
        }
        writeln!(
            out,
            "- `{folder}`: `npm update --before={settled_by}T23:59:59Z`"
        )
        .expect("a string");
    }
    if !rules.held.is_empty() {
        let names: Vec<String> = rules.held.keys().map(|n| format!("`{n}`")).collect();
        writeln!(
            out,
            "\nThen put back any held package the commands moved: {}.",
            names.join(", ")
        )
        .expect("a string");
    }
    println!("{out}");
    assert!(
        unread.is_empty(),
        "printed without these, which weren't answered:\n{}",
        unread.join("\n")
    );
}

/// The day `days` before `day`, both `YYYY-MM-DD`: a negative count is
/// after.
fn days_before(day: &str, days: i64) -> String {
    let mut parts = day
        .split('-')
        .map(|p| p.parse::<i64>().expect("a YYYY-MM-DD day"));
    let (y, m, d) = (
        parts.next().expect("a year"),
        parts.next().expect("a month"),
        parts.next().expect("a day"),
    );
    // Days from the civil calendar and back (Howard Hinnant's algorithm).
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let z = era * 146_097 + doe - days;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Every release of `name` that isn't yanked, with its day; for npm,
/// every one its registry still lists.
#[expect(
    clippy::disallowed_methods,
    reason = "keeps to crates.io's rate of one request a second"
)]
fn published(
    client: &link_fetch::blocking::Client,
    ecosystem: Ecosystem,
    name: &str,
) -> Result<Vec<Release>, String> {
    let mut found = Vec::new();
    match ecosystem {
        Ecosystem::Crates => {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let url = format!("https://crates.io/api/v1/crates/{name}");
            let about = answer(&url, || client.get(&url))?;
            for v in about["versions"].as_array().into_iter().flatten() {
                if v["yanked"].as_bool() == Some(true) {
                    continue;
                }
                let (Some(text), Some(day)) = (v["num"].as_str(), v["created_at"].as_str()) else {
                    return Err(format!("{url}: a version without its number or day"));
                };
                if let Some(version) = Version::parse(text) {
                    found.push(Release {
                        version,
                        text: text.to_string(),
                        day: day.get(..10).unwrap_or(day).to_string(),
                    });
                }
            }
        }
        Ecosystem::Npm => {
            let url = format!("https://registry.npmjs.org/{}", name.replace('/', "%2f"));
            let about = answer(&url, || client.get(&url))?;
            let versions = about["versions"].as_object();
            for (text, day) in about["time"].as_object().into_iter().flatten() {
                if !versions.is_some_and(|v| v.contains_key(text)) {
                    continue;
                }
                let (Some(version), Some(day)) = (Version::parse(text), day.as_str()) else {
                    continue;
                };
                found.push(Release {
                    version,
                    text: text.clone(),
                    day: day.get(..10).unwrap_or(day).to_string(),
                });
            }
        }
    }
    Ok(found)
}

/// Each crate a workspace member of `root/Cargo.lock` depends on, from
/// crates.io.
fn cargo_direct(root: &Path) -> Vec<Direct> {
    #[derive(serde::Deserialize)]
    struct Lock {
        package: Vec<Package>,
    }
    #[derive(serde::Deserialize)]
    struct Package {
        name: String,
        version: String,
        source: Option<String>,
        #[serde(default)]
        dependencies: Vec<String>,
    }
    let lock: Lock = toml::from_str(&crate::read(&root.join("Cargo.lock"))).expect("Cargo.lock");
    let mut versions: BTreeMap<&str, Vec<&Package>> = BTreeMap::new();
    for p in &lock.package {
        versions.entry(&p.name).or_default().push(p);
    }
    let mut found = BTreeSet::new();
    for member in lock.package.iter().filter(|p| p.source.is_none()) {
        for dep in &member.dependencies {
            let mut words = dep.split(' ');
            let name = words.next().unwrap_or_default();
            let version = words.next();
            let Some(package) = versions.get(name).and_then(|all| {
                all.iter()
                    .find(|p| version.is_none_or(|v| p.version == v))
                    .copied()
            }) else {
                continue;
            };
            if !package
                .source
                .as_deref()
                .is_some_and(|s| s.contains("crates.io"))
            {
                continue;
            }
            found.insert(Direct {
                ecosystem: Ecosystem::Crates,
                name: name.to_string(),
                locked: package.version.clone(),
                lock: "Cargo.lock".to_string(),
                workspace: ".".to_string(),
                pinned: false,
                beside: BTreeSet::new(),
            });
        }
    }
    found.into_iter().collect()
}

/// Each package a manifest of a tracked `package-lock.json` or
/// `pnpm-lock.yaml` under `root` names, at the version its lock holds.
fn npm_direct(root: &Path) -> Vec<Direct> {
    let mut found = BTreeSet::new();
    for file in tracked(root, "package-lock.json") {
        let lock: serde_json::Value = serde_json::from_str(&crate::read(&root.join(&file)))
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        let Some(packages) = lock["packages"].as_object() else {
            continue;
        };
        for (folder, manifest) in packages.iter().filter(|(k, _)| !k.contains("node_modules")) {
            let named = ["dependencies", "devDependencies", "optionalDependencies"]
                .iter()
                .flat_map(|t| manifest[*t].as_object().into_iter().flatten());
            let beside: BTreeSet<String> = named.clone().map(|(n, _)| n.clone()).collect();
            for (name, range) in named {
                let nested = format!("{folder}/node_modules/{name}");
                let Some(installed) = packages
                    .get(nested.trim_start_matches('/'))
                    .or_else(|| packages.get(&format!("node_modules/{name}")))
                else {
                    continue;
                };
                let from_npm = installed["resolved"]
                    .as_str()
                    .is_some_and(|r| r.starts_with("https://registry.npmjs.org/"));
                let (Some(version), true) = (installed["version"].as_str(), from_npm) else {
                    continue;
                };
                let range = range.as_str().unwrap_or_default();
                found.insert(Direct {
                    ecosystem: Ecosystem::Npm,
                    name: name.clone(),
                    locked: version.to_string(),
                    lock: file.clone(),
                    workspace: if folder.is_empty() {
                        ".".to_string()
                    } else {
                        folder.clone()
                    },
                    pinned: range.starts_with(|c: char| c.is_ascii_digit()),
                    beside: beside.clone(),
                });
            }
        }
    }
    for file in tracked(root, "pnpm-lock.yaml") {
        let text = crate::read(&root.join(&file));
        let mut name = None;
        for line in text.lines().take_while(|l| !l.starts_with("packages:")) {
            let depth = line.len() - line.trim_start().len();
            let line = line.trim();
            if depth == 6 && line.ends_with(':') {
                name = Some(line.trim_end_matches(':').trim_matches('\'').to_string());
            } else if let (8, Some(version), Some(n)) =
                (depth, line.strip_prefix("version: "), name.as_ref())
            {
                found.insert(Direct {
                    ecosystem: Ecosystem::Npm,
                    name: n.clone(),
                    locked: version.split('(').next().unwrap_or(version).to_string(),
                    lock: file.clone(),
                    workspace: ".".to_string(),
                    pinned: false,
                    beside: BTreeSet::new(),
                });
            }
        }
    }
    found.into_iter().collect()
}

/// Every package a tracked `pnpm-lock.yaml` under `root` holds: its lock
/// file, name and version.
fn pnpm_locked(root: &Path) -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    for file in tracked(root, "pnpm-lock.yaml") {
        let text = crate::read(&root.join(&file));
        let packages = text
            .lines()
            .skip_while(|l| !l.starts_with("packages:"))
            .skip(1)
            .take_while(|l| !l.starts_with("snapshots:"));
        for line in packages {
            let Some(key) = line.strip_prefix("  ").filter(|k| !k.starts_with(' ')) else {
                continue;
            };
            let key = key.trim_end_matches(':').trim_matches('\'');
            if let Some((name, version)) = key.rsplit_once('@').filter(|(n, _)| !n.is_empty()) {
                found.push((file.clone(), name.to_string(), version.to_string()));
            }
        }
    }
    found
}

/// The files git tracks under `root` whose name ends with `name`.
fn tracked(root: &Path, name: &str) -> Vec<String> {
    crate::tracked::tracked(root)
        .into_iter()
        .filter(|file| file.ends_with(name))
        .collect()
}

/// A line for each advisory OSV holds against a version `locked` names,
/// with the smallest release that fixes it, in the locked major version
/// when one does. One `[workspace.metadata.advisories]` accepts is
/// marked so.
fn security(
    client: &link_fetch::blocking::Client,
    locked: &BTreeSet<(Ecosystem, String, String, String)>,
    accepted: &BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    let all: Vec<_> = locked.iter().collect();
    let batch = "https://api.osv.dev/v1/querybatch";
    let mut against: BTreeMap<String, Vec<&(Ecosystem, String, String, String)>> = BTreeMap::new();
    for chunk in all.chunks(1000) {
        let queries: Vec<serde_json::Value> = chunk
            .iter()
            .map(|(e, name, version, _)| {
                serde_json::json!({"package": {"ecosystem": e.name(), "name": name}, "version": version})
            })
            .collect();
        let body = serde_json::json!({ "queries": queries });
        let found = answer(batch, || client.post(batch).json(&body))?;
        let results = found["results"]
            .as_array()
            .filter(|r| r.len() == chunk.len())
            .ok_or_else(|| format!("{batch}: not one result for each query"))?;
        for (package, result) in chunk.iter().zip(results) {
            for vuln in result["vulns"].as_array().into_iter().flatten() {
                if let Some(id) = vuln["id"].as_str() {
                    against.entry(id.to_string()).or_default().push(package);
                }
            }
        }
    }
    let mut lines = Vec::new();
    for (id, packages) in against {
        let url = format!("https://api.osv.dev/v1/vulns/{id}");
        let about = answer(&url, || client.get(&url))?;
        if about.get("withdrawn").is_some_and(|w| !w.is_null()) {
            continue;
        }
        let summary = about["summary"].as_str().unwrap_or("no summary").trim();
        for (ecosystem, name, version, file) in packages {
            let fixes: Vec<Version> = about["affected"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|a| {
                    a["package"]["name"] == name.as_str()
                        && a["package"]["ecosystem"] == ecosystem.name()
                })
                .flat_map(|a| a["ranges"].as_array().into_iter().flatten())
                .flat_map(|r| r["events"].as_array().into_iter().flatten())
                .filter_map(|e| e["fixed"].as_str().and_then(Version::parse))
                .collect();
            let at = Version::parse(version);
            let newer = fixes.iter().filter(|f| at.is_none_or(|a| **f > a));
            let fix = newer
                .clone()
                .filter(|f| at.is_some_and(|a| f.series() == a.series()))
                .min()
                .or_else(|| newer.min())
                .map(|f| format!("{}.{}.{}", f.parts.0, f.parts.1, f.parts.2))
                .unwrap_or_else(|| "no fixing release".to_string());
            let listed = accepted
                .get(&id)
                .map(|why| format!(" Accepted: {why}"))
                .unwrap_or_default();
            lines.push(format!(
                "- `{name}` {version} -> {fix} in {file}: {id}, {summary}.{listed}\n"
            ));
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_read() {
        let rules: Rules = toml::from_str(RULES).expect("upgrades.toml");
        assert!(rules.settle_days > 0);
    }

    #[test]
    fn a_day_counts_back_across_a_year() {
        assert_eq!(days_before("2026-01-05", 14), "2025-12-22");
        assert_eq!(days_before("2024-03-01", 1), "2024-02-29");
        assert_eq!(days_before("2026-12-21", -14), "2027-01-04");
    }

    #[test]
    fn a_caret_series_is_its_leftmost_part_not_zero() {
        let v = |t| Version::parse(t).expect("a version");
        assert_eq!(v("1.4.2").series(), v("1.9.0").series());
        assert_ne!(v("0.14.1").series(), v("0.15.0").series());
        assert!(v("2.0.0-rc.1").pre);
    }

    #[test]
    fn a_set_matches_by_prefix() {
        let set = Set {
            name: "Expo SDK".into(),
            within: None,
            packages: vec!["expo-*".into(), "react".into()],
            moves: String::new(),
            why: String::new(),
        };
        assert!(set.holds("expo-router"));
        assert!(set.holds("react"));
        assert!(!set.holds("react-dom"));
    }
}
