//! The folders an agent's are put aside in while it's away or being
//! deleted: each named in its note or its records before anything goes
//! there, dated anew when what's in it stays longer, and put back when the
//! agent is.

use super::*;
use link_agent_identity::picture::MediaType;
use link_files::nofollow::{Dir, Links};
use std::ffi::{OsStr, OsString};

use crate::carried::{self, Brought};

/// Where agent `name`'s folder is put aside today:
/// `~/.lnk/data/agents/move/<name>-<date>` (`-2`, `-3`, ... when that's
/// taken), where it's kept [`keep_days`].
fn aside(name: &str) -> anyhow::Result<PathBuf> {
    aside_in(&files_dir(), name)
}

/// Where a folder of `name`'s is put aside today, as an agent's folder
/// is ([`aside`]): a team's that left, under `team-<team>`.
pub fn aside_for(name: &str) -> anyhow::Result<PathBuf> {
    aside(name)
}

fn aside_in(root: &Path, name: &str) -> anyhow::Result<PathBuf> {
    link_files::create_private_dir(root)?;
    let base = format!("{name}-{}", date(now()));
    let mut to = root.join(&base);
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = root.join(format!("{base}-{n}"));
        n += 1;
    }
    Ok(to)
}

/// Where what's beside `home` and `agent` in an agent's folder is put
/// aside, in the folder they are.
const BESIDE: &str = "beside";

/// Writes the names of the folders of [`files_dir`] an agent's are put
/// aside in where the next try, or its return, finds them.
pub(super) type Record<'a> = dyn FnMut(&[String]) -> anyhow::Result<()> + 'a;

/// A debug build killed before the numbered one of the steps that put an
/// agent's folders aside or back, as `LNK_TEST_MOVE_STOP` says, so what
/// each leaves can be tested.
pub(crate) fn stop_here() {
    static STEP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let step = STEP.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let stop = link_secretive::test_var("LNK_TEST_MOVE_STOP");
    if stop.is_some_and(|stop| stop == step.to_string().as_str()) {
        // SAFETY: ends this process at once, as a power cut would.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
    }
}

