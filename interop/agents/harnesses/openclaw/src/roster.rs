//! A home brought in from an install of several agents, settled as this
//! agent's own before OpenClaw first runs in it. `lnk agent migrate`
//! copies the install's shared home for each of its agents, this agent's
//! folders where the install's own were, with settings that still name
//! them all: OpenClaw refuses two agents sharing a folder, and would run
//! agents whose files aren't here. A workspace or skills folder outside
//! the install didn't come, and is said.

use link_harness_contract::harness::home_files;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use link_format::WithinExt;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{Map, Value, json};

const DATABASE: &str = "agent/openclaw-agent.sqlite";
const STATE_DATABASE: &str = "state/openclaw.sqlite";

/// Settles the harness home `home`: the one agent whose database is here
/// kept in its settings, in a folder by its name, with its workspace where
/// Link keeps it, its jobs alone kept in the shared jobs file and store;
/// and no setting left naming a secret Link took. Returns the folders its
/// settings name that didn't come with it.
pub(crate) fn settle(home: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let state = home.join(".openclaw");
    let path = state.join("openclaw.json");
    // A plain file alone: a pipe or a link where its settings go holds
    // nothing of this home's to settle, and what writes it says so.
    let read = home_files::read(&path).and_then(|bytes| bytes.map(home_files::text).transpose());
    let text = match read {
        Ok(Some(text)) => text,
        Ok(None) => return Ok(Vec::new()),
        Err(err) => {
            link_format::aside_failed("read OpenClaw's settings", &err);
            return Ok(Vec::new());
        }
    };
    let mut config: Value =
        crate::json5::parse(&text).within(format!("reading {}", path.display()))?;
    let before = config.clone();
    let mine = keep_own(&state, &mut config)?;
    if let Some(mine) = &mine {
        crate::schedules::keep_only(&state, mine)?;
    }
    let outside = place_workspace(home, &mut config, mine.as_deref())?;
    drop_taken(&state, &mut config)?;
    if config != before {
        link_files::write_private(&path, serde_json::to_string_pretty(&config)?.as_bytes())?;
    }
    Ok(outside)
}

/// Whose home `home` is: the one agent whose database is in it, as
/// [`settle`] leaves a brought-in home. None when none is there, or more
/// than one is (a shared install not settled to a single agent), so a
/// reader falls back to the install's own, `main`.
pub(crate) fn own(home: &Path) -> anyhow::Result<Option<String>> {
    let mut ids = here(&home.join(".openclaw"))?.into_keys();
    Ok(match (ids.next(), ids.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    })
}

/// Each folder the settings of the install in `state` (`~/.openclaw`)
/// name outside it, which a move therefore leaves. None where they don't
/// read: the move says why when it gets there.
pub(crate) fn left(state: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(state.join("openclaw.json")).unwrap_or_default();
    let Ok(config) = crate::json5::parse(&text) else {
        return Vec::new();
    };
    let agents = &config["agents"];
    let listed = agents["list"].as_array().into_iter().flatten();
    let entries = agents["entries"]
        .as_object()
        .into_iter()
        .flat_map(Map::values);
    let workspaces = std::iter::once(&agents["defaults"])
        .chain(entries)
        .chain(listed)
        .map(|agent| &agent["workspace"]);
    let dirs = config["skills"]["load"]["extraDirs"].as_array();
    let home = state.parent().unwrap_or(state);
    let mut left = Vec::new();
    for named in workspaces.chain(dirs.into_iter().flatten()) {
        let Some(named) = named.as_str() else {
            continue;
        };
        let at = match named.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(named),
        };
        // `~/.agents` is copied too, as what programs share.
        let comes = at.starts_with(state) || at.starts_with(home.join(".agents"));
        if !comes && !left.iter().any(|l| l == named) {
            left.push(named.to_string());
        }
    }
    left
}

