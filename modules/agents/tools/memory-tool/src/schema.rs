//! The index's file: opened defensively, its tables made, and a copy of
//! it checked before it's used.

use super::*;
use crate::semantic::CHUNK_BYTES;

/// Opens the index `file`, trusting nothing of its own ([`harden`]).
pub fn open_file(file: &Path) -> Result<Connection> {
    let db =
        Connection::open(file).with_context(|| format!("opening the index {}", file.display()))?;
    harden(&db)?;
    Ok(db)
}

/// Trusts nothing of the index's own: it may be a copy fetched from a
/// bucket its agent writes, opened in a process serving every agent. No
/// function or view of its schema runs, and SQL can't corrupt it on
/// purpose (SQLite's defensive mode).
pub(super) fn harden(db: &Connection) -> Result<()> {
    use rusqlite::config::DbConfig;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    Ok(())
}

/// Makes what of the index's schema `db` lacks. A document or a passage
/// never takes an ID one had before (`AUTOINCREMENT`): its words, in
/// Tantivy, are named by it.
pub(super) fn create(db: &Connection) -> Result<()> {
    let queued = QUEUED
        .replace("{QUEUE_LATER}", &QUEUE_LATER.to_string())
        .replace("{OPENING}", &queue::OPENING.to_string())
        .replace("{LATEST}", &queue::LATEST.to_string());
    db.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS documents (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 path TEXT NOT NULL UNIQUE,
                 kind TEXT NOT NULL,
                 title TEXT NOT NULL,
                 size INTEGER NOT NULL,
                 modified INTEGER NOT NULL,
                 added INTEGER NOT NULL DEFAULT 0,
                 hash INTEGER NOT NULL DEFAULT 0,
                 since_kind TEXT,
                 since INTEGER,
                 changed INTEGER GENERATED ALWAYS AS (max(modified, added)) VIRTUAL
             );
             CREATE INDEX IF NOT EXISTS documents_changed ON documents(changed DESC, path);
             CREATE TABLE IF NOT EXISTS removed (
                 path TEXT PRIMARY KEY,
                 kind TEXT NOT NULL,
                 title TEXT NOT NULL,
                 at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS passages (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 document INTEGER NOT NULL,
                 start INTEGER NOT NULL,
                 end INTEGER NOT NULL,
                 line INTEGER NOT NULL,
                 hash INTEGER NOT NULL,
                 slot INTEGER
             );
             CREATE UNIQUE INDEX IF NOT EXISTS passages_slot ON passages(slot)
                 WHERE slot IS NOT NULL;
             CREATE TABLE IF NOT EXISTS free_slots (slot INTEGER PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS vectors (
                 model TEXT NOT NULL,
                 dimensions INTEGER NOT NULL,
                 cut TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS passages_document ON passages(document, start);
             CREATE TABLE IF NOT EXISTS queue (
                 passage INTEGER PRIMARY KEY,
                 priority INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS queue_order ON queue(priority, passage);
             CREATE TABLE IF NOT EXISTS derived (
                 document INTEGER NOT NULL,
                 start INTEGER NOT NULL,
                 body BLOB NOT NULL,
                 PRIMARY KEY (document, start)
             );
             CREATE TABLE IF NOT EXISTS links (
                 document INTEGER NOT NULL,
                 target TEXT NOT NULL,
                 wiki INTEGER NOT NULL,
                 line INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS links_document ON links(document);
             CREATE INDEX IF NOT EXISTS links_target ON links(target);
             CREATE TABLE IF NOT EXISTS unread (
                 path TEXT PRIMARY KEY,
                 why TEXT NOT NULL,
                 attempts INTEGER NOT NULL DEFAULT 0
             );
             CREATE TRIGGER IF NOT EXISTS passages_added AFTER INSERT ON passages
                 BEGIN {COUNT_ADDED} {queued} END;
             CREATE TRIGGER IF NOT EXISTS passages_removed AFTER DELETE ON passages
                 BEGIN {COUNT_REMOVED} {UNQUEUED} {FREED_GONE} END;
             CREATE TRIGGER IF NOT EXISTS passages_changed
                 AFTER UPDATE OF document, slot ON passages
                 BEGIN {COUNT_EMBEDDED} {queued} {FREED} END;
             PRAGMA user_version = {SCHEMA};"
    ))?;
    Ok(())
}

/// Each value of a copy that names a passage, a document or a slot.
const IDS: &str = "
    SELECT id FROM documents
    UNION ALL SELECT id FROM passages
    UNION ALL SELECT document FROM passages
    UNION ALL SELECT slot FROM passages WHERE slot IS NOT NULL
    UNION ALL SELECT slot FROM free_slots
    UNION ALL SELECT passage FROM queue
    UNION ALL SELECT seq FROM sqlite_sequence
    UNION ALL SELECT value FROM meta WHERE key = 'slots'";

/// The furthest into a file a passage starts, in bytes: past any file, and
/// far from where adding to it could wrap around.
const FURTHEST: i64 = 1 << 53;

/// A time whose place in the queue is still a whole number.
const EARLIEST: i64 = -(1 << 62);

/// The numbers of each table that name no ID, each with the least and
/// the most it may be: the index's own are always within, so a copy with
/// one that isn't was made by something else.
const NUMBERS: &[(&str, &str, i64, i64)] = &[
    ("meta", "value", 0, FURTHEST),
    ("documents", "size", 0, FURTHEST),
    ("documents", "modified", EARLIEST, i64::MAX),
    ("documents", "added", EARLIEST, i64::MAX),
    ("documents", "hash", i64::MIN, i64::MAX),
    ("documents", "since", i64::MIN, i64::MAX),
    ("removed", "at", i64::MIN, i64::MAX),
    ("passages", "start", 0, FURTHEST),
    ("passages", "end - start", 0, CHUNK_BYTES as i64),
    ("passages", "line", 1, u32::MAX as i64),
    ("passages", "hash", i64::MIN, i64::MAX),
    ("vectors", "dimensions", 0, u32::MAX as i64),
    ("queue", "priority", i64::MIN, i64::MAX),
    ("derived", "document", 0, FURTHEST),
    ("derived", "start", 0, FURTHEST),
    ("links", "document", 0, FURTHEST),
    ("links", "line", 0, u32::MAX as i64),
    ("unread", "attempts", 0, FURTHEST),
];

/// An error unless the index `file` (a copy fetched, not yet opened) is
/// whole and holds only the schema [`Index::open_tree`] makes: no view,
/// trigger, table or index of its own, and none made otherwise; names no
/// ID below zero or past [`crate::limits::Limits::copy_id_max`]; and has
/// no other number a search or a write would fail at ([`NUMBERS`]).
pub fn check_copy(file: &Path) -> Result<()> {
    let db = open_file(file)?;
    let checked: String = db.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if checked != "ok" {
        bail!("the index isn't whole: {}", link_format::clean(&checked));
    }
    let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version != SCHEMA {
        bail!("the index is of schema {version}, not {SCHEMA}");
    }
    let made = Connection::open_in_memory()?;
    harden(&made)?;
    create(&made)?;
    let schema = |db: &Connection| -> Result<HashSet<Vec<Option<String>>>> {
        let mut rows = db.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master")?;
        let rows = rows
            .query_map([], |row| {
                (0..4).map(|i| row.get(i)).collect::<rusqlite::Result<_>>()
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    };
    let expected = schema(&made)?;
    if let Some(odd) = schema(&db)?.into_iter().find(|row| !expected.contains(row)) {
        bail!(
            "the index holds a schema of its own: {}",
            link_format::clean(&format!("{odd:?}"))
        );
    }
    let most = crate::limits::limits().copy_id_max;
    let odd: bool = db.query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM ({IDS})
             WHERE typeof(id) != 'integer' OR id NOT BETWEEN 0 AND ?1)"
        ),
        [most],
        |row| row.get(0),
    )?;
    if odd {
        bail!("the index names a passage, a document or a slot outside 0 to {most}");
    }
    for (table, number, least, most) in NUMBERS {
        let odd: bool = db.query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM {table} WHERE {number} IS NOT NULL
                 AND (typeof({number}) != 'integer' OR {number} NOT BETWEEN ?1 AND ?2))"
            ),
            [least, most],
            |row| row.get(0),
        )?;
        if odd {
            bail!("the index has a {number} of its {table} outside {least} to {most}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy with a number no index of ours has is made again: a passage
    /// as long as a file, one ending before its start, a line past any,
    /// a count that's text or below zero.
    #[test]
    fn a_copy_with_numbers_out_of_range_is_refused() {
        let dir = link_test_kit::TempDir::new("index-numbers");
        std::fs::create_dir_all(dir.join("memory")).unwrap();
        // One of no text at all is cut as any other.
        std::fs::write(dir.join("memory/odd.md"), [0x80; 20_000]).unwrap();
        std::fs::write(dir.join("memory/a.md"), "# Sails\n\nBlue.\n").unwrap();
        let file = dir.join("index.sqlite");
        let mut index = Index::open(&dir, Some(&file)).unwrap();
        index.refresh().unwrap();
        drop(index);
        check_copy(&file).unwrap();
        for (n, odd) in [
            "UPDATE passages SET end = start + 1000000000",
            "UPDATE passages SET start = 9, end = 3",
            "UPDATE passages SET start = -9, end = 3",
            "UPDATE passages SET start = 9223372036854775800, end = 9223372036854775807",
            "UPDATE passages SET line = 1e12",
            "UPDATE passages SET line = 4294967296",
            "UPDATE meta SET value = 'many' WHERE key = 'passages'",
            "UPDATE meta SET value = 9223372036854775807 WHERE key = 'words'",
            "UPDATE meta SET value = -1 WHERE key = 'passages'",
            "UPDATE documents SET modified = -9223372036854775808",
            "UPDATE documents SET size = x'00'",
            "INSERT OR REPLACE INTO queue VALUES (1, 'soon')",
        ]
        .iter()
        .enumerate()
        {
            let copy = dir.join(format!("copy-{n}.sqlite"));
            std::fs::copy(&file, &copy).unwrap();
            Connection::open(&copy).unwrap().execute_batch(odd).unwrap();
            assert!(check_copy(&copy).is_err(), "{odd}");
        }
    }

    /// The index's connection trusts nothing of its file: its schema
    /// can't be written as a table, and none of its own functions run.
    #[test]
    fn the_index_is_opened_defensively() {
        let dir = link_test_kit::TempDir::new("index-defensive");
        let index = Index::open(&dir, Some(&dir.join("index.sqlite"))).unwrap();
        let written = index.db.execute_batch(
            "PRAGMA writable_schema = ON;
             UPDATE sqlite_master SET sql = 'CREATE TABLE meta (x)' WHERE name = 'meta';",
        );
        assert!(written.is_err(), "the schema was written");
        let trusted: i64 = index
            .db
            .query_row("PRAGMA trusted_schema", [], |row| row.get(0))
            .unwrap();
        assert_eq!(trusted, 0);
    }
}
