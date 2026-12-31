//! `lnk upgrade` and `lnk upgrade --check`: this `lnk`, how it was
//! installed, and the versions of it and its modules.

pub(super) use link_core::release::version_of;
use link_files::upgrade::Change;
use link_format::{Count, Note};

use super::*;
use crate::changing::{self, Changing, Work};

mod before;
mod migrating;
mod retiring;
pub(super) mod within;

use before::Before;
use retiring::retire;

/// This program, its links resolved.
pub(super) fn this_lnk() -> anyhow::Result<PathBuf> {
    let exe = link_secretive::process::program()?;
    Ok(exe.canonicalize().unwrap_or(exe))
}

/// How the lnk at `exe` was installed, from where it lives.
pub(super) fn installed_how(exe: &Path) -> &'static str {
    let dir = exe.parent().unwrap_or(exe);
    if exe.components().any(|c| c.as_os_str() == "Cellar") {
        "Homebrew"
    } else if dir.ends_with(".cargo/bin") {
        "cargo install"
    } else if dir.ends_with("target/debug") || dir.ends_with("target/release") {
        "a build, not installed"
    } else {
        "installed"
    }
}

/// The other lnks on the PATH than `exe`, in PATH order.
pub(super) fn other_lnks(exe: &Path) -> Vec<PathBuf> {
    let name = format!("lnk{}", std::env::consts::EXE_SUFFIX);
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.is_absolute())
    {
        let path = dir.join(&name);
        let Ok(real) = path.canonicalize() else {
            continue;
        };
        if real.is_file() && real != exe && !found.contains(&real) {
            found.push(real);
        }
    }
    found
}

/// Replaces this lnk and its installed modules with a release, in place.
/// Nothing is installed unless the release's checksum list is signed by a
/// key built into this binary (`link_core::release`), so a tampered
/// release is refused. Nothing is downloaded when the release is the
/// version already installed, modules and all. Root's copies of module
/// programs follow ([`root_programs::follow`]), asked first in a terminal,
/// without asking with `yes`, and named as next steps otherwise.
pub(super) async fn upgrade(
    out: &mut Out,
    version: Option<link_version::Version>,
    yes: bool,
) -> Result<Done, Report> {
    let (exe, dir) = install_dir()?;
    let followed = release::Followed::here().map_err(|err| {
        failed(
            sentence!("The upgrade failed; the installed lnk was left unchanged."),
            err,
        )
    })?;
    if let Some(copy) = followed.filter(|f| f.lacks(version.as_ref())) {
        return Err(Report::error(sentence!(
            "{} {} follows this machine's copy of its release, in {}, which holds no other.",
            Product::new("lnk"),
            Version::new(env!("CARGO_PKG_VERSION")),
            link_format::clean(&copy.into_source().to_string())
        ))
        .next(
            cmd!("lnk box create <cloud> --bundle <bundle>"),
            phrase!("on your own machine, make the box again from a new bundle"),
        ));
    }
    let changing = Changing::begin(match &version {
        Some(version) => lnk_command(["upgrade", &version.to_string()]),
        None => cmd!("lnk upgrade"),
    })?;
    changing.sweep();
    for kept in before::earlier()? {
        if before::holds_no_copy(&kept)? {
            out.block(Note(sentence!(
                "{} lists what an upgrade that was killed stopped: delete it once you've read this.",
                Shown::new(&kept)
            )));
        } else {
            out.block(Note(sentence!(
                "{} holds copies of files an upgrade that failed or was killed changed, each at \
                 its own path in it: put back any you miss, then delete it.",
                Shown::new(&kept)
            )));
        }
        let stopped = before::stopped(&kept)?;
        if !stopped.is_empty() {
            for stops in &stopped {
                out.block(Note(format::Sentence::adopt(stops)));
            }
            out.block(Note(sentence!(
                "That upgrade stopped them: start again any that still don't run."
            )));
        }
    }
    let base = release::base(&release::Source::here()?, version.as_ref())?;
    out.block(format::Progress::new(phrase!(
        "Upgrading {} (currently {})",
        Shown::new(&exe),
        Version::new(env!("CARGO_PKG_VERSION"))
    )));
    let opening = out.activity(phrase!("Checking the release's signature"));
    let release = Release::open(&base, &release::trusted_signers()).await;
    drop(opening);
    let release = release.map_err(|err| {
        failed(
            sentence!("The upgrade failed; the installed lnk was left unchanged."),
            err,
        )
        .next(
            cmd!("lnk upgrade --check"),
            phrase!("see whether a newer release is out"),
        )
    })?;
    out.block(Note(sentence!("Signature verified.")));
    // The release's signed version, before any archive.
    let current = link_version::version();
    let said = release::check_installable(
        release
            .version()
            .await
            .within("reading the release's version")?,
        version.as_ref(),
        Some(&current),
    )?;
    // Read before any file changes: once the release's programs have
    // converted the files, this lnk reads none of them. Where a newer
    // release converted them already, installing it is the way out, and
    // it upgrades the modules from outside Link.
    let pinned = match outside::Pinned::load() {
        Err(err) if said != current && link_files::schema::is_newer(&err) => None,
        pinned => Some(pinned?),
    };
    let (done, installed) = if said == current && current_here(&dir) {
        let done = Done::success(sentence!(
            "{} {} and its modules are this release already: nothing downloaded.",
            Product::new("lnk"),
            Version::new(current.to_string())
        ));
        // What an earlier upgrade left of its changes is finished: the
        // programs it renamed or removed, then the files.
        let history = link_cli::history::release();
        let incoming = link_cli::registry();
        let (renamed, removed) = retiring::retired(&history, incoming, &dir, pinned.as_ref())
            .within("reading this release's renamed modules")?;
        retire(out, incoming, &dir, &renamed, &removed)
            .within("finishing an earlier upgrade's removals")?;
        match finish(out, &exe, &dir, yes)? {
            Some(plan) => (migrating::next(done, &plan), false),
            None => return Ok(Done::success(sentence!("Nothing changed."))),
        }
    } else {
        match install(out, &release, &said, &exe, &dir, pinned.as_ref(), yes).await? {
            Some(done) => (done, true),
            None => {
                return Ok(Done::success(sentence!(
                    "Nothing installed: {} {} and its modules are as they were.",
                    Product::new("lnk"),
                    Version::new(current.to_string())
                )));
            }
        }
    };
    // Those from outside Link, each from its own place, when no version
    // was asked for (which is Link's).
    let done = match (&pinned, &version) {
        (Some(pinned), None) => {
            outside::upgrade(out, &dir, pinned).await?;
            done
        }
        (None, None) => done.next(
            cmd!("lnk upgrade"),
            phrase!("upgrade the modules from outside Link too"),
        ),
        (_, Some(_)) => done,
    };
    // An install noted them before its release's programs changed a file.
    if !installed {
        outside::note_strays(out, &dir, &[])?;
    }
    drop(changing);
    let left = root_programs::follow(out, &exe, &dir, yes)?;
    Ok(left.into_iter().fold(done, |done, command| {
        done.next(command, phrase!("bring root's copy to the new build"))
    }))
}

