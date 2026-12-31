//! SQLite databases a harness or memory keeps: copied whole with SQLite's
//! online backup, never as files beside a live write-ahead log, and
//! their paths rewritten through SQL, never as text.

use std::ffi::OsStr;
use std::fs::File;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use link_files::nofollow::Dir;
use link_format::WithinExt;
use link_harness_contract::harness::traces::Identity;

use anyhow::ensure;
use link_harness_contract::harness::databases;
use rusqlite::{Connection, OpenFlags};

/// `live`, an SQLite file another process may be writing, copied to
/// `to` with its write-ahead log in it, never opened where it is: SQLite
/// writes a database's shared memory beside it as it opens it, even read
/// only. Its file and log (or rollback journal) are copied as they are
/// beside `to`, again until neither changed while copied, then that copy is
/// opened, its log taken in, and written to `to` by SQLite's online backup.
/// Every file of the original stays byte for byte as it was.
pub fn backup(live: &Path, to: &Path) -> anyhow::Result<()> {
    ensure!(
        backup_within(live, to, BACKUP_TRIES)?,
        "{} is missing, or kept changing as it was copied",
        live.display()
    );
    Ok(())
}

/// How many times [`backup`] copies one that keeps changing.
const BACKUP_TRIES: usize = 51;

/// [`backup`], given up after `most` copies that `live` changed under:
/// whether `to` was made.
pub fn backup_within(live: &Path, to: &Path, most: usize) -> anyhow::Result<bool> {
    backup_seen(live, to, most, &mut || ())
}

/// [`backup`], then checked whole ([`check`]). A file SQLite can't read as a
/// database, though it starts as one does, is copied to `to` byte for byte
/// instead, its log or journal beside it: whether SQLite copied it.
pub fn copy(live: &Path, to: &Path) -> anyhow::Result<bool> {
    match backup(live, to).and_then(|()| check(to)) {
        Err(err) if unreadable(&err) => {
            let (from, name) = folder_of(live)?;
            ensure!(
                copied_still(&from, name, to, BACKUP_TRIES, &mut || ())?,
                "{} is missing, or kept changing as it was copied",
                live.display()
            );
            Ok(false)
        }
        made => made.map(|()| true),
    }
}

/// Whether SQLite can't read `path`, though it starts as a database does:
/// looked at in a copy of its own in `spool`, removed after. One that keeps
/// changing isn't told yet, and is as one it reads: its copy tells.
pub fn is_unreadable(path: &Path, spool: &Path) -> anyhow::Result<bool> {
    std::fs::create_dir_all(spool).within(format!("making {}", spool.display()))?;
    let to = spool.join(link_files::layout::temporary_name());
    let read = folder_of(path)
        .and_then(|(from, name)| copied_still(&from, name, &to, LOOK_TRIES, &mut || ()))
        .and_then(|still| match still {
            true => check(&to),
            false => Ok(()),
        });
    databases::remove_copy(&to);
    match read {
        Err(err) if unreadable(&err) => Ok(true),
        read => read.map(|()| false),
    }
}

/// How many times [`is_unreadable`] copies one that keeps changing.
const LOOK_TRIES: usize = 3;

/// A database that opens and isn't whole, and what SQLite said of it.
#[derive(Debug)]
struct NotWhole(String, String);

impl std::fmt::Display for NotWhole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} isn't whole: {}", self.0, self.1)
    }
}

impl std::error::Error for NotWhole {}

/// Whether `err` says the file itself can't be read as a database, never
/// that this machine couldn't read or write it now.
pub fn unreadable(err: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode;
    err.chain().any(|cause| {
        let code = cause
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code);
        cause.is::<NotWhole>()
            || matches!(
                code,
                // `Unknown`: what a schema this SQLite can't follow gives.
                Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt | ErrorCode::Unknown)
            )
    })
}

/// The folder database `live` is in, opened, and its name there. Who keeps
/// it may be confined to that folder and swap a file there for a link: each
/// is opened in the folder, never through one.
fn folder_of(live: &Path) -> anyhow::Result<(Dir, &OsStr)> {
    let name = live.file_name().within("a database has a name")?;
    let from = Dir::open(live.parent().unwrap_or(Path::new(".")))
        .within(format!("opening {}'s folder", live.display()))?;
    Ok((from, name))
}

