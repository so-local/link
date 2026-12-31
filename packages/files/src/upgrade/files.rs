//! The files of state an upgrade changes: found at their places, locked,
//! read and written. An agent may write the folders of its own, so each
//! folder there is opened from the one that holds it and no link is
//! followed.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, bail};

use super::constants::{DATA_TOML_BYTES, LOCKS_WAIT, STATE_BYTES};
use crate::layout::map::{Entry, Roots};
use crate::nofollow::{Dir, Kind};
use crate::schema::{Encoding, Place};

/// Where the location named `name` is, by this machine's map, checked.
fn location(name: &str, roots: &Roots) -> anyhow::Result<PathBuf> {
    use crate::layout::Hidden;
    // The map itself is at its fixed path, never mapped.
    if name == Entry::Hidden(Hidden::Map).name() {
        return Ok(Hidden::Map.at_default(&roots.hidden));
    }
    let key = Entry::parse(name)?;
    Ok(crate::layout::map::load(&roots.user_home, &roots.hidden)?.path(key, roots))
}

/// Whether `err` is only that the file isn't there.
fn absent(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    )
}

/// What's at a place.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// Each file, with what each `*` stood for.
    pub(super) files: Vec<(PathBuf, Vec<String>)>,
    /// What stands where a file or a folder of it should be and can't be
    /// read, with why.
    pub(super) unread: Vec<(PathBuf, anyhow::Error)>,
}

impl Found {
    /// Files past `path`, a folder on the way, can't be found. One in a
    /// safe, which no agent writes, stops the upgrade, since a file it
    /// holds would outlive it unconverted; any other is only named.
    fn stopped(&mut self, path: PathBuf, err: std::io::Error) -> anyhow::Result<()> {
        let err = anyhow::Error::new(err).context(format!("reading {}", path.display()));
        if crate::in_a_safe(&path) {
            return Err(err);
        }
        self.unread.push((path, err));
        Ok(())
    }

    /// What `segments` name in `dir`, the open folder at `at`, reached
    /// with `names` standing for each `*`. Each folder is opened from the
    /// one that holds it, and no link is followed: one a `*` meets is
    /// passed over, as are a hidden name and one being written, and one
    /// at a name the place spells is named.
    fn walk(
        &mut self,
        dir: &Dir,
        at: &Path,
        names: &[String],
        segments: &[&str],
    ) -> anyhow::Result<()> {
        let Some((segment, rest)) = segments.split_first() else {
            return Ok(());
        };
        let star = segment.split_once('*');
        let met = match star {
            None => vec![(segment.to_string(), None)],
            Some((before, after)) => {
                let listed = match dir.names() {
                    Ok(listed) => listed,
                    Err(err) => return self.stopped(at.to_path_buf(), err),
                };
                listed
                    .iter()
                    .filter_map(|name| name.to_str())
                    .filter(|name| !name.starts_with('.') && !crate::layout::is_temporary(name))
                    .filter_map(|name| {
                        let stood = name.strip_prefix(before)?.strip_suffix(after)?;
                        (!stood.is_empty()).then(|| (name.to_string(), Some(stood.to_string())))
                    })
                    .collect()
            }
        };
        for (name, stood) in met {
            let path = at.join(&name);
            let kind = match dir.kind(name.as_ref()) {
                Ok(kind) => kind,
                Err(err) if absent(&err) => continue,
                Err(err) => {
                    self.stopped(path, err)?;
                    continue;
                }
            };
            let names: Vec<String> = names.iter().cloned().chain(stood).collect();
            match (kind, rest) {
                (Kind::File, []) => self.files.push((path, names)),
                (Kind::Folder, [_, ..]) => match dir.folder(name.as_ref()) {
                    Ok(inside) => self.walk(&inside, &path, &names, rest)?,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => self.stopped(path, err)?,
                },
                (_, _) if star.is_none() => {
                    let what = match (kind, rest) {
                        (Kind::Link, _) => "is a link, and Link follows none here",
                        (_, []) => "isn't a file",
                        (_, _) => "isn't a folder",
                    };
                    let err = anyhow::anyhow!("{} {what}", path.display());
                    self.unread.push((path, err));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// What's at `place`. The location is the machine's own, by its map, so a
/// link above it is followed; under it, none is.
pub(super) fn found(place: &Place, roots: &Roots) -> anyhow::Result<Found> {
    let mut found = Found::default();
    let location = location(&place.location, roots)?;
    let mut segments: Vec<&str> = place.segments().collect();
    // A location that is the file itself is a name in its folder.
    let base = match segments.is_empty() {
        true => {
            let name = location.file_name().and_then(|name| name.to_str());
            segments.push(name.context("a location names its file")?);
            location.parent().context("a location is in a folder")?
        }
        false => &location,
    };
    match Dir::open(base) {
        Ok(dir) => found.walk(&dir, base, &[], &segments)?,
        Err(err) if absent(&err) => {}
        Err(err) => found.stopped(base.to_path_buf(), err)?,
    }
    Ok(found)
}

/// `place`'s file for what each `*` stands for.
pub(super) fn at(place: &Place, roots: &Roots, names: &[String]) -> anyhow::Result<PathBuf> {
    let mut path = location(&place.location, roots)?;
    let mut names = names.iter();
    for segment in place.segments() {
        match segment.split_once('*') {
            Some((before, after)) => {
                let stood = names.next().context("a name for each *")?;
                path.push(format!("{before}{stood}{after}"));
            }
            None => path.push(segment),
        }
    }
    Ok(path)
}

/// `file`'s writer lock, waited for until `until`.
pub(super) fn locked(file: &Path, until: Instant) -> anyhow::Result<crate::saved::Held> {
    crate::saved::lock_until(file, until)?.with_context(|| {
        format!(
            "another program kept the lock of {}, which an upgrade waits {} seconds for",
            file.display(),
            LOCKS_WAIT.as_secs()
        )
    })
}

/// A file of state's text, written as `encoding`, trusted as settings are,
/// up to what reading its schema has memory for wherever an agent may
/// write.
pub(super) fn text(path: &Path, encoding: Encoding) -> anyhow::Result<Option<String>> {
    let most = match encoding {
        Encoding::Toml if !crate::in_a_safe(path) => DATA_TOML_BYTES,
        _ => STATE_BYTES,
    };
    Ok(crate::fs::read_control_optional(path, most, "a file of state's")?.map(|read| read.text))
}

/// `path` written whole with `text`, keeping its permissions where it
/// was there: through a handle on its folder, never a link.
pub(super) fn replace(path: &Path, text: &str) -> anyhow::Result<()> {
    let writing = || format!("writing {}", path.display());
    let name = path.file_name().with_context(writing)?;
    let folder = match crate::fs::control_folder(path)? {
        Some(folder) => folder,
        None => {
            let parent = path.parent().with_context(writing)?;
            crate::create_private_dir(parent).with_context(writing)?;
            crate::fs::control_folder(path)?.with_context(writing)?
        }
    };
    let mode = match folder.stat(name) {
        Ok(stat) if stat.kind == Kind::File => stat.mode & 0o777,
        Ok(_) => bail!("{} isn't a file", path.display()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => 0o600,
        Err(err) => return Err(err).with_context(writing),
    };
    folder
        .write_whole(name, text.as_bytes(), mode)
        .with_context(writing)
}