/// Puts agent `name`'s folders aside: all of its folder `dir`, its Home,
/// its own folder and what else is there, and the state of its data
/// `data`, in one folder of `root` ([`files_dir`]): the last of `kept`,
/// those an earlier try used, dated today, where nothing else is in the
/// way, else a new one. `record` is told a folder's name before anything
/// goes there. Each is moved whole ([`link_files::moving`], as `~/Link`
/// may be on a disk of its own), so a stop leaves it whole at one end or
/// both, and the next try goes on from there: one that arrived isn't
/// moved again, only its going finished, and one that changed since (the
/// agent ran meanwhile) goes to a new folder, beside the first.
/// Each in `stays` is left where it is.
pub(super) fn keep_folder(
    root: &Path,
    name: &str,
    (dir, data): (&Path, &Path),
    stays: &[PathBuf],
    kept: &mut Vec<String>,
    record: &mut Record,
) -> anyhow::Result<()> {
    use link_agent_contract::folder::{AGENT, DATA, HOME};
    let mut parts: Vec<(PathBuf, PathBuf)> = Vec::new();
    for path in entries_of(dir)? {
        if stays.contains(&path) {
            continue;
        }
        let named = path.file_name().within("an entry of its folder")?;
        let to = match named == HOME || named == AGENT {
            true => PathBuf::from(named),
            false => Path::new(BESIDE).join(named),
        };
        parts.push((path, to));
    }
    for path in data_state(data)? {
        let named = path.file_name().within("a folder of its data")?;
        let to = Path::new(DATA).join(named);
        parts.push((path, to));
    }
    if parts.is_empty() {
        return Ok(());
    }
    let fits = |at: &Path| -> anyhow::Result<bool> {
        // A copy a stop cut short: what it's of is whole still.
        for folder in [at.to_path_buf(), at.join(DATA), at.join(BESIDE)] {
            clear_temporary(&folder)?;
        }
        for (path, to) in &parts {
            let to = at.join(to);
            if to.symlink_metadata().is_ok() && !link_files::moving::same(path, &to)? {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let last = kept.last().map(|last| root.join(last));
    let at = match last.filter(|at| at.is_dir()) {
        Some(at) if fits(&at)? => at,
        _ => {
            let new = new_aside(root, name)?;
            kept.push(new.clone());
            stop_here();
            record(kept)?;
            root.join(new)
        }
    };
    for (path, to) in parts {
        let to = at.join(to);
        if let Some(folder) = to.parent().filter(|folder| *folder != at) {
            link_files::create_private_dir(folder)?;
        }
        stop_here();
        match to.symlink_metadata().is_ok() {
            // There already, whole, and the same: only its going was left.
            true => link_files::moving::remove_whole(&path)?,
            false => link_files::moving::move_whole(&path, &to)?,
        }
    }
    stop_here();
    Ok(())
}

/// Puts what agent `agent`'s harness keeps of it, its memory and its chats
/// among it, aside with its folders ([`keep_folder`]), at
/// `data/harnesses/<harness>/` in the last of `kept`: what a move or a
/// backup carries, as its adapter says, so never its install or its keys.
/// What an earlier try put there stays, and the rest goes beside it.
pub(super) fn keep_state(
    root: &Path,
    agent: &Settings,
    kept: &mut Vec<String>,
    record: &mut Record,
) -> anyhow::Result<()> {
    use link_agent_contract::folder::DATA;
    let harness = agent.harness();
    let home = agent.box_of(harness);
    if entries_of(&home)?.is_empty() {
        return Ok(());
    }
    let state = crate::adapter::Adapter::find(harness)?.state()?;
    let at = last_aside(root, &agent.name, kept, record)?;
    let homes = at
        .join(DATA)
        .join(link_files::layout::harness_homes_folder());
    let mut to = homes.join(harness);
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = homes.join(format!("{harness}-{n}"));
        n += 1;
    }
    link_files::create_private_dir(&to)?;
    stop_here();
    crate::transfer::move_state(&home, &to, &state)?;
    // Nothing of its state was left.
    if entries_of(&to)?.is_empty() {
        std::fs::remove_dir(&to)?;
    }
    stop_here();
    Ok(())
}

/// The last of `kept` in `root`, or a new one where it's gone or there's
/// none, `record`ed first.
fn last_aside(
    root: &Path,
    name: &str,
    kept: &mut Vec<String>,
    record: &mut Record,
) -> anyhow::Result<PathBuf> {
    let last = kept.last().map(|last| root.join(last));
    if let Some(at) = last.filter(|at| at.is_dir()) {
        return Ok(at);
    }
    let new = new_aside(root, name)?;
    kept.push(new.clone());
    record(kept)?;
    Ok(root.join(new))
}

/// Puts the messages a cloud held for agent `name`, not given to it yet,
/// aside with its folders, at `data/held.jsonl`: a switch carried those it
/// could, and one it couldn't is never dropped. Where they are, if there
/// were any.
pub(super) fn keep_held(
    root: &Path,
    name: &str,
    kept: &mut Vec<String>,
    record: &mut Record,
) -> anyhow::Result<Option<PathBuf>> {
    let held = crate::bridge::held_file(name);
    if crate::bridge::held_waiting(name)? == (0, 0) {
        return Ok(None);
    }
    let data = last_aside(root, name, kept, record)?.join(link_agent_contract::folder::DATA);
    link_files::create_private_dir(&data)?;
    let mut to = data.join("held.jsonl");
    let mut n = 2;
    while to.symlink_metadata().is_ok() {
        to = data.join(format!("held-{n}.jsonl"));
        n += 1;
    }
    stop_here();
    link_files::moving::move_whole(&held, &to)?;
    Ok(Some(to))
}

/// The folder a stopped move or delete of `agent` put its files in, all or
/// part of them: none when none did.
pub fn begun(agent: &Settings) -> anyhow::Result<Option<PathBuf>> {
    let kept = settings::records::here(&agent.name)?.put_aside;
    let kept = kept.iter().rev().map(|kept| files_dir().join(kept));
    Ok(kept.into_iter().find(|kept| kept.is_dir()))
}

/// Whether agent `name`'s (`id`) copy here is going: a leave or a delete of
/// it began, and may have been cut, so it never counts as whole again.
pub fn leaving(name: &str, id: Option<&str>) -> anyhow::Result<bool> {
    let away = id.map(of_id).transpose()?.flatten().is_some();
    Ok(away || !settings::records::here(name)?.put_aside.is_empty())
}

/// Notes that agent `name`'s copy here is going, before anything of it does
/// ([`leaving`]), where no note of its move says so: the folder it's put
/// aside in is made and recorded.
pub(super) fn going(name: &str, kept: &mut Vec<String>) -> anyhow::Result<()> {
    if kept.is_empty() {
        kept.push(new_aside(&files_dir(), name)?);
        settings::records::put_aside(name, kept)?;
    }
    Ok(())
}

/// Puts the stopped copy of `agent` that's here aside, before one that
/// arrives takes its place: it may hold what no other does. From then on
/// it's [`leaving`], until what came is in place ([`arrived`]).
pub fn replaced(agent: &Settings) -> anyhow::Result<()> {
    if !agent.path().exists() {
        return Ok(());
    }
    let mut kept = settings::records::here(&agent.name)?.put_aside;
    going(&agent.name, &mut kept)?;
    let folder = agent.folder();
    let record: &mut Record = &mut |kept| settings::records::put_aside(&agent.name, kept);
    let folders = (&*agent.dir(), &*folder.data);
    keep_folder(&files_dir(), &agent.name, folders, &[], &mut kept, record)?;
    keep_state(&files_dir(), agent, &mut kept, record)?;
    keep_held(&files_dir(), &agent.name, &mut kept, record).map(drop)
}

/// Agent `name` arrived whole: its copy here is no longer [`leaving`].
/// Where what an earlier copy of it left here stays, kept [`keep_days`]
/// from today.
pub fn arrived(name: &str) -> anyhow::Result<Vec<String>> {
    stop_here();
    let mut kept = settings::records::here(name)?.put_aside;
    if kept.is_empty() {
        return Ok(Vec::new());
    }
    // One made to say it was going, which nothing was put in.
    kept.retain(|kept| std::fs::remove_dir(files_dir().join(kept)).is_err());
    renew(name, &mut kept, &mut |kept| {
        settings::records::put_aside(name, kept)
    })?;
    settings::records::forget_kept(name)?;
    Ok(kept)
}

/// Removes what a move that stopped left in `dir`, by its temporary
/// name: nothing where there's no such folder.
fn clear_temporary(dir: &Path) -> anyhow::Result<()> {
    let reading = || format!("reading {}", dir.display());
    let dir = match Dir::open_unlinked(dir) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        opened => opened.within(reading())?,
    };
    for name in dir.names().within(reading())? {
        if link_files::layout::is_temporary(&name.to_string_lossy()) {
            dir.remove_all(&name).within(reading())?;
        }
    }
    Ok(())
}

/// A new folder of `root` for agent `name`'s, by its name
/// ([`aside_in`]), made here, so no other agent is given the same.
fn new_aside(root: &Path, name: &str) -> anyhow::Result<String> {
    use std::os::unix::fs::DirBuilderExt;
    loop {
        let at = aside_in(root, name)?;
        match std::fs::DirBuilder::new().mode(0o700).create(&at) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err).within(format!("creating {}", at.display())),
        }
        let named = at.file_name().and_then(OsStr::to_str);
        return Ok(named.within("a folder put aside has a name")?.to_string());
    }
}

