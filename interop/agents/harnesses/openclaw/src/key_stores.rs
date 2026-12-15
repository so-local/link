//! OpenClaw's auth profile stores in its SQLite databases, as its own
//! onboarding writes them: each store one JSON value (`{version,
//! profiles}`, the shape `auth-profiles.json` held) in one cell of a
//! table, where `key_stores.toml` says. An original's databases are read
//! from a private copy of their files, never opened where they are, so
//! its shared memory stays as it was and a row only in its log is read.
//! A copy's stores keep none of the secrets Link took, nor a page SQLite
//! freed; `lnk agent migrate` takes them out of every other cell and file
//! of the copy itself.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use link_format::WithinExt;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;

/// Where OpenClaw keeps its auth profiles in its databases.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    store: Vec<Store>,
}

/// One store: the cell `table`'s `value` column holds in the row whose
/// `key` column is `row`, in database `database`, a path in OpenClaw's
/// home, or with `each_agent` in each agent's folder (`agents/<agent>`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Store {
    database: String,
    each_agent: bool,
    table: String,
    key: String,
    value: String,
    row: String,
}

static LAYOUT: LazyLock<Layout> = LazyLock::new(|| {
    toml::from_str(include_str!("key_stores.toml")).expect("key_stores.toml reads")
});

/// The first bytes of every SQLite database file.
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// Each store's databases in OpenClaw home `root`, that are there.
fn databases<'a>(root: &'a Path, store: &'a Store) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = if store.each_agent {
        std::fs::read_dir(root.join("agents"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|agent| agent.path().join(&store.database))
            .collect()
    } else {
        vec![root.join(&store.database)]
    };
    found.retain(|p| p.is_file());
    found.sort();
    found
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn has_table(db: &Connection, table: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )
}

/// Each auth profile store OpenClaw keeps in its databases in its home
/// `root`, an original: read from a copy of each database's files (its
/// log and journal with it) in a private folder of the system's, removed
/// once read.
pub(super) fn stores(root: &Path) -> anyhow::Result<Vec<serde_json::Value>> {
    let mut found = Vec::new();
    for store in &LAYOUT.store {
        for database in databases(root, store) {
            if let Some(held) = read_copy(&database, store)? {
                found.push(held);
            }
        }
    }
    Ok(found)
}

/// Store `store`'s JSON in database `live`, read from a copy.
fn read_copy(live: &Path, store: &Store) -> anyhow::Result<Option<serde_json::Value>> {
    use std::os::unix::fs::DirBuilderExt;
    // The copy opens with NOFOLLOW, which refuses a path through any
    // symlink, and a Mac's temporary folder is under /var, a symlink to
    // /private/var: so the folder's real path.
    let folder = std::env::temp_dir()
        .canonicalize()
        .within("finding the temporary folder")?
        .join(link_files::layout::temporary_name());
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&folder)
        .within(format!("making {}", folder.display()))?;
    let read = (|| -> anyhow::Result<Option<serde_json::Value>> {
        let copy = folder.join("store.sqlite");
        for end in ["", "-wal", "-journal"] {
            let mut from = live.as_os_str().to_owned();
            from.push(end);
            let from = PathBuf::from(from);
            if from.is_file() {
                let mut to = copy.as_os_str().to_owned();
                to.push(end);
                std::fs::copy(&from, PathBuf::from(to))
                    .within(format!("copying {}", from.display()))?;
            }
        }
        let db = Connection::open_with_flags(
            &copy,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .within(format!("opening a copy of {}", live.display()))?;
        if !has_table(&db, &store.table)? {
            return Ok(None);
        }
        let text: Option<String> = db
            .query_row(
                &format!(
                    "SELECT {} FROM {} WHERE {} = ?1",
                    quoted(&store.value),
                    quoted(&store.table),
                    quoted(&store.key)
                ),
                [&store.row],
                |row| row.get(0),
            )
            .optional()
            .within(format!("reading {}'s auth profiles", live.display()))?;
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
    })();
    let _ = std::fs::remove_dir_all(&folder);
    read
}

/// Every SQLite database under OpenClaw home `root`, a copy, its
/// backups among them, keeping none of `values` in a store: a store's
/// profiles holding one go, and the database is rebuilt (`VACUUM`) with
/// its log folded in, so no freed page keeps them. A link is never
/// followed.
pub(super) fn forget(root: &Path, values: &[&str]) -> anyhow::Result<()> {
    let values: Vec<&str> = values.iter().copied().filter(|v| !v.is_empty()).collect();
    if values.is_empty() {
        return Ok(());
    }
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let kind = entry
                .file_type()
                .within(format!("reading {}", path.display()))?;
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() && is_sqlite(&path) {
                scrub(&path, &values)
                    .within(format!("taking secrets out of {}", path.display()))?;
            }
        }
    }
    Ok(())
}

fn is_sqlite(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == SQLITE_HEADER
}

