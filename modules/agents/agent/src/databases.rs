//! SQLite databases a harness or memory keeps: copied whole with SQLite's
//! online backup, never as files beside a live write-ahead log, and
//! their paths rewritten through SQL, never as text.

use link_format::WithinExt;
use std::path::Path;

use anyhow::ensure;
use rusqlite::{Connection, OpenFlags};

/// `live`, an SQLite file another process may be writing, copied to
/// `to` with its write-ahead log in it, never opened where it is: SQLite
/// writes a database's shared memory beside it as it opens it, even read
/// only. Its file and log (or rollback journal) are copied as they are
/// beside `to`, again until neither changed while copied, then that copy is
/// opened, its log taken in, and written to `to` by SQLite's online backup.
/// Every file of the original stays byte for byte as it was.
#[expect(clippy::disallowed_methods, reason = "backs off before copying again")]
pub fn backup(live: &Path, to: &Path) -> anyhow::Result<()> {
    let folder = to.parent().unwrap_or(Path::new("."));
    let held = folder.join(link_files::layout::temporary_name());
    let beside = |path: &Path, end: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        std::path::PathBuf::from(name)
    };
    let ends = ["", "-wal", "-journal"];
    let copied = (|| -> anyhow::Result<()> {
        let mut tries = 0;
        loop {
            let before = stamps(live, &ends, &beside);
            for end in ends {
                let from = beside(live, end);
                if from.exists() {
                    std::fs::copy(&from, beside(&held, end))
                        .within(format!("copying {}", from.display()))?;
                }
            }
            if before == stamps(live, &ends, &beside) {
                break;
            }
            ensure!(
                tries < 50,
                "{} kept changing as it was copied",
                live.display()
            );
            tries += 1;
            std::thread::sleep(std::time::Duration::from_millis(100));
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
        Ok(())
    })();
    for end in ["", "-wal", "-journal", "-shm"] {
        let _ = std::fs::remove_file(beside(&held, end));
    }
    copied
}

/// The length and last change of each of `live`'s files `ends` names,
/// beside it: none for one that isn't there.
fn stamps(
    live: &Path,
    ends: &[&str],
    beside: &dyn Fn(&Path, &str) -> std::path::PathBuf,
) -> Vec<Option<(u64, std::time::SystemTime)>> {
    ends.iter()
        .map(|end| {
            std::fs::metadata(beside(live, end))
                .ok()
                .and_then(|m| Some((m.len(), m.modified().ok()?)))
        })
        .collect()
}

/// An error unless the database at `path`, a copy, reads whole
/// (`quick_check`). Opened to write, so its log is gone once it's closed.
pub fn check(path: &Path) -> anyhow::Result<()> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let said: String = db.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    ensure!(said == "ok", "{} isn't whole: {said}", path.display());
    Ok(())
}

/// In the database at `path`, each text value naming a path in a folder
/// of `pairs` names the same path in its second folder instead, whole
/// names only ([`link_settings::folders::replace_paths`]), the first pair
/// first. Every ordinary table's every column; a full-text index follows
/// its table by the table's own triggers, so it and its own tables are
/// left to them. How many values changed.
pub fn rewrite(path: &Path, pairs: &[(String, String)]) -> anyhow::Result<usize> {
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
            for (was, now) in pairs {
                let rows: Vec<(i64, String)> = tx
                    .prepare(&format!(
                        "SELECT rowid, {col} FROM {quoted} \
                         WHERE typeof({col}) = 'text' AND instr({col}, ?1) > 0"
                    ))?
                    .query_map([was], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                for (rowid, text) in rows {
                    let out = link_settings::folders::replace_paths(&text, was, now);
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
        assert_eq!(rewrite(&copy, &pairs).unwrap(), 1);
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
        assert_eq!(rewrite(&copy, &pairs).unwrap(), 0);
    }
}
