//! A pull: each file read from the cheapest cloud that has it, archives
//! restored first, never over a file changed here.

use std::collections::BTreeMap;

use super::*;
use crate::arriving::Arriving;
use crate::clouds::Kind;
use crate::constants::SMALL_FILE;
use anyhow::anyhow;

/// Where the files `pull` gets come from.
#[derive(Debug, Default)]
pub struct PullPlan {
    /// Files to download, by cloud.
    pub download: Vec<(Cloud, Vec<String>)>,
    /// Archived files to restore first, by cloud.
    pub restore: Vec<(Cloud, Vec<String>)>,
    /// Matching files already here, unchanged since they were checked.
    pub here: Vec<String>,
    /// Matching files not pulled: a folder on the way to them here is a
    /// link, which would lead outside the folder.
    pub refused: Vec<String>,
    /// Matching files not here that none of the clouds read from has.
    pub elsewhere: Vec<String>,
    /// Matching files none of the clouds read from has the latest version
    /// of, and a cloud that has it.
    pub newer: Vec<(String, String)>,
    /// Files to get that another cloud has a copy of too, of a version no
    /// check says.
    pub unknown: Vec<String>,
    /// Matching files, and another cloud whose copy differs from what
    /// every check saw: someone wrote it, so it may be newer.
    pub changed: Vec<(String, String)>,
    /// Patterns no file matches, beside others that some do.
    pub unmatched: Vec<String>,
    pub bytes: u64,
}

/// `lnk storage pull`, first half: for each file matching `patterns`, the
/// cheapest cloud to read it from (`from`, if given), of those with its
/// latest version ([`Entry::current`]). An older one is never read in its
/// place, but `as_is`: what these clouds hold is then what's asked for.
pub fn plan_pull(
    root: &Path,
    manifest: &Manifest,
    clouds: &[Cloud],
    patterns: &[String],
    as_is: bool,
) -> anyhow::Result<PullPlan> {
    let mut plan = PullPlan::default();
    let mut unmatched: Vec<&String> = patterns.iter().collect();
    for (path, entry) in &manifest.files {
        if !patterns.iter().any(|p| matches(p, path)) {
            continue;
        }
        unmatched.retain(|p| !matches(p, path));
        if !files::safe_path(path) || !files::parents_are_real(root, path) {
            plan.refused.push(path.clone());
            continue;
        }
        let current = entry.current();
        let latest = current.first().and_then(|cloud| entry.version(cloud));
        // A copy asked for as it is may be another since it was checked.
        if !as_is && latest.is_some_and(|latest| is_here(root, path, &latest)) {
            plan.changed.extend(differing(path, entry, ""));
            plan.here.push(path.clone());
            continue;
        }
        // A copy that differs from the file as it was last here is read
        // only when no copy matches it: it's what the cloud holds, and
        // it lands only where no file is here or `--replace` says so,
        // and, unless `--replace`, only while it's as a check last proved
        // it ([`as_checked`]).
        let read =
            |cloud: &Cloud| as_is || current.is_empty() || current.contains(&cloud.name.as_str());
        let best = clouds
            .iter()
            .enumerate()
            .filter(|(_, cloud)| read(cloud))
            .filter_map(|(i, cloud)| {
                let copy = entry.clouds.get(&cloud.name)?;
                let restore = copy.class.as_deref().is_some_and(needs_restore);
                let order = (copy.differs, restore, cloud.kind.read_order(), i);
                Some((order, cloud, restore))
            })
            .min_by_key(|(order, ..)| *order);
        let Some((_, cloud, restore)) = best else {
            let older = clouds.iter().any(|c| entry.clouds.contains_key(&c.name));
            match current.first().filter(|_| older) {
                Some(cloud) => plan.newer.push((path.clone(), cloud.to_string())),
                None => plan.elsewhere.push(path.clone()),
            }
            continue;
        };
        let changed = (!as_is).then(|| differing(path, entry, &cloud.name));
        match changed.flatten() {
            Some(changed) => plan.changed.push(changed),
            None if entry
                .clouds
                .keys()
                .any(|name| *name != cloud.name && entry.version(name).is_none()) =>
            {
                plan.unknown.push(path.clone());
            }
            None => {}
        }
        let list = if restore {
            &mut plan.restore
        } else {
            plan.bytes += entry.size;
            &mut plan.download
        };
        match list.iter_mut().find(|(c, _)| c.name == cloud.name) {
            Some((_, files)) => files.push(path.clone()),
            None => list.push((cloud.clone(), vec![path.clone()])),
        }
    }
    if unmatched.len() == patterns.len() {
        return Err(link_format::refused(anyhow!(
            "no files in your clouds match {} (lnk storage list --tree shows what's there; --refresh lists the clouds again)",
            patterns.join(" ")
        )));
    }
    plan.unmatched = unmatched.into_iter().cloned().collect();
    Ok(plan)
}