/// Whether every Link module in `dir` is this lnk's version, under its
/// own name: then a release of this version changes nothing.
fn current_here(dir: &Path) -> bool {
    let current = link_version::version();
    registry::installed(&registry::REGISTRY, dir)
        .into_iter()
        .all(|module| {
            version_of(&dir.join(&registry::REGISTRY[module].component.program))
                .is_ok_and(|found| found == current)
        })
}

/// The changes the installed programs still have to make, made after
/// the person's yes: the plan, `None` when they said no.
fn finish(out: &mut Out, exe: &Path, dir: &Path, yes: bool) -> Result<Option<Vec<Change>>, Report> {
    let programs: Vec<PathBuf> = std::iter::once(exe.to_path_buf())
        .chain(
            registry::installed(&registry::REGISTRY, dir)
                .into_iter()
                .map(|module| dir.join(&registry::REGISTRY[module].component.program)),
        )
        .collect();
    let unfinished = |err| {
        failed(sentence!("Couldn't finish the files' changes."), err)
            .next(cmd!("lnk upgrade"), phrase!("try again"))
    };
    let (plan, spoken) = migrating::plan(&programs).map_err(unfinished)?;
    if plan.is_empty() {
        // A transfer an earlier run started, and the person agreed to, is
        // finished though nothing else is planned.
        let roots = link_files::upgrade::roots().map_err(unfinished)?;
        if link_files::upgrade::under_way(&roots).map_err(unfinished)? {
            migrating::apply(&programs, &spoken, &plan).map_err(unfinished)?;
        }
        return Ok(Some(plan));
    }
    if !migrating::agreed(out, None, &plan, yes)? {
        return Ok(None);
    }
    let before = Before::begin().map_err(unfinished)?;
    let mut stopped = Vec::new();
    let made = migrating::stop_readers(&programs[1..], |_| None, &plan, &before, &mut stopped)
        .and_then(|()| migrating::apply(&programs, &spoken, &plan));
    // What stopped is said below, whichever way it went.
    before.forget();
    let made = match made {
        Ok(made) => made,
        Err(err) => {
            migrating::say_stopped(out, &stopped);
            return Err(unfinished(err));
        }
    };
    migrating::said(out, &made, &stopped);
    Ok(Some(plan))
}

