//! Deleting from a cloud: never a file's last copy.

use super::*;

/// What `delete` would delete from which cloud.
#[derive(Debug, Default)]
pub struct RemovePlan {
    pub delete: Vec<(Cloud, Vec<String>)>,
    /// Files that would then have no copy anywhere, here or in a cloud.
    pub last_copies: Vec<String>,
    /// Archived copies, charged for their minimum storage period anyway.
    pub archived: Vec<(String, String)>,
    /// Copies a link stands in the way of: the cloud, the file, and why.
    /// The link and what it leads to stay, and so does what's recorded.
    pub linked: Vec<(String, String, String)>,
    /// Copies recorded that are there no more: the cloud and the file.
    /// The record of them is gone from the manifest, which is to be saved.
    pub gone: Vec<(String, String)>,
}

/// `lnk storage remove`, first half. What's in the clouds is as they list
/// it now, never as this machine remembers it. A file is left only where
/// one here, or a copy in a cloud it isn't removed from, is what each
/// copy removed holds ([`only_in`]).
pub fn plan_remove(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    all_clouds: &[Cloud],
    from: &[Cloud],
    patterns: &[String],
) -> anyhow::Result<RemovePlan> {
    let matching = |path: &str| patterns.iter().any(|p| matches(p, path));
    let mut plan = RemovePlan::default();
    for cloud in from {
        let mut held: std::collections::BTreeMap<String, Entry> = manifest
            .files
            .iter()
            .filter(|(path, entry)| entry.clouds.contains_key(&cloud.name) && matching(path))
            .map(|(path, entry)| (path.clone(), entry.clone()))
            .collect();
        if held.is_empty() {
            continue;
        }
        refresh(engine, manifest, cloud)?;
        // A link is listed as no copy.
        held.retain(|path, _| {
            let listed = manifest.files.get(path);
            !listed.is_some_and(|entry| entry.clouds.contains_key(&cloud.name))
        });
        let unlisted: Vec<String> = held.keys().cloned().collect();
        if unlisted.is_empty() {
            continue;
        }
        for (path, why) in engine.linked(cloud, &unlisted)? {
            let Some(mut was) = held.remove(&path) else {
                continue;
            };
            let copy = was.clouds.remove(&cloud.name).unwrap_or_default();
            was.clouds.clear();
            let entry = manifest.files.entry(path.clone()).or_insert(was);
            entry.clouds.insert(cloud.name.clone(), copy);
            plan.linked.push((cloud.name.clone(), path, why));
        }
        let gone = held.into_keys().map(|path| (cloud.name.clone(), path));
        plan.gone.extend(gone);
    }
    plan.linked.sort();
    let behind: std::collections::BTreeSet<(String, String)> = plan
        .linked
        .iter()
        .map(|(cloud, path, _)| (cloud.clone(), path.clone()))
        .collect();
    let linked =
        |cloud: &Cloud, path: &str| behind.contains(&(cloud.name.clone(), path.to_string()));
    let (going, others): (Vec<Cloud>, Vec<Cloud>) = all_clouds
        .iter()
        .cloned()
        .partition(|cloud| from.iter().any(|c| c.name == cloud.name));
    let asked = |path: &str, entry: &Entry| {
        matching(path) && going.iter().any(|c| entry.clouds.contains_key(&c.name))
    };
    let mut gone = seen_now(engine, manifest, &others, &asked);
    gone.extend(from.iter().map(|cloud| cloud.name.as_str()));

    let mut last = std::collections::BTreeSet::new();
    for cloud in from {
        let files: Vec<String> = manifest
            .files
            .iter()
            .filter(|(path, entry)| entry.clouds.contains_key(&cloud.name) && matching(path))
            .filter(|(path, _)| !linked(cloud, path))
            .map(|(path, _)| path.clone())
            .collect();
        if files.is_empty() {
            continue;
        }
        for path in &files {
            let class = manifest.files[path].clouds[&cloud.name].class.as_deref();
            if let Some(class) = class.filter(|c| is_archive(c)) {
                plan.archived
                    .push((cloud.name.clone(), format!("{path} ({class})")));
            }
        }
        let only = only_in(Some(root), manifest, &cloud.name, &gone);
        last.extend(
            only.into_iter()
                .filter(|path| matching(path) && !linked(cloud, path)),
        );
        plan.delete.push((cloud.clone(), files));
    }
    if plan.delete.is_empty() && plan.linked.is_empty() && plan.gone.is_empty() {
        bail!("no copies in those clouds match {}", patterns.join(" "));
    }
    plan.last_copies = last.into_iter().collect();
    Ok(plan)
}

/// `lnk storage remove`, second half.
pub fn apply_remove(
    engine: &dyn Engine,
    manifest: &mut Manifest,
    plan: &RemovePlan,
) -> anyhow::Result<()> {
    for (cloud, names) in &plan.delete {
        engine.delete(cloud, names)?;
        for name in names {
            if let Some(entry) = manifest.files.get_mut(name) {
                entry.clouds.remove(&cloud.name);
                if entry.clouds.is_empty() {
                    manifest.files.remove(name);
                }
            }
        }
    }
    Ok(())
}