/// The agent of each database in the state folder `state`, by the folder
/// it's in, as the database itself says.
fn here(state: &Path) -> anyhow::Result<BTreeMap<String, PathBuf>> {
    let mut found = BTreeMap::new();
    for folder in crate::key_stores::agents(state)? {
        let database = folder.join(DATABASE);
        if !database.is_file() {
            continue;
        }
        let id: Option<String> = open(&database)?
            .query_row(
                "SELECT agent_id FROM schema_meta WHERE meta_key = 'primary'",
                [],
                |row| row.get(0),
            )
            .optional()
            .within(format!("reading whose {} is", database.display()))?
            .flatten();
        if let Some(id) = id {
            found.insert(id, folder);
        }
    }
    Ok(found)
}

fn open(database: &Path) -> anyhow::Result<Connection> {
    Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .within(format!("opening {}", database.display()))
}

/// Opens the state store, letting off a file that isn't a database: a
/// settle shouldn't be stopped by a store Link can't read, so it's said,
/// not swallowed, and `None` comes back. A file that isn't a database
/// opens but fails the first read, so a probe of its schema surfaces that
/// here, where each caller is let off the same way.
fn open_store(database: &Path) -> anyhow::Result<Option<Connection>> {
    let db = open(database)?;
    match has_table(&db, "sqlite_master") {
        Ok(_) => Ok(Some(db)),
        Err(err) => {
            link_format::aside_failed(
                &format!("read {} to settle it", database.display()),
                &anyhow::Error::from(err),
            );
            Ok(None)
        }
    }
}

/// The ids of the agents `config` names, in `agents.entries` or the older
/// `agents.list`.
fn named(config: &Value) -> Vec<String> {
    let entries = config["agents"]["entries"]
        .as_object()
        .map(|e| e.keys().cloned().collect::<Vec<_>>());
    entries.unwrap_or_else(|| {
        config["agents"]["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["id"].as_str().map(str::to_owned))
            .collect()
    })
}

fn object<'a>(config: &'a mut Value, at: &str) -> Option<&'a mut Map<String, Value>> {
    config.pointer_mut(at).and_then(Value::as_object_mut)
}

fn array<'a>(config: &'a mut Value, at: &str) -> Option<&'a mut Vec<Value>> {
    config.pointer_mut(at).and_then(Value::as_array_mut)
}

fn entry<'a>(config: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if config.pointer("/agents/entries").is_some() {
        return object(config, "/agents/entries")?.get_mut(id);
    }
    array(config, "/agents/list")?
        .iter_mut()
        .find(|a| a["id"] == id)
}

/// Of the agents `config` names, only the one whose database is here,
/// its folder by its name, and every other setting naming an agent
/// naming it. Returns the agent the home is, when it's one.
fn keep_own(state: &Path, config: &mut Value) -> anyhow::Result<Option<String>> {
    let roster = named(config);
    let mut here = here(state)?;
    if here.is_empty()
        && let Some(mine) = sharing_main(state, config, &roster)
    {
        here.insert(mine, state.join("agents/main"));
    }
    let kept: Vec<&String> = roster.iter().filter(|id| here.contains_key(*id)).collect();
    let [mine] = kept.as_slice() else {
        return Ok(match roster.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        });
    };
    let mine = (*mine).clone();
    if roster.len() == 1 && here[&mine].file_name().is_some_and(|n| n == mine.as_str()) {
        return Ok(Some(mine));
    }
    let folder = state.join("agents").join(&mine);
    if here[&mine] != folder && !folder.exists() {
        std::fs::rename(&here[&mine], &folder).within(format!(
            "moving {} to {}",
            here[&mine].display(),
            folder.display()
        ))?;
    }
    // Reached by `pointer_mut`, as indexing adds what's missing, and
    // OpenClaw refuses a setting it doesn't know.
    if let Some(entries) = object(config, "/agents/entries") {
        entries.retain(|id, _| *id == mine);
    }
    if let Some(list) = array(config, "/agents/list") {
        list.retain(|a| a["id"] == mine.as_str());
    }
    if let Some(entry) = entry(config, &mine).and_then(Value::as_object_mut) {
        entry.insert("agentDir".into(), json!(folder.join("agent")));
    }
    for pointer in ["/agents/defaults/systemAgent/agentId", "/talk/agentId"] {
        if let Some(id) = config.pointer_mut(pointer) {
            *id = json!(mine);
        }
    }
    if let Some(bindings) = array(config, "/bindings") {
        bindings.retain(|b| b["agentId"] == mine.as_str());
    }
    forget_others(state, &mine)?;
    Ok(Some(mine))
}