/// Installs `release`, which says it is `said`, once the person agrees
/// to it and to what its programs will change: its core in place of
/// `exe`, and the modules in `dir` as its own registry selects them,
/// noting the programs there that are neither Link's nor from outside.
/// `None` when they said no, and nothing's installed.
async fn install(
    out: &mut Out,
    release: &Release,
    said: &link_version::Version,
    exe: &Path,
    dir: &Path,
    pinned: Option<&outside::Pinned>,
    yes: bool,
) -> Result<Option<Done>, Report> {
    // The incoming core supplies the incoming release's registry and migrations.
    let work = Work::new(dir, changing::UPGRADE)?;
    let result = install_from(out, release, said, exe, work.path(), pinned, yes).await;
    drop(work);
    let Some((installed, plan)) = result? else {
        return Ok(None);
    };
    let done = Done::success(sentence!(
        "Installed {} {}, and its modules: {}.",
        Product::new("lnk"),
        Version::new(said.to_string()),
        Value::List(
            installed
                .iter()
                .map(|p| Value::from(module_name(p)))
                .collect()
        )
    ));
    Ok(Some(migrating::next(done, &plan)))
}

/// [`install`], downloading into `work`: the modules it put and what
/// its programs planned.
async fn install_from(
    out: &mut Out,
    release: &Release,
    said: &link_version::Version,
    exe: &Path,
    work: &Path,
    pinned: Option<&outside::Pinned>,
    yes: bool,
) -> Result<Option<(Vec<String>, Vec<Change>)>, Report> {
    let dir = exe.parent().within("finding lnk's folder")?;
    // A refusal naming a bridge release is answered by upgrading there
    // first: the same upgrade again would be refused again.
    // Everything here comes before the first change.
    let refused = |err: anyhow::Error| {
        let bridge = bridge(&err);
        let unwritable = err
            .downcast_ref::<before::Unwritable>()
            .and_then(|unwritable| Some((unwritable.folder.clone(), unwritable.fix?)));
        let mut report = failed(
            sentence!(
                "The upgrade failed; the downloaded work folder was removed, and {} {} and your files are as they were.",
                Product::new("lnk"),
                Version::new(link_version::version().to_string())
            ),
            err,
        );
        if let Some((folder, fix)) = unwritable {
            let folder = format::Path::new(&folder);
            let command = match fix {
                before::Fix::Mode => cmd!("chmod u+w {}", folder),
                before::Fix::Owner => {
                    // One with no name to give is put right by its ID.
                    let me = link_machine::machine::user_name()
                        .unwrap_or_else(|| link_machine::machine::user_id().to_string());
                    cmd!("sudo chown {} {}", link_format::clean(&me), folder)
                }
            };
            report = report.next(command, phrase!("let yourself write there"));
        }
        match bridge {
            Some(bridge) => report.next(
                lnk_command(["upgrade", &bridge]),
                phrase!("upgrade to the bridge release first"),
            ),
            None => report.next(cmd!("lnk upgrade"), phrase!("try the upgrade again")),
        }
    };
    let fetched = fetch(out, release, said, dir, work, pinned)
        .await
        .map_err(refused)?;
    let incoming = |module: &String| work.join(&fetched.incoming[module].component.program);
    let programs: Vec<PathBuf> = std::iter::once(work.join("lnk"))
        .chain(fetched.selected.iter().map(incoming))
        .collect();
    let (plan, spoken) = migrating::plan(&programs).map_err(refused)?;
    let installing = sentence!(
        "Installs {} {} and its modules: {}.",
        Product::new("lnk"),
        Version::new(said.to_string()),
        Value::List(
            fetched
                .selected
                .iter()
                .map(|p| Value::from(module_name(p)))
                .collect()
        )
    );
    // An older release reads no file a newer one wrote: its programs
    // name each such file in the plan, kept as it is, before the yes.
    if *said < link_version::version() {
        out.block(Note(sentence!(
            "{} {} came before this one: each file it can't read stays as it is, named below.",
            Product::new("lnk"),
            Version::new(said.to_string())
        )));
        for module in registry::installed(&registry::REGISTRY, dir) {
            if !fetched.incoming.contains_key(module) {
                out.block(Note(sentence!(
                    "{} {} has no {} module, so it stays at {}: {} removes it.",
                    Product::new("lnk"),
                    Version::new(said.to_string()),
                    module_name(module),
                    Version::new(link_version::version().to_string()),
                    lnk_command(["module", "remove", module])
                )));
            }
        }
    }
    if !migrating::agreed(out, Some(installing), &plan, yes)? {
        return Ok(None);
    }
    // Nothing is put in place until every change is made: the older
    // release's own programs stop what they run, then each file the
    // release writes and each program it replaces is kept as it is now
    // that nothing writes it, and the release's programs make the changes
    // from the work folder, so a step that fails puts everything back.
    let mut before = Before::begin().map_err(refused)?;
    let mut stopped = Vec::new();
    let new = |program: &Path| {
        let new = work.join(program.file_name()?);
        new.is_file().then_some(new)
    };
    let older = older(dir, &fetched);
    let kept = migrating::stop_readers(&older, new, &plan, &before, &mut stopped)
        .and_then(|()| before::keep(&mut before, &fetched, &plan, exe, dir));
    let agreed = match kept {
        Ok(agreed) => agreed,
        // Nothing changed yet.
        Err(err) => {
            before.forget();
            migrating::say_stopped(out, &stopped);
            return Err(refused(err));
        }
    };
    // The new release shows the notes of every release since this one.
    link_core::update::upgrading_from(&link_version::version());
    // The programs that are neither Link's nor from outside are noted
    // while this release still reads the settings they're noted in.
    let link: Vec<String> = fetched
        .selected
        .iter()
        .cloned()
        .chain(
            fetched
                .renamed
                .iter()
                .map(|(program, _)| program)
                .chain(fetched.removed.iter().map(|(program, _)| program))
                .map(|program| program.strip_prefix("lnk-").unwrap_or(program).to_string()),
        )
        .collect();
    let noted = match outside::Pinned::load() {
        // Settings a newer release wrote are its own to note them in.
        Err(err) if link_files::schema::is_newer(&err) => Ok(()),
        pinned => pinned.and_then(|pinned| {
            let strays = outside::strays(dir, &pinned, &link);
            outside::note(out, &pinned, strays)
        }),
    };
    let made = noted.and_then(|()| migrating::apply(&programs, &spoken, &agreed));
    before.converted();
    let made = made.and_then(|made| put(out, &fetched, exe, dir, work).map(|()| made));
    let made = match made {
        Ok(made) => made,
        Err(err) => {
            let until = std::time::Instant::now() + link_files::upgrade::LOCKS_WAIT;
            let left = before.restore(out, until);
            migrating::say_stopped(out, &stopped);
            return Err(put_back(err, &left));
        }
    };
    before.forget();
    migrating::said(out, &made, &stopped);
    // What a module runs isn't stopped unless its files changed: one that
    // runs something is asked what, as its removal would be.
    let running: Vec<PathBuf> = fetched
        .selected
        .iter()
        .filter(|module| fetched.incoming[*module].removal.is_some())
        .map(|module| dir.join(&fetched.incoming[module].component.program))
        .collect();
    restarts(out, &running);
    Ok(Some((fetched.selected, plan)))
}

