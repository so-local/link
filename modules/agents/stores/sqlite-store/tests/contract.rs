//! `lnk-sqlite-store` run as its callers run it: the store's contract, and
//! its file.

link_test_kit::program!(unit);

use link_secretive::Duplicate;
use link_store_contract::store::{Agent, Driver, Job, Place, Store as _};
use link_test_kit::TempDir;

/// The driver's file, in the folder it's given.
const FILE: &str = "events.sqlite";

/// The driver keeps the store's contract, run as its callers run it.
#[test]
fn it_keeps_the_contract() {
    let dir = TempDir::new("contract");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    let agent = Agent {
        id: "a-1".into(),
        owner: "me@box".into(),
    };
    link_store_contract::store::check(&driver, &agent);
    link_store_contract::store::check_jobs(&driver, &agent);
    link_store_contract::store::check_files(&driver, &agent);
    link_store_contract::store::check_narrowing(&driver, &agent);
    // Only the user's.
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(dir.join(FILE))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// A file that isn't there is read as holding nothing, and isn't
/// made by a read; a link in its place is refused.
#[test]
fn a_read_makes_nothing_and_follows_no_link() {
    let root = TempDir::new("contract-reads");
    // Not made yet: a read makes none.
    let dir = root.join("store");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    let agent = Agent::default();
    assert!(driver.read(&agent, "t", 1).unwrap().is_empty());
    assert!(driver.threads(&agent).unwrap().is_empty());
    assert!(!dir.exists());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("elsewhere"), "").unwrap();
    std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join(FILE)).unwrap();
    assert!(driver.read(&agent, "t", 1).is_err());
    let event = serde_json::json!({"seq": 1, "role": "user", "text": "hi"});
    assert!(driver.append(&agent, "t", &event).is_err());
    assert_eq!(std::fs::read(dir.join("elsewhere")).unwrap(), b"");
}

/// Behind the store bridge, as a harness in its sandbox calls it: the
/// same contract, through calls proved as the agent; another agent's
/// conversations, or a call naming another agent, refused.
#[test]
fn it_keeps_the_contract_behind_the_store_bridge() {
    let dir = TempDir::new("contract-bridged");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir.join("chats"));
    let bridged = link_store_contract::testing::store_bridge(&dir, "a-1", driver);
    let agent = Agent {
        id: "a-1".into(),
        owner: "me@box".into(),
    };
    link_store_contract::store::check(&bridged, &agent);
    link_store_contract::store::check_jobs(&bridged, &agent);
    link_store_contract::store::check_files(&bridged, &agent);
    link_store_contract::store::check_narrowing(&bridged, &agent);
    assert!(dir.join("chats").join(FILE).exists());
    let theirs = Agent {
        id: "b-2".into(),
        ..agent.clone()
    };
    let refused = bridged.read(&theirs, "telegram:42", 1).unwrap_err();
    assert!(format!("{refused:#}").contains("refused"), "{refused:#}");
    let posing = link_store_contract::store::Bridged {
        binding: link_sandbox_binding::Binding {
            identity: link_sandbox_binding::Identity {
                agent: "b-2".into(),
                ..bridged.binding.identity.clone()
            },
            ..bridged.binding.duplicate()
        },
        ..bridged.duplicate()
    };
    // Named another agent bound here, proved with this one's key.
    link_sandbox_binding::Keyring::at(&dir.join("keys"))
        .bind(
            &posing.binding.identity,
            &link_secretive::Secret::from("1".repeat(32)),
        )
        .unwrap();
    let refused = posing.read(&theirs, "telegram:42", 1).unwrap_err();
    assert!(
        format!("{refused:#}").contains("proof isn't agent b-2's"),
        "{refused:#}"
    );
}

/// Its contract says it keeps jobs; a file written before it kept them
/// holds none, and takes them at the first write, its conversations
/// kept.
#[test]
fn a_file_from_before_jobs_takes_them() {
    let dir = TempDir::new("contract-jobs-later");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    assert!(driver.contract().unwrap().jobs);
    let agent = Agent::default();
    let event = serde_json::json!({"seq": 1, "role": "user", "text": "hi"});
    driver.append(&agent, "t", &event).unwrap();
    // As one written before jobs: their tables gone.
    rusqlite::Connection::open(dir.join(FILE))
        .unwrap()
        .execute_batch("DROP TABLE jobs; DROP TABLE job_days;")
        .unwrap();
    assert!(driver.job_list(&agent, Place::Waiting).unwrap().is_empty());
    assert_eq!(driver.job_next(&agent).unwrap(), None);
    assert_eq!(driver.job_day(&agent).unwrap(), (0, 0));
    assert!(
        !driver
            .job_shift(&agent, "j", Place::Waiting, Place::Firing)
            .unwrap()
    );
    let job = Job {
        id: "j".into(),
        spec: serde_json::json!({"text": "later"}),
        due: 5,
    };
    driver.job_put(&agent, Place::Waiting, &job).unwrap();
    assert_eq!(driver.job_next(&agent).unwrap(), Some(5));
    assert_eq!(driver.read(&agent, "t", 1).unwrap(), [event]);
}