/// File `path`, and a cloud but `read`, the one it's read from, whose copy
/// is known to differ and to be no version any check saw.
fn differing(path: &str, entry: &Entry, read: &str) -> Option<(String, String)> {
    let mut others = entry.clouds.iter().filter(|(name, _)| *name != read);
    let (name, _) = others.find(|(name, copy)| copy.differs && entry.version(name).is_none())?;
    Some((path.to_string(), name.clone()))
}

/// Looks at the copies `plan`'s files have in each of `clouds` but the
/// one they're read from, one run of the engine a cloud, which asks for
/// those files alone: one written again since a check saw it goes to
/// [`PullPlan::changed`]. A cloud that doesn't answer is said, and keeps
/// no file from coming.
pub fn look_beside(
    engine: &dyn Engine,
    manifest: &mut Manifest,
    clouds: &[Cloud],
    plan: &mut PullPlan,
) {
    let read: Vec<(&str, &String)> = plan
        .restore
        .iter()
        .chain(&plan.download)
        .flat_map(|(cloud, files)| files.iter().map(|file| (cloud.name.as_str(), file)))
        .collect();
    let mut changed = Vec::new();
    for cloud in clouds {
        let beside: Vec<String> = read
            .iter()
            .filter(|(from, file)| {
                let known = |entry: &Entry| entry.version(&cloud.name).is_some();
                *from != cloud.name && manifest.files.get(*file).is_some_and(known)
            })
            .map(|(_, file)| (*file).clone())
            .collect();
        match written_again(engine, manifest, cloud, &beside) {
            Ok(again) => changed.extend(again.into_iter().map(|file| (file, cloud.name.clone()))),
            Err(err) => crate::said::warn(
                link_format::sentence!(
                    "{} couldn't be asked whether its copies changed, so a newer one there isn't known.",
                    link_format::Name::new("storage", cloud.name.clone())
                ),
                &err,
            ),
        }
    }
    plan.changed.extend(changed);
}

/// Looks at the copies in `clouds` of the files a pull brought, `came`,
/// that nothing says the version of, by the checksum each cloud reports:
/// one that's another goes to [`PullPlan::changed`], and only one that
/// can't be told stays in [`PullPlan::unknown`].
pub fn check_beside(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    clouds: &[Cloud],
    plan: &mut PullPlan,
    came: &[String],
) {
    let mut untold = std::collections::BTreeSet::new();
    let mut told = std::collections::BTreeSet::new();
    for cloud in clouds {
        let beside: Vec<String> = came
            .iter()
            .filter(|file| {
                let copy = manifest.files.get(*file);
                copy.and_then(|entry| entry.clouds.get(&cloud.name))
                    .is_some_and(|copy| !copy.differs && copy.stamp.is_none())
            })
            .cloned()
            .collect();
        if beside.is_empty() {
            continue;
        }
        match compared(engine, root, manifest, cloud, &beside, Proof::Reported) {
            Ok((checked, absent)) => {
                let files = checked.differs.iter().cloned();
                plan.changed
                    .extend(files.map(|file| (file, cloud.name.clone())));
                untold.extend(checked.errors.into_iter().map(|(file, _)| file));
                untold.extend(absent);
                told.extend(beside);
            }
            Err(err) => {
                crate::said::warn(
                    link_format::sentence!(
                        "{} couldn't be asked about its copies, so a newer one there isn't known.",
                        link_format::Name::new("storage", cloud.name.clone())
                    ),
                    &err,
                );
                untold.extend(beside);
            }
        }
    }
    plan.unknown
        .retain(|file| untold.contains(file) || !told.contains(file));
}

/// Those of `names` whose copy in `cloud` was written again since a check
/// kept a stamp of it, each recorded as of no version known.
fn written_again(
    engine: &dyn Engine,
    manifest: &mut Manifest,
    cloud: &Cloud,
    names: &[String],
) -> anyhow::Result<Vec<String>> {
    let mut stamped = BTreeMap::new();
    for name in names {
        let copy = manifest
            .files
            .get(name)
            .and_then(|e| e.clouds.get(&cloud.name));
        if let Some(stamp) = copy.and_then(|copy| copy.stamp.clone()) {
            stamped.insert(name.clone(), stamp);
        }
    }
    if stamped.is_empty() {
        return Ok(Vec::new());
    }
    let asked: Vec<String> = stamped.keys().cloned().collect();
    let now = engine.stamps(cloud, &asked)?;
    let mut changed = Vec::new();
    for (name, then) in stamped {
        if now.get(&name).is_none_or(|now| *now == then) {
            continue;
        }
        let copy = manifest
            .files
            .get_mut(&name)
            .and_then(|entry| entry.clouds.get_mut(&cloud.name));
        if let Some(copy) = copy {
            copy.written_again();
        }
        changed.push(name);
    }
    Ok(changed)
}