/// What a failed upgrade ends with, once what it changed was put back but
/// for `left`, each path with where its copy is and why.
fn put_back(err: anyhow::Error, left: &[String]) -> Report {
    let lnk = Product::new("lnk");
    let version = Version::new(link_version::version().to_string());
    if left.is_empty() {
        return failed(
            sentence!(
                "The upgrade failed; {} {} and your files are as they were.",
                lnk,
                version
            ),
            err,
        )
        .next(cmd!("lnk upgrade"), phrase!("try the upgrade again"));
    }
    failed(
        sentence!("The upgrade failed, and not everything could be put back as it was."),
        err.context(format!(
            "couldn't put back {}",
            link_format::clean(&left.join("; "))
        )),
    )
    .next(
        cmd!("lnk upgrade"),
        phrase!("try the upgrade again, once you put back what's named here from its copy"),
    )
}

/// The older release's programs in `dir`, which stop what they run
/// before any file changes: each of this release's modules installed,
/// and each the incoming release renames or removes.
fn older(dir: &Path, fetched: &Fetched) -> Vec<PathBuf> {
    let mut programs: Vec<PathBuf> = registry::installed(&registry::REGISTRY, dir)
        .into_iter()
        .map(|module| dir.join(&registry::REGISTRY[module].component.program))
        .collect();
    for program in fetched
        .renamed
        .iter()
        .map(|(program, _)| program)
        .chain(fetched.removed.iter().map(|(program, _)| program))
    {
        let path = dir.join(program);
        if path.is_file() && !programs.contains(&path) {
            programs.push(path);
        }
    }
    programs
}

