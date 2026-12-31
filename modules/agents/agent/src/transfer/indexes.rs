//! Memory's index in a move: copied as it's sent, SQLite's file with
//! SQLite's online backup and the parts beside it as files, and put in its
//! engine's folder when it arrives.
//!
//! An engine keeps its index as `index.sqlite` and its parts beside it,
//! each named after it (`index.sqlite.<part>`, a file or a folder of
//! files), such as Link Memory's words and vectors. Its parts are copied
//! first and its SQLite file last, each consistent alone, and the engine
//! sets right a part that differs from the file it came with.

use std::ffi::OsStr;

use super::*;
use link_files::nofollow::{Dir, Kind};
use link_format::WithinExt;

/// The name of memory's index in its engine's folder.
pub const INDEX: &str = "index.sqlite";

/// How many times a part that's a folder is copied while files in it are
/// replaced as it's read (an engine merging what it keeps there).
const FOLDER_TRIES: usize = 8;

/// Memory's index as a move carries it: each entry's path in the stream
/// and its copy, in a folder of the spool removed with it.
pub(super) struct Carried {
    folder: PathBuf,
    pub(super) entries: Vec<(String, PathBuf)>,
}

impl Drop for Carried {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.folder, std::fs::remove_dir_all(&self.folder));
    }
}

/// How many times a copy carries an index that changes as it's copied,
/// before it leaves it to the switch, which finds memory stopped.
const COPY_TRIES: usize = 3;

/// Memory's index for `phase`, when the agent has one: copied into the
/// spool now, never the live files, as [`index_from`] copies it. None too
/// for a copy, as the agent answers, whose index memory keeps writing.
pub(super) fn index_of(settings: &Settings, phase: Phase) -> anyhow::Result<Option<Carried>> {
    let Some(engine) = &settings.memory else {
        return Ok(None);
    };
    check_engine(engine)?;
    let live = settings.memory_state(engine);
    index_from(&live, engine, &spool(), |live, to| match phase {
        Phase::Copy => crate::databases::backup_within(live, to, COPY_TRIES),
        _ => crate::databases::backup(live, to).map(|()| true),
    })
}

/// The index of `engine` in its folder `live`, copied into a folder of
/// `spool`: each of its parts first (`memory/<engine>/index.sqlite.<part>`,
/// a folder's files each an entry), then its SQLite file
/// (`memory/<engine>/index.sqlite`) as `backup` copies it: consistent while
/// memory writes, never the live file and its `-wal`. None when there's no
/// index, or `backup` made no copy.
pub(super) fn index_from(
    live: &Path,
    engine: &str,
    spool: &Path,
    backup: impl FnOnce(&Path, &Path) -> anyhow::Result<bool>,
) -> anyhow::Result<Option<Carried>> {
    let file = live.join(INDEX);
    // The engine writes this folder, and is confined to it: what it holds
    // is read through its handle, a link there never followed.
    let held = match Dir::open(live) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        opened => opened.within(format!("opening {}", live.display()))?,
    };
    match is_there(&held) {
        Ok(true) => {}
        Ok(false) => return Ok(None),
        // Left out as a part is, and said: what's there isn't the engine's.
        Err(err) => {
            link_format::aside_failed(&format!("carry memory's {INDEX}"), &err);
            return Ok(None);
        }
    }
    link_files::create_private_dir(spool)?;
    let carried = Carried {
        folder: spool.join(format!("index-{}", link_files::random_token()?)),
        entries: Vec::new(),
    };
    link_files::create_private_dir(&carried.folder)?;
    let mut carried = carried;
    let prefix = format!("{INDEX}.");
    let parts = held.names()?.into_iter().filter_map(|name| {
        let name = name.into_string().ok()?; // an engine names its parts in text
        (name.starts_with(&prefix) && name.len() > prefix.len()).then_some(name)
    });
    for part in parts {
        let (from, to) = (OsStr::new(&part), carried.folder.join(&part));
        let copied = match held.kind(from) {
            Ok(Kind::Folder) => copy_folder(&held, from, &to),
            Ok(Kind::File) => Dir::open(&carried.folder)
                .and_then(|into| copy_file(&held, from, &into))
                .map(|()| vec![String::new()]),
            Ok(Kind::Link) => Err(linked()),
            // A socket or a pipe holds nothing to carry.
            Ok(Kind::Other) => continue,
            // Gone since it was listed, as the engine replaces it.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => Err(err),
        };
        match copied {
            Ok(files) => carried.entries.extend(files.into_iter().map(|name| {
                let (entry, copy) = match name.is_empty() {
                    true => (part.clone(), to.clone()),
                    false => (format!("{part}/{name}"), to.join(&name)),
                };
                (format!("memory/{engine}/{entry}"), copy)
            })),
            // Left out: the engine makes it again.
            Err(err) => link_format::aside_failed(&format!("carry memory's {part}"), &err),
        }
    }
    let copy = carried.folder.join(INDEX);
    if !backup(&file, &copy).within(format!("copying {}", file.display()))? {
        return Ok(None);
    }
    carried
        .entries
        .push((format!("memory/{engine}/{INDEX}"), copy));
    Ok(Some(carried))
}