/// The files of the database `name` in `from` copied to `to`, again until
/// none changed while copied: false once `most` copies did. `copied` is
/// called after each.
#[expect(clippy::disallowed_methods, reason = "backs off before copying again")]
fn copied_still(
    from: &Dir,
    name: &OsStr,
    to: &Path,
    most: usize,
    copied: &mut dyn FnMut(),
) -> anyhow::Result<bool> {
    let mut tries = 0;
    loop {
        let before = stamps(from, name)?;
        copy_files(from, name, to)?;
        copied();
        if before[0].is_some() && before == stamps(from, name)? {
            return Ok(true);
        }
        tries += 1;
        if tries >= most {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// [`backup_within`], `copied` called after each copy.
fn backup_seen(
    live: &Path,
    to: &Path,
    most: usize,
    copied: &mut dyn FnMut(),
) -> anyhow::Result<bool> {
    let (from, name) = folder_of(live)?;
    let folder = to.parent().unwrap_or(Path::new("."));
    let held = folder.join(link_files::layout::temporary_name());
    let made = (|| -> anyhow::Result<bool> {
        if !copied_still(&from, name, &held, most, copied)? {
            return Ok(false);
        }
        let source = Connection::open_with_flags(
            &held,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        source.backup(
            rusqlite::MAIN_DB,
            to,
            None::<fn(rusqlite::backup::Progress)>,
        )?;
        Ok(true)
    })();
    databases::remove_copy(&held);
    made
}

/// What a database's files are named after its own name: itself, its
/// write-ahead log and its rollback journal.
const ENDS: [&str; 3] = ["", "-wal", "-journal"];

/// The file beside `path` whose name is its own and then `end`.
fn beside(path: &Path, end: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    std::path::PathBuf::from(name)
}

/// The file in `from` named `name` and then `end`, to read, never through
/// a link and never waiting on a pipe: none where it isn't there.
fn opened(from: &Dir, name: &OsStr, end: &str) -> anyhow::Result<Option<File>> {
    let name = beside(Path::new(name), end).into_os_string();
    match from.open_file(&name, libc::O_RDONLY, 0) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        file => Ok(Some(
            file.within(format!("reading {}", name.to_string_lossy()))?,
        )),
    }
}

/// The files of the database `name` in `from` as they are now, copied to
/// `held` in place of all an earlier try left there: a log since folded in
/// would be replayed over the newer file.
fn copy_files(from: &Dir, name: &OsStr, held: &Path) -> anyhow::Result<()> {
    for end in ENDS {
        let to = beside(held, end);
        match std::fs::remove_file(&to) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                return Err(err).within(format!("removing {}", to.display()));
            }
            _ => {}
        }
        // A log goes as it's folded in, and the database itself as it's
        // replaced, at any moment: the stamps then differ.
        if let Some(mut file) = opened(from, name, end)? {
            File::options()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&to)
                .and_then(|mut to| std::io::copy(&mut file, &mut to))
                .within(format!(
                    "copying {} to {}",
                    name.to_string_lossy(),
                    to.display()
                ))?;
        }
    }
    Ok(())
}

/// What tells one state of a file from another: which file it is, its
/// length, and when its contents and the file itself last changed.
type Stamp = (u64, u64, (i64, i64), (i64, i64));

/// The stamp of each file of the database `name` in `from`: none for one
/// that isn't there.
fn stamps(from: &Dir, name: &OsStr) -> anyhow::Result<[Option<Stamp>; 3]> {
    use std::os::unix::fs::MetadataExt;
    let mut stamps = [None; 3];
    for (stamp, end) in stamps.iter_mut().zip(ENDS) {
        if let Some(file) = opened(from, name, end)? {
            let m = file.metadata()?;
            *stamp = Some((
                m.ino(),
                m.len(),
                (m.mtime(), m.mtime_nsec()),
                (m.ctime(), m.ctime_nsec()),
            ));
        }
    }
    Ok(stamps)
}

/// An error unless the database at `path`, a copy, reads whole
/// (`quick_check`). Opened to write, so its log is gone once it's closed.
pub fn check(path: &Path) -> anyhow::Result<()> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let said: String = db.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    match said == "ok" {
        true => Ok(()),
        false => Err(NotWhole(path.display().to_string(), said).into()),
    }
}