/// Dates each folder of `kept` today, so it's kept [`keep_days`] more,
/// each new name recorded before its folder has it. One that's gone is
/// no longer named.
pub(super) fn renew(name: &str, kept: &mut Vec<String>, record: &mut Record) -> anyhow::Result<()> {
    let root = files_dir();
    let today = now() / 86400;
    for old in kept.clone() {
        let at = root.join(&old);
        if at.is_dir() && day_of(&old) != Some(today) {
            let new = new_aside(&root, name)?;
            let place = kept.iter().position(|kept| *kept == old).unwrap_or(0);
            kept.insert(place, new.clone());
            stop_here();
            record(kept)?;
            let to = root.join(new);
            stop_here();
            std::fs::rename(&at, &to).within(format!(
                "moving {} to {}",
                at.display(),
                to.display()
            ))?;
        }
    }
    kept.retain(|kept| root.join(kept).is_dir());
    Ok(())
}

/// Lets go of what an agent named `name`, deleted or gone without its last
/// records, left in them, which the next of its name never has: kept
/// [`keep_days`] from today, and said.
pub(crate) fn let_go(name: &str) -> anyhow::Result<()> {
    let settings::records::Here {
        mut put_aside,
        archived,
        ..
    } = settings::records::here(name)?;
    if put_aside.is_empty() && archived.is_empty() {
        return Ok(());
    }
    renew(name, &mut put_aside, &mut |kept| {
        settings::records::put_aside(name, kept)
    })?;
    let folders = put_aside.iter().map(|kept| files_stay(kept));
    let said: Vec<String> = folders
        .chain(crate::deleted::earlier(name, None)?)
        .collect();
    if !said.is_empty() {
        link_format::aside(
            link_format::Report::warning(link_format::sentence!(
                "An agent named {} was deleted here before, and this is another.",
                link_format::Name::new("agent", name)
            ))
            .why(link_format::Sentence::adopt(&said.join(" "))),
        );
    }
    settings::records::forget_kept(name)
}

/// Says that an agent's files stay in the folder of [`files_dir`] `kept`.
pub(super) fn files_stay(kept: &str) -> String {
    let at = tilde(&files_dir().join(kept));
    format!("Its files stay in {at} {}.", kept_for())
}

