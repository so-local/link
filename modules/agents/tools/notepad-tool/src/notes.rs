//! The agent's notes: one markdown file in its own folder
//! (`memory/notes.md`), what it noted for itself, a note a line.
//! `remember` adds a note, changes one or forgets one, and never lets the
//! file grow past its most, so the notes stay a section of the agent's
//! prompt (its harness reads the file into it).
//!
//! The file is written in one step, through the handle of the folder
//! it's in, never through a link, one writer at a time.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use link_files::nofollow;
use serde::Serialize;

use crate::limits::limits;

/// The agent's notes file, and the most it may hold.
#[derive(Clone, Debug)]
pub struct Notes {
    /// The agent's own folder, the notes in it.
    root: PathBuf,
    /// The folders on the way to the notes, as names (`memory`).
    folder: Vec<String>,
    /// Its file's name (`notes.md`).
    name: String,
    /// The most it may hold, in bytes.
    pub most: u64,
}

/// How a note says the conversation it was saved in: after it, as
/// `(from telegram:42)`.
const FROM_OPEN: &str = "(from ";
const FROM_CLOSE: &str = ")";

/// A note's line without the conversation it says it was saved in.
fn unlabelled(line: &str) -> &str {
    match line.rfind(&format!(" {FROM_OPEN}")) {
        Some(at) if line.ends_with(FROM_CLOSE) => &line[..at],
        _ => line,
    }
}

/// What `remember` did.
#[derive(Debug, PartialEq, Serialize)]
pub struct Remembered {
    /// `added`, `changed`, `forgot`, or `unchanged` (already noted).
    pub done: &'static str,
    /// The notes' path in the agent's folder.
    pub path: String,
    /// Their size now, and the most they may be, in bytes.
    pub bytes: u64,
    pub most: u64,
}

impl Notes {
    /// The notes at `file`, a markdown file's path in `root` (the agent's
    /// own folder), outside any hidden folder, holding at most `most`
    /// bytes.
    pub fn new(root: &Path, file: &str, most: u64) -> Result<Notes> {
        let mut names = Vec::new();
        for part in Path::new(file).components() {
            match part {
                Component::Normal(name) => names.push(
                    name.to_str()
                        .context("the notes' path isn't text")?
                        .to_string(),
                ),
                _ => bail!("the notes' path ({file}) isn't plain, in the agent's folder"),
            }
        }
        let Some((name, folder)) = names.split_last() else {
            bail!("the notes are a file, not the agent's folder");
        };
        ensure!(
            name.ends_with(".md"),
            "the notes ({file}) are a markdown file"
        );
        ensure!(
            names.iter().all(|n| !n.starts_with('.')),
            "the notes ({file}) can't be in a hidden folder"
        );
        ensure!(most > 0, "the notes may hold at least a byte");
        let notes = Notes {
            root: root.to_path_buf(),
            folder: folder.to_vec(),
            name: name.clone(),
            most,
        };
        // Made private as they're opened: a folder not made yet has none.
        if let Ok(dir) = notes.dir() {
            make_private(&dir, &notes.name)
                .with_context(|| format!("making {} yours alone", notes.path()))?;
        }
        Ok(notes)
    }

    /// The folder the notes are in, opened a name at a time from the
    /// agent's folder: a link on the way is refused.
    fn dir(&self) -> Result<nofollow::Dir> {
        let mut dir = match self.folder.is_empty() {
            true => nofollow::Dir::open(&self.root),
            false => nofollow::Dir::search_unlinked(&self.root),
        }
        .with_context(|| format!("opening {}", self.root.display()))?;
        for name in &self.folder {
            dir = dir
                .folder(OsStr::new(name))
                .with_context(|| format!("opening {} (a link is refused)", self.path()))?;
        }
        Ok(dir)
    }

    /// The notes' path in the agent's folder (`memory/notes.md`).
    pub fn path(&self) -> String {
        let mut path = self.folder.join("/");
        if !path.is_empty() {
            path.push('/');
        }
        path + &self.name
    }

    /// Adds `note`, or, with `replaces`, changes the one note holding that
    /// text to `note`, or forgets it when `note` is empty. Refused past the
    /// most, saying how far.
    pub fn remember(&self, note: &str, replaces: Option<&str>) -> Result<Remembered> {
        self.remember_from(note, replaces, None)
    }

    /// [`Self::remember`], the note labelled with the conversation it was
    /// saved in (`from`, its thread), so the notes read as what was said
    /// where. A note that looks like it holds a secret is refused
    /// ([`link_format::scrub::secret_shaped`]): the notes are in every
    /// later prompt.
    pub fn remember_from(
        &self,
        note: &str,
        replaces: Option<&str>,
        from: Option<&str>,
    ) -> Result<Remembered> {
        // One line each: a note's own lines joined.
        let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
        let replaces = replaces.map(str::trim).filter(|r| !r.is_empty());
        ensure!(
            !note.is_empty() || replaces.is_some(),
            "a note to add, or 'replaces' to change or forget one"
        );
        if let Some(why) = link_format::scrub::secret_shaped(&note) {
            bail!(
                "nothing was noted: {why}, and your notes are never where a secret is kept (they \
                 go into every later prompt). A password manager keeps one"
            );
        }
        let note = match from
            .map(str::trim)
            .filter(|f| !f.is_empty() && !note.is_empty())
        {
            Some(from) => format!("{note} {FROM_OPEN}{}{FROM_CLOSE}", link_format::clean(from)),
            None => note,
        };
        let dir = self.dir()?;
        let _held = dir
            .lock(libc::LOCK_EX)
            .context("holding the notes' folder")?;
        self.write(&dir, &note, replaces)
    }

