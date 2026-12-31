//! A project's dot files that run outside the sandbox, read only at the
//! top of every folder a sandbox writes, unless its policy names the
//! folder in `write_dot_files` (a spec's `[files] write_dot_files`).
//!
//! What's written there runs later as you, outside the sandbox, without
//! your running the project itself:
//!
//! - `.git`, all of it: its settings (`core.fsmonitor`, `core.sshCommand`,
//!   aliases, filters) run on any git command, its hooks on a commit, a
//!   checkout or a push, and a file in it (`commondir`) can point git at
//!   settings elsewhere. As a file (a worktree's or a submodule's), it
//!   says where git finds them.
//! - `.envrc`, which direnv runs when you `cd` into the folder.
//! - `.vscode`, whose tasks and settings your editor runs when it opens
//!   the folder, and `.idea`, JetBrains IDEs' run configurations.
//! - The hooks folder git's settings name in the folder (`core.hooksPath`,
//!   such as husky's `.husky/_`), and settings files they include from it.
//!   Each is kept where it really is, and each link to it that's in the
//!   folder is a link there.
//! - The repository a `.git` file names in the folder (`git init
//!   --separate-git-dir`), and a worktree's main one, as `.git` is.
//!   One below the top is read only, and each folder above it pinned
//!   (`scripts` for `scripts/hooks`): a folder above a mount could be
//!   renamed and made again. husky's `.husky` is kept whole, below.
//!   Each is kept in whichever folder the sandbox writes holds it, not
//!   only the one whose settings name it.
//! - What makes the folder a repository itself, which git takes it for
//!   where its top has no `.git` ([`top`]).
//! - What a hook manager run from a stub in `.git/hooks` reads from the
//!   top of the folder ([`hook_managers`]: pre-commit's and lefthook's
//!   settings, husky's folder), where it's there, and lefthook's second
//!   file where its first is.
//!
//! A folder the whole machine writes, sticky and open to everyone (`/tmp`,
//! X's `/tmp/.X11-unix`), has none: no project lives there, and any user
//! may already make or take away what's at its top. A program can give its
//! own folder that mode, so one of yours is a project whatever its mode.
//!
//! On Linux each is mounted read only over the folder's own bind; one that
//! isn't there is made empty for the run (a folder, or for an included
//! settings file, a file) and removed after ([`crate::linux::mounts`]),
//! but for `.envrc`, which direnv won't run until it's allowed. In Link's
//! own data folders (`~/Link/Agents`, `~/Link/Teams`), where no person's
//! project lives, none is made: one a program in the sandbox makes is
//! kept for the next as its run ends, where no tool looks, and the file tool
//! never writes one. A `lefthook-local.yml` that appears in any other folder is
//! put aside then, never removed, since it may be its owner's. A link
//! there is refused: what it points at could be swapped. So is one that
//! can't be looked at, once its folder is open to its owner again
//! ([`crate::reopened`]). On macOS,
//! Seatbelt refuses writing each path, there or not, matched without case
//! as the Mac's disks are.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::constants::EVERYONES_FOLDERS;
use crate::git_settings::Named;

mod top;
use top::at_the_top;

/// The names at the top of a folder that run outside the sandbox, as
/// the sandbox's contract lists them (`dot_files.toml`).
pub fn names() -> &'static [String] {
    &link_sandbox_contract::dot_files::get().names
}

/// What hook managers read from the top of a folder, and run from a stub
/// git's hooks start: pre-commit's settings, lefthook's settings and
/// scripts, husky's folder. Kept read only where they're there; none is
/// made where it isn't.
pub fn hook_managers() -> &'static [String] {
    &link_sandbox_contract::dot_files::get().hook_managers
}

/// Whether `name` (one part of a path) is one of [`names`], whatever its
/// case, as a Mac's disk finds it.
pub fn named(name: &str) -> bool {
    link_sandbox_contract::dot_files::named(name)
}

/// What a path at the top of a folder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// A link (Linux refuses the sandbox).
    Link,
    /// It can't be looked at, so it may be anything (Linux refuses the
    /// sandbox).
    Unseen,
}

