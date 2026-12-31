//! A push: the files to send, each sent to every cloud and checked, and
//! what the manifest records of it.

use std::iter::Peekable;
use std::path::PathBuf;

use super::cleaning::{inside, listed_folders, written_in};
use super::*;
use crate::clouds::Kind;
use crate::constants::{LISTED_AT_ONCE, RUN_BYTES, RUN_FILES, SMALL_AT_ONCE};
use crate::engine::Sent;
use crate::gathered::Gathered;

/// How a push or a check went on one cloud.
#[derive(Debug, Default)]
pub struct Checked {
    pub cloud: String,
    pub same: Vec<String>,
    pub missing: Vec<String>,
    pub differs: Vec<String>,
    pub errors: Vec<(String, String)>,
    /// Of `same`, those a pull brought: the others were here.
    pub came: Vec<String>,
    /// Archived files whose restore hasn't finished (pull).
    pub waiting: Vec<String>,
    /// The engine's error, when sending failed for some files.
    pub failed: Option<String>,
    /// Files push skipped: unchanged here since their copy there was
    /// checked.
    pub unchanged: usize,
}

impl Checked {
    pub fn all_same(&self) -> bool {
        self.missing.is_empty() && self.differs.is_empty() && self.errors.is_empty()
    }

    /// Adds what a later run of the same push found.
    fn add(&mut self, later: Self) {
        self.same.extend(later.same);
        self.missing.extend(later.missing);
        self.differs.extend(later.differs);
        self.errors.extend(later.errors);
        self.failed = self.failed.take().or(later.failed);
    }
}

/// The files here under each of `paths` (in the bucket), without repeats.
/// A path with none is the person's to fix, refused with `again`, the
/// command that names one that has files.
pub fn locals(
    root: &Path,
    paths: &[String],
    again: link_format::Command,
) -> anyhow::Result<Vec<Local>> {
    use link_format::{Exit, Foreign, Report, prose, sentence};
    let mut all: Vec<Local> = Vec::new();
    for path in paths {
        let found = files::walk(root, path)?;
        if found.is_empty() {
            let shown = if path.is_empty() { "the bucket" } else { path };
            let root = link_format::Path::new(root);
            // The storage push journey's grade: "nothing to do: photos/2019
            // has no files in ~/Link/Drive" ended on `lnk storage list`,
            // which can't fix a path.
            return Err(crate::said::said(
                Report::error(sentence!(
                    "{} has no files in {}.",
                    Foreign::new(shown),
                    root.clone()
                ))
                .why(prose!(
                    "A path starts in {} unless you're in another of Link's folders.",
                    root
                ))
                .exit(Exit::Usage)
                .next(again, "name a folder there that holds files"),
            ));
        }
        all.extend(found);
    }
    all.sort_by(|a, b| a.path.cmp(&b.path));
    all.dedup_by(|a, b| a.path == b.path);
    Ok(all)
}

