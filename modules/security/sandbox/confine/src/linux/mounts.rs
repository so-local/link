//! The empty placeholders Linux puts where a project's dot file isn't
//! ([`crate::dotfiles`]), so a read-only mount has something to cover:
//! made when a sandbox starts, and removed when it ends.
//!
//! `lnk-sandbox placeholders` stands in front of bubblewrap, as
//! the program a wrapped command starts with. It makes each one, runs
//! bubblewrap, waits, and removes what it made; `lnk sandbox run`, which
//! starts the wrapped command itself, does that in its own process
//! ([`held`]). Another sandbox on the
//! same folder may be using one at that moment, and removing a folder
//! another sandbox has mounted over undoes that mount, opening the path
//! to it. So each placeholder is kept in a list in Link's settings, with
//! the runs holding it (`placeholders.json`, under a lock), before it's made:
//! a run that finds one there already holds it too, and one is removed only
//! once no run that goes on ([`runs`]) holds it, and only while it's still the
//! same empty folder or file Link made (same device and inode, nothing in
//! it). A run killed outright leaves its own; the next that has any removes
//! them.
//!
//! In Link's own data folders nothing is made ([`crate::dotfiles`]): each
//! name that wasn't there is kept in the same list as one to sweep, and
//! when a run ends, whatever a program made at each of its own is
//! kept for the next run there, all it holds with it, never through a link,
//! and said ([`within`]), or removed where it holds nothing. Another run
//! holding the same name doesn't stop that. A run that finds it there keeps
//! it read only meanwhile, and leaves that one to the run that made it, but
//! sweeps there too as it ends. One left by a run killed outright is swept
//! by the next run that has any. In a folder of yours a name is swept too
//! where an empty one would change what your tools do ([`sweeps`]).

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use link_files::nofollow::Kind;

/// One placeholder to have while a sandbox runs: `rel` in `folder`, an
/// empty folder, or for `file`, an empty file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub folder: PathBuf,
    pub rel: PathBuf,
    pub file: bool,
}

mod cli;
mod links;
mod list;
mod moved;
mod names;
mod runs;
mod start;
mod sweeps;
mod within;
pub use cli::Placeholders;
pub(crate) use cli::wrapping;
pub(crate) use links::left;
use list::{Listed, Record, locked};
use moved::Folders;
use names::{found, holds, make_in, open_folder, open_to_empty};
pub use start::Paths;
pub(crate) use start::fill;
use sweeps::{Left, sweep};

/// What was made by another run's program where one is swept, as this one
/// found it: its path, device and inode. That run takes it away as it ends.
type Theirs = Vec<(PathBuf, (u64, u64))>;

/// The device and inode of what's at `path`, a link itself.
fn which(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let there = path.symlink_metadata().ok()?; // nothing there is no one's
    Some((there.dev(), there.ino()))
}

/// Where in `argv` the command [`wrapping`] runs starts: bubblewrap's
/// own program, 0 when it isn't wrapped. (Its descriptors, such as
/// `--block-fd`'s, pass through this program unchanged.)
pub fn command_at(argv: &[String]) -> usize {
    let mut at = 0;
    loop {
        let args = &argv[at..];
        let boundary = if args.first().is_some_and(|x| x == "/usr/bin/sudo") {
            args.iter().position(|x| x == "--")
        } else if args
            .get(1)
            .is_some_and(|word| matches!(word.as_str(), "placeholders" | "worker"))
        {
            args.iter().position(|x| x == "--")
        } else {
            None
        };
        match boundary {
            Some(end) => at += end + 1,
            None => return at,
        }
    }
}

/// Runs `sandbox placeholders <args>`: has its placeholders, runs the
/// command, removes them; the command's exit status.
pub fn run(given: Placeholders) -> anyhow::Result<i32> {
    #[cfg(target_os = "linux")]
    // SAFETY: a plain prctl: SIGTERM here when whatever started this
    // goes, so its sandbox ends and its placeholders go with it.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM)
    };
    held(
        given,
        |program| link_secretive::process::carried(program),
        link_secretive::process::Terminal::Passed,
    )
}

/// What [`wrapping`] wrote for `exe` to run, when `argv` is that: the
/// arguments [`held`] takes.
pub fn stage<'a>(exe: &Path, argv: &'a [String]) -> Option<&'a [String]> {
    let (program, rest) = argv.split_first()?;
    (Path::new(program) == exe && rest.first()? == "placeholders").then(|| &rest[1..])
}