    fn write(&self, dir: &nofollow::Dir, note: &str, replaces: Option<&str>) -> Result<Remembered> {
        // What's there now, past the most too (edited by hand), to say so.
        let current = || -> Result<String> {
            let max = self.most.max(limits().file_max);
            match dir.read(OsStr::new(&self.name), max) {
                Ok(bytes) => String::from_utf8(bytes).context("the notes aren't text"),
                // None yet: empty.
                Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
                // A link is replaced, never followed.
                Err(err) if nofollow::is_link(&err) => Ok(String::new()),
                Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                    bail!("your notes aren't a file of at most {max} bytes: they're edited by hand")
                }
                Err(err) => Err(err).with_context(|| format!("reading {}", self.path())),
            }
        };
        // A hand edit takes no lock: one made while the note was added is
        // read again, never written over.
        for _ in 0..limits().tries {
            let before = current()?;
            let (after, done) = self.edited(&before, note, replaces)?;
            let Some(after) = after else {
                return Ok(self.remembered(done, before.len() as u64));
            };
            if current()? != before {
                continue;
            }
            replace(dir, &self.name, after.as_bytes())
                .with_context(|| format!("writing {}", self.path()))?;
            return Ok(self.remembered(done, after.len() as u64));
        }
        bail!("your notes kept changing as they were written: try again")
    }

    /// The notes `before`, `note` added, changed or forgotten: what they
    /// are after (none when unchanged), and what was done. Refused past
    /// the most, saying how far.
    fn edited(
        &self,
        before: &str,
        note: &str,
        replaces: Option<&str>,
    ) -> Result<(Option<String>, &'static str)> {
        let mut lines: Vec<String> = before.lines().map(str::to_string).collect();
        let line = format!("- {note}");
        let done = match replaces {
            // Noted already, wherever it was.
            None if lines
                .iter()
                .any(|l| unlabelled(l.trim()) == unlabelled(&line)) =>
            {
                "unchanged"
            }
            None => {
                lines.push(line);
                "added"
            }
            Some(old) => {
                let holding: Vec<usize> = (0..lines.len())
                    .filter(|&i| lines[i].contains(old))
                    .collect();
                let &[at] = holding.as_slice() else {
                    match holding.len() {
                        0 => bail!("no note holds {old:?}: your notes are in your instructions"),
                        n => bail!("{n} notes hold {old:?}: give more of the one to change"),
                    }
                };
                match note.is_empty() {
                    true => {
                        lines.remove(at);
                        "forgot"
                    }
                    false => {
                        lines[at] = line;
                        "changed"
                    }
                }
            }
        };
        let mut after = lines.join("\n");
        if !after.is_empty() {
            after.push('\n');
        }
        let bytes = after.len() as u64;
        if done == "unchanged" {
            return Ok((None, done));
        }
        // Forgetting is always allowed: it's how notes past their most
        // (edited by hand) shrink.
        ensure!(
            bytes <= self.most || done == "forgot",
            "that makes your notes {bytes} bytes, past their most ({}): change or forget \
             some first ('replaces'), or say it in fewer words",
            self.most
        );
        Ok((Some(after), done))
    }

    fn remembered(&self, done: &'static str, bytes: u64) -> Remembered {
        Remembered {
            done,
            path: self.path(),
            bytes,
            most: self.most,
        }
    }
}

/// Replaces file `name` in `dir` with `bytes`, whole, in one step:
/// written to a file of its own beside it, then renamed over it, so a
/// reader sees the old or the new, never part, and the folder synced, so
/// the rename outlasts a crash. A link at `name` is replaced, never
/// followed. The file is the user's alone (0600).
fn replace(dir: &nofollow::Dir, name: &str, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let temp = link_files::layout::temporary_name();
    let temp = OsStr::new(&temp);
    // Drawn at random and made new: another writer's file is never
    // removed or written through.
    let renamed = dir
        .create_new(temp, 0o600)
        .and_then(|mut file| {
            // Made 0600 whatever the umask.
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| dir.rename(temp, OsStr::new(name)))
        .and_then(|()| dir.sync_all());
    if let Err(err) = &renamed
        && let Err(left) = dir.remove_file(temp)
        && left.kind() != io::ErrorKind::NotFound
    {
        link_format::daemon::warn!("a note's file of its own wasn't removed after {err}: {left}");
    }
    renamed
}

/// Makes file `name` in `dir` the user's alone (0600), when it's there, a
/// regular file and its only name: one kept before, as the umask left it,
/// is private from the first time it's opened, not the first time it's
/// written. A link or anything else there is left as it is.
fn make_private(dir: &nofollow::Dir, name: &str) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let file = match dir.open_file(OsStr::new(name), libc::O_RDONLY, 0) {
        Ok(file) => file,
        Err(err)
            if nofollow::is_link(&err)
                || matches!(
                    err.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                ) =>
        {
            return Ok(());
        }
        Err(err) => return Err(err),
    };
    let meta = file.metadata()?;
    if meta.nlink() == 1 && meta.mode() & 0o777 != 0o600 {
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