/// The agent besides `main` whose settings give it `main`'s folder, as a
/// copy made for it does: the one an install without databases is.
fn sharing_main(state: &Path, config: &mut Value, roster: &[String]) -> Option<String> {
    let folder = state.join("agents/main/agent");
    let mut sharing = roster.iter().filter(|id| {
        *id != "main"
            && entry(config, id).is_some_and(|e| {
                e["agentDir"]
                    .as_str()
                    .is_some_and(|d| Path::new(d) == folder)
            })
    });
    let mine = sharing.next()?.clone();
    (sharing.next().is_none() && folder.is_dir()).then_some(mine)
}

/// The other agents' databases, gone from OpenClaw's register of them.
fn forget_others(state: &Path, mine: &str) -> anyhow::Result<()> {
    let database = state.join(STATE_DATABASE);
    if !database.is_file() {
        return Ok(());
    }
    let Some(db) = open_store(&database)? else {
        return Ok(());
    };
    if has_table(&db, "agent_databases")? {
        db.execute("DELETE FROM agent_databases WHERE agent_id <> ?1", [mine])
            .within(format!("writing {}", database.display()))?;
    }
    Ok(())
}

fn has_table(db: &Connection, table: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )
}

/// The workspace of agent `mine` (or the default one) in the folder Link
/// keeps it in, moved there when it came elsewhere in the home. Returns
/// each folder the settings name that isn't in the home.
fn place_workspace(
    home: &Path,
    config: &mut Value,
    mine: Option<&str>,
) -> anyhow::Result<Vec<PathBuf>> {
    let state = home.join(".openclaw");
    let target = state.join("workspace");
    // Whether `path` came: in the state folder, which is copied whole, or
    // a folder that's here.
    let came = |path: &Path| path.starts_with(home) && (path.starts_with(&state) || path.is_dir());
    let written = |value: &Value| {
        value.as_str().map(|p| match p.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(p),
        })
    };
    let mut outside = Vec::new();
    let own = mine.and_then(|id| {
        let mut config = config.clone();
        entry(&mut config, id).and_then(|e| written(&e["workspace"]))
    });
    let shared = written(&config["agents"]["defaults"]["workspace"]);
    if let Some(at) = own.clone().or(shared.clone()) {
        let mut moved = false;
        if !came(&at) {
            outside.push(at.clone());
            moved = true;
        } else if at != target && at.is_dir() && !target.exists() && !target.starts_with(&at) {
            // (A workspace that holds where it would move stays put.)
            std::fs::rename(&at, &target).within(format!(
                "moving {} to {}",
                at.display(),
                target.display()
            ))?;
            moved = true;
        }
        if moved {
            if let Some(entry) = mine
                .and_then(|id| entry(config, id))
                .and_then(Value::as_object_mut)
                && entry.contains_key("workspace")
            {
                entry.insert("workspace".into(), json!(target));
            }
            if let Some(default) = config.pointer_mut("/agents/defaults/workspace")
                && shared.as_ref() == Some(&at)
            {
                *default = json!(target);
            }
        }
    }
    let dirs = config["skills"]["load"]["extraDirs"].as_array();
    outside.extend(
        dirs.into_iter()
            .flatten()
            .filter_map(written)
            .filter(|dir| !dir.starts_with(home)),
    );
    Ok(outside)
}