/// Records what a check found for `cloud`. `class` is the storage class
/// files were just sent with, for copies that are new.
/// `locals` is sorted by path.
pub(super) fn record(
    manifest: &mut Manifest,
    cloud: &str,
    locals: &[Local],
    results: &[(String, Found)],
    class: Option<&str>,
) -> Checked {
    let mut checked = Checked {
        cloud: cloud.to_string(),
        ..Checked::default()
    };
    let now = files::now();
    for (path, found) in results {
        let Ok(at) = locals.binary_search_by(|l| l.path.as_str().cmp(path)) else {
            continue;
        };
        let local = &locals[at];
        let entry = manifest.files.entry(path.clone()).or_default();
        let nanos = subsec(local);
        // Whether a check, or a listing's class, knew the copy before.
        let known = entry
            .clouds
            .get(cloud)
            .is_some_and(|copy| copy.checked.is_some() || copy.class.is_some());
        // A copy checked against what the file was isn't checked against
        // what it is, this cloud's too until its answer below says so: one
        // that failed would else be skipped as unchanged from here on.
        entry.becomes(local.size, local.modified, nanos);
        match found {
            Found::Same => {
                let old = entry.clouds.get(cloud);
                let class = match old {
                    Some(old) if known => old.class.clone(),
                    _ => class.map(str::to_string),
                };
                entry.clouds.insert(
                    cloud.to_string(),
                    Copy {
                        size: local.size,
                        checked: Some(now),
                        differs: false,
                        class,
                        ..Copy::default()
                    },
                );
                checked.same.push(path.clone());
            }
            Found::Missing => {
                entry.clouds.remove(cloud);
                checked.missing.push(path.clone());
            }
            Found::Differs => {
                let copy = entry.clouds.entry(cloud.to_string()).or_default();
                match copy.checked {
                    // The same file it was checked against, and not now.
                    Some(_) => copy.written_again(),
                    None => copy.differs = true,
                }
                checked.differs.push(path.clone());
            }
            Found::Error(why) => {
                // What was sent, if it was, may be another version: its
                // listing then says that it was written again.
                entry.uncheck(cloud);
                checked.errors.push((path.clone(), why.clone()));
            }
        }
        if entry.clouds.is_empty() {
            manifest.files.remove(path);
        }
    }
    checked
}

/// Keeps how `cloud` lists each of `same`, the copies a check just
/// proved the same as the files here ([`Copy::stamp`]). A listing that
/// fails is said, and those copies are then as ones only seen in a
/// listing, not checked: nothing could tell a later change, so the next
/// push checks them again.
pub(super) fn stamp(engine: &dyn Engine, manifest: &mut Manifest, cloud: &Cloud, same: &[String]) {
    if same.is_empty() {
        return;
    }
    let stamps = match engine.stamps(cloud, same) {
        Ok(stamps) => Some(stamps),
        Err(err) => {
            crate::said::warn(
                link_format::sentence!(
                    "{} couldn't be listed after its check, so the next push checks its copies again.",
                    link_format::Name::new("storage", cloud.name.clone())
                ),
                &err,
            );
            None
        }
    };
    for path in same {
        if let Some(copy) = manifest
            .files
            .get_mut(path)
            .and_then(|entry| entry.clouds.get_mut(&cloud.name))
        {
            match &stamps {
                Some(stamps) => copy.stamp = stamps.get(path).cloned(),
                None => (copy.checked, copy.stamp) = (None, None),
            }
        }
    }
}

/// How `push` sends files.
#[derive(Debug, Clone, Default)]
pub struct Push {
    /// Replace copies that differ from the files here.
    pub replace: bool,
    /// Store them in each cloud's archive tier.
    pub archive: bool,
    /// More flags for the engine, as the user gave them.
    pub flags: Vec<String>,
    /// Send and check every file, even those unchanged since their copy
    /// was checked.
    pub all: bool,
    /// Where to gather the files first ([`Gathered`]), for a folder
    /// another program may be writing in: none sends them from it.
    pub gather: Option<std::path::PathBuf>,
}

/// The nanoseconds of `local`'s modification time within its second.
fn subsec(local: &Local) -> u32 {
    (local.stamp.nanos % 1_000_000_000) as u32
}

/// Whether `local` is as it was when its copy in `cloud` was checked, by
/// size and modification time to the nanosecond, so push can skip it.
fn unchanged(manifest: &Manifest, cloud: &str, local: &Local) -> bool {
    manifest.files.get(&local.path).is_some_and(|entry| {
        entry.size == local.size
            && entry.modified == local.modified
            && entry.modified != 0
            && entry.nanos == subsec(local)
            && entry.clouds.get(cloud).is_some_and(|copy| {
                copy.checked.is_some() && !copy.differs && copy.size == local.size
            })
    })
}