/// One path that runs outside, at the top of a folder the sandbox writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The folder the sandbox writes that holds it.
    pub folder: PathBuf,
    /// Its path in the folder: `.git`, `.husky/_`.
    pub rel: PathBuf,
    /// What it is; when it isn't there, what Linux makes in its place.
    pub kind: Kind,
    /// Whether it's there, or can't be looked at: only one that surely
    /// isn't there is made, or removed after.
    pub exists: bool,
    /// A folder above a hooks folder or included file below the top:
    /// kept from being renamed or removed, not read only, so what else is
    /// in it stays the sandbox's to write.
    pub pin: bool,
    /// Only a hook manager's to read ([`hook_managers`]), and nothing
    /// git's own settings name.
    pub managed: bool,
    /// Whether its folder is in Link's own data folders
    /// (`~/Link/Agents`, `~/Link/Teams`), where no person's project
    /// lives: one that isn't there is never made, but removed when a
    /// run ends ([`Entry::sweeps`]).
    pub swept: bool,
    /// What settings name in it, where they name only that and it isn't
    /// there yet, each from the folder: all a sweep removes of it.
    pub within: BTreeSet<PathBuf>,
    /// The folders whose tools run it: with the dot files of each open, so
    /// is it.
    pub by: BTreeSet<PathBuf>,
}

impl Entry {
    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.rel)
    }

    /// Whether Linux puts an empty placeholder here while a sandbox runs:
    /// it isn't there, but for `.envrc`, which direnv runs only once you
    /// `direnv allow` it, so a new one runs nothing by itself.
    /// Never in Link's data folders, which are swept instead.
    pub fn placeholder(&self) -> bool {
        !self.swept && self.missing() && self.rel != Path::new(".envrc")
    }

    /// Whether Linux removes it when a run ends, if a program in the
    /// sandbox made it: in Link's data folders, where it wasn't there,
    /// `.envrc` too.
    pub fn sweeps(&self) -> bool {
        self.swept && self.missing()
    }

    /// Not there, and nothing of a folder kept above it: what a
    /// placeholder or a sweep is for.
    fn missing(&self) -> bool {
        !self.exists && !self.pin && self.kind != Kind::Link
    }

    /// Whether Linux mounts it read only: it's there, or a placeholder is.
    pub fn mounted(&self) -> bool {
        self.exists || self.placeholder()
    }

    /// Whether it's a mount of its own on Linux: never a link, and nothing
    /// in a folder that isn't there.
    pub fn stands(&self) -> bool {
        self.kind != Kind::Link && self.mounted() && self.folder.is_dir()
    }
}

/// What runs outside from the folders the sandbox writes (`write`,
/// resolved), but for those in `open`: at the top of each ([`names`] and
/// what hook managers read), and what `named`, git's settings for them,
/// names in any. `data`: Link's data folders ([`Entry::swept`]).
pub(crate) fn of(
    write: &[PathBuf],
    open: &[PathBuf],
    named: &Named,
    data: &[PathBuf],
) -> Vec<Entry> {
    let kept = kept(write, open);
    let mut entries = Vec::new();
    for folder in &kept {
        let own = at_the_top(folder);
        // Inside another it writes, a folder above it could be renamed and
        // made again, with all of these.
        if own.iter().any(|entry| entry.exists)
            && let Some((outer, rel)) = holder(write, folder)
        {
            pins(&mut entries, outer, rel, &one(folder));
        }
        own.into_iter().for_each(|entry| push(&mut entries, entry));
    }
    let mut whole: Vec<&PathBuf> = Vec::new();
    for (places, kind, repositories) in [
        (&named.repositories, Kind::Folder, true),
        (&named.hooks, Kind::Folder, false),
        (&named.includes, Kind::File, false),
    ] {
        for (place, by) in places {
            // What a repository holds is kept with it, all of it.
            if covered(&kept, place) || whole.iter().any(|kept| place.starts_with(kept)) {
                continue;
            }
            let Some((folder, rel)) = holder(write, place) else {
                continue;
            };
            below_the_top(&mut entries, folder, rel, kind, by);
            // One the sandbox is given itself has its own top's kept.
            if repositories && !write.contains(place) {
                whole.push(place);
            }
        }
    }
    // In a folder that's everyone's, nothing is made or taken away.
    entries.retain(|entry| entry.exists || !shared(&entry.folder));
    for entry in &mut entries {
        entry.swept |= link_sandbox_contract::dot_files::in_swept(&entry.folder, data);
    }
    entries
}