/// Of `names`, those a pull with `options` may bring to `root`: one that's
/// here already is looked at only as it's pulled.
pub fn would_come(root: &Path, names: &[String], options: &Download) -> Vec<String> {
    let keeping = &options.keeping;
    let comes = |name: &&String| match root.join(name).symlink_metadata() {
        Ok(_) => options.replace && !keeping.all,
        Err(_) => !keeping.only_here,
    };
    names.iter().filter(comes).cloned().collect()
}

/// `lnk storage pull`, second half: asks for archived files to be
/// restored (a no-op for those restored already) and tries to read them,
/// downloads the rest, and checks what arrived. Returns each cloud's
/// check.
pub fn apply_pull(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    plan: &PullPlan,
    options: &Download,
) -> anyhow::Result<Vec<Checked>> {
    options.keeping.check(root)?;
    let mut clouds = plan.restore.iter().chain(&plan.download);
    if let Some(flag) = options.keeping.stopping
        && let Some((cloud, _)) = clouds.find(|(c, _)| c.kind == Kind::Drive && !c.encrypted)
    {
        return Err(link_format::refused(anyhow!(
            "Link copies the files from {} itself, and can't stop as --{flag} asks: leave it out, \
             or name fewer files",
            cloud.name
        )));
    }
    // Checked again right before, so a link there by now is said before
    // anything is asked of a cloud: the plan may be old. One put there
    // later is met as each file is put in place.
    for (_, names) in plan.restore.iter().chain(&plan.download) {
        if let Some(name) = names.iter().find(|n| !files::parents_are_real(root, n)) {
            bail!("{name}: a folder on the way to it is now a link; nothing pulled");
        }
    }
    let mut reports = Vec::new();
    for (cloud, names) in &plan.restore {
        let (names, changed) = as_checked(engine, manifest, cloud, names, options)?;
        if names.is_empty() {
            reports.push(Checked {
                cloud: cloud.name.clone(),
                differs: changed,
                ..Checked::default()
            });
            continue;
        }
        let names = &names;
        if let Err(err) = engine.restore(cloud, names) {
            crate::said::warn(
                link_format::sentence!("Restoring files in {} didn't work.", cloud.name.as_str()),
                &err,
            );
        }
        let (mut report, absent, failed) = bring(engine, root, manifest, cloud, names, options)?;
        // Fails for those still archived; they're waiting, not lost.
        link_format::Reported::reported(failed.map_or(Ok(()), Err), "download the files again");
        report.waiting = absent;
        report.differs.extend(changed);
        reports.push(report);
    }
    for (cloud, names) in &plan.download {
        let (names, changed) = as_checked(engine, manifest, cloud, names, options)?;
        let (mut report, absent, failed) = bring(engine, root, manifest, cloud, &names, options)?;
        report.failed = failed.map(|e| format!("{e:#}"));
        let mut linked = match absent.is_empty() {
            true => Default::default(),
            false => engine.linked(cloud, &absent)?,
        };
        for name in absent {
            let why = linked.remove(&name);
            let why = why.unwrap_or_else(|| "didn't arrive".to_string());
            report.errors.push((name, why));
        }
        report.differs.extend(changed);
        reports.push(report);
    }
    Ok(reports)
}

