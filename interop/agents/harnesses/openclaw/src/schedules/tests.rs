use super::*;
use link_harness_contract::asp::schedules::{
    DestinationOwner, DestinationThread, WhenCron, WhenEvery,
};
use link_test_kit::TempDir;
use serde_json::json;

fn put(root: &Path, value: &Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value).unwrap();
    std::fs::create_dir_all(root.join("cron")).unwrap();
    std::fs::write(root.join(JOBS), &bytes).unwrap();
    bytes
}

#[test]
fn malformed_native_state_is_an_error_and_never_cleared() {
    let root = TempDir::new("native-malformed");
    std::fs::create_dir_all(root.join("cron")).unwrap();
    std::fs::write(root.join(JOBS), b"{broken").unwrap();
    assert!(export_root(&root, None).is_err());
    assert_eq!(std::fs::read(root.join(JOBS)).unwrap(), b"{broken");
}

#[test]
fn clearing_checks_the_export_revision_and_keeps_a_retryable_archive() {
    let root = TempDir::new("native-handoff");
    let initial = native(vec![job()]);
    let bytes = put(&root, &initial);
    let exported = export_root(&root, None).unwrap();
    let revision = exported.source_revision.unwrap();
    let changed = native(vec![job(), unsupported()]);
    let changed_bytes = put(&root, &changed);
    assert!(clear_root(&root, &revision).is_err());
    assert_eq!(std::fs::read(root.join(JOBS)).unwrap(), changed_bytes);
    put(&root, &initial);
    clear_root(&root, &revision).unwrap();
    clear_root(&root, &revision).unwrap();
    assert_eq!(
        std::fs::read(root.join(ARCHIVE).join(format!("{revision}.json"))).unwrap(),
        bytes
    );
    assert!(export_root(&root, None).unwrap().carried.is_empty());
}

#[test]
fn unsupported_jobs_are_named_with_a_reason_and_other_jobs_survive() {
    let root = TempDir::new("native-omissions");
    prepare(&root);
    put(&root, &native(vec![job(), unsupported()]));
    let exported = export_root(&root, None).unwrap();
    assert_eq!(exported.carried.len(), 1);
    assert_eq!(exported.not_carried.len(), 1);
    assert_eq!(exported.not_carried[0].job, "unsupported");
    assert!(!exported.not_carried[0].reason.is_empty());
    let mut invalid = job();
    invalid["schedule"] = json!({"kind":"cron", "expr":"90 25 * * *", "tz":"Europe/Lisbon"});
    put(&root, &native(vec![invalid]));
    let exported = export_root(&root, None).unwrap();
    assert_eq!(exported.not_carried.len(), 1);
    assert!(exported.carried.is_empty());
}