/// Of `write`, each folder once whose dot files the sandbox may not write:
/// none in `open`, and none that's everyone's.
pub(crate) fn kept(write: &[PathBuf], open: &[PathBuf]) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::new();
    for folder in write {
        if !open.contains(folder) && !kept.contains(folder) && !shared(folder) {
            kept.push(folder.clone());
        }
    }
    kept
}

/// Each of `write` that git finds its hooks or settings in for one of its
/// folders, by `named` or in the repository itself, or that's in such a
/// folder: given by name, so written, and what's written there runs outside.
pub(crate) fn given(write: &[PathBuf], named: &Named) -> Vec<PathBuf> {
    let folders = &link_sandbox_contract::dot_files::get().repository.folders;
    let own = named
        .repositories
        .keys()
        .flat_map(|repository| folders.iter().map(|name| repository.join(name)));
    let named = named.hooks.keys().chain(named.includes.keys()).cloned();
    let places: Vec<PathBuf> = named.chain(own).collect();
    write
        .iter()
        .filter(|folder| places.iter().any(|place| folder.starts_with(place)))
        .cloned()
        .collect()
}

/// Says each of `given` ([`given`]), as a sandbox starts.
pub(crate) fn say_given(given: &[PathBuf]) {
    for folder in given {
        link_format::aside(link_format::Note(link_format::sentence!(
            "Git finds its hooks or settings in {}, which this sandbox is given to write: what it \
             writes there runs outside it when you next use git.",
            link_format::Foreign::new(&folder.display().to_string())
        )));
    }
}

/// Each folder on the way to what git's settings name (`named`) and to what
/// hook managers read in one of `kept`: closed, one would hide it.
pub(crate) fn ways(kept: &[PathBuf], named: &Named) -> Vec<PathBuf> {
    let places = [&named.repositories, &named.hooks, &named.includes];
    let read = hook_managers().iter().map(Path::new);
    let read: BTreeSet<&Path> = read.filter_map(Path::parent).collect();
    let named = places
        .into_iter()
        .flat_map(|places| places.keys())
        .filter(|place| !covered(kept, place))
        .filter_map(|place| place.parent().map(Path::to_path_buf));
    let managed = kept
        .iter()
        .flat_map(|folder| read.iter().map(|above| folder.join(above)));
    named.chain(managed).collect()
}

/// The outermost of `write` that `place` is in, one of everyone's only
/// where no other is, and its path there.
pub(crate) fn holder<'a>(write: &'a [PathBuf], place: &'a Path) -> Option<(&'a Path, &'a Path)> {
    write
        .iter()
        .filter(|folder| place != folder.as_path())
        .filter_map(|folder| Some((folder.as_path(), place.strip_prefix(folder).ok()?))) // not in it
        .min_by_key(|(folder, _)| (shared(folder), folder.components().count()))
}

/// `folder` alone, as [`Entry::by`].
fn one(folder: &Path) -> BTreeSet<PathBuf> {
    BTreeSet::from([folder.to_path_buf()])
}

/// Whether `folder` is one the whole machine writes, sticky and open to
/// everyone (`/tmp`, X's `/tmp/.X11-unix`): no project lives there, any
/// user may already make or take away a `.git` in it, and another
/// installation's sandboxes write it too, so nothing is made, mounted or
/// swept at its top.
pub(crate) fn shared(folder: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // SAFETY: geteuid has no preconditions.
    let runner = unsafe { libc::geteuid() };
    folder.metadata().is_ok_and(|m| {
        m.is_dir()
            && m.permissions().mode() & 0o1002 == 0o1002
            && everyones(folder, m.uid(), runner)
    })
}

/// Whether a sandbox `runner` runs can't have given `folder`, `owner`'s,
/// its mode: another user's, or one of [`EVERYONES_FOLDERS`]. Root may
/// change any folder's, so for root only those are.
fn everyones(folder: &Path, owner: u32, runner: u32) -> bool {
    (runner != 0 && owner != runner)
        || EVERYONES_FOLDERS
            .iter()
            .any(|named| folder == Path::new(named))
}