/// [`run`]'s work in the process that starts the sandbox, in place of a
/// process of its own in front of it: decides what this start mounts and has
/// its placeholders ([`Paths`]), pins bubblewrap's mount sources, starts its
/// command as `command` makes it, stands in front of it as `terminal` says,
/// waits, and removes them; the command's exit status.
pub fn held(
    given: Placeholders,
    command: impl FnOnce(&str) -> std::process::Command,
    terminal: link_secretive::process::Terminal,
) -> anyhow::Result<i32> {
    let cli::Parts {
        dir,
        paths,
        command: mut argv,
    } = given.parts()?;
    // Every one held before anything runs, or nothing runs.
    let mut links = Vec::new();
    let mut theirs = Theirs::new();
    let mut run = None;
    let mut folders = None;
    if let Some(paths) = &paths {
        let started = paths.unlisted().and_then(|start| match start {
            Some(start) => Ok(start),
            None => locked(&dir, |listed| {
                let me = run.insert(runs::begin(&dir)?);
                let start = paths.start(listed, &dir, &me.name)?;
                folders = Some(Folders::of(listed, &me.name)?);
                Ok(start)
            }),
        });
        match started.and_then(|start| {
            fill(&mut argv, start.words, &start.mounts).map(|()| (start.links, start.theirs))
        }) {
            Ok(there) => (links, theirs) = there,
            Err(err) => {
                if let Some(run) = run {
                    link_format::Reported::reported(
                        release(&dir, paths.data(), &run.name),
                        "release the held mount",
                    );
                }
                return Err(err);
            }
        }
    }
    let status = (|| -> anyhow::Result<_> {
        #[cfg(target_os = "linux")]
        let (argv, pins, asked) = {
            // The root-owned worker stage maps controller state first and
            // pins the resulting private views immediately before bubblewrap.
            // Pinning here would replace the paths its idmap plan must match;
            // it asks bubblewrap for its report itself.
            let worker = argv
                .first()
                .is_some_and(|exe| Path::new(exe) == link_sandbox_contract::box_workers::program())
                && argv.get(1).is_some_and(|word| word == "worker");
            match worker {
                true => (argv, None, None),
                false => {
                    let asked = super::session::ask(&mut argv)?;
                    let pins = super::pins::Pins::of(&mut argv)?;
                    (argv, Some(pins), Some(asked))
                }
            }
        };
        let mut command = command(&argv[0]);
        command.args(&argv[1..]);
        // Where this stage leaves why it failed, never the sandbox's.
        command.env_remove(link_format::INNER);
        #[cfg(target_os = "linux")]
        if let Some(pins) = &pins {
            pins.pass_to(&mut command);
        }
        #[cfg(target_os = "linux")]
        if let Some(asked) = &asked {
            asked.pass_to(&mut command);
        }
        let started = link_secretive::process::adopt_children().and_then(|()| command.spawn());
        #[cfg(target_os = "linux")]
        drop(pins);
        // Every stop passed on, the terminal's as `terminal` says, to
        // bubblewrap's sandbox once it names it ([`super::session`]): it
        // waits for the command to end, then removes the placeholders.
        let status = started.and_then(|mut child| {
            link_secretive::process::stand_in_front(child.id(), terminal);
            #[cfg(target_os = "linux")]
            let covering = asked.map(|asked| asked.started(child.id()));
            let status = link_secretive::process::wait_in_front(&mut child);
            // What bubblewrap left running as it ended, ended after it.
            let cleaned =
                link_secretive::process::end_left(link_sandbox_contract::constants::BUBBLEWRAP);
            #[cfg(target_os = "linux")]
            if let Some(covering) = covering {
                covering.ended();
            }
            if status.is_err() {
                link_format::Reported::reported(cleaned, "end the sandbox's adopted processes");
            } else {
                cleaned?;
            }
            status
        });
        let status = status.with_context(|| format!("running {}", argv[0]))?;
        Ok(status)
    })();
    let noted = links::note(&dir, &links);
    if let (Some(paths), Some(run)) = (&paths, &run) {
        release_from(&dir, paths.data(), &run.name, folders.as_ref(), &theirs)?;
    }
    noted?;
    let status = status?;
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return Ok(128 + signal);
    }
    Ok(status.code().unwrap_or(1))
}