/// Whether an index is in its engine's folder `held`. Anything there but a
/// file is an error, as one that can't be looked at is.
fn is_there(held: &Dir) -> std::io::Result<bool> {
    match held.kind(OsStr::new(INDEX)) {
        Ok(Kind::File) => Ok(true),
        Ok(Kind::Link) => Err(linked()),
        Ok(Kind::Folder | Kind::Other) => Err(std::io::Error::other("it isn't a file")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

/// Why what's a link isn't carried.
fn linked() -> std::io::Error {
    std::io::Error::other("it's a link, or holds one: not following it")
}

/// The files of the folder `name` in `held` copied into `to`, by their
/// names: begun again when one goes as it's copied, as an engine merging
/// its files replaces them.
fn copy_folder(held: &Dir, name: &OsStr, to: &Path) -> std::io::Result<Vec<String>> {
    let mut tries = 0;
    loop {
        tries += 1;
        link_format::aside_unless_missing(to, std::fs::remove_dir_all(to));
        std::fs::create_dir_all(to)?;
        let copied = (|| -> std::io::Result<Vec<String>> {
            let (from, into) = (held.folder(name)?, Dir::open(to)?);
            let mut names = Vec::new();
            for name in from.names()? {
                let Some(text) = name.to_str().map(str::to_string) else {
                    continue;
                };
                // Plain files alone: a lock or a list of the engine's own
                // starts with a dot.
                if text.starts_with('.') {
                    continue;
                }
                match from.kind(&name)? {
                    Kind::File => {}
                    Kind::Link => return Err(linked()),
                    Kind::Folder | Kind::Other => continue,
                }
                copy_file(&from, &name, &into)?;
                names.push(text);
            }
            Ok(names)
        })();
        match copied {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && tries < FOLDER_TRIES => {}
            done => return done,
        }
    }
}

/// The file `name` in `from`, never through a link, copied to `into`.
fn copy_file(from: &Dir, name: &OsStr, into: &Dir) -> std::io::Result<()> {
    let mut file = from.open_file(name, libc::O_RDONLY, 0)?;
    std::io::copy(&mut file, &mut into.create_new(name, 0o600)?)?;
    Ok(())
}

/// The copy of memory's index at `copy`, as `entry` in the stream.
pub(super) fn add_index<W: Write>(
    tar: &mut tar::Builder<W>,
    entry: &str,
    copy: &Path,
    ctx: &Out,
) -> anyhow::Result<()> {
    let file = std::fs::File::open(copy)?;
    let len = file.metadata()?.len();
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o600);
    header.set_mtime(crate::moved::now());
    header.set_entry_type(tar::EntryType::Regular);
    stream::append_file(
        tar,
        &mut header,
        Path::new(entry),
        file,
        len,
        ctx.have,
        &ctx.spool,
    )?;
    Ok(())
}

/// An error unless `engine` can be a memory engine's name, a folder of
/// its own: lowercase letters, digits and dashes.
fn check_engine(engine: &str) -> anyhow::Result<()> {
    ensure!(
        !engine.is_empty()
            && engine.len() <= 40
            && engine
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "{:?} isn't a memory engine's name",
        link_format::clean(engine)
    );
    Ok(())
}

/// Memory's index of each engine that came (`memory/<engine>/index.sqlite`
/// in `from`, staging, and its parts beside it) put in its engine's folder
/// (`place` of the engine), in place of the one there, its journal and
/// every part it had: memory reads it as it is, and doesn't make it
/// again.
pub(super) fn put_index(from: &Path, place: impl Fn(&str) -> PathBuf) -> anyhow::Result<()> {
    let Ok(engines) = std::fs::read_dir(from) else {
        return Ok(());
    };
    let prefix = format!("{INDEX}.");
    let parts_in = |dir: &Path| -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|e| e.file_name().to_str().map(str::to_string))
                    .filter(|name| name.starts_with(&prefix) && name.len() > prefix.len())
                    .collect()
            })
            .unwrap_or_default()
    };
    for engine in engines.flatten() {
        let Some(name) = engine.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let index = engine.path().join(INDEX);
        let real = engine.file_type().is_ok_and(|t| t.is_dir())
            && index.symlink_metadata().is_ok_and(|m| m.is_file());
        if check_engine(&name).is_err() || !real {
            continue;
        }
        let to = place(&name);
        link_files::create_private_dir(&to)?;
        for old in ["", "-wal", "-shm", "-journal"] {
            link_format::aside_unless_missing(
                AsRef::<std::path::Path>::as_ref(&to.join(format!("{INDEX}{old}"))),
                std::fs::remove_file(to.join(format!("{INDEX}{old}"))),
            );
        }
        // None of the parts there goes with the index that came.
        for part in parts_in(&to) {
            let old = to.join(part);
            link_format::aside_unless_missing(
                &old,
                std::fs::remove_dir_all(&old).or_else(|_| std::fs::remove_file(&old)),
            );
        }
        for part in parts_in(&engine.path()) {
            let from = engine.path().join(&part);
            let real = from
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() || m.is_dir());
            if real {
                std::fs::rename(&from, to.join(&part))
                    .within(format!("putting memory's {part} in {}", to.display()))?;
            }
        }
        std::fs::rename(&index, to.join(INDEX))
            .within(format!("putting memory's index in {}", to.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copied(live: &Path, to: &Path) -> anyhow::Result<bool> {
        crate::databases::backup(live, to).map(|()| true)
    }
    use link_test_kit::TempDir;

    /// No index is nothing to carry, while a link or a folder in its place
    /// is an error that says so, and what the link names isn't carried.
    #[test]
    fn a_link_in_the_index_s_place_is_never_taken_for_none() {
        let dir = TempDir::new("index-linked");
        let live = dir.join("live");
        std::fs::create_dir(&live).unwrap();
        let held = Dir::open(&live).unwrap();
        assert!(!is_there(&held).unwrap());
        std::fs::write(dir.join("outside"), "PRIVATE").unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), live.join(INDEX)).unwrap();
        assert!(is_there(&held).unwrap_err().to_string().contains("a link"));
        let carried = index_from(&live, "link", &dir.join("spool"), copied).unwrap();
        assert!(carried.is_none());
        std::fs::remove_file(live.join(INDEX)).unwrap();
        std::fs::create_dir(live.join(INDEX)).unwrap();
        assert!(is_there(&held).is_err());
    }

    /// A part that's a link, or holds one, is an error that says so: the
    /// index goes without the whole part, and with the others.
    #[test]
    fn a_part_that_is_or_holds_a_link_is_left_out_whole() {
        let dir = TempDir::new("index-part-linked");
        let live = dir.join("live");
        std::fs::create_dir_all(live.join("index.sqlite.words")).unwrap();
        std::fs::write(live.join("index.sqlite.words/a"), "its own").unwrap();
        std::fs::write(live.join("index.sqlite.vectors"), "its own").unwrap();
        std::fs::write(dir.join("outside"), "PRIVATE").unwrap();
        for link in ["index.sqlite.codes", "index.sqlite.words/b"] {
            std::os::unix::fs::symlink(dir.join("outside"), live.join(link)).unwrap();
        }
        rusqlite::Connection::open(live.join(INDEX))
            .unwrap()
            .execute_batch("CREATE TABLE t (x TEXT);")
            .unwrap();
        let held = Dir::open(&live).unwrap();
        let words = OsStr::new("index.sqlite.words");
        let said = copy_folder(&held, words, &dir.join("copy")).unwrap_err();
        assert!(said.to_string().contains("a link"), "{said}");
        let carried = index_from(&live, "link", &dir.join("spool"), copied).unwrap();
        let entries: Vec<_> = carried.iter().flat_map(|c| &c.entries).collect();
        let names: Vec<_> = entries.iter().map(|(entry, _)| entry.as_str()).collect();
        assert_eq!(
            names,
            [
                "memory/link/index.sqlite.vectors",
                "memory/link/index.sqlite"
            ]
        );
    }

    /// A part of the index, a folder of one or a file in that, swapped for
    /// a link as the index is copied: what the link names is never carried.
    #[test]
    fn a_part_swapped_for_a_link_is_never_carried() {
        for swapped in [
            "index.sqlite.codes",
            "index.sqlite.words",
            "index.sqlite.words/a",
        ] {
            let dir = TempDir::new("index-swapped");
            let (live, outside) = (dir.join("live"), dir.join("outside"));
            for (at, text) in [(&live, "its own"), (&outside, "PRIVATE")] {
                std::fs::create_dir_all(at.join("index.sqlite.words")).unwrap();
                std::fs::write(at.join("index.sqlite.codes"), text).unwrap();
                std::fs::write(at.join("index.sqlite.words/a"), text).unwrap();
            }
            rusqlite::Connection::open(live.join(INDEX))
                .unwrap()
                .execute_batch("CREATE TABLE t (x TEXT);")
                .unwrap();
            let link = dir.join("link");
            std::os::unix::fs::symlink(outside.join(swapped), &link).unwrap();
            let swapping = link_test_kit::fault::Swapping::start(&live.join(swapped), &link);
            for _ in 0..200 {
                let carried = index_from(&live, "link", &dir.join("spool"), copied)
                    .unwrap()
                    .unwrap();
                for (entry, copy) in &carried.entries {
                    let bytes = std::fs::read(copy).unwrap();
                    assert!(
                        !bytes.windows(7).any(|w| w == b"PRIVATE"),
                        "{swapped}: {entry}"
                    );
                }
            }
            drop(swapping);
        }
    }
}