/// Run outside the sandbox, in a folder the sandbox writes, `lnk-sqlite-store`
/// never writes through a link planted where SQLite keeps its journal:
/// the write is refused, and what the link points at is as it was.
#[test]
fn a_journal_planted_as_a_link_is_never_written_through() {
    let dir = TempDir::new("sqlite-journal-link");
    let agent = Agent {
        id: "aaaaaaaaaaaa".into(),
        owner: "me@box".into(),
    };
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    let event = serde_json::json!({"seq": 1, "role": "user", "text": "hi"});
    driver.append(&agent, "t", &event).unwrap();
    let theirs = dir.join("theirs");
    std::fs::write(&theirs, "theirs\n").unwrap();
    std::os::unix::fs::symlink(&theirs, dir.join("events.sqlite-journal")).unwrap();
    let event = serde_json::json!({"seq": 2, "role": "user", "text": "again"});
    assert!(driver.append(&agent, "t", &event).is_err());
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "theirs\n");
}

/// A crash in the middle of a write leaves the file and the journal that
/// undoes it. Every read answers with what was kept before that write,
/// and a removal works, whichever comes first.
#[test]
fn a_store_left_by_a_crash_is_read_as_it_was_before_the_write() {
    let root = TempDir::new("contract-crashed");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let agent = Agent {
        id: "a-1".into(),
        owner: "me@box".into(),
    };
    let whole = root.join("whole");
    let driver = Driver::at("sqlite", program.clone(), &whole);
    for seq in 1..=40 {
        let event = serde_json::json!({"seq": seq, "role": "user", "text": "k".repeat(2000)});
        driver.append(&agent, "t", &event).unwrap();
    }
    driver
        .job_put(
            &agent,
            Place::Waiting,
            &Job {
                id: "j1".into(),
                spec: serde_json::json!({"text": "hi"}),
                due: 5,
            },
        )
        .unwrap();
    // A writer partway: with one page of memory it has written some of
    // its change to the file, and its journal holds what was there.
    let mut writer = rusqlite::Connection::open(whole.join(FILE)).unwrap();
    writer.execute_batch("PRAGMA cache_size = 1").unwrap();
    let partway = writer.transaction().unwrap();
    partway
        .execute("UPDATE events SET event = replace(event, 'k', 'z')", [])
        .unwrap();
    type Reads = fn(&Driver, &Agent) -> bool;
    let reads: [(&str, Reads); 6] = [
        ("last", |d, a| d.last(a, "t").unwrap() == 40),
        ("read", |d, a| {
            let events = d.read(a, "t", 1).unwrap();
            events.len() == 40 && events.iter().all(|e| e["text"] == "k".repeat(2000))
        }),
        ("threads", |d, a| d.threads(a).unwrap().len() == 1),
        ("leases", |d, a| {
            d.leases(a, std::time::Duration::from_secs(60))
                .unwrap()
                .is_empty()
        }),
        ("job_next", |d, a| d.job_next(a).unwrap().is_some()),
        ("remove", |d, a| {
            d.remove(a, "t").unwrap();
            d.last(a, "t").unwrap() == 0
        }),
    ];
    for (name, reads) in reads {
        // What a crash here leaves on disk.
        let dir = root.join(name);
        std::fs::create_dir(&dir).unwrap();
        for file in [FILE, "events.sqlite-journal"] {
            std::fs::copy(whole.join(file), dir.join(file)).unwrap();
        }
        let driver = Driver::at("sqlite", program.clone(), &dir);
        assert!(reads(&driver, &agent), "{name}");
        assert!(!dir.join("events.sqlite-journal").exists(), "{name}");
    }
}

/// What a person deletes is gone from the file, not only from what's
/// listed: the file is archived and backed up as it is.
#[test]
fn a_removed_conversation_leaves_no_word_in_the_file() {
    let dir = TempDir::new("contract-removed");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    let agent = Agent::default();
    let marker = "a word nobody else writes";
    for seq in 1..=3 {
        let event = serde_json::json!({"seq": seq, "role": "user", "text": marker});
        driver.append(&agent, "t", &event).unwrap();
    }
    let holds = || {
        let file = std::fs::read(dir.join(FILE)).unwrap();
        file.windows(marker.len()).any(|w| w == marker.as_bytes())
    };
    assert!(holds());
    driver.remove(&agent, "t").unwrap();
    assert!(!holds());
}

/// What one agent keeps under two owners: `local`, its first, and the
/// account that owns it once its person signs in.
fn owners() -> (Agent, Agent) {
    let owned = |owner: &str| Agent {
        id: "c0d3r1a2b3c4".into(),
        owner: owner.into(),
    };
    (
        owned("me@box"),
        owned("acct-0123456789abcdef0123456789abcdef"),
    )
}

fn said(seq: u64, text: &str) -> serde_json::Value {
    serde_json::json!({"seq": seq, "role": "user", "text": text})
}