/// Has each of `wanted` for run `me`, by `listed`, the list in `dir`: each part
/// of its path that isn't there made empty (never through a link, each by name
/// in its folder opened as it was checked), and each one Link made before held
/// too; and each of `swept` kept as one to sweep when `me` ends. The list says
/// what's to be made before any of it is, so whatever stops this, the next run
/// knows whose it is.
fn have(
    listed: &mut Listed,
    dir: &Path,
    wanted: &[Wanted],
    swept: &[Wanted],
    me: &str,
) -> anyhow::Result<()> {
    let records = &mut listed.records;
    let placed: Vec<PathBuf> = wanted
        .iter()
        .chain(swept)
        .map(|one| one.folder.join(&one.rel))
        .collect();
    // What this run keeps as it found it may be what another's program made
    // where nothing was: that run takes it away as it ends, or the next to
    // end where that one was killed, and this one's mount with it. So this
    // one sweeps there too, whoever else is alive, and what a sweep couldn't
    // take stays until it ends.
    let mut also = Vec::new();
    for record in records.iter_mut().filter(|record| record.sweep) {
        let shared = placed
            .iter()
            .any(|at| at.starts_with(&record.path) || record.path.starts_with(at));
        if !shared {
            continue;
        }
        record.hold(me);
        also.extend((record.ino != 0).then(|| record.clone()));
    }
    let swept = swept.iter().map(|sweep| Record {
        path: sweep.folder.join(&sweep.rel),
        folder: sweep.folder.clone(),
        dev: 0,
        ino: 0,
        file: sweep.file,
        sweep: true,
        holders: vec![me.to_string()],
    });
    let also = also.into_iter().map(|record| Record {
        dev: 0,
        ino: 0,
        holders: vec![me.to_string()],
        ..record
    });
    for sweep in swept.chain(also) {
        match records
            .iter_mut()
            .find(|r| r.sweep && r.ino == 0 && r.path == sweep.path)
        {
            Some(record) => record.hold(me),
            None => records.push(sweep),
        }
    }
    let mut making = false;
    for want in wanted {
        for (path, file) in unmade(want)? {
            making = true;
            match records.iter_mut().find(|r| r.to_make(&path)) {
                Some(record) => record.hold(me),
                None => records.push(Record {
                    path,
                    folder: want.folder.clone(),
                    dev: 0,
                    ino: 0,
                    file,
                    sweep: false,
                    holders: vec![me.to_string()],
                }),
            }
        }
    }
    if making {
        list::write(dir, listed)?;
    }
    let records = &mut listed.records;
    for want in wanted {
        let mut at = want.folder.clone();
        let mut folder = open_folder(&want.folder)
            .with_context(|| format!("opening {}", want.folder.display()))?;
        let parts: Vec<_> = want.rel.components().collect();
        for (i, part) in parts.iter().enumerate() {
            let name = part.as_os_str();
            at.push(name);
            let last = i + 1 == parts.len();
            let file = last && want.file;
            let found = match found(&folder, name) {
                Ok(found) => found,
                Err(_) => {
                    make_in(&folder, at.parent(), name, file).with_context(|| {
                        format!(
                            "making {} empty, so the sandbox can't write it",
                            at.display()
                        )
                    })?;
                    found(&folder, name)?
                }
            };
            if found.kind == Kind::Link {
                bail!(
                    "{} is a link: not making {} through it",
                    at.display(),
                    want.folder.join(&want.rel).display()
                );
            }
            let which = (found.dev, found.ino);
            let is = |r: &&mut Record| {
                r.to_make(&at) || !r.sweep && r.path == at && (r.dev, r.ino) == which
            };
            if let Some(record) = records.iter_mut().find(is) {
                (record.dev, record.ino) = which;
                record.hold(me);
            }
            if !last {
                folder = folder
                    .folder(name)
                    .with_context(|| format!("opening {}", at.display()))?;
            }
        }
    }
    Ok(())
}

impl Record {
    /// Whether run `me` holds it.
    fn held_by(&self, me: &str) -> bool {
        self.holders.iter().any(|holder| holder == me)
    }

    /// Has run `me` hold it too.
    fn hold(&mut self, me: &str) {
        if !self.held_by(me) {
            self.holders.push(me.to_string());
        }
    }

    /// Whether it's a placeholder at `path`, and still the one made there.
    fn keeps(&self, path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        let is = |there: std::fs::Metadata| (there.dev(), there.ino()) == (self.dev, self.ino);
        !self.sweep && self.path == path && path.symlink_metadata().is_ok_and(is)
    }

    /// Whether it's a placeholder at `path` that isn't made yet.
    fn to_make(&self, path: &Path) -> bool {
        !self.sweep && self.ino == 0 && self.path == path
    }
}