/// Every setting naming a secret store entry Link emptied, taken out: all
/// but a channel's, off under Link and connected again on the way out.
fn drop_taken(state: &Path, config: &mut Value) -> anyhow::Result<()> {
    let database = state.join(STATE_DATABASE);
    if !database.is_file() {
        return Ok(());
    }
    let Some(db) = open_store(&database)? else {
        return Ok(());
    };
    if !has_table(&db, "secret_store_entries")? {
        return Ok(());
    }
    let taken: Vec<String> = db
        .prepare("SELECT name FROM secret_store_entries WHERE value = ''")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    fn walk(value: &mut Value, taken: &[String]) {
        match value {
            Value::Object(map) => {
                map.retain(|_, v| {
                    !(v["source"] == "store"
                        && v["id"]
                            .as_str()
                            .is_some_and(|id| taken.iter().any(|t| t == id)))
                });
                map.values_mut().for_each(|v| walk(v, taken));
            }
            Value::Array(list) => list.iter_mut().for_each(|v| walk(v, taken)),
            _ => {}
        }
    }
    if let Some(root) = config.as_object_mut() {
        for (key, value) in root {
            if key != "channels" {
                walk(value, &taken);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use serde_json::{Value, json};

    /// Agent `id`'s database in agent folder `folder` of state `state`.
    fn database(state: &Path, folder: &str, id: &str) {
        let dir = state.join("agents").join(folder).join("agent");
        std::fs::create_dir_all(&dir).unwrap();
        let db = Connection::open(dir.join("openclaw-agent.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE schema_meta (meta_key TEXT PRIMARY KEY, role TEXT, agent_id TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO schema_meta VALUES ('primary', 'agent', ?1)",
            [id],
        )
        .unwrap();
    }

    fn write(state: &Path, config: &Value) {
        std::fs::create_dir_all(state).unwrap();
        std::fs::write(state.join("openclaw.json"), config.to_string()).unwrap();
    }

    fn read(state: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(state.join("openclaw.json")).unwrap()).unwrap()
    }

    /// The copy `lnk agent migrate` makes for agent `work` of three: its
    /// database and workspace where the install's own were, its settings
    /// still naming all three, `main`'s and its own paths rewritten to one.
    #[test]
    fn an_agent_of_several_arrives_as_the_one_agent_it_is() {
        let home = link_test_kit::TempDir::new("openclaw-roster");
        let state = home.join(".openclaw");
        database(&state, "main", "work");
        std::fs::create_dir_all(state.join("workspace")).unwrap();
        let shared = state.join("agents/main/agent");
        write(
            &state,
            &json!({
                "agents": {
                    "defaults": {"workspace": state.join("workspace"),
                        "systemAgent": {"agentId": "main"}},
                    "entries": {
                        "main": {"workspace": state.join("workspace"), "agentDir": shared},
                        "work": {"name": "work", "workspace": state.join("workspace"),
                            "agentDir": shared},
                        "custom": {"workspace": "/elsewhere/custom",
                            "agentDir": state.join("agents/custom/agent")},
                    }
                },
                "talk": {"agentId": "main"},
                "bindings": [{"agentId": "work", "match": {"channel": "telegram"}},
                    {"agentId": "main", "match": {"channel": "discord"}}],
            }),
        );
        assert!(settle(&home).unwrap().is_empty());
        let config = read(&state);
        let keys = |v: &Value| {
            let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        assert_eq!(keys(&config), ["agents", "bindings", "talk"]);
        assert_eq!(keys(&config["agents"]), ["defaults", "entries"]);
        assert_eq!(
            config["agents"]["entries"],
            json!({"work": {"name": "work", "workspace": state.join("workspace"),
                "agentDir": state.join("agents/work/agent")}})
        );
        assert!(
            state
                .join("agents/work/agent/openclaw-agent.sqlite")
                .is_file()
        );
        assert!(!state.join("agents/main").exists());
        assert_eq!(
            config["agents"]["defaults"]["systemAgent"]["agentId"],
            "work"
        );
        assert_eq!(config["talk"]["agentId"], "work");
        assert_eq!(config["bindings"].as_array().unwrap().len(), 1);
        settle(&home).unwrap();
        assert_eq!(read(&state), config);
    }

    /// The install's own agent of several keeps its folders and loses the
    /// others' entries, which have nothing in this home.
    #[test]
    fn the_own_agent_of_several_keeps_only_itself() {
        let home = link_test_kit::TempDir::new("openclaw-roster-own");
        let state = home.join(".openclaw");
        database(&state, "main", "main");
        std::fs::create_dir_all(state.join("workspace")).unwrap();
        write(
            &state,
            &json!({"agents": {"entries": {
                "main": {"agentDir": state.join("agents/main/agent")},
                "work": {"agentDir": state.join("agents/work/agent"),
                    "workspace": state.join("workspace-work")},
            }}}),
        );
        settle(&home).unwrap();
        let entries = read(&state)["agents"]["entries"].clone();
        assert_eq!(
            entries.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["main"]
        );
        assert!(state.join("agents/main/agent").is_dir());
    }

    /// A workspace set to the state folder itself can't move into it, and
    /// stays where it is.
    #[test]
    fn a_workspace_that_is_the_home_stays() {
        let home = link_test_kit::TempDir::new("openclaw-roster-home-workspace");
        let state = home.join(".openclaw");
        database(&state, "main", "main");
        write(
            &state,
            &json!({"agents": {"defaults": {"workspace": state}}}),
        );
        settle(&home).unwrap();
        assert_eq!(
            read(&state)["agents"]["defaults"]["workspace"],
            json!(state)
        );
    }

    /// A home brought in as one agent of several keeps only its own jobs,
    /// in its file and its store; the other agents' go with their own
    /// homes. Settling a settled home changes nothing more.
    #[test]
    fn settling_keeps_only_the_agents_own_jobs() {
        let home = link_test_kit::TempDir::new("openclaw-roster-jobs");
        let state = home.join(".openclaw");
        database(&state, "work", "work");
        std::fs::create_dir_all(state.join("cron")).unwrap();
        std::fs::write(
            state.join("cron/jobs.json"),
            json!({"version": 1, "jobs": [
                {"id": "w1", "agentId": "work"},
                {"id": "m1", "agentId": "main"},
                {"id": "n1"},
            ]})
            .to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(state.join("state")).unwrap();
        let store = Connection::open(state.join("state/openclaw.sqlite")).unwrap();
        store
            .execute_batch(
                "CREATE TABLE cron_jobs (agent_id TEXT, job_id TEXT, job_json TEXT);
                 INSERT INTO cron_jobs VALUES \
                 ('work', 'w1', '{\"id\":\"w1\",\"agentId\":\"work\"}'), \
                 ('main', 'm1', '{\"id\":\"m1\",\"agentId\":\"main\"}'), \
                 (NULL, 'n1', '{\"id\":\"n1\"}');",
            )
            .unwrap();
        drop(store);
        write(&state, &json!({"agents": {"entries": {"work": {}}}}));

        let jobs_of = || -> Vec<String> {
            let doc: Value =
                serde_json::from_slice(&std::fs::read(state.join("cron/jobs.json")).unwrap())
                    .unwrap();
            doc["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|j| j["id"].as_str().unwrap().to_owned())
                .collect()
        };
        let rows_of = || -> Vec<String> {
            let store = Connection::open(state.join("state/openclaw.sqlite")).unwrap();
            let mut query = store
                .prepare("SELECT job_id FROM cron_jobs ORDER BY job_id")
                .unwrap();
            let rows = query.query_map([], |row| row.get::<_, String>(0)).unwrap();
            rows.collect::<Result<_, _>>().unwrap()
        };

        settle(&home).unwrap();
        assert_eq!(jobs_of(), ["w1"]);
        assert_eq!(rows_of(), ["w1"]);
        settle(&home).unwrap();
        assert_eq!(jobs_of(), ["w1"]);
        assert_eq!(rows_of(), ["w1"]);
    }

    /// A state store that isn't a database doesn't stop settling: a first
    /// start settles, and forget_others and drop_taken are let off a store
    /// Link can't read, as keep_only is, never a start refused by it.
    #[test]
    fn settling_lets_off_a_state_store_that_isnt_a_database() {
        let home = link_test_kit::TempDir::new("openclaw-roster-badstore");
        let state = home.join(".openclaw");
        database(&state, "work", "work");
        std::fs::create_dir_all(state.join("state")).unwrap();
        std::fs::write(state.join("state/openclaw.sqlite"), b"not a database").unwrap();
        write(&state, &json!({"agents": {"entries": {"work": {}}}}));
        settle(&home).unwrap();
    }

    /// Moving one agent out of a shared install starts only that agent's jobs.
    /// The install's `cron/jobs.json` and store hold every agent's: `ops`'s,
    /// another agent's, the install's own (`main`, written and unmarked).
    /// Settle narrows the brought home to `ops`, dropping the rest, and the
    /// standalone set_up turns OpenClaw's own cron back on without writing any
    /// job back — so `ops`, run on its own, fires its own schedules and no one
    /// else's. `set_up`'s home is the install directory settle left, `.openclaw`.
    #[test]
    fn moving_an_agent_out_starts_only_its_own_jobs() {
        let home = link_test_kit::TempDir::new("openclaw-roster-moveout");
        let state = home.join(".openclaw");
        database(&state, "ops", "ops");
        std::fs::create_dir_all(state.join("cron")).unwrap();
        std::fs::write(
            state.join("cron/jobs.json"),
            json!({"version": 1, "jobs": [
                {"id": "o1", "agentId": "ops"},
                {"id": "r1", "agentId": "research"},
                {"id": "m1", "agentId": "main"},
                {"id": "n1"},
            ]})
            .to_string(),
        )
        .unwrap();
        std::fs::create_dir_all(state.join("state")).unwrap();
        let store = Connection::open(state.join("state/openclaw.sqlite")).unwrap();
        store
            .execute_batch(
                "CREATE TABLE cron_jobs (agent_id TEXT, job_id TEXT, job_json TEXT);
                 INSERT INTO cron_jobs VALUES \
                 ('ops', 'o1', '{\"id\":\"o1\",\"agentId\":\"ops\"}'), \
                 ('research', 'r1', '{\"id\":\"r1\",\"agentId\":\"research\"}'), \
                 ('main', 'm1', '{\"id\":\"m1\",\"agentId\":\"main\"}'), \
                 (NULL, 'n1', '{\"id\":\"n1\"}');",
            )
            .unwrap();
        drop(store);
        write(
            &state,
            &json!({"cron": {"enabled": false}, "agents": {"entries": {"ops": {}}}}),
        );

        // The move out: settle narrows the brought home to `ops`, then the
        // standalone set_up turns its own cron back on.
        settle(&home).unwrap();
        crate::standalone::set_up(&state, None).unwrap();

        let doc: Value =
            serde_json::from_slice(&std::fs::read(state.join("cron/jobs.json")).unwrap()).unwrap();
        let jobs: Vec<&str> = doc["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|j| j["id"].as_str().unwrap())
            .collect();
        assert_eq!(jobs, ["o1"], "only ops's job stays in the native cron file");

        let store = Connection::open(state.join("state/openclaw.sqlite")).unwrap();
        let rows: Vec<String> = {
            let mut query = store
                .prepare("SELECT job_id FROM cron_jobs ORDER BY job_id")
                .unwrap();
            let rows = query.query_map([], |row| row.get::<_, String>(0)).unwrap();
            rows.collect::<Result<_, _>>().unwrap()
        };
        drop(store);
        assert_eq!(rows, ["o1"], "only ops's job stays in the store");

        assert_eq!(
            read(&state)["cron"]["enabled"],
            true,
            "its own cron is turned back on for the move out"
        );
    }

    /// A jobs file Link can't read doesn't stop a home from settling: it's
    /// left as it is, for the export to name not carried.
    #[test]
    fn an_unreadable_jobs_file_doesnt_stop_settling() {
        let home = link_test_kit::TempDir::new("openclaw-roster-badjobs");
        let state = home.join(".openclaw");
        database(&state, "work", "work");
        std::fs::create_dir_all(state.join("cron")).unwrap();
        std::fs::write(state.join("cron/jobs.json"), b"{ not valid json").unwrap();
        write(&state, &json!({"agents": {"entries": {"work": {}}}}));
        settle(&home).unwrap();
        assert_eq!(
            std::fs::read(state.join("cron/jobs.json")).unwrap(),
            b"{ not valid json"
        );
    }

    /// A workspace in the home but not at OpenClaw's usual place moves
    /// there; one outside it, or a skills folder outside it, didn't come,
    /// and is named.
    #[test]
    fn a_workspace_moves_where_link_keeps_it_and_what_stayed_out_is_named() {
        let home = link_test_kit::TempDir::new("openclaw-roster-workspace");
        let state = home.join(".openclaw");
        database(&state, "main", "work");
        std::fs::create_dir_all(state.join("ws/work")).unwrap();
        std::fs::write(state.join("ws/work/MEMORY.md"), "- tea\n").unwrap();
        write(
            &state,
            &json!({"agents": {"entries": {
                "main": {"agentDir": state.join("agents/main/agent")},
                "work": {"agentDir": state.join("agents/main/agent"),
                    "workspace": state.join("ws/work")},
            }, "defaults": {}},
            "skills": {"load": {"extraDirs": ["/elsewhere/skills", state.join("mine")]}}}),
        );
        assert_eq!(settle(&home).unwrap(), [PathBuf::from("/elsewhere/skills")]);
        assert_eq!(
            std::fs::read_to_string(state.join("workspace/MEMORY.md")).unwrap(),
            "- tea\n"
        );

        let home = link_test_kit::TempDir::new("openclaw-roster-outside");
        let state = home.join(".openclaw");
        write(
            &state,
            &json!({"agents": {"defaults": {"workspace": "/elsewhere/notes"}}}),
        );
        assert_eq!(settle(&home).unwrap(), [PathBuf::from("/elsewhere/notes")]);
        assert_eq!(
            read(&state)["agents"]["defaults"]["workspace"],
            json!(state.join("workspace"))
        );
    }

    /// An older install's agents keep no database: the copy's two agents
    /// sharing `main`'s folder are `main` and itself.
    #[test]
    fn an_agent_with_no_database_is_known_by_the_folder_it_shares() {
        let home = link_test_kit::TempDir::new("openclaw-roster-older");
        let state = home.join(".openclaw");
        let shared = state.join("agents/main/agent");
        std::fs::create_dir_all(&shared).unwrap();
        write(
            &state,
            &json!({"agents": {"list": [
                {"id": "main", "agentDir": shared}, {"id": "ops", "agentDir": shared},
                {"id": "other", "agentDir": state.join("agents/other/agent")}]}}),
        );
        settle(&home).unwrap();
        assert_eq!(
            read(&state)["agents"]["list"],
            json!([{"id": "ops", "agentDir": state.join("agents/ops/agent")}])
        );
        assert!(state.join("agents/ops/agent").is_dir());
    }

    /// A secret Link took leaves its store entry empty: a setting naming
    /// it goes, but a channel's, which is off under Link and set again on
    /// the way out.
    #[test]
    fn a_setting_naming_a_secret_link_took_goes() {
        let home = link_test_kit::TempDir::new("openclaw-roster-refs");
        let state = home.join(".openclaw");
        std::fs::create_dir_all(state.join("state")).unwrap();
        let db = Connection::open(state.join("state/openclaw.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE secret_store_entries (name TEXT, value TEXT, kind TEXT,
               deleted_at_ms INTEGER);
             INSERT INTO secret_store_entries VALUES ('TAKEN', '', 'secret', NULL);
             INSERT INTO secret_store_entries VALUES ('KEPT', 'value', 'secret', NULL);",
        )
        .unwrap();
        drop(db);
        let reference = |id: &str| json!({"source": "store", "provider": "default", "id": id});
        write(
            &state,
            &json!({"tools": {"web": {"search": {"apiKey": reference("TAKEN"), "on": true}}},
                "talk": {"apiKey": reference("KEPT")},
                "channels": {"telegram": {"botToken": reference("TAKEN")}}}),
        );
        settle(&home).unwrap();
        let config = read(&state);
        assert_eq!(config["tools"]["web"]["search"], json!({"on": true}));
        assert_eq!(config["talk"]["apiKey"], reference("KEPT"));
        assert_eq!(
            config["channels"]["telegram"]["botToken"],
            reference("TAKEN")
        );
    }

    /// The plan names each folder outside the install before anything is
    /// copied; what's in it comes.
    #[test]
    fn folders_outside_the_install_are_named_beforehand() {
        let home = link_test_kit::TempDir::new("openclaw-left");
        let state = home.join(".openclaw");
        std::fs::create_dir_all(&state).unwrap();
        let config = json!({
            "agents": {"defaults": {"workspace": state.join("workspace")},
                       "entries": {"work": {"workspace": "/elsewhere/work"}}},
            "skills": {"load": {"extraDirs": ["/elsewhere/skills", state.join("mine")]}}});
        std::fs::write(state.join("openclaw.json"), config.to_string()).unwrap();
        assert_eq!(left(&state), ["/elsewhere/work", "/elsewhere/skills"]);
    }
}
