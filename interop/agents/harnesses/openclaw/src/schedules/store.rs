//! OpenClaw's jobs in its state database, `state/openclaw.sqlite`: the
//! table its cron keeps them in, read for an export and emptied once the
//! export is taken.

use anyhow::Context;
use link_harness_contract::harness::schedules as source;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use super::{EMPTY, Found, JOBS};

const DATABASE: &str = "state/openclaw.sqlite";
/// The job's definition, and what its cron keeps beside it.
const JOB_TABLE: &str = "cron_jobs";
/// Notes a job keeps between its runs, gone with it.
const SCRATCH_TABLE: &str = "cron_job_scratch";

/// One job's row.
pub(super) struct Row {
    /// Its definition, with the columns that override it.
    pub job: Value,
    /// What its runs have left, which changes as they go.
    state: Value,
}

impl Row {
    /// The job as it stands: its definition and its runs' state.
    pub fn current(&self) -> Value {
        let mut job = self.job.clone();
        job["state"] = self.state.clone();
        job
    }
}

fn database(home: &Path) -> PathBuf {
    home.join(DATABASE)
}

fn has_table(db: &Connection, table: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )
}

/// Reads the store from a copy, with its log, so reading an install
/// changes no file of it: `None` where the home has none yet.
fn read<T>(
    home: &Path,
    read: impl FnOnce(&Connection) -> anyhow::Result<T>,
) -> anyhow::Result<Option<T>> {
    let path = database(home);
    if !path.try_exists()? {
        return Ok(None);
    }
    anyhow::ensure!(
        std::fs::symlink_metadata(&path)?.is_file(),
        "{} is not a regular file",
        path.display()
    );
    crate::key_stores::with_copy(&path, read).map(Some)
}