/// Every agent of an install shares its jobs file: each agent's export
/// holds its own jobs alone, a job naming no agent the install's own.
#[test]
fn each_agent_exports_its_own_jobs_alone() {
    let root = TempDir::new("native-agents");
    let mut ops = job();
    ops["id"] = "ops-weekly".into();
    ops["agentId"] = "ops".into();
    let mut unnamed = job();
    unnamed["id"] = "unnamed".into();
    unnamed.as_object_mut().unwrap().remove("agentId");
    put(&root, &native(vec![job(), ops, unnamed]));
    let ids = |agent| {
        let exported = export_root(&root, agent).unwrap();
        assert!(
            exported.not_carried.is_empty(),
            "{:?}",
            exported.not_carried
        );
        exported
            .carried
            .iter()
            .map(|s| s.origin.as_ref().unwrap().job.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(None), ["inv-monthly", "unnamed"]);
    assert_eq!(ids(Some("main")), ["inv-monthly", "unnamed"]);
    assert_eq!(ids(Some("ops")), ["ops-weekly"]);
}

/// A home brought in as one agent of several exports that agent's own
/// jobs, not the install's `main`: the shared jobs file holds both, and
/// the home's database says whose home it is.
#[test]
fn export_reads_the_homes_own_agent() {
    let home = TempDir::new("native-own-agent");
    let state = home.join(".openclaw");
    let dir = state.join("agents/ops/agent");
    std::fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("openclaw-agent.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE schema_meta (meta_key TEXT PRIMARY KEY, role TEXT, agent_id TEXT);",
    )
    .unwrap();
    db.execute(
        "INSERT INTO schema_meta VALUES ('primary', 'agent', 'ops')",
        [],
    )
    .unwrap();
    drop(db);
    let mut ops = job();
    ops["id"] = "ops-weekly".into();
    ops["agentId"] = "ops".into();
    put(&state, &native(vec![job(), ops]));
    let exported = export(&home).unwrap();
    let ids: Vec<_> = exported
        .carried
        .iter()
        .map(|s| s.origin.as_ref().unwrap().job.clone())
        .collect();
    assert_eq!(ids, ["ops-weekly"]);
}

#[test]
fn duplicate_source_identity_is_refused_instead_of_double_firing() {
    let root = TempDir::new("native-duplicate");
    prepare(&root);
    put(&root, &native(vec![job(), job()]));
    assert!(export_root(&root, None).is_err());
}
// Persisted cron shape at the adapter's pinned OpenClaw revision.
fn job() -> Value {
    json!({"id":"inv-monthly", "name":"Draft invoices", "agentId":"main", "enabled":true,
        "createdAtMs":1780000000000_u64, "sessionTarget":"isolated", "wakeMode":"now",
        "schedule":{"kind":"cron", "expr":"0 9 1 * *", "tz":"Europe/Lisbon"},
        "payload":{"kind":"agentTurn", "message":"Draft this month's invoices."},
        "delivery":{"mode":"announce", "channel":"telegram"}})
}
fn native(jobs: Vec<Value>) -> Value {
    json!({"version":1,"jobs":jobs})
}
fn prepare(_root: &Path) {}
fn unsupported() -> Value {
    let mut job = job();
    job["id"] = "unsupported".into();
    job["payload"] = json!({"kind":"command", "command":"backup"});
    job
}

#[test]
fn pinned_cron_interval_phase_owner_and_topic_routes_are_preserved() {
    let root = TempDir::new("openclaw-schedules");
    let mut every = job();
    every["id"] = "inbox-am".into();
    every["name"] = "Morning inbox".into();
    every["schedule"] = json!({"kind":"every", "everyMs":600000, "anchorMs":1780000017000_u64});
    every["delivery"] = json!({"mode":"announce", "channel":"telegram", "to":"-42", "threadId":7});
    put(&root, &native(vec![job(), every]));
    let exported = export_root(&root, None).unwrap();
    assert!(exported.not_carried.is_empty(), "{exported:?}");
    assert_eq!(exported.carried[0].name, "Draft invoices");
    assert_eq!(
        exported.carried[0].to,
        Destination::Owner(DestinationOwner {
            connection: Some("telegram".into())
        })
    );
    assert_eq!(
        exported.carried[0].when,
        When::Cron(WhenCron {
            cron: "0 9 1 * *".into(),
            zone: "Europe/Lisbon".into()
        })
    );
    assert_eq!(
        exported.carried[1].when,
        When::Every(WhenEvery {
            seconds: 600,
            anchor: 1780000017
        })
    );
    assert_eq!(
        exported.carried[1].to,
        Destination::Thread(DestinationThread {
            thread: "telegram:-42.7".into()
        })
    );
    assert_eq!(export_root(&root, None).unwrap(), exported);
}

/// The store a real OpenClaw 2026.12.3 keeps its jobs in, its columns
/// that are read, holding the rows such an install wrote.
fn store(root: &Path) {
    let rows: Value = serde_json::from_str(include_str!("real-rows-2026.12.3.json")).unwrap();
    std::fs::create_dir_all(root.join("state")).unwrap();
    let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE cron_jobs (store_key TEXT NOT NULL, job_id TEXT NOT NULL, agent_id TEXT,
           enabled INTEGER NOT NULL, job_json TEXT NOT NULL,
           state_json TEXT NOT NULL DEFAULT '{}', sort_order INTEGER NOT NULL DEFAULT 0,
           updated_at INTEGER NOT NULL, PRIMARY KEY (store_key, job_id));
         CREATE TABLE cron_job_scratch (store_key TEXT NOT NULL, job_id TEXT NOT NULL,
           content TEXT, PRIMARY KEY (store_key, job_id));",
    )
    .unwrap();
    for (order, row) in rows.as_array().unwrap().iter().enumerate() {
        db.execute(
            "INSERT INTO cron_jobs VALUES ('/h/cron/jobs.json', ?1, ?2, ?3, ?4, ?5, ?6, 0)",
            rusqlite::params![
                row["job_json"]["id"].as_str().unwrap(),
                row["agent_id"].as_str(),
                row["enabled"].as_i64().unwrap(),
                row["job_json"].to_string(),
                row["state_json"].to_string(),
                order as i64,
            ],
        )
        .unwrap();
    }
}