/// How long what's put aside today is kept, as said.
pub fn kept_for() -> String {
    match keep_days() {
        Some(days) => format!("for {days} days"),
        None => "until you delete it".into(),
    }
}

/// Until when the folder `aside` is kept, in words: a date where
/// something prunes it, else that it waits until you delete it. The
/// folder's name carries the day it was put aside, as [`aside_for`] writes
/// it.
pub fn kept_until(aside: &Path) -> String {
    let dated = aside.file_name().and_then(|n| n.to_str()).and_then(day_of);
    match (keep_days(), dated) {
        (Some(days), Some(day)) => date((day + days) * 86400),
        _ => "you delete it".into(),
    }
}

/// What's in folder `dir`, by its paths, sorted, but what a write or a
/// move that stopped left; nothing where it isn't there.
pub(crate) fn entries_of(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).within(format!("reading {}", dir.display())),
    };
    let mut paths = entries
        .map(|entry| Ok(entry?.path()))
        .collect::<std::io::Result<Vec<_>>>()
        .within(format!("reading {}", dir.display()))?;
    paths.retain(|path| {
        !path
            .file_name()
            .is_some_and(|name| link_files::layout::is_temporary(&name.to_string_lossy()))
    });
    paths.sort();
    Ok(paths)
}

/// Every original an install was set aside in, by its folder in
/// [`files_dir`], across all agents. Empty where none is.
pub fn homes_set_aside() -> anyhow::Result<Vec<PathBuf>> {
    entries_of(&files_dir())
}

/// What of an agent's data `data` is its state: each entry but its
/// harnesses' homes and the rest it keeps only while it runs
/// ([`link_files::layout::agent_runtime_folders`]), which keep
/// credentials and sign-ins.
fn data_state(data: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let runtime = link_files::layout::agent_runtime_folders();
    let mut state = entries_of(data)?;
    state.retain(|path| {
        !runtime
            .iter()
            .any(|r| path.file_name() == Some(OsStr::new(r)))
    });
    Ok(state)
}

/// What agent `note` left here, if it's kept, as an agent's folder: its
/// own folder and its data's state, and as its Home its files folder,
/// which a move carries. Nothing is there for one of yours, which was
/// never put aside.
pub fn kept_files(note: &Note) -> Option<link_agent_contract::folder::Folder> {
    let kept = note.kept.iter().rev().map(|kept| files_dir().join(kept));
    let kept = kept.into_iter().find(|kept| kept.is_dir())?;
    let home = settings::home(&note.name);
    let files = match note.files.as_deref().unwrap_or(&home).strip_prefix(&home) {
        Ok(inside) => kept.join(link_agent_contract::folder::HOME).join(inside),
        Err(_) => kept.join("files"),
    };
    Some(link_agent_contract::folder::Folder::new(
        &kept,
        &kept.join(link_agent_contract::folder::DATA),
        Some(&files),
    ))
}

/// The folders of Home `home` that hold more than files folder `files`, by
/// their paths in it, each with the name in it that leads to `files`: every
/// one on the way there, or Home alone where `files` is elsewhere.
fn beside(home: &Path, files: &Path) -> Vec<(PathBuf, Option<OsString>)> {
    let Ok(inside) = files.strip_prefix(home) else {
        return vec![(PathBuf::new(), None)];
    };
    let mut at = PathBuf::new();
    inside
        .iter()
        .map(|name| {
            let folder = (at.clone(), Some(name.to_os_string()));
            at.push(name);
            folder
        })
        .collect()
}

/// The folder `inside` in the one at `top`, open, and the names in it but
/// those in `but` and of empty folders.
fn others(top: &Path, inside: &Path, but: &[OsString]) -> std::io::Result<(Dir, Vec<OsString>)> {
    let dir = crate::layout::step_down(top, inside, None)?;
    let mut names = dir.names()?;
    names.retain(|name| {
        !but.contains(name)
            && !dir
                .folder(name)
                .and_then(|folder| folder.names())
                .is_ok_and(|names| names.is_empty())
    });
    Ok((dir, names))
}

/// The names in an agent's own folder (`agent/`) a move carries, its
/// picture's in each format and what it keeps of the harnesses it left
/// ([`crate::carried`]) among them.
fn carried_own() -> Vec<OsString> {
    link_store_contract::storage::Collection::ALL
        .iter()
        .map(|collection| collection.directory().into())
        .chain([link_harness_contract::harness::layout::HARNESSES.into()])
        .chain(MediaType::ALL.map(|format| format.file_name().into()))
        .collect()
}