/// Adds `next`, or what it asks beyond the one that's there already.
pub(crate) fn push(entries: &mut Vec<Entry>, next: Entry) {
    let path = next.path();
    match entries.iter_mut().find(|entry| entry.path() == path) {
        Some(kept) => {
            kept.managed &= next.managed;
            // Kept read only, whatever else only pins it.
            kept.pin &= next.pin;
            // All of it, where one asks for all.
            match kept.within.is_empty() || next.within.is_empty() {
                true => kept.within.clear(),
                false => kept.within.extend(next.within),
            }
            kept.by.extend(next.by);
        }
        None => entries.push(next),
    }
}

/// Adds `rel` (a repository, a hooks folder, or an included file), read
/// only. Below the top, each folder above it is pinned, so none can be
/// renamed and made again with what the sandbox wants there; where one of
/// them isn't there (a placeholder would be made, which could be), that
/// one is kept whole instead.
pub(crate) fn below_the_top(
    entries: &mut Vec<Entry>,
    folder: &Path,
    rel: &Path,
    kind: Kind,
    by: &BTreeSet<PathBuf>,
) {
    let there = |above: &&Path| {
        folder
            .join(above)
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_dir())
    };
    let mut above: Vec<&Path> = rel.ancestors().skip(1).collect();
    above.retain(|above| !above.as_os_str().is_empty());
    above.reverse();
    let mut next = match above.iter().find(|above| !there(above)) {
        Some(gone) => Entry {
            within: BTreeSet::from([rel.to_path_buf()]),
            ..entry(folder, gone, Kind::Folder)
        },
        None => entry(folder, rel, kind),
    };
    next.by.clone_from(by);
    if let Some(above) = next.rel.parent() {
        pins(entries, folder, above, by);
    }
    push(entries, next);
}

/// Pins `rel` in `folder`, and each folder above it there.
fn pins(entries: &mut Vec<Entry>, folder: &Path, rel: &Path, by: &BTreeSet<PathBuf>) {
    let mut above: Vec<&Path> = rel.ancestors().collect();
    above.reverse();
    for rel in above.into_iter().filter(|rel| !rel.as_os_str().is_empty()) {
        push(
            entries,
            Entry {
                pin: true,
                by: by.clone(),
                ..entry(folder, rel, Kind::Folder)
            },
        );
    }
}

/// Whether `place` is in one of [`names`] of one of `kept` already.
fn covered(kept: &[PathBuf], place: &Path) -> bool {
    kept.iter()
        .filter_map(|folder| place.strip_prefix(folder).ok()?.components().next()) // not in it
        .any(|first| named(&first.as_os_str().to_string_lossy()))
}

/// `rel` in `folder` as it is now; `missing`, what to make when it isn't
/// there. A link on the way to it is a link, and only one that isn't
/// there is missing: any other failure leaves it unseen.
fn entry(folder: &Path, rel: &Path, missing: Kind) -> Entry {
    let mut at = folder.to_path_buf();
    let mut kind = missing;
    let mut exists = true;
    for part in rel.components() {
        at.push(part);
        match at.symlink_metadata() {
            Ok(meta) if meta.file_type().is_symlink() => {
                kind = Kind::Link;
                break;
            }
            Ok(meta) if meta.is_dir() => kind = Kind::Folder,
            Ok(_) => kind = Kind::File,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                kind = missing;
                exists = false;
                break;
            }
            Err(_) => {
                kind = Kind::Unseen;
                break;
            }
        }
    }
    Entry {
        folder: folder.to_path_buf(),
        rel: rel.to_path_buf(),
        kind,
        exists,
        pin: false,
        managed: false,
        swept: false,
        within: BTreeSet::new(),
        by: one(folder),
    }
}