#[test]
fn jobs_kept_in_the_sqlite_store_are_all_carried_or_named() {
    let root = TempDir::new("native-sqlite");
    store(&root);
    let exported = export_in(&root, None, Some("Europe/Lisbon")).unwrap();
    let mut carried: Vec<_> = exported.carried.iter().map(|s| s.name.clone()).collect();
    carried.sort();
    assert_eq!(carried, ["hourly", "morning", "once", "plain", "topic"]);
    // OpenClaw's own dreaming job isn't the person's: neither carried
    // nor named as a loss. The rest all come.
    assert!(
        exported.not_carried.is_empty(),
        "{:?}",
        exported.not_carried
    );
    let named = |name: &str| exported.carried.iter().find(|s| s.name == name).unwrap();
    let owner = Destination::Owner(DestinationOwner { connection: None });
    assert_eq!(named("hourly").to, owner);
    assert_eq!(named("once").to, owner);
    assert_eq!(named("plain").to, owner);
    assert!(!named("plain").enabled);
    assert_eq!(
        named("plain").when,
        When::Cron(WhenCron {
            cron: "30 7 * * 1".into(),
            zone: "Europe/Lisbon".into()
        })
    );
}

/// With no name for the machine's zone, a job naming none says why it
/// stays, and the rest come.
#[test]
fn a_job_with_no_zone_on_a_machine_with_none_is_named() {
    let root = TempDir::new("native-no-zone");
    store(&root);
    let exported = export_in(&root, None, None).unwrap();
    assert_eq!(exported.not_carried.len(), 1);
    assert_eq!(exported.not_carried[0].name, "plain");
}