/// The parts of the way to `want` that aren't there, each to be made, and
/// whether it's a file.
fn unmade(want: &Wanted) -> anyhow::Result<Vec<(PathBuf, bool)>> {
    let mut at = want.folder.clone();
    let mut folder =
        Some(open_folder(&want.folder).with_context(|| format!("opening {}", at.display()))?);
    let mut unmade = Vec::new();
    let mut parts = want.rel.components().peekable();
    while let Some(part) = parts.next() {
        let name = part.as_os_str();
        at.push(name);
        let last = parts.peek().is_none();
        let there = folder
            .take()
            .and_then(|above| Some((found(&above, name).ok()?, above)));
        match there {
            None => unmade.push((at.clone(), last && want.file)),
            Some((found, above)) if found.kind == Kind::Folder && !last => {
                let opened = above.folder(name);
                folder = Some(opened.with_context(|| format!("opening {}", at.display()))?);
            }
            // The last, or what [`have`] refuses.
            Some(_) => break,
        }
    }
    Ok(unmade)
}

/// Lets go of what run `me` holds ([`let_go`]). An error names what
/// couldn't be removed, which the next run tries again while it's still the
/// same one there. `data`: Link's own data folders.
fn release(dir: &Path, data: &[PathBuf], me: &str) -> anyhow::Result<()> {
    release_from(dir, data, me, None, &Theirs::new())
}

/// [`release`], of what's in `folders` wherever they are now, but for what's
/// `theirs`.
fn release_from(
    dir: &Path,
    data: &[PathBuf],
    me: &str,
    folders: Option<&Folders>,
    theirs: &Theirs,
) -> anyhow::Result<()> {
    let left = locked(dir, |listed| {
        if let Some(folders) = folders {
            folders.follow(listed, me);
        }
        Ok(let_go(listed, dir, data, Some(me), theirs))
    })?;
    anyhow::ensure!(left.is_empty(), "{}", kept_open(&left));
    Ok(())
}

/// Why `left`, what a sweep couldn't remove, matters.
fn kept_open(left: &[String]) -> String {
    format!(
        "a sandboxed program made what a person's tools run outside the sandbox, and it couldn't be \
         removed: {}. Remove it before running git or opening the folder in an editor there",
        left.join(", ")
    )
}

/// Lets go of what run `me` holds, or None only of what those that are
/// gone did, and removes every placeholder nobody alive holds, if it's still
/// the empty one Link made (checked and removed by name in its folder, opened
/// without following a link); the deepest first, so a folder made for one
/// inside it goes too. Each path `me` swept, or nobody alive holds, is swept
/// ([`sweep`]): what couldn't be is listed still, and named. So is each that a
/// run that's gone held, which may have made it, and none that's `theirs`: it
/// was there before `me`, and whoever made it goes on.
fn let_go(
    listed: &mut Listed,
    dir: &Path,
    data: &[PathBuf],
    me: Option<&str>,
    theirs: &Theirs,
) -> Vec<String> {
    let alive = runs::alive(dir, me);
    runs::clear(dir, &alive);
    let records = &mut listed.records;
    let mut sweeps = Vec::new();
    for record in records.iter_mut() {
        let held = me.is_some_and(|me| record.held_by(me));
        let mut holders = record.holders.iter();
        let killed = holders.any(|one| !alive.contains(one) && me != Some(one.as_str()));
        record.holders.retain(|holder| alive.contains(holder));
        let theirs = || {
            let found = |(path, was): &(PathBuf, _)| {
                *path == record.path && which(path).is_some_and(|now| now == *was)
            };
            theirs.iter().any(found)
        };
        let alone = record.holders.is_empty();
        if record.sweep && (alone || killed || held && !theirs()) {
            sweeps.push(record.clone());
        }
    }
    let made: Vec<_> = records
        .iter()
        .filter(|r| !r.sweep)
        .map(|r| (r.dev, r.ino))
        .collect();
    let left = sweep(&sweeps, &made, dir, data);
    records.retain(|r| !(r.sweep && r.holders.is_empty()));
    let mut free: Vec<Record> = records
        .iter()
        .filter(|r| r.holders.is_empty())
        .cloned()
        .collect();
    records.retain(|r| !r.holders.is_empty());
    free.sort_by_key(|r| std::cmp::Reverse(r.path.components().count()));
    for record in free {
        if let Err(err) = take_away(&record) {
            let what = format!("remove the empty {}", record.path.display());
            link_format::aside_failed(&what, &err);
            records.push(record);
            continue;
        }
        let rel = record.path.strip_prefix(&record.folder);
        if let Some(Err(err)) = rel.ok().map(|rel| within::tidy(&record.folder, rel, data)) {
            let what = format!("tidy what's kept of {}", record.path.display());
            link_format::aside_failed(&what, &err);
        }
    }
    let named = left.iter().map(Left::to_string).collect();
    records.extend(left.into_iter().filter_map(|left| {
        let (dev, ino) = left.which?;
        Some(Record {
            path: left.path,
            folder: left.folder,
            dev,
            ino,
            file: false,
            sweep: true,
            holders: Vec::new(),
        })
    }));
    named
}