/// An error for one of `entries` (those of folders that exist) Linux
/// can't keep read only: a link, which the sandbox could point elsewhere,
/// or one that can't be looked at. A link that `left` says a run made is let
/// be: it's no more than the file a program may make there, and refusing it
/// would let one stop the next start. Those let be.
pub(crate) fn refuse_unkept(
    entries: &[Entry],
    left: impl Fn(&Entry) -> bool,
) -> anyhow::Result<Vec<PathBuf>> {
    let mut let_be = Vec::new();
    for entry in entries {
        if entry.kind == Kind::Unseen {
            let closed = closed_above(entry);
            anyhow::bail!(
                "{} can't be looked at, so the sandbox can't keep what runs outside it read only \
                 there: {} is closed to you. Have its owner let you list and search it, or leave \
                 {} out of what the sandbox writes",
                entry.path().display(),
                closed.display(),
                entry.folder.display()
            );
        }
        if entry.kind != Kind::Link || !entry.folder.is_dir() {
            continue;
        }
        if left(entry) {
            let_be.push(entry.path());
            continue;
        }
        return Err(crate::links::Unkept {
            link: entry.path(),
            // None where it's kept by name, whoever's dot files are open.
            folders: entry.by.iter().cloned().collect(),
        }
        .into());
    }
    Ok(let_be)
}

/// The folder that keeps `entry` from being looked at.
fn closed_above(entry: &Entry) -> PathBuf {
    let mut at = entry.folder.clone();
    for part in entry.rel.components() {
        let next = at.join(part);
        if next.symlink_metadata().is_err() {
            break;
        }
        at = next;
    }
    at
}

/// Of `entries` (those of folders that exist), what Linux has while the
/// sandbox runs ([`crate::linux::mounts`]): made empty where it isn't there,
/// and held where it's one another run made, so that run doesn't remove it
/// from under this one. A HEAD that's a folder already may be another run's
/// as well as yours, which isn't Link's to take away. Any other folder
/// that's only pinned is no one's placeholder.
pub fn wanted(entries: &[Entry]) -> Vec<crate::linux::mounts::Wanted> {
    let head = &link_sandbox_contract::dot_files::get().repository.head;
    entries
        .iter()
        .filter(|e| e.folder.is_dir() && e.mounted() && e.kind != Kind::Link)
        .filter(|e| !e.pin || e.rel == Path::new(head))
        .map(|e| crate::linux::mounts::Wanted {
            folder: e.folder.clone(),
            rel: e.rel.clone(),
            file: e.kind == Kind::File,
        })
        .collect()
}

/// Of `entries` (those of folders that exist), what Linux removes when a
/// run ends where a program in the sandbox made it ([`Entry::sweeps`]),
/// each as a folder and its path there: of what settings only name
/// something in, that alone.
pub fn swept(entries: &[Entry]) -> Vec<crate::linux::mounts::Wanted> {
    entries
        .iter()
        .filter(|e| e.folder.is_dir() && e.sweeps())
        .flat_map(|e| {
            let whole = e.within.is_empty().then_some(&e.rel);
            whole
                .into_iter()
                .chain(&e.within)
                .map(|rel| crate::linux::mounts::Wanted {
                    folder: e.folder.clone(),
                    rel: rel.clone(),
                    file: e.kind == Kind::File,
                })
        })
        .collect()
}

/// A Seatbelt regex matching `rel` in `folder`, and what's in it (or, for
/// a file, it alone), whatever the case of `rel`'s letters: a Mac's disk
/// finds `.GIT` at `.git`, and folds `ſ` to `s` and the Kelvin sign to `k`.
pub fn seatbelt_regex(folder: &Path, rel: &Path, file: bool) -> String {
    let mut out = String::from("^");
    out += &escape(&folder.display().to_string());
    out.push('/');
    for c in rel.display().to_string().chars() {
        match c {
            's' | 'S' => out += "(s|S|\u{17f})",
            'k' | 'K' => out += "(k|K|\u{212a})",
            c if c.is_ascii_alphabetic() => {
                out.push('[');
                out.push(c.to_ascii_lowercase());
                out.push(c.to_ascii_uppercase());
                out.push(']');
            }
            c => out += &escape(&c.to_string()),
        }
    }
    out += match file {
        true => "$",
        false => "(/|$)",
    };
    out
}

/// `text` for a Seatbelt regex: its special characters escaped, and a
/// quote, which would end the profile's string, as any one character.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '"' => out.push('.'),
            '.' | '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests;