/// Puts back the picture agent `agent` left here with, as `note` says
/// where, if it has none: a backup carries none.
pub fn picture_back(note: &Note, agent: &Settings) -> anyhow::Result<()> {
    let own = agent.folder().agent;
    if crate::picture::read(&own)?.is_some() {
        return Ok(());
    }
    for kept in note.kept.iter().rev() {
        let left = files_dir()
            .join(kept)
            .join(link_agent_contract::folder::AGENT);
        if let Some(picture) = crate::picture::read(&left)? {
            return crate::picture::put(&own, Some(&picture));
        }
    }
    Ok(())
}

/// What of an agent's folder put aside at `kept` a move didn't carry, by
/// the folders it's in: each by its path in `kept` and in the agent's
/// folder, and the names in it that aren't more. `home` is the agent's
/// Home, and `files` its files folder.
fn more_in(home: &Path, files: &Path) -> Vec<(PathBuf, PathBuf, Vec<OsString>)> {
    use link_agent_contract::folder::{AGENT, HOME};
    beside(home, files)
        .into_iter()
        .map(|(inside, way)| {
            let at = Path::new(HOME).join(inside);
            (at.clone(), at, way.into_iter().collect())
        })
        .chain([
            (AGENT.into(), AGENT.into(), carried_own()),
            (BESIDE.into(), PathBuf::new(), Vec::new()),
        ])
        .collect()
}

/// Whether the agent's folder put aside at `kept` holds more than a move
/// carries ([`more_in`]). What can't be read counts.
pub(super) fn holds_more(kept: &Path, home: &Path, files: &Path) -> bool {
    more_in(home, files)
        .iter()
        .any(|(at, _, carried)| match others(kept, at, carried) {
            Ok((_, names)) => !names.is_empty(),
            Err(err) => err.kind() != std::io::ErrorKind::NotFound,
        })
}

/// Puts back into the folder of agent `agent`, back here, what of it
/// waited here while `note` said it was elsewhere: all but what a move
/// carries, which came with it. Each is moved to its place, or copied
/// where it can't be, wherever there's none of its name; what stays is
/// said, and kept [`keep_days`] from today. The latest put aside goes
/// first. Done again after a stop, it goes on with the rest.
pub fn home_back(note: &mut Note, agent: &Settings) -> anyhow::Result<Brought> {
    let mut back = Brought::default();
    // What a move that didn't carry it left here, the latest first.
    for kept in note.kept.iter().rev() {
        let left = files_dir()
            .join(kept)
            .join(link_agent_contract::folder::AGENT);
        carried::back(&left, &agent.folder().agent)?;
    }
    if !note.holds_more() {
        return Ok(back);
    }
    note.renew()?;
    let (was_home, top) = (settings::home(&note.name), agent.dir());
    let files = note.files.as_deref().unwrap_or(&was_home);
    let put_back = |kept: &Path, back: &mut Brought| -> anyhow::Result<()> {
        std::fs::create_dir_all(&top).within(format!("creating {}", top.display()))?;
        for (inside, place, carried) in more_in(&was_home, files) {
            let (from, names) = match others(kept, &inside, &carried) {
                Ok(others) => others,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err.into()),
            };
            if names.is_empty() {
                continue;
            }
            let into = crate::layout::step_down(&top, &place, Some(0o755))?;
            let (at, to) = (kept.join(&inside), top.join(&place));
            let mut copied = Vec::new();
            for name in names {
                stop_here();
                let mut moved = from.rename_new_to(&name, &into, &name);
                // An empty folder is no one's: removed only if it's one.
                if moved
                    .as_ref()
                    .is_err_and(|err| err.kind() == std::io::ErrorKind::AlreadyExists)
                    && into.remove_folder(&name).is_ok()
                {
                    moved = from.rename_new_to(&name, &into, &name);
                }
                match moved {
                    Ok(()) => back.came.push(place.join(&name).display().to_string()),
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        back.stayed.push((
                            at.join(&name),
                            anyhow::anyhow!("{} is there already", to.join(&name).display()),
                        ));
                    }
                    // Another disk's, or a folder it can't move: the copy
                    // says why where that can't be done either.
                    Err(_) => copied.push(name),
                }
            }
            let copied = carried::bring((&from, &at), copied, (&into, &to), Links::Keep)?;
            back.came.extend(copied.came);
            back.stayed.extend(copied.stayed);
        }
        Ok(())
    };
    for kept in note.kept.iter().rev() {
        let kept = files_dir().join(kept);
        put_back(&kept, &mut back)
            .within(format!("the rest of its Home stays in {}", kept.display()))?;
    }
    stop_here();
    Ok(back)
}