/// Names each thing `programs`, just put in place, say still runs the
/// program they replaced, with the command its module gives to start it
/// again: it runs the earlier release's programs until then. One that
/// can't say what it runs is named, why it couldn't said as it was asked.
fn restarts(out: &mut Out, programs: &[PathBuf]) {
    for program in programs {
        let Some(running) = crate::installing::running(program) else {
            out.block(Report::warning(sentence!(
                "{} couldn't say what it runs: anything it started before runs the earlier release's programs until it's started again.",
                program.file_name().unwrap_or_default().display().to_string()
            )));
            continue;
        };
        for running in running {
            out.block(Note(sentence!(
                "{} still runs the earlier release's programs: {} starts it on the new ones.",
                link_format::clean(&running.what),
                lnk_command(&running.restart)
            )));
        }
    }
}

/// A release downloaded into its work folder, not yet in place.
struct Fetched {
    /// Its registry.
    incoming: std::collections::BTreeMap<String, link_component::Resolved>,
    /// The modules it installs.
    selected: Vec<String>,
    /// Each module program renamed since, and its module's new ID.
    renamed: Vec<(String, String)>,
    /// Each installed program of a module the release no longer ships,
    /// and its removal.
    removed: Vec<(String, link_spec::history::WireRemoved)>,
}

/// Downloads `release` into `work`, its core and the modules it
/// installs, putting nothing in place.
async fn fetch(
    out: &mut Out,
    release: &Release,
    said: &link_version::Version,
    dir: &Path,
    work: &Path,
    pinned: Option<&outside::Pinned>,
) -> anyhow::Result<Fetched> {
    let wait = out.activity(phrase!("Downloading the new lnk"));
    let asset = release::program_asset("core")?;
    let archive = release.get(&asset).await?;
    drop(wait);
    release::unpack(&archive, &asset, work)?;
    let new = work.join("lnk");
    let new_version = version_of(&new)?;
    ensure!(
        new_version == *said,
        "the release is lnk {said} but holds lnk {new_version}"
    );
    let mut asking = link_secretive::process::command(&new);
    link_component::asking(&mut asking);
    let answer = link_core::answers::Said::shipped().output(
        asking
            .arg(link_cli::REGISTRY_FLAG)
            .stdin(std::process::Stdio::null()),
    )?;
    ensure!(
        answer.status.success(),
        "the downloaded core did not describe its release registry: {}",
        link_format::clean(String::from_utf8_lossy(&answer.stderr).trim())
    );
    let incoming = link_component::parse_registry(&answer.stdout)?;
    let history = incoming_history(&new)?;
    let mut installed = registry::installed(&incoming, dir);
    // A module renamed since: its new name installed in its place.
    let (renamed, removed) = retiring::retired(&history, &incoming, dir, pinned)?;
    for (_, now) in &renamed {
        let now = incoming[now].component.id.as_str();
        if !installed.contains(&now) {
            installed.push(now);
        }
    }
    // Where a newer release's settings can't say which modules are from
    // outside Link, the next upgrade, which can read them, retires these.
    let (renamed, removed) = match pinned {
        Some(_) => (renamed, removed),
        None => Default::default(),
    };
    let selected = link_component::upgrade_programs(&incoming, &installed)?;
    let mut steps = format::Steps::new(selected.len());
    for module in &selected {
        out.step(
            &mut steps,
            phrase!("Downloading the {} module", module_name(module)),
        );
        let asset = release::program_asset(module)?;
        let archive = release.get(&asset).await?;
        release::unpack(&archive, &asset, work)?;
        let program = &incoming[*module].component.program;
        ensure!(
            work.join(program).is_file(),
            "the release archive has no {program}"
        );
    }
    let selected = selected.iter().map(|s| s.to_string()).collect();
    Ok(Fetched {
        incoming,
        selected,
        renamed,
        removed,
    })
}