/// Removes the placeholder `record` is, if it's still the empty one Link
/// made: one that's gone, holds something, or is another's now stays as it
/// is. An error is one that couldn't be told, or removed, which the next
/// run to end tries again.
fn take_away(record: &Record) -> std::io::Result<()> {
    use std::io::ErrorKind::{DirectoryNotEmpty, NotADirectory, NotFound};
    let (Some(parent), Some(name)) = (record.path.parent(), record.path.file_name()) else {
        return Ok(());
    };
    let gone = |err: &std::io::Error| matches!(err.kind(), NotFound | NotADirectory);
    let moved = |err: &std::io::Error| {
        // [`open_folder`]'s own.
        link_files::nofollow::is_link(err) || err.kind() == std::io::ErrorKind::Other
    };
    let folder = match open_to_empty(parent) {
        // A folder above it that's gone, or another now, holds none of it.
        Err(err) if gone(&err) || moved(&err) => return Ok(()),
        folder => folder?,
    };
    let found = match found(&folder, name) {
        Err(err) if gone(&err) => return Ok(()),
        found => found?,
    };
    // One never said to be made is told by being empty alone.
    if record.ino != 0 && (found.dev, found.ino) != (record.dev, record.ino) {
        return Ok(());
    }
    let removed = match record.file {
        true if found.kind == Kind::File && found.size == holds(name).len() as u64 => {
            folder.remove_file(name)
        }
        false if found.kind == Kind::Folder => folder.remove_folder(name),
        _ => Ok(()),
    };
    match removed {
        // Only while empty: removing a folder fails otherwise.
        Err(err) if gone(&err) || err.kind() == DirectoryNotEmpty => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;

    fn temp(name: &str) -> link_test_kit::TempDir {
        let dir = link_test_kit::TempDir::new(&format!("placeholders-{name}"));
        std::fs::create_dir_all(dir.join("app")).unwrap();
        dir
    }

    fn want(dir: &Path, rel: &str, file: bool) -> Wanted {
        Wanted {
            folder: dir.join("app"),
            rel: rel.into(),
            file,
        }
    }

    /// [`have`], with the list in `dir`.
    pub(super) fn hold(
        dir: &Path,
        wanted: &[Wanted],
        swept: &[Wanted],
        me: &str,
    ) -> anyhow::Result<()> {
        locked(dir, |listed| have(listed, dir, wanted, swept, me))
    }

    /// A run that goes on, by the list in `dir`.
    pub(super) fn run(dir: &Path) -> runs::Run {
        link_files::create_private_dir(dir).unwrap();
        runs::begin(dir).unwrap()
    }

    /// One that never did.
    pub(super) const GONE: &str = "gone";

    #[test]
    fn what_a_run_makes_goes_when_nobody_holds_it() {
        let dir = temp("held");
        let settings = dir.join("settings");
        let (this, other) = (run(&settings), run(&settings));
        let (me, other) = (this.name.as_str(), other.name.as_str());
        let wanted = [
            want(&dir, ".vscode", false),
            want(&dir, ".husky/_", false),
            want(&dir, ".x.conf", true),
        ];
        hold(&settings, &wanted, &[], me).unwrap();
        assert!(dir.join("app/.husky/_").is_dir() && dir.join("app/.x.conf").is_file());
        // Another run (gone by now) holds them too; this one ending keeps
        // them while it's alive, and they go once it's gone.
        hold(&settings, &wanted, &[], other).unwrap();
        release(&settings, &[], me).unwrap();
        assert!(dir.join("app/.vscode").is_dir(), "held by another");
        release(&settings, &[], other).unwrap();
        for gone in [".vscode", ".husky", ".x.conf"] {
            assert!(!dir.join("app").join(gone).exists(), "{gone}");
        }
        assert!(!settings.join("placeholders.json").exists());
    }

    #[test]
    fn only_the_empty_one_link_made_is_removed() {
        let dir = temp("theirs");
        let settings = dir.join("settings");
        // The user's own empty folder: never Link's to remove.
        std::fs::create_dir(dir.join("app/.idea")).unwrap();
        hold(
            &settings,
            &[want(&dir, ".idea", false), want(&dir, ".vscode", false)],
            &[],
            GONE,
        )
        .unwrap();
        // Something put in it since, and one replaced: both stay.
        std::fs::write(dir.join("app/.vscode/tasks.json"), "{}").unwrap();
        release(&settings, &[], GONE).unwrap();
        assert!(dir.join("app/.idea").is_dir());
        assert!(dir.join("app/.vscode/tasks.json").is_file());
        assert!(!settings.join("placeholders.json").exists());

        hold(&settings, &[want(&dir, ".git", false)], &[], GONE).unwrap();
        std::fs::remove_dir(dir.join("app/.git")).unwrap();
        std::fs::create_dir(dir.join("app/.git")).unwrap();
        // A run killed outright left it; the next one to end tidies up,
        // but not a folder that's someone else's now.
        release(&settings, &[], GONE).unwrap();
    }

    /// A project folder reached through a link on the way, or one whose
    /// last part is a link, gets nothing made in it.
    #[test]
    fn a_folder_reached_through_a_link_is_refused() {
        let dir = temp("on-the-way");
        std::os::unix::fs::symlink(dir.join("app"), dir.join("linked")).unwrap();
        let through = |at: PathBuf| Wanted {
            folder: at,
            rel: ".vscode".into(),
            file: false,
        };
        for at in [dir.join("linked"), dir.join("linked/../linked")] {
            assert!(
                hold(&dir.join("settings"), &[through(at.clone())], &[], GONE).is_err(),
                "{at:?}"
            );
        }
        std::fs::create_dir(dir.join("real")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("app/sub")).unwrap();
        let err = hold(
            &dir.join("settings"),
            &[through(dir.join("app/sub/."))],
            &[],
            GONE,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("isn't where it was"), "{err:#}");
        assert!(!dir.join("app/.vscode").exists() && !dir.join("real/.vscode").exists());
    }

    /// `run` holds the placeholders itself only where the stage is its
    /// own program's.
    #[test]
    fn the_stage_is_found_only_for_its_own_program() {
        let exe = Path::new("/x/lnk-sandbox");
        let command = ["bwrap", "--", "sh"].map(str::to_string).to_vec();
        let argv = wrapping(exe, Path::new("/s"), &Paths::default(), command).unwrap();
        assert_eq!(stage(exe, &argv), Some(&argv[2..]));
        assert_eq!(stage(Path::new("/y/lnk-sandbox"), &argv), None);
        assert_eq!(stage(exe, &argv[2..]), None);
        assert_eq!(stage(exe, &[]), None);
    }

    #[test]
    fn nothing_is_made_through_a_link() {
        let dir = temp("link");
        std::fs::create_dir(dir.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join("app/.husky")).unwrap();
        let err = hold(
            &dir.join("settings"),
            &[want(&dir, ".husky/_", false)],
            &[],
            GONE,
        )
        .unwrap_err();
        assert!(err.to_string().contains("is a link"), "{err}");
        assert!(!dir.join("elsewhere/_").exists());
    }

    /// A run goes on by the file it holds locked, whatever its process's
    /// number is, or whose that is by now.
    #[test]
    fn a_run_goes_on_until_its_lock_is_let_go() {
        let dir = temp("alive");
        let (first, second) = (run(&dir), run(&dir));
        let names = |of: &[&runs::Run]| of.iter().map(|run| run.name.clone()).collect();
        assert_eq!(runs::alive(&dir, None), names(&[&first, &second]));
        assert_eq!(runs::alive(&dir, Some(&first.name)), names(&[&second]));
        let held = |run: &runs::Run| dir.join(crate::constants::RUNS).join(&run.name);
        let (first_at, second_at) = (held(&first), held(&second));
        // Killed outright, it leaves its file.
        drop(first);
        assert!(first_at.exists());
        let alive = runs::alive(&dir, None);
        assert_eq!(alive, names(&[&second]));
        runs::clear(&dir, &alive);
        assert!(!first_at.exists() && second_at.exists());
        runs::clear(&dir, &runs::alive(&dir, Some(&second.name)));
        assert!(!dir.join(crate::constants::RUNS).exists());
    }

    /// The list says what's made before it is: where it can't, nothing is,
    /// and what a run killed in between made goes with the next, while it's
    /// empty.
    #[test]
    fn nothing_is_made_that_the_list_doesnt_say() {
        let dir = temp("said-first");
        let settings = dir.join("settings");
        let wanted = [want(&dir, ".husky/_", false), want(&dir, ".x.conf", true)];
        // No file takes a folder's place.
        std::fs::create_dir_all(settings.join("placeholders.json/in")).unwrap();
        hold(&settings, &wanted, &[], GONE).unwrap_err();
        assert_eq!(std::fs::read_dir(dir.join("app")).unwrap().count(), 0);
        std::fs::remove_dir_all(settings.join("placeholders.json")).unwrap();
        let said = |name: &str| Record {
            path: dir.join("app").join(name),
            folder: dir.join("app"),
            dev: 0,
            ino: 0,
            file: false,
            sweep: false,
            holders: vec![GONE.into()],
        };
        locked(&settings, |Listed { records, .. }| {
            records.extend([".idea", ".vscode", ".husky"].map(said));
            Ok(())
        })
        .unwrap();
        for made in [".idea", ".vscode"] {
            std::fs::create_dir(dir.join("app").join(made)).unwrap();
        }
        std::fs::write(dir.join("app/.vscode/tasks.json"), "{}").unwrap();
        release(&settings, &[], GONE).unwrap();
        assert!(!dir.join("app/.idea").exists());
        assert!(dir.join("app/.vscode/tasks.json").is_file());
        assert!(!settings.join("placeholders.json").exists());
    }

    /// Where bubblewrap's own program is, behind every stage in front of it.
    #[test]
    fn the_command_is_found_behind_each_stage() {
        assert_eq!(command_at(&["bwrap".to_string(), "--".into()]), 0);
        let worker: Vec<String> = [
            "/usr/local/lib/lnk/lnk-sandbox",
            "worker",
            "--plan",
            "/s/worker.json",
            "--",
            "/usr/bin/bwrap",
            "--",
            "sh",
        ]
        .map(str::to_string)
        .to_vec();
        let (exe, dir) = (Path::new("/x/lnk-sandbox"), Path::new("/s"));
        let nested = wrapping(exe, dir, &Paths::default(), worker).unwrap();
        assert_eq!(nested[command_at(&nested)], "/usr/bin/bwrap");
    }

    /// In Link's data folders, what a program made where a dot file wasn't
    /// goes when its run ends, even while another run holds the same path:
    /// kept for the next, whole, where it holds something. Nothing is made for it, and a
    /// link there goes itself, never what it points at.
    #[test]
    fn what_a_program_made_where_one_is_swept_goes_when_its_run_ends() {
        let dir = temp("swept");
        let settings = dir.join("settings");
        let (this, other) = (run(&settings), run(&settings));
        let (me, other) = (this.name.as_str(), other.name.as_str());
        std::fs::create_dir(dir.join("elsewhere")).unwrap();
        std::fs::write(dir.join("elsewhere/keep"), "kept").unwrap();
        let swept = [
            want(&dir, ".git", false),
            want(&dir, ".envrc", false),
            want(&dir, ".vscode", false),
        ];
        // Another run, alive, holds them too: this one ending still sweeps.
        hold(&settings, &[], &swept, other).unwrap();
        hold(&settings, &[], &swept, me).unwrap();
        for made in [".git", ".envrc", ".vscode"] {
            assert!(!dir.join("app").join(made).exists(), "nothing made: {made}");
        }
        std::fs::create_dir_all(dir.join("app/.git/hooks")).unwrap();
        std::fs::write(dir.join("app/.git/hooks/pre-commit"), "#!/bin/sh\n").unwrap();
        std::fs::write(dir.join("app/.envrc"), "echo hi\n").unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join("app/.vscode")).unwrap();
        release(&settings, &[dir.join("app")], me).unwrap();
        for gone in [".git", ".envrc", ".vscode"] {
            assert!(
                dir.join("app").join(gone).symlink_metadata().is_err(),
                "{gone}"
            );
        }
        assert!(
            dir.join("elsewhere/keep").is_file(),
            "never through the link"
        );
        let kept = dir.join("app/.lnk/kept");
        assert!(kept.join("dot-git/hooks/pre-commit").is_file());
        assert!(kept.join("dot-envrc").is_file() && !settings.join("set-aside").exists());
        // The other holds them still: listed until it ends.
        let list = std::fs::read_to_string(settings.join("placeholders.json")).unwrap();
        assert!(list.contains(".git"), "{list}");
    }

    /// Of a folder that wasn't there, only what's named in it is removed,
    /// and a link made on the way to it, never through one.
    #[test]
    fn only_the_named_path_is_swept_of_what_a_program_made() {
        let dir = temp("swept-named");
        let (settings, app) = (dir.join("settings"), dir.join("app"));
        let this = run(&settings);
        let me = this.name.as_str();
        let swept = [want(&dir, "tools/git/hooks", false)];
        hold(&settings, &[], &swept, me).unwrap();
        std::fs::create_dir_all(app.join("tools/git/hooks")).unwrap();
        std::fs::write(app.join("tools/kept"), "").unwrap();
        release(&settings, &[dir.join("app")], me).unwrap();
        assert!(!app.join("tools/git/hooks").exists());
        assert!(app.join("tools/git").is_dir() && app.join("tools/kept").is_file());
        std::fs::rename(app.join("tools"), app.join("other")).unwrap();
        std::fs::create_dir(app.join("other/git/hooks")).unwrap();
        hold(&settings, &[], &swept, me).unwrap();
        std::os::unix::fs::symlink("other", app.join("tools")).unwrap();
        release(&settings, &[dir.join("app")], me).unwrap();
        assert!(!app.join("tools").is_symlink(), "a link still leads there");
        assert!(app.join("other/git/hooks").is_dir(), "through the link");
    }

    /// The one file that isn't empty is git's, and goes as the rest do.
    #[test]
    fn where_a_repositorys_rest_is_said_to_be_here() {
        let dir = temp("here");
        let settings = dir.join("settings");
        let this = run(&settings);
        let me = this.name.as_str();
        let at = dir.join("app/commondir");
        for (written, left) in [(None, false), (Some("elsewhere"), true)] {
            hold(&settings, &[want(&dir, "commondir", true)], &[], me).unwrap();
            assert_eq!(std::fs::read_to_string(&at).unwrap(), ".\n");
            if let Some(text) = written {
                std::fs::write(&at, text).unwrap();
            }
            release(&settings, &[], me).unwrap();
            assert_eq!(at.exists(), left);
        }
    }

    /// A run killed outright never swept its own: the next run to end
    /// does, once nobody alive holds them.
    #[test]
    fn a_killed_runs_sweep_is_done_by_the_next_to_end() {
        let dir = temp("swept-killed");
        let settings = dir.join("settings");
        hold(&settings, &[], &[want(&dir, ".idea", false)], GONE).unwrap();
        std::fs::create_dir(dir.join("app/.idea")).unwrap();
        std::fs::write(dir.join("app/.idea/workspace.xml"), "<x/>").unwrap();
        release(&settings, &[dir.join("app")], GONE).unwrap();
        assert!(!dir.join("app/.idea").exists());
        assert!(!settings.join("placeholders.json").exists());
    }

    /// A program that closes its folder, or what it made there, keeps
    /// nothing there: its owner's rights are given back, and it's removed.
    #[test]
    fn what_is_in_a_closed_folder_is_swept() {
        if !link_test_kit::gate::ordinary() {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        for (folder, made) in [
            (0o000, 0o755),
            (0o311, 0o755),
            (0o555, 0o755),
            (0o755, 0o000),
        ] {
            let dir = temp("swept-closed");
            let settings = dir.join("settings");
            let this = run(&settings);
            let me = this.name.as_str();
            hold(&settings, &[], &[want(&dir, ".git", false)], me).unwrap();
            let git = dir.join("app/.git");
            std::fs::create_dir_all(git.join("hooks")).unwrap();
            let mode = |path: &Path, bits| {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).unwrap()
            };
            mode(&git, made);
            mode(&dir.join("app"), folder);
            let released = release(&settings, &[dir.join("app")], me);
            mode(&dir.join("app"), 0o755);
            released.unwrap();
            assert!(
                git.symlink_metadata().is_err(),
                "left in {folder:o}, {made:o}"
            );
        }
    }

    /// What a sweep couldn't remove is tried again by the next run to end,
    /// while it's the same one: what you made there since is yours.
    #[test]
    fn what_a_sweep_left_is_removed_later_only_while_its_the_same() {
        let dir = temp("swept-later");
        let (settings, git) = (dir.join("settings"), dir.join("app/.git"));
        std::fs::create_dir(&git).unwrap();
        let there = git.metadata().unwrap();
        let left = |ino| {
            locked(&settings, |Listed { records, .. }| {
                records.push(Record {
                    path: git.clone(),
                    folder: dir.join("app"),
                    dev: there.dev(),
                    ino,
                    file: false,
                    sweep: true,
                    holders: Vec::new(),
                });
                Ok(())
            })
            .unwrap();
        };
        let this = run(&settings);
        let me = this.name.as_str();
        left(there.ino() + 1);
        release(&settings, &[dir.join("app")], me).unwrap();
        assert!(git.exists(), "another's was removed");
        left(there.ino());
        release(&settings, &[dir.join("app")], me).unwrap();
        assert!(!git.exists());
        // A run that finds nothing there sweeps whatever is made meanwhile.
        left(u64::MAX);
        hold(&settings, &[], &[want(&dir, ".git", false)], me).unwrap();
        std::fs::create_dir_all(git.join("hooks")).unwrap();
        release(&settings, &[dir.join("app")], me).unwrap();
        assert!(!git.exists());
    }
}