/// Of `asked`, copies checked before, those `cloud` has as they were, in
/// the folders `under`, reading none. A few are asked for by name, which
/// says all their check kept. More are looked for in one listing, as an
/// unchanged push has to stay quick: S3's gives each copy's size and when
/// the storage wrote it, which is after its check for one replaced since.
fn standing(
    engine: &dyn Engine,
    manifest: &Manifest,
    cloud: &Cloud,
    under: &[String],
    asked: &[String],
) -> anyhow::Result<std::collections::HashSet<String>> {
    let copy = |path: &str| manifest.files.get(path)?.clouds.get(&cloud.name);
    let held = manifest.files.iter().filter(|(path, entry)| {
        entry.clouds.contains_key(&cloud.name) && under.iter().any(|folder| inside(path, folder))
    });
    let listing = held.count().div_ceil(LISTED_AT_ONCE);
    let named = cloud.kind == Kind::Drive || asked.len().div_ceil(SMALL_AT_ONCE) <= listing;
    if !named && let Some(now) = written_in(engine, cloud, under)? {
        let stands = |path: &str| {
            let (copy, now) = (copy(path)?, now.get(path)?);
            let written = link_format::time::parse_rfc3339(&now.at)?;
            let checked = std::time::UNIX_EPOCH + std::time::Duration::from_secs(copy.checked?);
            Some(now.size == copy.size && written <= checked)
        };
        let stand = asked.iter().filter(|path| stands(path) == Some(true));
        return Ok(stand.cloned().collect());
    }
    let mut now = std::collections::HashMap::new();
    if named {
        now = engine.stamps(cloud, asked)?;
    } else {
        for folder in under {
            let listed = engine.list(cloud, folder)?.into_iter();
            now.extend(listed.filter_map(|one| Some((one.path, one.stamp?))));
        }
    }
    let stands = |path: &str| {
        let now = now.get(path)?;
        let then = copy(path)?.stamp.as_ref();
        Some(then.is_none_or(|then| then == now))
    };
    let stand = asked.iter().filter(|path| stands(path) == Some(true));
    Ok(stand.cloned().collect())
}

/// Of `locals`, those a push skips in `cloud`: only those whose copy is
/// there as it was checked ([`standing`]). Another machine, a rule of the
/// bucket's or its console may have deleted or replaced one since, and a
/// disk copied from another says it's the same drive, and may lack what
/// the other was sent.
fn skipped<'a>(
    engine: &dyn Engine,
    manifest: &Manifest,
    cloud: &Cloud,
    under: &[String],
    locals: &'a [Local],
) -> std::collections::HashSet<&'a str> {
    let mut skipped: std::collections::HashSet<&str> = locals
        .iter()
        .filter(|local| unchanged(manifest, &cloud.name, local))
        .map(|local| local.path.as_str())
        .collect();
    if skipped.is_empty() {
        return skipped;
    }
    let asked: Vec<String> = skipped.iter().map(|path| path.to_string()).collect();
    match standing(engine, manifest, cloud, under, &asked) {
        Ok(stand) => skipped.retain(|path| stand.contains(*path)),
        Err(err) => {
            crate::said::warn(
                link_format::sentence!(
                    "{} couldn't be asked for the copies it has, so every file is checked there.",
                    link_format::Name::new("storage", cloud.name.clone())
                ),
                &err,
            );
            skipped.clear();
        }
    }
    skipped
}

/// Where a push's files are sent from, a run at a time.
pub(super) enum Source<'a> {
    /// Copies Link makes of each run's.
    Copies(Gathered),
    /// The folder they're in.
    Here(&'a Path),
}