/// Downloads `names` from `cloud` and checks what's here then: how it
/// went, those that aren't here, and why the engine failed, if it did.
/// Only those not here, or to replace, are downloaded, to a folder of
/// Link's first, and each is put in place through no link.
fn bring(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    cloud: &Cloud,
    names: &[String],
    options: &Download,
) -> anyhow::Result<(Checked, Vec<String>, Option<anyhow::Error>)> {
    // As its last check had it: the one below takes the size of what's here.
    let sizes: BTreeMap<&String, u64> = names
        .iter()
        .filter_map(|name| Some((name, manifest.files.get(name)?)))
        .map(|(name, entry)| {
            (
                name,
                entry.version(&cloud.name).map_or(entry.size, |v| v.size),
            )
        })
        .collect();
    let (mut report, mut wanted) = arrived(engine, root, manifest, cloud, names)?;
    let keeping = &options.keeping;
    let left = match keeping.only_here {
        true => std::mem::take(&mut wanted),
        false => Vec::new(),
    };
    let replace = options.replace && !keeping.all;
    if replace {
        wanted.append(&mut report.differs);
        wanted.extend(report.errors.drain(..).map(|(name, _)| name));
        wanted.sort();
    }
    let stays = report.differs.first();
    let mut failed = stays.map(|name| anyhow!("{name} here differs from its copy, and stays"));
    if wanted.is_empty() {
        return Ok((report, left, failed));
    }
    let size = |name: &String| sizes.get(name).copied().unwrap_or(0);
    let sized: Vec<(&str, u64)> = wanted.iter().map(|n| (n.as_str(), size(n))).collect();
    let mut files = sized.into_iter().peekable();
    let mut arriving = Arriving::new(engine.aside()?, root)?;
    let mut unplaced = BTreeMap::new();
    while files.peek().is_some() {
        let part = arriving.part(&mut files)?;
        unplaced.extend(part.too_large);
        if part.files.is_empty() {
            continue;
        }
        // Those that came are put in place whether or not all did.
        let (small, large): (Vec<String>, Vec<String>) = part
            .files
            .iter()
            .cloned()
            .partition(|name| size(name) <= SMALL_FILE);
        for (names, small) in [(small, true), (large, false)] {
            if names.is_empty() {
                continue;
            }
            let options = Download {
                small,
                ..options.clone()
            };
            let came = engine.download(cloud, &arriving.root(), &names, &options);
            failed = failed.or(came.err());
        }
        for name in part.files {
            if let Err(err) = arriving.place(&name, replace, keeping) {
                unplaced.insert(name, format!("not put in its place: {err:#}"));
            }
        }
    }
    drop(arriving);
    wanted.retain(|name| !unplaced.contains_key(name));
    report.errors.extend(unplaced);
    let (now, mut absent) = arrived(engine, root, manifest, cloud, &wanted)?;
    absent.extend(left);
    report.came.clone_from(&now.same);
    report.same.extend(now.same);
    report.missing.extend(now.missing);
    report.differs.extend(now.differs);
    report.errors.extend(now.errors);
    Ok((report, absent, failed))
}

/// Of `names` in `cloud`, those whose copy is as it was when a check last
/// proved it, and those written again since behind Link's back: those
/// aren't what was pushed, so they're never pulled as good, only taken
/// as they are with `replace`, and recorded as differing. A copy no check
/// kept a stamp of is taken as its cloud has it.
fn as_checked(
    engine: &dyn Engine,
    manifest: &mut Manifest,
    cloud: &Cloud,
    names: &[String],
    options: &Download,
) -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let changed = written_again(engine, manifest, cloud, names)?;
    if options.replace {
        return Ok((names.to_vec(), Vec::new()));
    }
    let good = names.iter().filter(|name| !changed.contains(name));
    Ok((good.cloned().collect(), changed))
}

/// Checks which of `names` are here now against `cloud`, and which
/// aren't.
fn arrived(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    cloud: &Cloud,
    names: &[String],
) -> anyhow::Result<(Checked, Vec<String>)> {
    compared(engine, root, manifest, cloud, names, Proof::Checksum)
}

/// [`arrived`], by what `proof` takes.
fn compared(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    cloud: &Cloud,
    names: &[String],
    proof: Proof,
) -> anyhow::Result<(Checked, Vec<String>)> {
    let mut locals = Vec::new();
    let mut absent = Vec::new();
    let mut linked = Vec::new();
    for name in names {
        if !files::parents_are_real(root, name) {
            let why = "a folder on the way to it is now a link, which leads outside the folder";
            linked.push((name.clone(), why.to_string()));
            continue;
        }
        // Only the file itself: a folder of that name here isn't it.
        match files::walk(root, name)?
            .into_iter()
            .find(|local| &local.path == name)
        {
            Some(local) => locals.push(local),
            None => absent.push(name.clone()),
        }
    }
    // `record` looks them up by path.
    locals.sort_by(|a, b| a.path.cmp(&b.path));
    let present: Vec<String> = locals.iter().map(|l| l.path.clone()).collect();
    // The version each copy was, before the file here has a time of its own.
    let read: Vec<Option<Version>> = present
        .iter()
        .map(|path| manifest.files.get(path)?.version(&cloud.name))
        .collect();
    let results = engine.check(cloud, root, &present, proof)?;
    let mut checked = record(manifest, &cloud.name, &locals, &results, None);
    for (path, read) in present.iter().zip(read) {
        if let (Some(read), Some(entry)) = (read, manifest.files.get_mut(path))
            && checked.same.contains(path)
        {
            entry.arrived(read);
        }
    }
    stamp(engine, manifest, cloud, &checked.same);
    checked.errors.extend(linked);
    Ok((checked, absent))
}