/// In the database at `path`, each text value naming a path in a folder
/// of `pairs` names the same path in its second folder instead, whole
/// names only ([`link_settings::folders::replace_paths`]), the first pair
/// first. Every ordinary table's every column; a full-text index follows
/// its table by the table's own triggers, so it and its own tables are
/// left to them. A path in one of `identities` stays as it was written.
/// How many values changed.
pub fn rewrite(
    path: &Path,
    pairs: &[(String, String)],
    identities: &[Identity],
) -> anyhow::Result<usize> {
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .within(format!("opening {}", path.display()))?;
    let tables: Vec<(String, String, String)> = db
        .prepare("SELECT name, type, coalesce(sql, '') FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let virtuals: Vec<&str> = tables
        .iter()
        .filter(|(_, _, sql)| sql.to_uppercase().starts_with("CREATE VIRTUAL"))
        .map(|(name, ..)| name.as_str())
        .collect();
    let ordinary = |name: &str, sql: &str| {
        !name.starts_with("sqlite_")
            && !sql.to_uppercase().contains("WITHOUT ROWID")
            && !virtuals
                .iter()
                .any(|v| name == *v || name.starts_with(&format!("{v}_")))
    };
    let tx = db.transaction()?;
    let mut changed = 0;
    for (table, _, sql) in &tables {
        if !ordinary(table, sql) {
            continue;
        }
        let quoted = format!("\"{}\"", table.replace('"', "\"\""));
        let columns: Vec<String> = tx
            .prepare(&format!("PRAGMA table_info({quoted})"))?
            .query_map([], |row| row.get(1))?
            .collect::<Result<_, _>>()?;
        for column in columns {
            let col = format!("\"{}\"", column.replace('"', "\"\""));
            let fixed: Vec<&str> = identities
                .iter()
                .filter(|i| i.table == *table && i.column == column)
                .map(|i| &*i.field)
                .collect();
            for (was, now) in pairs {
                let rows: Vec<(i64, String)> = tx
                    .prepare(&format!(
                        "SELECT rowid, {col} FROM {quoted} \
                         WHERE typeof({col}) = 'text' AND instr({col}, ?1) > 0"
                    ))?
                    .query_map([was], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                for (rowid, text) in rows {
                    let out = replace_but(&text, was, now, &fixed);
                    if out != text {
                        tx.execute(
                            &format!("UPDATE {quoted} SET {col} = ?1 WHERE rowid = ?2"),
                            rusqlite::params![out, rowid],
                        )?;
                        changed += 1;
                    }
                }
            }
        }
    }
    tx.commit()?;
    Ok(changed)
}

/// `text` with each path in folder `was` in folder `now` instead, but in
/// the string each JSON field of `fields` holds.
fn replace_but(text: &str, was: &str, now: &str, fields: &[&str]) -> String {
    let replaced = |text: &str| link_settings::folders::replace_paths(text, was, now);
    let mut out = String::new();
    let (mut from, mut at) = (0, 0);
    while let Some((start, end)) = fields
        .iter()
        .filter_map(|field| held_by(&text[at..], field))
        .min()
    {
        out.push_str(&replaced(&text[from..at + start]));
        out.push_str(&text[at + start..at + end]);
        at += end;
        from = at;
    }
    out.push_str(&replaced(&text[from..]));
    out
}

/// Where the string JSON field `field` holds first starts and ends in
/// `text`, its quotes with it.
fn held_by(text: &str, field: &str) -> Option<(usize, usize)> {
    let key = format!("\"{field}\"");
    text.match_indices(&key).find_map(|(at, _)| {
        let after = text[at + key.len()..].trim_start().strip_prefix(':')?;
        let value = after.trim_start().strip_prefix('"')?;
        let mut escaped = false;
        let ends = value.find(|c| {
            let ends = c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
            ends
        })?;
        let start = text.len() - value.len() - 1;
        Some((start, start + ends + 2))
    })
}

/// The database at `path`, a copy, keeping none of `values`: every text
/// cell of every ordinary table holding one loses it, a full-text index
/// following its table by its triggers, then the database is rebuilt
/// (secure delete, `VACUUM`) with its log folded in, so no freed page
/// keeps it.
pub fn forget(path: &Path, values: &[&str]) -> anyhow::Result<()> {
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .within(format!("opening {}", path.display()))?;
    db.execute_batch("PRAGMA secure_delete = ON")?;
    let tables: Vec<(String, String)> = db
        .prepare("SELECT name, upper(coalesce(sql, '')) FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let virtuals: Vec<&str> = tables
        .iter()
        .filter(|(_, sql)| sql.starts_with("CREATE VIRTUAL"))
        .map(|(name, _)| name.as_str())
        .collect();
    let tx = db.transaction()?;
    for (table, _) in &tables {
        if table.starts_with("sqlite_")
            || virtuals
                .iter()
                .any(|v| table == v || table.starts_with(&format!("{v}_")))
        {
            continue;
        }
        let quoted = format!("\"{}\"", table.replace('"', "\"\""));
        let columns: Vec<String> = tx
            .prepare(&format!("PRAGMA table_info({quoted})"))?
            .query_map([], |row| row.get(1))?
            .collect::<Result<_, _>>()?;
        for column in columns {
            let col = format!("\"{}\"", column.replace('"', "\"\""));
            for value in values.iter().filter(|v| !v.is_empty()) {
                tx.execute(
                    &format!(
                        "UPDATE {quoted} SET {col} = replace({col}, ?1, '') \
                         WHERE typeof({col}) = 'text' AND instr({col}, ?1) > 0"
                    ),
                    [value],
                )?;
            }
        }
    }
    tx.commit()?;
    db.execute_batch("VACUUM")?;
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Copying a database another process holds open in WAL mode, its
    /// log and shared memory beside it, leaves every file of the original
    /// byte for byte as it was: no reader's mark in its shared memory, no
    /// log folded in, no file made or taken away.
    #[test]
    fn a_backup_leaves_the_originals_files_as_they_were() {
        let dir = link_test_kit::TempDir::new("databases-untouched");
        let live = dir.join("live");
        std::fs::create_dir(&live).unwrap();
        let db = Connection::open(live.join("state.sqlite")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE t (v TEXT);
             INSERT INTO t VALUES ('only in the log');",
        )
        .unwrap();
        let files = || {
            let mut all: Vec<(String, Vec<u8>)> = std::fs::read_dir(&live)
                .unwrap()
                .map(|e| e.unwrap().path())
                .map(|p| {
                    let name = p.file_name().unwrap().to_string_lossy().into_owned();
                    (name, std::fs::read(&p).unwrap())
                })
                .collect();
            all.sort();
            all
        };
        let before = files();
        assert!(
            before.iter().any(|(n, _)| n.ends_with("-shm")),
            "{before:?}"
        );
        let copy = dir.join("copy.sqlite");
        backup(&live.join("state.sqlite"), &copy).unwrap();
        check(&copy).unwrap();
        let after = files();
        let names = |all: &[(String, Vec<u8>)]| all.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
        assert_eq!(names(&after), names(&before));
        for ((name, was), (_, now)) in before.iter().zip(&after) {
            assert!(was == now, "{name} changed");
        }
        let v: String = Connection::open(&copy)
            .unwrap()
            .query_row("SELECT v FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "only in the log");
        drop(db);
    }

    /// A database whose pages are damaged, or that is none past its first
    /// bytes, is told and copied byte for byte; a whole one isn't.
    #[test]
    fn a_damaged_database_is_told_and_copied_as_it_is() {
        let dir = link_test_kit::TempDir::new("databases-damaged");
        let (path, spool) = (dir.join("state.db"), dir.join("spool"));
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE t (v TEXT); CREATE INDEX i ON t (v);")
            .unwrap();
        for at in 0..500 {
            db.execute("INSERT INTO t VALUES (?1)", [format!("row {at}")])
                .unwrap();
        }
        drop(db);
        let to = dir.join("copy.db");
        assert!(!is_unreadable(&path, &spool).unwrap());
        assert!(copy(&path, &to).unwrap());
        let whole = std::fs::read(&path).unwrap();
        let mut torn = whole.clone();
        torn[4096..12288].fill(b'x');
        let header = [&whole[..16], b"not one"].concat();
        for damaged in [torn, whole[..5000].to_vec(), header] {
            std::fs::write(&path, &damaged).unwrap();
            assert!(is_unreadable(&path, &spool).unwrap());
            assert!(!copy(&path, &to).unwrap());
            assert!(std::fs::read(&to).unwrap() == damaged);
        }
        assert_eq!(std::fs::read_dir(&spool).unwrap().count(), 0);
        // Gone, it's this machine's error, never a damaged database.
        std::fs::remove_file(&path).unwrap();
        assert!(copy(&path, &to).is_err());
    }

    /// The database, or its log, swapped for a link to another between two
    /// copies: the first holds its own rows, and the second is refused.
    #[test]
    fn a_database_swapped_for_a_link_is_never_copied() {
        for swapped in ["state.sqlite", "state.sqlite-wal"] {
            let dir = link_test_kit::TempDir::new("databases-swapped");
            for (folder, value) in [("live", "its own"), ("outside", "PRIVATE")] {
                std::fs::create_dir(dir.join(folder)).unwrap();
                let db = Connection::open(dir.join(folder).join("state.sqlite")).unwrap();
                db.execute_batch(&format!(
                    "PRAGMA journal_mode = WAL; CREATE TABLE t (v TEXT);
                     INSERT INTO t VALUES ('{value}');"
                ))
                .unwrap();
                // Its log stays beside it, as where a program was killed.
                std::mem::forget(db);
            }
            let (live, link) = (dir.join("live"), dir.join("link"));
            std::os::unix::fs::symlink(dir.join("outside").join(swapped), &link).unwrap();
            // As it was left, then swapped once and for all.
            let copied = |to: &str| {
                let to = dir.join(to);
                backup(&live.join("state.sqlite"), &to).map(|()| {
                    let bytes = std::fs::read(&to).unwrap();
                    assert!(!bytes.windows(7).any(|w| w == b"PRIVATE"), "{swapped}");
                })
            };
            copied("before").unwrap();
            std::fs::rename(&link, live.join(swapped)).unwrap();
            assert!(copied("after").is_err(), "{swapped}");
        }
    }

    /// A database whose log is folded in between two tries at copying it
    /// is copied as it is by the second: the log the first try copied is
    /// gone, never replayed over the newer file.
    #[test]
    fn a_second_try_keeps_no_log_of_the_first() {
        let dir = link_test_kit::TempDir::new("databases-retried");
        let from = Dir::open(&dir).unwrap();
        let live = dir.join("state.sqlite");
        let held = dir.join("held");
        let db = Connection::open(&live).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE t (v INTEGER);
             INSERT INTO t VALUES (1);",
        )
        .unwrap();
        copy_files(&from, live.file_name().unwrap(), &held).unwrap();
        assert!(beside(&held, "-wal").exists());
        db.execute_batch("UPDATE t SET v = 2").unwrap();
        // The last connection's close folds the log in and removes it.
        drop(db);
        assert!(!beside(&live, "-wal").exists());
        copy_files(&from, live.file_name().unwrap(), &held).unwrap();
        assert!(!beside(&held, "-wal").exists());
        let v: i64 = Connection::open(&held)
            .unwrap()
            .query_row("SELECT v FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 2);
    }

    /// A database missing for a moment, as one being replaced is, ends
    /// no copy: that try takes nothing, keeps nothing of an earlier one,
    /// and the next takes what's there.
    #[test]
    fn a_database_missing_for_a_moment_is_tried_again() {
        let dir = link_test_kit::TempDir::new("databases-replaced");
        let from = Dir::open(&dir).unwrap();
        let (live, held) = (dir.join("live"), dir.join("held"));
        std::fs::write(&live, "old").unwrap();
        copy_files(&from, live.file_name().unwrap(), &held).unwrap();
        std::fs::remove_file(&live).unwrap();
        copy_files(&from, live.file_name().unwrap(), &held).unwrap();
        assert!(!held.exists());
        assert!(stamps(&from, live.file_name().unwrap()).unwrap()[0].is_none());
        std::fs::write(&live, "new").unwrap();
        copy_files(&from, live.file_name().unwrap(), &held).unwrap();
        assert_eq!(std::fs::read(&held).unwrap(), b"new");
    }

    /// One that changes under every copy is given up after as many as were
    /// asked for, leaving nothing.
    #[test]
    fn a_database_that_keeps_changing_is_given_up() {
        let dir = link_test_kit::TempDir::new("databases-busy");
        let (live, to) = (dir.join("live.sqlite"), dir.join("copy.sqlite"));
        std::fs::write(&live, "0").unwrap();
        let mut copies = 0;
        let made = backup_seen(&live, &to, 3, &mut || {
            copies += 1;
            std::fs::write(&live, "0".repeat(copies + 1)).unwrap();
        });
        assert!(!made.unwrap());
        assert_eq!(copies, 3);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// A database's paths are rewritten through SQL, whole names only,
    /// its full-text index following by its triggers; a backup carries
    /// what's only in its write-ahead log yet.
    #[test]
    fn a_databases_paths_are_rewritten_through_sql() {
        let dir = link_test_kit::TempDir::new("databases");
        let live = dir.join("state.db");
        let db = Connection::open(&live).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE messages (id INTEGER PRIMARY KEY, content TEXT, n INTEGER);
             CREATE VIRTUAL TABLE messages_fts USING fts5(content, content=messages, content_rowid=id);
             CREATE TRIGGER m_au AFTER UPDATE ON messages BEGIN
               INSERT INTO messages_fts(messages_fts, rowid, content) VALUES('delete', old.id, old.content);
               INSERT INTO messages_fts(rowid, content) VALUES (new.id, new.content);
             END;
             INSERT INTO messages VALUES (1, 'read /h/.otter/notes.md and /h/.otter-old', 7);
             INSERT INTO messages_fts(rowid, content) SELECT id, content FROM messages;",
        )
        .unwrap();
        // Still open: the row is in the write-ahead log, not the file.
        let copy = dir.join("copy.db");
        backup(&live, &copy).unwrap();
        check(&copy).unwrap();
        let pairs = [(
            "/h/.otter".to_string(),
            "/l/Harnesses/otter/.otter".to_string(),
        )];
        assert_eq!(rewrite(&copy, &pairs, &[]).unwrap(), 1);
        let copied = Connection::open(&copy).unwrap();
        let content: String = copied
            .query_row("SELECT content FROM messages", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            content,
            "read /l/Harnesses/otter/.otter/notes.md and /h/.otter-old"
        );
        let found: i64 = copied
            .query_row(
                "SELECT count(*) FROM messages_fts WHERE messages_fts MATCH '\"Harnesses\"'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(found, 1);
        drop(db);
        assert_eq!(rewrite(&copy, &pairs, &[]).unwrap(), 0);
    }

    /// A path that's part of an identity stays as it was written, and one
    /// beside it names where the home is now.
    #[test]
    fn a_path_that_is_an_identity_is_never_rewritten() {
        let dir = link_test_kit::TempDir::new("databases-identity");
        let copy = dir.join("state.db");
        let held = r#"{"profile_id": "/was/.otter", "at":"/was/.otter/x","in":{"profile_id":"/was/.otter"}}"#;
        let db = Connection::open(&copy).unwrap();
        db.execute_batch("CREATE TABLE meta (key TEXT, value TEXT)")
            .unwrap();
        db.execute("INSERT INTO meta VALUES ('/was/.otter', ?1)", [held])
            .unwrap();
        drop(db);
        let identities = [Identity {
            table: "meta".into(),
            column: "value".into(),
            field: "profile_id".into(),
        }];
        let pairs = [("/was/.otter".to_string(), "/now".to_string())];
        assert_eq!(rewrite(&copy, &pairs, &identities).unwrap(), 2);
        let db = Connection::open(&copy).unwrap();
        let (key, value): (String, String) = db
            .query_row("SELECT key, value FROM meta", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(key, "/now");
        assert_eq!(value, held.replace("/was/.otter/x", "/now/x"));
    }

    /// Only a plain file beside a database is its log: a pipe there is
    /// never waited on, nor a link followed, and each is named.
    #[test]
    fn what_isnt_a_plain_file_beside_a_database_is_refused() {
        let dir = link_test_kit::TempDir::new("databases-pipe");
        let live = dir.join("state.db");
        Connection::open(&live)
            .unwrap()
            .execute_batch("CREATE TABLE t (v TEXT)")
            .unwrap();
        let elsewhere = dir.join("elsewhere");
        std::fs::write(&elsewhere, "yours").unwrap();
        let log = beside(&live, "-wal");
        std::os::unix::fs::symlink(&elsewhere, &log).unwrap();
        let err = backup(&live, &dir.join("copy.db")).unwrap_err();
        assert!(format!("{err:#}").contains("state.db-wal"), "{err:#}");
        std::fs::remove_file(&log).unwrap();
        let name = std::ffi::CString::new(log.to_str().unwrap()).unwrap();
        // SAFETY: a valid C string; the result is checked.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let err = backup(&live, &dir.join("copy.db")).unwrap_err();
        assert!(format!("{err:#}").contains("state.db-wal"), "{err:#}");
    }
}