impl Source<'_> {
    /// The next run of `files`, those of `locals`: as many as are sent,
    /// checked and recorded before the next.
    fn run<'f>(
        &mut self,
        files: &mut Peekable<impl Iterator<Item = &'f str>>,
        locals: &[Local],
    ) -> anyhow::Result<Vec<&'f str>> {
        if let Self::Copies(gathered) = self {
            return gathered.part(files);
        }
        let mut run = Vec::new();
        let mut bytes = 0u64;
        while let Some(file) = files.peek().copied() {
            let size = local_of(locals, file).map_or(0, |local| local.size);
            bytes = bytes.saturating_add(size);
            if !run.is_empty() && (run.len() >= RUN_FILES || bytes > RUN_BYTES) {
                break;
            }
            run.push(file);
            files.next();
        }
        Ok(run)
    }

    /// The folder the engine is to send from.
    fn root(&self) -> PathBuf {
        match self {
            Self::Copies(gathered) => gathered.root(),
            Self::Here(root) => root.to_path_buf(),
        }
    }

    /// Whether what was sent of `local` is what the push looked at.
    fn took(&self, local: &Local) -> bool {
        match self {
            Self::Copies(gathered) => gathered.took(local),
            Self::Here(root) => still(root, local),
        }
    }
}

/// `file` among `locals`, which are sorted by path.
fn local_of<'a>(locals: &'a [Local], file: &str) -> Option<&'a Local> {
    let at = locals
        .binary_search_by(|l| l.path.as_str().cmp(file))
        .ok()?;
    locals.get(at)
}

/// Sends each of `sending` from `source` and checks it, a run at a time,
/// `done` told each cloud's answers for the run, by its place, before the
/// next. A run that can't be gathered is each cloud's failure, past what
/// was sent before it, and a cloud whose check failed is sent no more.
pub(super) fn sent_in_runs(
    engine: &dyn Engine,
    mut source: Source,
    sending: &[Sending],
    locals: &[Local],
    done: &mut dyn FnMut(usize, Sent) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let all: std::collections::BTreeSet<&str> = sending
        .iter()
        .flat_map(|one| one.files.iter().map(String::as_str))
        .collect();
    let mut files = all.iter().copied().peekable();
    let mut going = vec![true; sending.len()];
    let mut first = true;
    // Both are sorted by path.
    let of = |one: &Sending, run: &[&str]| -> Vec<String> {
        let its = |file: &&&str| one.files.binary_search_by(|f| f.as_str().cmp(file)).is_ok();
        run.iter()
            .filter(its)
            .map(|file| file.to_string())
            .collect()
    };
    while files.peek().is_some() && going.contains(&true) {
        let run = match source.run(&mut files, locals) {
            Ok(run) => run,
            Err(err) if first => return Err(err),
            Err(err) => {
                // What went before it is there, and recorded.
                let why = format!("{err:#}");
                let rest: Vec<&str> = files.collect();
                for (at, one) in sending.iter().enumerate().filter(|(at, _)| going[*at]) {
                    let failed = of(one, &rest).into_iter();
                    let sent = Sent {
                        failed: None,
                        checked: Ok(failed.map(|f| (f, Found::Error(why.clone()))).collect()),
                    };
                    done(at, sent)?;
                }
                return Ok(());
            }
        };
        first = false;
        let (places, of_run): (Vec<usize>, Vec<Sending>) = sending
            .iter()
            .enumerate()
            .filter(|(at, _)| going[*at])
            .map(|(at, one)| {
                let files = of(one, &run);
                let sending = Sending {
                    cloud: one.cloud,
                    files,
                    upload: one.upload.clone(),
                };
                (at, sending)
            })
            .filter(|(_, one)| !one.files.is_empty())
            .unzip();
        let answers = engine.send_and_check(&source.root(), &of_run);
        anyhow::ensure!(
            answers.len() == places.len(),
            "the engine answered for {} of {} clouds",
            answers.len(),
            places.len()
        );
        for (at, mut sent) in places.into_iter().zip(answers) {
            unless_written(&|local| source.took(local), locals, &mut sent);
            going[at] = sent.checked.is_ok();
            done(at, sent)?;
        }
    }
    Ok(())
}

/// Whether the file at `local`'s path in `root` is as `local` has it.
fn still(root: &Path, local: &Local) -> bool {
    std::fs::symlink_metadata(root.join(&local.path))
        .is_ok_and(|now| now.len() == local.size && files::Stamp::of(&now) == local.stamp)
}