#[test]
fn clearing_the_sqlite_store_leaves_no_job_to_run_and_keeps_an_archive() {
    let root = TempDir::new("native-sqlite-clear");
    store(&root);
    let revision = export_root(&root, None).unwrap().source_revision.unwrap();
    clear_root(&root, &revision).unwrap();
    clear_root(&root, &revision).unwrap();
    let after = export_root(&root, None).unwrap();
    assert!(after.carried.is_empty() && after.not_carried.is_empty());
    let kept = root.join(ARCHIVE).join(format!("{revision}.sqlite"));
    let kept = rusqlite::Connection::open(kept).unwrap();
    let morning: String = kept
        .query_row(
            "SELECT job_json FROM cron_jobs WHERE sort_order = 2",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(morning.contains("Say good morning"), "{morning}");
}

#[test]
fn a_store_changed_after_export_is_never_cleared() {
    let root = TempDir::new("native-sqlite-changed");
    store(&root);
    let revision = export_root(&root, None).unwrap().source_revision.unwrap();
    let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
    db.execute("UPDATE cron_jobs SET enabled = 0", []).unwrap();
    assert!(clear_root(&root, &revision).is_err());
    let left: i64 = db
        .query_row("SELECT count(*) FROM cron_jobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 6);
}

/// A job in `cron/jobs.json` that the store doesn't hold yet, as before
/// OpenClaw has imported it, is carried beside the store's.
#[test]
fn a_jobs_file_not_yet_imported_is_read_beside_the_store() {
    let root = TempDir::new("native-both");
    prepare(&root);
    store(&root);
    put(&root, &native(vec![job()]));
    assert_eq!(
        export_in(&root, None, Some("UTC")).unwrap().carried.len(),
        6
    );
}

#[test]
fn a_clear_stopped_before_the_jobs_file_finishes_on_retry() {
    let root = TempDir::new("native-both-retry");
    store(&root);
    let bytes = put(&root, &native(vec![job()]));
    let revision = export_root(&root, None).unwrap().source_revision.unwrap();
    clear_root(&root, &revision).unwrap();
    // As a stop left it: the store emptied, the file not yet.
    std::fs::write(root.join(JOBS), bytes).unwrap();
    clear_root(&root, &revision).unwrap();
    assert!(export_root(&root, None).unwrap().carried.is_empty());
}

/// An interval as OpenClaw writes it, anchored mid-second, is carried.
#[test]
fn an_interval_anchored_between_seconds_keeps_its_phase() {
    let root = TempDir::new("native-interval-anchor");
    let mut every = job();
    every["schedule"] =
        json!({"kind": "every", "everyMs": 7_200_000, "anchorMs": 1_797_994_362_502_u64});
    put(&root, &native(vec![every]));
    let exported = export_root(&root, None).unwrap();
    assert_eq!(
        exported.carried[0].when,
        When::Every(WhenEvery {
            seconds: 7200,
            anchor: 1_797_994_362
        })
    );
}

/// The disabled check OpenClaw makes by itself in a fresh install is its
/// own, never one of the person's left behind; enabled, it's theirs.
#[test]
fn the_check_openclaw_made_and_left_off_is_its_own() {
    for enabled in [false, true] {
        let root = TempDir::new("native-provisioned");
        std::fs::create_dir_all(root.join("state")).unwrap();
        let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE cron_jobs (store_key TEXT, job_id TEXT, agent_id TEXT,
               enabled INTEGER, sort_order INTEGER, updated_at INTEGER,
               job_json TEXT, state_json TEXT);
             CREATE TABLE config_machine_state (state_key TEXT PRIMARY KEY, value_json TEXT);
             INSERT INTO config_machine_state VALUES ('automation-default:/j:main',
               '{\"jobId\":\"check\",\"phase\":\"complete\"}');",
        )
        .unwrap();
        let job = json!({"id": "check", "agentId": "main", "name": "Proactive check (main)",
            "schedule": {"kind": "every", "everyMs": 1800000}, "sessionKey": "agent:main:main",
            "wakeMode": "now", "payload": {"kind": "agentTurn", "message": "Review"}});
        db.execute(
            "INSERT INTO cron_jobs VALUES ('s', 'check', 'main', ?1, 0, 0, ?2, '{}')",
            rusqlite::params![enabled, job.to_string()],
        )
        .unwrap();
        drop(db);
        let exported = export_root(&root, None).unwrap();
        assert!(exported.carried.is_empty());
        assert_eq!(exported.not_carried.len(), usize::from(enabled));
    }
}

/// A state database its gateway left open, its log and shared memory
/// beside it, is read without a byte of the install changing.
#[test]
fn an_export_leaves_the_install_byte_for_byte() {
    let live = TempDir::new("native-wal-live");
    let install = TempDir::new("native-wal-install");
    std::fs::create_dir_all(live.join("state")).unwrap();
    std::fs::create_dir_all(install.join("state")).unwrap();
    let db = rusqlite::Connection::open(live.join("state/openclaw.sqlite")).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE cron_jobs (store_key TEXT, job_id TEXT, agent_id TEXT, enabled INTEGER,
             sort_order INTEGER, updated_at INTEGER, job_json TEXT, state_json TEXT);
         CREATE TABLE config_machine_state (state_key TEXT, value_json TEXT);",
    )
    .unwrap();
    let files = [
        "openclaw.sqlite",
        "openclaw.sqlite-wal",
        "openclaw.sqlite-shm",
    ];
    for name in files {
        std::fs::copy(
            live.join("state").join(name),
            install.join("state").join(name),
        )
        .unwrap();
    }
    let bytes = || files.map(|name| std::fs::read(install.join("state").join(name)).unwrap());
    let before = bytes();
    export_root(&install, None).unwrap();
    assert_eq!(bytes(), before);
}

/// Settling a brought-in copy whose cron folder is a link out to the
/// person's own install never writes through the link: the original keeps
/// every agent's jobs, whatever the copy is settled to.
#[test]
fn settling_never_writes_through_a_linked_cron_folder() {
    let original = TempDir::new("openclaw-cron-original");
    let copy = TempDir::new("openclaw-cron-copy");
    std::fs::create_dir_all(original.join("cron")).unwrap();
    let mut main = job();
    main["id"] = "m".into();
    main["agentId"] = "main".into();
    let mut work = job();
    work["id"] = "w".into();
    work["agentId"] = "work".into();
    let bytes = serde_json::to_vec(&native(vec![main, work])).unwrap();
    std::fs::write(original.join(JOBS), &bytes).unwrap();
    // The copy of a dotfiles install keeps cron as a link out: migrate
    // brings in linked files, not linked folders.
    std::os::unix::fs::symlink(original.join("cron"), copy.join("cron")).unwrap();
    keep_only(&copy, "work").unwrap();
    assert_eq!(std::fs::read(original.join(JOBS)).unwrap(), bytes);
}