/// Puts a fetched release's programs in place, from `work`.
fn put(
    out: &mut Out,
    fetched: &Fetched,
    exe: &Path,
    dir: &Path,
    work: &Path,
) -> anyhow::Result<()> {
    let incoming = &fetched.incoming;
    for module in &fetched.selected {
        let program = &incoming[module].component.program;
        release::put(&work.join(program), &dir.join(program))?;
    }
    release::put(&work.join("lnk"), exe)?;
    retire(out, incoming, dir, &fetched.renamed, &fetched.removed)
}

/// The bridge release a protocol refusal in `err` names, the one to
/// upgrade to first, if it's one.
fn bridge(err: &anyhow::Error) -> Option<String> {
    use link_version::protocol::Older;
    err.chain().find_map(|cause| {
        let older = cause.downcast_ref::<Older>().or_else(|| {
            match cause.downcast_ref::<link_version::Unread>() {
                Some(link_version::Unread::Older(older)) => Some(older),
                _ => None,
            }
        });
        older.and_then(|older| older.bridge.clone())
    })
}

/// The incoming core's command history, for the modules it renames and
/// removes.
fn incoming_history(new: &Path) -> anyhow::Result<link_cli::history::Wire> {
    let mut asking = link_secretive::process::command(new);
    link_spec::history::asking(&mut asking);
    let answer = link_core::answers::Said::shipped().output(
        asking
            .arg(link_cli::HISTORY_FLAG)
            .stdin(std::process::Stdio::null()),
    )?;
    ensure!(
        answer.status.success(),
        "the downloaded core did not describe its command history: {}",
        link_format::clean(String::from_utf8_lossy(&answer.stderr).trim())
    );
    let history = link_cli::history::Wire::parse("the downloaded lnk", &answer.stdout)?;
    for renamed in &history.renamed {
        history.name(&renamed.module)?;
    }
    Ok(history)
}

/// `lnk upgrade --check`: whether a newer `lnk` is out ([`check_core`]),
/// and a newer release of each module added from outside Link
/// ([`outside::check`]). Installs nothing. Each is checked whatever the
/// other found, and the check fails when any of them couldn't be made,
/// `lnk`'s own refusal first.
pub(super) async fn check(out: &mut Out) -> Result<Done, Report> {
    let core = check_core(out).await;
    let modules = match install_dir() {
        Ok((_, dir)) => outside::check(out, &dir).await,
        Err(err) => Err(err),
    };
    checked(core, modules)
}

/// What `lnk upgrade --check` ends with, from `lnk`'s own check and how
/// many modules couldn't be checked: `lnk`'s refusal first, then why the
/// modules couldn't be listed, else one naming how many weren't checked,
/// else what `lnk`'s check found.
fn checked(core: Result<Done, Report>, modules: Result<usize, Report>) -> Result<Done, Report> {
    let done = core?;
    let unchecked = modules?;
    if unchecked > 0 {
        return Err(Report::error(sentence!(
            "Couldn't check {} for a newer release.",
            Count::new(unchecked as u64, "module", "modules")
        ))
        .next(cmd!("lnk upgrade --check"), phrase!("try the check again")));
    }
    Ok(done)
}