/// Takes back `sent`'s answer for each file that wasn't sent `as_looked`,
/// as `locals` (sorted by path) has it: what its cloud holds may not be
/// the version the push looked at.
fn unless_written(as_looked: &dyn Fn(&Local) -> bool, locals: &[Local], sent: &mut Sent) {
    let Ok(checked) = &mut sent.checked else {
        return;
    };
    for (path, found) in checked.iter_mut().filter(|(_, f)| *f == Found::Same) {
        let looked = locals.binary_search_by(|l| l.path.as_str().cmp(path));
        if !looked.is_ok_and(|at| as_looked(&locals[at])) {
            *found = Found::Error("it changed as it was sent, so push it again".into());
        }
    }
}

/// `lnk storage push`: sends the files under `paths` to each of `clouds`,
/// then checks what it sent and records what's there. A file unchanged
/// since its copy in a cloud was checked is skipped there, unless `all`.
/// They go a run at a time, `keep` saving the manifest after each, so one
/// that's stopped is asked again only for its last run.
pub fn push(
    engine: &dyn Engine,
    root: &Path,
    manifest: &mut Manifest,
    clouds: &[Cloud],
    paths: &[String],
    options: &Push,
    keep: &dyn Fn(&Manifest) -> anyhow::Result<()>,
) -> anyhow::Result<Vec<Checked>> {
    let locals = locals(root, paths, link_format::cmd!("lnk storage push <folder>"))?;
    if options.archive
        && let Some(cloud) = clouds.iter().find(|c| c.kind.archive_class().is_none())
    {
        bail!(
            "{} has no archive tier: push --archive --cloud one of your aws or gcp clouds",
            cloud.name
        );
    }
    // Each cloud's files: those changed since their copy there was
    // checked, unless all.
    let mut reports = Vec::new();
    // Each part sent, and its report's place in `reports`.
    let mut sending = Vec::new();
    let mut places = Vec::new();
    let under = listed_folders(paths, &locals);
    for cloud in clouds {
        let skipped = match options.all {
            true => Default::default(),
            false => skipped(engine, manifest, cloud, &under, &locals),
        };
        let names: Vec<String> = locals
            .iter()
            .filter(|l| !skipped.contains(l.path.as_str()))
            .map(|l| l.path.clone())
            .collect();
        let unchanged = locals.len() - names.len();
        reports.push(Checked {
            cloud: cloud.name.clone(),
            unchanged,
            ..Checked::default()
        });
        if names.is_empty() {
            continue;
        }
        let class = if options.archive {
            cloud.kind.archive_class()
        } else {
            None
        };
        places.push(reports.len() - 1);
        sending.push(Sending {
            cloud,
            files: names,
            upload: Upload {
                replace: options.replace,
                whatever: false,
                class: class.map(str::to_string),
                flags: options.flags.clone(),
            },
        });
    }
    if sending.is_empty() {
        return Ok(reports);
    }
    let source = match &options.gather {
        Some(at) => Source::Copies(Gathered::new(at.clone(), root)?),
        None => Source::Here(root),
    };
    // Recorded one cloud after another, each into the same manifest, so
    // no cloud's record is lost; a cloud whose check failed records
    // nothing more, and the first such failure is the push's.
    let mut error = None;
    sent_in_runs(engine, source, &sending, &locals, &mut |at, sent| {
        let one = &sending[at];
        let results = match sent.checked {
            Ok(results) => results,
            Err(err) => {
                error.get_or_insert(err);
                return Ok(());
            }
        };
        let class = one.upload.class.as_deref();
        let mut report = record(manifest, &one.cloud.name, &locals, &results, class);
        stamp(engine, manifest, one.cloud, &report.same);
        report.failed = sent.failed.map(|e| e.to_string());
        reports[places[at]].add(report);
        keep(manifest)
    })?;
    match error {
        Some(err) => Err(err),
        None => Ok(reports),
    }
}
