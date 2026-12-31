//! Where a document's text is read from: the index keeps only where each
//! passage is, so its text is read from the agent's file, or, for what
//! memory made itself and no file holds (a document's extracted text, a
//! conversation's copy made from its events), from the index's
//! `derived` table: in pieces, one for what each write added, so a
//! conversation that grows writes only what it grew by.

use anyhow::Result;
use rusqlite::{Connection, params};

use crate::tree::Files;

/// Keeps `body` as what document `document` holds from byte `start`.
pub(crate) fn keep(db: &Connection, document: i64, start: u64, body: &[u8]) -> Result<()> {
    db.execute(
        "INSERT INTO derived (document, start, body) VALUES (?1, ?2, ?3)",
        params![document, start as i64, body],
    )?;
    Ok(())
}

/// Forgets what's kept of document `document`.
pub(crate) fn forget(db: &Connection, document: i64) -> Result<()> {
    db.execute("DELETE FROM derived WHERE document = ?1", [document])?;
    Ok(())
}

/// Whether document `document`'s text is kept here.
pub(crate) fn made(db: &Connection, document: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS (SELECT 1 FROM derived WHERE document = ?1)",
        [document],
        |row| row.get(0),
    )?)
}

/// Bytes `start` to `end` of what's kept of document `document`, joined
/// from the pieces that hold them; none when it isn't kept here.
pub(crate) fn kept(
    db: &Connection,
    document: i64,
    start: u64,
    end: u64,
) -> Result<Option<Vec<u8>>> {
    let (from, to) = (
        i64::try_from(start).unwrap_or(i64::MAX),
        i64::try_from(end).unwrap_or(i64::MAX),
    );
    let mut pieces = db.prepare_cached(
        "SELECT substr(body, max(?2 - start, 0) + 1, ?3 - max(start, ?2)) FROM derived
         WHERE document = ?1 AND start < ?3 AND start >= coalesce(
             (SELECT max(start) FROM derived WHERE document = ?1 AND start <= ?2), 0)
         ORDER BY start",
    )?;
    let mut joined = Vec::new();
    let mut rows = pieces.query(params![document, from, to])?;
    while let Some(row) = rows.next()? {
        joined.extend_from_slice(row.get_ref(0)?.as_bytes()?);
    }
    match joined.is_empty() && !made(db, document)? {
        true => Ok(None),
        false => Ok(Some(joined)),
    }
}

/// Document `document`'s bytes, at `path`, no more than `most` of a
/// file: none when its file is gone or larger.
pub(crate) fn whole(
    db: &Connection,
    files: &dyn Files,
    document: i64,
    path: &str,
    most: u64,
) -> Result<Option<Vec<u8>>> {
    match kept(db, document, 0, u64::MAX)? {
        Some(body) => Ok(Some(body)),
        None => files.read(path, most),
    }
}

/// Bytes `start` to `end` of document `document`, at `path`: a passage,
/// read without the rest of its file where it's kept on this machine.
pub(crate) fn range(
    db: &Connection,
    files: &dyn Files,
    document: i64,
    path: &str,
    start: u64,
    end: u64,
) -> Result<Option<Vec<u8>>> {
    match kept(db, document, start, end)? {
        Some(bytes) => Ok(Some(bytes)),
        None => files.read_range(path, start, end),
    }
}