/// Whether a newer `lnk` is out, by the latest release's signed
/// `VERSION`, written down for the notice `lnk up` and other
/// participating commands give (`link_core::update`). An `lnk`
/// following this machine's copy of its own release, as on a box made
/// from your own build, has nothing later to check for, and says so.
async fn check_core(out: &mut Out) -> Result<Done, Report> {
    let current = link_version::version();
    let followed = release::Followed::here()
        .map_err(|err| failed(sentence!("Couldn't check for a newer lnk."), err))?;
    if let Some(release::Followed::Copy(copy)) = followed {
        link_core::update::record_release(&copy, None);
        return Ok(Done::success(sentence!(
            "{} {} follows this machine's copy of its release, in {}, which holds no later one.",
            Product::new("lnk"),
            Version::new(current.to_string()),
            link_format::clean(&copy.to_string())
        )));
    }
    let source = release::Source::here()?;
    let latest = async {
        let base = release::base(&source, None)?;
        let release = Release::open(&base, &release::trusted_signers()).await?;
        let version = release.version().await?;
        let advisories = release.advisories().await?.affecting(&current);
        anyhow::Ok(version.map(|version| (version, advisories)))
    };
    let latest = tokio::time::timeout(std::time::Duration::from_secs(30), latest).await;
    let latest = match latest {
        Ok(latest) => latest,
        Err(_) => Err(anyhow::anyhow!(
            "the release host didn't answer in 30 seconds"
        )),
    };
    let later = link_core::update::record_release(&source, latest.as_ref().ok().cloned().flatten());
    let latest = latest.map_err(|err| {
        link_core::update::notice(true, true);
        failed(sentence!("Couldn't check for a newer lnk."), err)
            .next(cmd!("lnk upgrade --check"), phrase!("try the check again"))
    })?;
    if let (Some(later), Some((offered, _))) = (later, &latest) {
        out.block(
            Report::warning(sentence!(
                "The releases offer {} {} as the latest, and offered {} before.",
                Product::new("lnk"),
                Version::new(offered.to_string()),
                Version::new(later.to_string())
            ))
            .why(prose!(
                "It may have been withdrawn, or an old release is being served again. Every \
                 advisory known is kept until a later release is out."
            )),
        );
    }
    if let Some((_, advisories)) = &latest {
        for advisory in advisories {
            link_format::aside(Note(sentence!(
                "{} advisory {}: {} Fixed in lnk {}. Run {}.",
                advisory.level.to_string(),
                link_format::clean(&advisory.id),
                link_format::clean(&advisory.summary),
                Version::new(advisory.fixed.to_string()),
                cmd!("lnk upgrade")
            )));
        }
    }
    Ok(match latest.map(|(version, _)| version) {
        Some(latest) if latest > current => Done::success(sentence!(
            "{} {} is out (you have {}).",
            Product::new("lnk"),
            Version::new(latest.to_string()),
            Version::new(current.to_string())
        ))
        .next(cmd!("lnk upgrade"), phrase!("install it")),
        Some(_) => Done::success(sentence!(
            "{} {} is the latest.",
            Product::new("lnk"),
            Version::new(current.to_string())
        )),
        None => Done::success(sentence!("The latest release doesn't say its version."))
            .next(cmd!("lnk upgrade"), phrase!("fetch it")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check fails when any part of it couldn't be made: `lnk`'s own
    /// refusal is what it ends with, then the modules'; with every part
    /// made, it's what `lnk`'s check found.
    #[test]
    fn a_check_that_could_not_be_made_fails_the_whole() {
        let refused = || Err(Report::error(sentence!("Couldn't check for a newer lnk.")));
        let latest = || Ok(Done::success(sentence!("Nothing newer is out.")));
        let headline = |result: Result<Done, Report>| result.unwrap_err().headline.to_string();
        let unlisted = || Err(Report::error(sentence!("Couldn't read the modules.")));
        assert_eq!(
            headline(checked(refused(), Ok(0))),
            "Couldn't check for a newer lnk."
        );
        assert_eq!(
            headline(checked(refused(), Ok(2))),
            "Couldn't check for a newer lnk."
        );
        assert_eq!(
            headline(checked(refused(), unlisted())),
            "Couldn't check for a newer lnk."
        );
        assert_eq!(
            headline(checked(latest(), unlisted())),
            "Couldn't read the modules."
        );
        assert_eq!(
            headline(checked(latest(), Ok(2))),
            "Couldn't check 2 modules for a newer release."
        );
        assert!(checked(latest(), Ok(0)).is_ok());
    }

    /// A module the release removes is stopped through `lnk module
    /// remove`'s own path before its program goes, so nothing it runs is
    /// left with no program to stop it; one that can't stop is kept, and
    /// named with the command that removes it later.
    #[cfg(unix)]
    #[test]
    fn a_retired_module_is_stopped_before_its_program_goes() {
        let dir = link_test_kit::TempDir::new("upgrade-retire");
        let stopped = dir.join("stopped");
        let module = |name: &str, stop: &str| {
            let script = format!(
                "#!/bin/sh\ncase \"$*\" in\n\
                 'uninstall --parts --json') echo '{{\"parts\": []}}' ;;\n\
                 uninstall) {stop} ;;\nesac\n"
            );
            link_test_kit::write_program(&dir.join(name), script).unwrap();
        };
        module(
            "lnk-hooks",
            &format!("echo hooks >> '{}'", stopped.display()),
        );
        module("lnk-stuck", "echo 'its service is busy' >&2; exit 1");
        // One that can't list what it keeps can't be told to stop.
        link_test_kit::write_program(
            &dir.join("lnk-mute"),
            format!(
                "#!/bin/sh
case \"$*\" in\nuninstall) echo mute >> '{}' ;;\n*) exit 1 ;;\nesac\n",
                stopped.display()
            ),
        )
        .unwrap();
        let removal = |module: &str| link_spec::history::WireRemoved {
            module: module.into(),
            why: "Use lnk webhook-connection.".into(),
            since: link_version::Version::new(1, 1, 0),
        };
        let removed = [
            ("lnk-hooks".to_string(), removal("hooks")),
            ("lnk-stuck".to_string(), removal("stuck")),
            ("lnk-mute".to_string(), removal("mute")),
        ];
        let (mut out, captured) = Out::capture(false, &["lnk", "upgrade"]);
        retire(
            &mut out,
            &std::collections::BTreeMap::new(),
            &dir,
            &[],
            &removed,
        )
        .unwrap();
        drop(out);
        assert_eq!(std::fs::read_to_string(&stopped).unwrap(), "hooks\n");
        assert!(!dir.join("lnk-hooks").exists());
        assert!(dir.join("lnk-stuck").is_file());
        let said = format!("{}{}", captured.stdout(), captured.stderr());
        assert!(said.contains("Kept lnk-stuck"), "{said}");
        assert!(said.contains("its service is busy"), "{said}");
        assert!(said.contains("lnk module remove stuck"), "{said}");
        assert!(dir.join("lnk-mute").is_file());
        assert!(said.contains("lnk module remove mute"), "{said}");
    }

    /// What a module runs on the program an upgrade replaced is named once
    /// the new one is in place, each with the command its module gives to
    /// start it again: an agent still running the earlier release's
    /// programs isn't left for its owner to guess. One that can't say what
    /// it runs is named too, never taken for one running nothing.
    #[cfg(unix)]
    #[test]
    fn what_still_runs_the_earlier_programs_is_named_with_its_restart() {
        let dir = link_test_kit::TempDir::new("upgrade-restarts");
        let module = |name: &str, answer: &str| {
            let script = format!(
                "#!/bin/sh\ncase \"$*\" in\n\
                 'uninstall --parts --json') echo '{answer}' ;;\n*) exit 1 ;;\nesac\n"
            );
            link_test_kit::write_program(&dir.join(name), script).unwrap();
        };
        module(
            "lnk-agent",
            r#"{"parts": [], "running": [{"what": "Your agent link-up", "restart": ["agent", "restart", "--agent", "link-up"]}]}"#,
        );
        module("lnk-quiet", r#"{"parts": []}"#);
        link_test_kit::write_program(&dir.join("lnk-mute"), "#!/bin/sh\nexit 1\n").unwrap();
        let programs = [
            dir.join("lnk-agent"),
            dir.join("lnk-quiet"),
            dir.join("lnk-mute"),
        ];
        let (mut out, captured) = Out::capture(false, &["lnk", "upgrade"]);
        restarts(&mut out, &programs);
        out.finish(Ok(Done::success(sentence!("Installed."))));
        let said = format!("{}{}", captured.stdout(), captured.stderr());
        assert!(said.contains("Your agent link-up"), "{said}");
        assert!(said.contains("earlier release"), "{said}");
        assert!(said.contains("lnk agent restart --agent link-up"), "{said}");
        let (mut out, captured) = Out::capture(false, &["lnk", "upgrade"]);
        restarts(&mut out, &programs[1..]);
        out.finish(Ok(Done::success(sentence!("Installed."))));
        let said = format!("{}{}", captured.stdout(), captured.stderr());
        assert!(said.contains("lnk-mute"), "{said}");
        assert!(said.contains("earlier release"), "{said}");
        assert!(!said.contains("lnk-quiet"), "{said}");
    }

    /// A refusal naming a bridge release names the upgrade to it, not the
    /// same upgrade again; another names none.
    #[test]
    fn a_bridge_refusal_names_the_bridge_release() {
        let protocol = link_version::Protocol::parse(
            "name = \"upgrade\"\ncurrent = 3\noldest = 2\nupgrade = \"lnk upgrade\"\n\
             bridge = \"0.0.20\"\n",
        )
        .unwrap();
        let refused = anyhow::Error::new(protocol.read("the downloaded lnk", 1).unwrap_err())
            .context("asking lnk-hooks what it changes");
        assert_eq!(bridge(&refused).as_deref(), Some("0.0.20"));
        let older = protocol.accept("the downloaded lnk", 1).unwrap_err();
        assert_eq!(
            bridge(&anyhow::Error::new(older)).as_deref(),
            Some("0.0.20")
        );
        assert_eq!(bridge(&anyhow::anyhow!("the network went away")), None);
    }
}