/// An agent is its ID, whoever owns it: all it kept before its owner
/// signed in is there after, read with nothing written, and added to.
#[test]
fn an_agents_things_stay_its_own_when_its_owner_changes() {
    let dir = TempDir::new("contract-owners");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    let (local, account) = owners();
    let other = Agent {
        id: "0th3ragent12".into(),
        ..local.clone()
    };
    driver
        .append(&local, "chat:one", &said(1, "before"))
        .unwrap();
    driver
        .append(&other, "chat:one", &said(1, "another's"))
        .unwrap();
    let job = Job {
        id: "aaaaaaaaaaa1".into(),
        spec: serde_json::json!({"text": "Post it"}),
        due: 100,
    };
    driver.job_put(&local, Place::Waiting, &job).unwrap();
    let first = driver
        .file_write(&local, "memory/notes.md", b"tea", 0)
        .unwrap();

    let before = std::fs::read(dir.join(FILE)).unwrap();
    assert_eq!(driver.read(&account, "chat:one", 1).unwrap().len(), 1);
    assert_eq!(driver.threads(&account).unwrap().len(), 1);
    assert_eq!(driver.job_list(&account, Place::Waiting).unwrap().len(), 1);
    let (notes, version) = driver
        .file_read(&account, "memory/notes.md")
        .unwrap()
        .unwrap();
    assert_eq!(notes, b"tea");
    assert_eq!(first, link_store_contract::store::Written::Version(version));
    assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);

    driver
        .append(&account, "chat:one", &said(2, "after"))
        .unwrap();
    for whose in [&account, &local] {
        assert_eq!(driver.read(whose, "chat:one", 1).unwrap().len(), 2);
    }
    assert_eq!(driver.read(&other, "chat:one", 1).unwrap().len(), 1);
}

/// A copy in `to` of `driver`'s file as a writer killed midway leaves it:
/// part of its write in the file, and what was there in the journal.
fn killed_midway(from: &std::path::Path, to: &std::path::Path) {
    let db = rusqlite::Connection::open(from.join(FILE)).unwrap();
    // Too little kept in memory for its write, so some of it is on disk.
    db.execute_batch("PRAGMA cache_size = 1; BEGIN IMMEDIATE;")
        .unwrap();
    db.execute("UPDATE events SET event = event || ' '", [])
        .unwrap();
    std::fs::create_dir_all(to).unwrap();
    for file in ["", "-journal"].map(|beside| format!("{FILE}{beside}")) {
        std::fs::copy(from.join(&file), to.join(&file)).unwrap();
    }
    let whole = |dir: &std::path::Path| std::fs::read(dir.join(FILE)).unwrap();
    db.execute_batch("ROLLBACK").unwrap();
    assert_ne!(whole(from), whole(to), "nothing of the write was on disk");
}

/// A writer killed midway leaves its file to be put back as it was: the
/// next call does it, a read or a write, and nothing kept is lost.
#[test]
fn a_file_a_killed_writer_left_is_read_and_written() {
    let dir = TempDir::new("contract-killed");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let agent = Agent::default();
    let text = "x".repeat(2000);
    let driver = Driver::at("sqlite", program.clone(), &dir.join("whole"));
    for seq in 1..=60 {
        driver
            .append(&agent, "chat:one", &said(seq, &text))
            .unwrap();
    }
    for first in ["read", "write"] {
        let left = dir.join(first);
        killed_midway(&dir.join("whole"), &left);
        let driver = Driver::at("sqlite", program.clone(), &left);
        if first == "write" {
            driver.append(&agent, "chat:one", &said(61, "on")).unwrap();
        }
        let kept = driver.read(&agent, "chat:one", 1).unwrap();
        assert_eq!(kept.len(), if first == "write" { 61 } else { 60 });
        assert_eq!(kept[59], said(60, &text));
    }
}

/// A file of another shape is refused, read or written, naming it, and is
/// left as it is.
#[test]
fn a_file_of_another_shape_is_refused() {
    let dir = TempDir::new("contract-shape");
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_lnk-sqlite-store"));
    let driver = Driver::at("sqlite", program, &dir);
    let agent = Agent::default();
    for shape in [
        "CREATE TABLE events (owner TEXT, agent TEXT, thread TEXT, seq INTEGER, event TEXT)",
        "CREATE TABLE events (agent TEXT, thread TEXT, seq INTEGER, event TEXT); \
         PRAGMA user_version = 2",
    ] {
        if dir.join(FILE).exists() {
            std::fs::remove_file(dir.join(FILE)).unwrap();
        }
        rusqlite::Connection::open(dir.join(FILE))
            .unwrap()
            .execute_batch(shape)
            .unwrap();
        let before = std::fs::read(dir.join(FILE)).unwrap();
        for refused in [
            driver.read(&agent, "t", 1).map(drop),
            driver.file_read(&agent, "memory/notes.md").map(drop),
            driver.append(&agent, "t", &said(1, "hi")).map(drop),
        ] {
            let refused = format!("{:#}", refused.unwrap_err());
            assert!(refused.contains("another release of Link"), "{refused}");
        }
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), before);
    }
}