/// Opens the store to write, `None` where the home has none yet.
fn open(home: &Path, flags: OpenFlags) -> anyhow::Result<Option<Connection>> {
    let path = database(home);
    if !path.try_exists()? {
        return Ok(None);
    }
    let db = Connection::open_with_flags(&path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .with_context(|| format!("opening {}", path.display()))?;
    Ok(has_table(&db, JOB_TABLE)?.then_some(db))
}

pub(super) fn holds_jobs_table(home: &Path) -> anyhow::Result<bool> {
    Ok(read(home, |db| Ok(has_table(db, JOB_TABLE)?))?.unwrap_or(false))
}

/// The jobs OpenClaw made by itself (`automation-default:` records), by id.
pub(super) fn provisioned(home: &Path) -> anyhow::Result<Vec<String>> {
    Ok(read(home, provisioned_in)?.unwrap_or_default())
}

fn provisioned_in(db: &Connection) -> anyhow::Result<Vec<String>> {
    if !has_table(db, "config_machine_state")? {
        return Ok(Vec::new());
    }
    let mut query = db.prepare(
        "SELECT value_json FROM config_machine_state WHERE state_key LIKE 'automation-default:%'",
    )?;
    let records = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    records
        .iter()
        .map(|text| {
            let record: Value = serde_json::from_str(text).context("reading a job's record")?;
            Ok(record["jobId"].as_str().unwrap_or_default().to_owned())
        })
        .collect()
}

/// Every job the store holds, in its order.
pub(super) fn rows(home: &Path) -> anyhow::Result<Vec<Row>> {
    Ok(read(home, rows_in)?.unwrap_or_default())
}

fn rows_in(db: &Connection) -> anyhow::Result<Vec<Row>> {
    if !has_table(db, JOB_TABLE)? {
        return Ok(Vec::new());
    }
    let mut query = db.prepare(
        "SELECT agent_id, enabled, job_json, state_json FROM cron_jobs
         ORDER BY store_key, sort_order, updated_at, job_id",
    )?;
    let rows = query.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, bool>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    rows.map(|row| {
        let (agent, enabled, job, state) = row?;
        let mut job: Value = serde_json::from_str(&job).context("reading a job OpenClaw keeps")?;
        anyhow::ensure!(job.is_object(), "a job OpenClaw keeps isn't an object");
        job["enabled"] = json!(enabled);
        if job["agentId"].is_null()
            && let Some(agent) = agent
        {
            job["agentId"] = json!(agent);
        }
        if let Some(object) = job.as_object_mut() {
            object.remove("state");
        }
        let state = serde_json::from_str(&state).context("reading a job's state")?;
        Ok(Row { job, state })
    })
    .collect()
}

/// Whether the clear whose rows are archived is done, finishing one stopped
/// between the store and the jobs file: the file is emptied where it still
/// holds the bytes archived in `kept_file`.
pub(super) fn finish(home: &Path, kept_file: &Path) -> anyhow::Result<bool> {
    let Some(bytes) = source::read(&home.join(JOBS))? else {
        return Ok(true);
    };
    if bytes == EMPTY {
        return Ok(true);
    }
    if source::read(kept_file)? != Some(bytes) {
        return Ok(false);
    }
    link_files::write_private(&home.join(JOBS), EMPTY)?;
    Ok(true)
}

/// Keeps in the store only agent `agent`'s jobs, dropping every other
/// agent's: a home brought in from an install of several holds them all,
/// a row naming no agent being the install's own, `own`, and each agent's
/// jobs are its own to keep where its home goes. Idempotent, and a home
/// with no store is untouched.
pub(super) fn keep_only(home: &Path, agent: &str, own: &str) -> anyhow::Result<()> {
    // A store that can't be opened is let off, like the jobs file, so a
    // first start — which settles — isn't stopped by a linked state folder
    // or a database Link can't read; it's said rather than swallowed.
    let db = match open(home, OpenFlags::SQLITE_OPEN_READ_WRITE) {
        Ok(Some(db)) => db,
        Ok(None) => return Ok(()),
        Err(err) => {
            link_format::aside_failed(
                &format!("read {} to settle it", database(home).display()),
                &err,
            );
            return Ok(());
        }
    };
    // Decide each job's agent as the export does — its JSON's agentId, else
    // the row's column, else the install's own — and drop it by its job_id
    // when it isn't this agent's, so a row whose column and JSON disagree
    // goes by what the export reads, never the column alone.
    let drop: Vec<String> = {
        let mut query = db.prepare("SELECT job_id, agent_id, job_json FROM cron_jobs")?;
        let read = query.query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut drop = Vec::new();
        for row in read {
            let (job_id, column, job_json) = row?;
            // A row with no job_id to drop it by is kept and said, never a
            // stop of the settle, as the person's own install's rows are.
            let Some(job_id) = job_id else {
                link_format::aside_failed(
                    &format!("read a job OpenClaw keeps in {}", database(home).display()),
                    &anyhow::anyhow!("a row has no job_id"),
                );
                continue;
            };
            // Its owner as the export reads it: the JSON's agentId, else the
            // row's column, else the install's own. A JSON Link can't parse
            // keeps the row, named, rather than stopping the settle.
            let owner = match job_json.as_deref().map(serde_json::from_str::<Value>) {
                Some(Ok(json)) => json["agentId"]
                    .as_str()
                    .map(str::to_owned)
                    .or(column)
                    .unwrap_or_else(|| own.to_owned()),
                None => column.unwrap_or_else(|| own.to_owned()),
                Some(Err(err)) => {
                    link_format::aside_failed(
                        &format!("read the job {job_id} OpenClaw keeps"),
                        &anyhow::Error::from(err),
                    );
                    continue;
                }
            };
            if owner != agent {
                drop.push(job_id);
            }
        }
        drop
    };
    for job_id in &drop {
        db.execute("DELETE FROM cron_jobs WHERE job_id = ?1", [job_id])?;
    }
    Ok(())
}

/// Archives what the home holds under `revision` (its rows in a database of
/// their own, its jobs file as it was), then empties the store and the file.
pub(super) fn clear(
    home: &Path,
    archive: &Path,
    revision: &str,
    found: &Found,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(archive)?;
    if let Some(bytes) = &found.file {
        link_files::write_private(&archive.join(format!("{revision}.json")), bytes)?;
    }
    let db =
        open(home, OpenFlags::SQLITE_OPEN_READ_WRITE)?.context("OpenClaw's job store went away")?;
    let kept = archive.join(format!("{revision}.sqlite"));
    // Made empty and private before SQLite opens it, anew on a retry.
    link_files::write_private(&kept, b"")?;
    let kept = kept.to_str().context("the archive's path isn't UTF-8")?;
    db.execute("ATTACH DATABASE ?1 AS kept", [kept])?;
    let change = db.unchecked_transaction()?;
    for table in [JOB_TABLE, SCRATCH_TABLE] {
        if has_table(&change, table)? {
            change.execute_batch(&format!(
                "CREATE TABLE kept.{table} AS SELECT * FROM main.{table};
                 DELETE FROM main.{table};"
            ))?;
        }
    }
    change.commit()?;
    if found.file.is_some() {
        link_files::write_private(&home.join(JOBS), EMPTY)?;
    }
    Ok(())
}