/// Database `path` keeping none of `values`, as [`forget`] says.
fn scrub(path: &Path, values: &[&str]) -> anyhow::Result<()> {
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA secure_delete = ON")?;
    let tx = db.transaction()?;
    for store in &LAYOUT.store {
        if !has_table(&tx, &store.table)? {
            continue;
        }
        let (table, key, value) = (
            quoted(&store.table),
            quoted(&store.key),
            quoted(&store.value),
        );
        let held: Option<String> = tx
            .query_row(
                &format!("SELECT {value} FROM {table} WHERE {key} = ?1"),
                [&store.row],
                |row| row.get(0),
            )
            .optional()?;
        let Some(text) = held else { continue };
        let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(profiles) = json.get_mut("profiles").and_then(|p| p.as_object_mut()) {
            profiles.retain(|_, p| {
                let held = p.to_string();
                !values.iter().any(|v| held.contains(v))
            });
        }
        tx.execute(
            &format!("UPDATE {table} SET {value} = ?1 WHERE {key} = ?2"),
            rusqlite::params![json.to_string(), store.row],
        )?;
    }
    tx.commit()?;
    db.execute_batch("VACUUM")?;
    db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::configuring::{forget_values, stored};
    use rusqlite::Connection;
    use serde_json::json;
    use std::path::Path;

    const KEY: &str = "sk-ant-api03-installer-tail8key";

    fn store(key: &str) -> String {
        json!({"version": 1, "profiles": {
            "anthropic:default": {"type": "api_key", "provider": "anthropic", "key": key},
            "anthropic:me": {"type": "oauth", "provider": "anthropic", "access": "a"},
        }})
        .to_string()
    }

    /// The shared store as onboarding leaves it with the gateway running:
    /// state/openclaw.sqlite in WAL mode, its row only in the log.
    fn shared(root: &Path) {
        std::fs::create_dir_all(root.join("state")).unwrap();
        let db = Connection::open(root.join("state/openclaw.sqlite")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;
             CREATE TABLE config_machine_state (state_key TEXT PRIMARY KEY,
               value_json TEXT NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO config_machine_state VALUES ('gateway.port', '18789', 1);
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO config_machine_state VALUES ('authProfiles.store', ?1, 2)",
            [store(KEY)],
        )
        .unwrap();
        // Left open, as a running gateway leaves it: its log not folded in.
        std::mem::forget(db);
    }

    /// Agent `agent`'s own store, and a backup beside it as OpenClaw's
    /// startup migration makes one.
    fn agent(root: &Path, agent: &str) {
        let folder = root.join("agents").join(agent).join("agent");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("openclaw-agent.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE auth_profile_store (store_key TEXT PRIMARY KEY,
               store_json TEXT NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE notes (k TEXT PRIMARY KEY, v TEXT);
             INSERT INTO notes VALUES ('kept', 'in the database');",
        )
        .unwrap();
        db.execute(
            "INSERT INTO auth_profile_store VALUES ('primary', ?1, 1)",
            [store(KEY)],
        )
        .unwrap();
        drop(db);
        std::fs::copy(
            &path,
            folder.join("openclaw-agent.sqlite.pre-startup-migration-1.bak"),
        )
        .unwrap();
    }

    /// Every file under `root` holding `needle`'s bytes.
    fn holding(root: &Path, needle: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if std::fs::read(&path)
                    .unwrap()
                    .windows(needle.len())
                    .any(|w| w == needle.as_bytes())
                {
                    found.push(path.display().to_string());
                }
            }
        }
        found
    }

    /// The key OpenClaw's onboarding keeps in its shared store, in its
    /// state database's log, is named once by its provider's variable,
    /// and reading it leaves every file of the install as it was.
    #[test]
    fn a_key_in_its_state_database_is_named() {
        let home = link_test_kit::TempDir::new("openclaw-state-key");
        let root = home.join(".openclaw");
        shared(&root);
        agent(&root, "main");
        let before = sums(&root);
        let said: serde_json::Value = serde_json::from_str(&stored(&root).unwrap()).unwrap();
        assert_eq!(
            said,
            json!({"variables": [{"name": "ANTHROPIC_API_KEY", "value": KEY}]})
        );
        assert_eq!(
            sums(&root),
            before,
            "reading the stores changed the install"
        );
    }

    /// Once Link has the key, no file of the copy holds any of it: not
    /// the shared store, an agent's, a backup of either, nor a log. A
    /// sign-in's profile and every other row stay.
    #[test]
    fn a_copy_s_databases_keep_no_key_link_took() {
        let home = link_test_kit::TempDir::new("openclaw-state-clean");
        let root = home.join(".openclaw");
        shared(&root);
        agent(&root, "main");
        forget_values(&home, &[KEY.to_string().into()]).unwrap();
        assert_eq!(holding(&root, &KEY[KEY.len() - 8..]), Vec::<String>::new());
        let db = Connection::open(root.join("state/openclaw.sqlite")).unwrap();
        let kept: String = db
            .query_row(
                "SELECT value_json FROM config_machine_state WHERE state_key = 'authProfiles.store'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(kept.contains("anthropic:me"), "{kept}");
        let port: String = db
            .query_row(
                "SELECT value_json FROM config_machine_state WHERE state_key = 'gateway.port'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(port, "18789");
        let agent = Connection::open(root.join("agents/main/agent/openclaw-agent.sqlite")).unwrap();
        let note: String = agent
            .query_row("SELECT v FROM notes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(note, "in the database");
    }

    fn sums(root: &Path) -> Vec<(String, Vec<u8>)> {
        let mut all = Vec::new();
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    all.push((path.display().to_string(), std::fs::read(&path).unwrap()));
                }
            }
        }
        all.sort();
        all
    }
}