/// Settling the store keeps a job that is an agent's only by its JSON, its
/// column disagreeing, and drops it for another agent: it decides by what
/// the export reads — the JSON's agentId, else the column, else the
/// install's own — and drops by job_id, never the column alone.
#[test]
fn settling_the_store_decides_the_owner_as_the_export_does() {
    let root = TempDir::new("openclaw-store-owner");
    std::fs::create_dir_all(root.join("state")).unwrap();
    let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE cron_jobs (store_key TEXT, job_id TEXT, agent_id TEXT, enabled INTEGER,
           sort_order INTEGER, updated_at INTEGER, job_json TEXT, state_json TEXT);",
    )
    .unwrap();
    // work's job, its column null but its JSON naming work; and main's own,
    // its column naming main and its JSON none.
    let rows = [
        ("w", None::<&str>, json!({"id": "w", "agentId": "work"})),
        ("m", Some("main"), json!({"id": "m", "agentId": null})),
    ];
    for (id, column, json) in rows {
        db.execute(
            "INSERT INTO cron_jobs VALUES ('s', ?1, ?2, 1, 0, 0, ?3, '{}')",
            rusqlite::params![id, column, json.to_string()],
        )
        .unwrap();
    }
    drop(db);
    super::store::keep_only(&root, "work", "main").unwrap();
    let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
    let kept: Vec<String> = db
        .prepare("SELECT job_id FROM cron_jobs ORDER BY job_id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kept, ["w"]);
}

/// A store Link can't open doesn't stop settling, which a first start runs:
/// it's let off, like the jobs file, whether it's not a database or a link
/// Link won't follow.
#[test]
fn settling_lets_off_a_store_it_cant_open() {
    for broken in ["not a database", "link"] {
        let root = TempDir::new("openclaw-store-unopenable");
        std::fs::create_dir_all(root.join("state")).unwrap();
        let store = root.join("state/openclaw.sqlite");
        match broken {
            "link" => {
                let elsewhere = root.join("real.sqlite");
                let db = rusqlite::Connection::open(&elsewhere).unwrap();
                db.execute_batch("CREATE TABLE cron_jobs (job_id TEXT);")
                    .unwrap();
                drop(db);
                std::os::unix::fs::symlink(&elsewhere, &store).unwrap();
            }
            _ => std::fs::write(&store, b"not a database at all").unwrap(),
        }
        super::store::keep_only(&root, "work", "main").unwrap();
    }
}

/// A row Link can't read — its JSON unparseable, or no job_id to drop it
/// by — is kept and said, never a stop of the settle, as a store it can't
/// open is. A row that is another agent's and readable still goes.
#[test]
fn settling_keeps_a_row_it_cant_read() {
    let root = TempDir::new("openclaw-store-bad-row");
    std::fs::create_dir_all(root.join("state")).unwrap();
    let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE cron_jobs (agent_id TEXT, job_id TEXT, job_json TEXT);
         INSERT INTO cron_jobs VALUES
           ('work', 'w', '{\"id\":\"w\",\"agentId\":\"work\"}'),
           ('research', 'r', '{\"id\":\"r\",\"agentId\":\"research\"}'),
           ('work', 'b', 'not json at all'),
           ('main', NULL, '{\"id\":\"x\",\"agentId\":\"research\"}');",
    )
    .unwrap();
    drop(db);
    super::store::keep_only(&root, "work", "main").unwrap();
    let db = rusqlite::Connection::open(root.join("state/openclaw.sqlite")).unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM cron_jobs", [], |row| row.get(0))
        .unwrap();
    let others: i64 = db
        .query_row(
            "SELECT count(*) FROM cron_jobs WHERE job_id = 'r'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    // The agent's own and the two it couldn't read stay; the other's goes.
    assert_eq!((count, others), (3, 0));
}
