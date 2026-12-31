//! An agent that keeps its things in a database, carried by `lnk archive`.

use std::path::{Path, PathBuf};

use link_store_contract::store::Store as _;
use link_test_kit::env;

use super::*;

/// The store driver `sqlite` of the data in `chats`, as built beside `lnk`.
fn sqlite(chats: &Path) -> link_store_contract::store::Driver {
    let program = link_test_kit::programs().join("lnk-sqlite-store");
    link_store_contract::store::Driver::at("sqlite", program, chats)
}

/// The agent of [`ID`], as its owner here has it.
pub(super) fn owned() -> link_store_contract::store::Agent {
    link_store_contract::store::Agent {
        id: ID.into(),
        owner: link_agent_contract::identity::local_owner().unwrap(),
    }
}

/// Agent `name` with a chat, a scheduled message, a skill and its
/// instructions kept in one database, and a chat kept compact.
fn kept_in_a_database(home: &Path, bin: &Path, name: &str) {
    use link_store_contract::store::{Agent, Job, Place, Store as _};
    an_agent(home, name, "link");
    let settings = home.join("Link/Safe/Agents").join(name).join("agent.toml");
    let text = std::fs::read_to_string(&settings).unwrap();
    let storage = [
        "conversations",
        "schedule",
        "skills",
        "instructions",
        "memory",
    ]
    .map(|collection| format!("{collection} = \"sqlite\"\n"))
    .concat();
    std::fs::write(&settings, format!("{text}\n[behavior.storage]\n{storage}")).unwrap();
    link_test_kit::link_program(
        &link_test_kit::programs().join("lnk-sqlite-store"),
        &bin.join("lnk-sqlite-store"),
    )
    .unwrap();
    let chats = home.join(".lnk/data/agents").join(name).join("chats");
    std::fs::create_dir_all(chats.join("telegram-42")).unwrap();
    std::fs::write(chats.join("telegram-42/store.sqlite"), "").unwrap();
    let agent = Agent {
        id: ID.into(),
        owner: link_agent_contract::identity::local_owner().unwrap(),
    };
    let driver = sqlite(&chats);
    for event in [
        serde_json::json!({"seq": 1, "role": "user", "text": "Kept in rows", "at": ""}),
        serde_json::json!({"seq": 2, "role": "evidence", "text": "", "at": "",
            "evidence": proposed()}),
    ] {
        driver.append(&agent, "telegram:42", &event).unwrap();
    }
    let job = Job {
        id: "aaaaaaaaaaa1".into(),
        spec: serde_json::json!({"id": "aaaaaaaaaaa1", "kind": "schedule", "text": "Post it"}),
        due: 100,
    };
    driver.job_put(&agent, Place::Waiting, &job).unwrap();
    let skill = b"---\nname: rows\ndescription: Kept in rows\n---\n# Rows\n";
    driver
        .file_write(&agent, "skills/rows/SKILL.md", skill, 0)
        .unwrap();
    driver
        .file_write(&agent, "instructions/instruction.md", b"Be kind.", 0)
        .unwrap();
    driver
        .file_write(&agent, "memory/notes.md", b"Likes tea.", 0)
        .unwrap();
    let said = serde_json::json!({"seq": 1, "role": "user", "text": "Kept compact", "at": ""});
    let proposed = serde_json::json!({"seq": 2, "role": "evidence", "text": "", "at": "",
        "evidence": proposed()});
    let mut frames = link_store_contract::store::compact::named("slack:D1");
    let lines = format!("{said}\n{proposed}\n");
    frames.extend(link_store_contract::store::compact::encode(lines.as_bytes()).unwrap());
    std::fs::create_dir_all(chats.join("slack-D1")).unwrap();
    std::fs::write(chats.join("slack-D1/events.zst"), frames).unwrap();
}

/// What a store driver keeps goes in an archive as files, read through the
/// driver, never written, and the database itself stays: each is read
/// where the archive lands, in the new agent's own folder, and a scheduled message is in the archive, dropped and
/// counted by an import. So does a chat kept compact.
#[test]
fn what_a_database_keeps_goes_as_files() {
    let (here, here_lnk) = machine("archive-rows-here");
    let (there, there_lnk) = machine("archive-rows-there");
    kept_in_a_database(&here, &here.join("bin"), "coder");
    let database = here.join(".lnk/data/agents/coder/chats/events.sqlite");
    let before = std::fs::read(&database).unwrap();
    ok(&archive(
        &here,
        &here_lnk,
        &["export", "--select", "agent.coder"],
    ));
    assert_eq!(std::fs::read(&database).unwrap(), before);
    let file = here.join("Link/Archive/coder.tar.gz");
    let inside = unpacked(&file);
    assert!(!inside.contains("events.sqlite"));
    let at = inside
        .find(ID)
        .map(|at| &inside[at.saturating_sub(700)..at + 20]);
    assert_eq!(at, None);
    for held in ["Kept in rows", "Post it", "Be kind.", "Likes tea."] {
        assert!(inside.contains(held), "{held} isn't in the archive");
    }

    // Brought where that driver isn't installed: none is, and each file is
    // where the new agent reads it.
    let path = file.display().to_string();
    let imported = ok(&archive(&there, &there_lnk, &["import", &path]));
    assert!(imported.contains("1 message scheduled"), "{imported}");
    assert!(!imported.contains("didn't come"), "{imported}");
    assert!(imported.contains("--storage.skills"), "{imported}");
    let chats = there.join(".lnk/data/agents/coder/chats");
    for (folder, log, words) in [
        ("telegram-42", "events.jsonl", "Kept in rows"),
        ("slack-D1", "events.zst", "Kept compact"),
    ] {
        let kept = std::fs::read(chats.join(folder).join(log)).unwrap();
        let files = std::collections::BTreeMap::from([(log.to_string(), kept)]);
        let chat = link_store_contract::store::folder::Conversation::from_files(folder, &files);
        let events = chat.unwrap().expect("a chat").events;
        assert!(events[0].contains(words) && events.len() == 2, "{events:?}");
    }
    assert!(!chats.join("events.sqlite").exists());
    let own = there.join("Link/Agents/coder/agent");
    // Files the agent didn't read, since its database keeps its skills.
    assert!(!own.join("skills/review").exists());
    for (path, words) in [
        ("unread-from-file/skills/review/SKILL.md", "# Review"),
        ("instructions/instruction.md", "Be kind."),
        ("skills/rows/SKILL.md", "# Rows"),
        ("memory/notes.md", "Likes tea."),
    ] {
        let held = std::fs::read_to_string(own.join(path)).unwrap();
        assert!(held.contains(words), "{path}: {held}");
    }
    let settings =
        std::fs::read_to_string(there.join("Link/Safe/Agents/coder/agent.toml")).unwrap();
    for collection in ["skills", "instructions", "memory"] {
        assert!(
            settings.contains(&format!("{collection} = \"file\"")),
            "{settings}"
        );
    }
    assert!(
        settings.contains("conversations = \"sqlite\""),
        "{settings}"
    );
}

/// Deletes agent `coder` of `home`, keeping its files: what it says.
fn delete(home: &Path, lnk: &Path) -> String {
    let deleted = env::command(home.join("bin/lnk-agent"), home)
        .env("LNK_EXE", lnk)
        .args(["delete", "coder", "--yes"])
        .output()
        .unwrap();
    let said = ok(&deleted);
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Has agent `coder` of `home` keep what `change` makes of its settings.
fn settle(home: &Path, change: impl Fn(String) -> String) {
    let settings = home.join("Link/Safe/Agents/coder/agent.toml");
    let text = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(&settings, change(text)).unwrap();
}

/// Has agent `coder` of `home`, which [`kept_in_a_database`] made, keep its
/// skills and notes in files, with no connection, so it starts here.
fn keeps_files_now(home: &Path) {
    settle(home, |text| {
        let mut table: toml::Table = toml::from_str(&text).unwrap();
        table.remove("connections");
        let storage = table["behavior"]["storage"].as_table_mut().unwrap();
        for collection in ["skills", "memory"] {
            storage.insert(collection.into(), "file".into());
        }
        toml::to_string(&table).unwrap()
    });
}

/// What `lnk` says, on one line.
fn in_a_line(output: &std::process::Output) -> String {
    let text = ok(output);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Imports the archive at `file` on a machine of its own: the new agent's
/// own folder there.
fn brought(test: &str, file: &Path) -> (link_test_kit::TempDir, PathBuf) {
    let (there, lnk) = machine(test);
    ok(&archive(
        &there,
        &lnk,
        &["import", &file.display().to_string()],
    ));
    let own = there.join("Link/Agents/coder/agent");
    (there, own)
}

/// An agent that keeps its skills and notes in files, and whose database
/// still holds others, goes with both: the ones it uses in their places,
/// the others in a folder that says what they are, and it's said. So does
/// one a deletion archives.
#[test]
fn what_an_agent_no_longer_reads_goes_beside_what_it_uses() {
    let (home, lnk) = machine("archive-unread");
    kept_in_a_database(&home, &home.join("bin"), "coder");
    keeps_files_now(&home);
    // And this machine keeps skills and notes nowhere else now.
    std::fs::write(
        home.join(".lnk/safe/agents/policy.toml"),
        "schema = 1\n[storage]\nskills = [\"file\"]\nmemory = [\"file\"]\n",
    )
    .unwrap();
    let own = home.join("Link/Agents/coder/agent");
    std::fs::create_dir_all(own.join("memory")).unwrap();
    std::fs::write(own.join("memory/notes.md"), "Likes coffee.").unwrap();
    let exported = in_a_line(&archive(
        &home,
        &lnk,
        &["export", "--select", "agent.coder"],
    ));
    let deleted = delete(&home, &lnk);
    for said in [&exported, &deleted] {
        assert!(
            said.contains("coder's skills and memory in sqlite"),
            "{said}"
        );
        assert!(said.contains("unread-from-sqlite"), "{said}");
    }
    let mut archives: Vec<PathBuf> = std::fs::read_dir(home.join("Link/Archive"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    archives.sort();
    assert_eq!(archives.len(), 2, "{archives:?}: {deleted}");
    for (n, file) in archives.iter().enumerate() {
        let (_there, own) = brought(&format!("archive-unread-{n}"), file);
        for (path, words) in [
            ("memory/notes.md", "Likes coffee."),
            ("skills/review/SKILL.md", "# Review"),
            ("unread-from-sqlite/memory/notes.md", "Likes tea."),
            ("unread-from-sqlite/skills/rows/SKILL.md", "# Rows"),
        ] {
            let held = std::fs::read_to_string(own.join(path)).unwrap();
            assert!(held.contains(words), "{path}: {held}");
        }
        assert!(!own.join("skills/rows").exists());
    }
}

/// The database is in a folder the agent's own programs write, so a name
/// in it is no path until it's checked: a chat, a skill or a narrowing
/// named outside its folder stops an export, and nothing is written there.
#[test]
fn a_name_in_a_database_is_never_a_path_out_of_it() {
    let (home, lnk) = machine("archive-names");
    kept_in_a_database(&home, &home.join("bin"), "coder");
    let database = home.join(".lnk/data/agents/coder/chats/events.sqlite");
    let whole = std::fs::read(&database).unwrap();
    let out = home.join("out");
    let up = "../".repeat(24);
    let named = format!("{up}{}", out.strip_prefix("/").unwrap().display());
    for (table, column, name) in [
        ("events", "thread", named.clone()),
        ("events", "thread", out.display().to_string()),
        ("events", "thread", "..".into()),
        ("files", "path", format!("skills/{named}/SKILL.md")),
        ("tools", "thread", named.clone()),
        ("jobs", "id", named.clone()),
    ] {
        std::fs::write(&database, &whole).unwrap();
        let db = rusqlite::Connection::open(&database).unwrap();
        if table == "tools" {
            sqlite(database.parent().unwrap())
                .tools_narrow(&owned(), "telegram:42", &["web__search".into()])
                .unwrap();
        }
        let of = if table == "files" {
            " WHERE path LIKE 'skills/%'"
        } else {
            ""
        };
        db.execute(&format!("UPDATE {table} SET {column} = ?1{of}"), [&name])
            .unwrap();
        drop(db);
        let to = home.join("a.tar.gz").display().to_string();
        let output = archive(
            &home,
            &lnk,
            &["export", "--select", "agent.coder", "--to", &to],
        );
        assert!(!out.exists(), "{table} {name}: {}", said(&output));
        let refused = said_refused(&output);
        assert!(refused.contains("isn't"), "{table} {name}: {refused}");
    }
}

/// Files in its folder that an agent doesn't read, since its specification
/// keeps them somewhere else, are never put where the new one would read
/// them: not when that place holds none yet, not in a deletion, which
/// reads no bucket, and not for one too large for any store.
#[test]
fn files_left_in_its_folder_are_never_taken_for_the_ones_it_uses() {
    for place in ["sqlite", "bucket"] {
        let (home, lnk) = machine(&format!("archive-folder-{place}"));
        an_agent(&home, "coder", "link");
        settle(&home, |text| {
            format!("{text}\n[behavior.storage]\nskills = \"{place}\"\n")
        });
        let data = home.join(".lnk/data/agents/coder");
        std::fs::create_dir_all(&data).unwrap();
        let skill = home.join("Link/Agents/coder/agent/skills/review");
        std::fs::write(skill.join("large.bin"), vec![b'a'; 5 << 20]).unwrap();
        // An export would ask the bucket for what it keeps now.
        let said = match place {
            "sqlite" => in_a_line(&archive(
                &home,
                &lnk,
                &["export", "--select", "agent.coder"],
            )),
            _ => delete(&home, &lnk),
        };
        assert!(said.contains("coder's skills in file"), "{place}: {said}");
        if place == "sqlite" {
            assert_eq!(std::fs::read_dir(&data).unwrap().count(), 0);
        }
        let file = std::fs::read_dir(home.join("Link/Archive"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let (_there, own) = brought(&format!("archive-folder-{place}-there"), &file);
        assert!(!own.join("skills/review").exists(), "{place}");
        let left = own.join("unread-from-file/skills/review");
        assert!(left.join("SKILL.md").is_file(), "{place}");
        assert_eq!(left.join("large.bin").metadata().unwrap().len(), 5 << 20);
    }
}

/// Two chats a database keeps whose names make one folder both go, the one
/// a connection names in it and the other in one of its own.
#[test]
fn two_chats_of_one_folder_both_go() {
    let (home, lnk) = machine("archive-one-folder");
    kept_in_a_database(&home, &home.join("bin"), "coder");
    let store = sqlite(&home.join(".lnk/data/agents/coder/chats"));
    for (thread, text) in [
        ("telegram-42", "Said beside"),
        ("telegram-42-2", "Said third"),
    ] {
        let said = serde_json::json!({"schema": 1, "seq": 1, "role": "user", "text": text,
            "at": "2026-01-02T03:04:05Z"});
        store.append(&owned(), thread, &said).unwrap();
    }
    ok(&archive(
        &home,
        &lnk,
        &["export", "--select", "agent.coder"],
    ));
    let (there, _) = brought(
        "archive-one-folder-there",
        &home.join("Link/Archive/coder.tar.gz"),
    );
    let chats = there.join(".lnk/data/agents/coder/chats");
    for (folder, words) in [
        ("telegram-42", "Kept in rows"),
        ("telegram-42-2", "Said third"),
        ("telegram-42-3", "Said beside"),
    ] {
        let log = std::fs::read_to_string(chats.join(folder).join("events.jsonl")).unwrap();
        assert!(log.contains(words), "{folder}: {log}");
    }
}

/// An agent whose machine's policy can't be read, so where it keeps
/// anything can't be told, is deleted all the same, its folder kept.
#[test]
fn an_agent_whose_places_cant_be_told_is_deleted() {
    let (home, lnk) = machine("archive-untold");
    an_agent(&home, "coder", "link");
    std::fs::create_dir_all(home.join(".lnk/safe/agents")).unwrap();
    std::fs::write(
        home.join(".lnk/safe/agents/policy.toml"),
        "schema = 1\n[storage]\nskills = []\n",
    )
    .unwrap();
    let said = delete(&home, &lnk);
    assert!(said.contains("couldn't be kept as one archive"), "{said}");
}

/// A deleted agent's archive holds the chats a database kept, so the
/// import its deletion names brings them back.
#[test]
fn a_deleted_agents_chats_in_a_database_come_back() {
    let (home, lnk) = machine("archive-rows-deleted");
    kept_in_a_database(&home, &home.join("bin"), "coder");
    let said = delete(&home, &lnk);
    assert!(said.contains("lnk archive import"), "{said}");
    let kept: Vec<PathBuf> = std::fs::read_dir(home.join("Link/Archive"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    let [kept] = kept.as_slice() else {
        panic!("{kept:?}: {said}");
    };
    ok(&archive(
        &home,
        &lnk,
        &["import", &kept.display().to_string()],
    ));
    let log = home.join(".lnk/data/agents/coder/chats/telegram-42/events.jsonl");
    let log = std::fs::read_to_string(log).unwrap();
    assert!(log.contains("Kept in rows"), "{log}");
}

/// The store driver `bucket` of `home`, whose engine is a stand-in that
/// keeps each object as a file of `objects`.
pub(super) fn bucket(home: &Path, bin: &Path) -> link_store_contract::store::Driver {
    let program = link_test_kit::programs().join("lnk-bucket-store");
    link_test_kit::link_program(&program, &bin.join("lnk-bucket-store")).unwrap();
    bucket_of(home, ID, "coder")
}

/// [`bucket`], the one of agent `name`, whose ID is `id`.
pub(crate) fn bucket_of(home: &Path, id: &str, name: &str) -> link_store_contract::store::Driver {
    let safe = home.join(".lnk/safe/storage");
    let engine = home.join("engine.py");
    std::fs::create_dir_all(&safe).unwrap();
    std::fs::write(
        &engine,
        include_str!("../../../stores/bucket-store/src/store/tests/engine.py"),
    )
    .unwrap();
    // The word that names an object is `<remote>-crypt:<path>`.
    let script = format!(
        "#!/usr/bin/env python3\nimport os, sys\n\
         args = [{:?} + a.split(\"-crypt:\", 1)[1] if \"-crypt:\" in a else a for a in sys.argv[1:]]\n\
         os.execvp(\"python3\", [\"python3\", {:?}] + args)\n",
        format!("{}/", home.join("objects").display()),
        engine.display().to_string(),
    );
    link_test_kit::write_program(&home.join("rclone"), script).unwrap();
    std::fs::write(
        safe.join("clouds.toml"),
        format!(
            "schema = 1\n[[cloud]]\nname = \"disk\"\nkind = \"s3\"\n\
             [cloud.buckets.\"agent:{id}\"]\nid = \"a1g2e3n4t5b6\"\n\
             name = \"local-link/agent-{id}\"\nencrypted = true\n"
        ),
    )
    .unwrap();
    let program = link_test_kit::programs().join("lnk-bucket-store");
    let chats = home.join(format!(".lnk/data/agents/{name}/chats"));
    link_store_contract::store::Driver::at("bucket", program, &chats)
        .with_env("HOME", &home.display().to_string())
        .with_env("LNK_RCLONE", &home.join("rclone").display().to_string())
}

/// What a bucket keeps goes in an export as files too, while the agent
/// keeps its chats there and once its new ones are kept elsewhere: each
/// chat's folder says where it is.
#[test]
fn what_a_bucket_keeps_goes_as_files() {
    use link_store_contract::store::{Agent, Store as _};
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let (home, lnk) = machine("archive-bucket");
    an_agent(&home, "coder", "link");
    let settings = home.join("Link/Safe/Agents/coder/agent.toml");
    let elsewhere = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(
        &settings,
        format!("{elsewhere}\n[behavior.storage]\nconversations = \"bucket\"\n"),
    )
    .unwrap();
    let chat = home.join(".lnk/data/agents/coder/chats/telegram-42");
    std::fs::create_dir_all(&chat).unwrap();
    std::fs::write(chat.join("store.bucket"), "").unwrap();
    let agent = Agent {
        id: ID.into(),
        owner: link_agent_contract::identity::local_owner().unwrap(),
    };
    let said = serde_json::json!({"seq": 1, "role": "user", "text": "Kept afar", "at": ""});
    bucket(&home, &home.join("bin"))
        .append(&agent, "telegram:42", &said)
        .unwrap();
    for (to, text) in [("there.tar.gz", None), ("before.tar.gz", Some(&elsewhere))] {
        if let Some(text) = text {
            std::fs::write(&settings, text).unwrap();
        }
        let to = home.join(to);
        let at = to.display().to_string();
        let exported = env::command(link_test_kit::programs().join("lnk-archive"), &home)
            .env("LNK_EXE", &lnk)
            .env("LNK_RCLONE", home.join("rclone"))
            .args(["export", "--select", "agent.coder", "--to", &at])
            .output()
            .unwrap();
        ok(&exported);
        assert!(unpacked(&to).contains("Kept afar"), "{at}");
    }
}

/// A program that reads one long conversation and ends with it, as a print
/// of a chat does, still has its older events copied into blocks: the
/// driver it leaves finishes them.
#[test]
fn blocks_are_made_though_the_reader_ends_with_its_read() {
    use std::io::{BufRead as _, Write as _};
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let (home, _) = machine("archive-bucket-read");
    let driver = bucket(&home, &home.join("bin"));
    // Each block takes a moment to write.
    std::fs::write(home.join("slow"), "").unwrap();
    let chat = home.join("objects/.link/agent/conversations/chat");
    std::fs::create_dir_all(chat.join("events")).unwrap();
    for seq in 1..=600 {
        let said = serde_json::json!({"seq": seq, "role": "user", "text": "Kept afar"});
        std::fs::write(chat.join(format!("events/{seq:020}")), said.to_string()).unwrap();
    }
    let mut serve = env::command(&driver.program, &home);
    serve
        .arg("serve")
        .env(link_store_contract::store::DIR_ENV, &driver.dir)
        .envs(driver.env.iter().map(|(name, value)| (name, value)))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    let mut serving = link_test_kit::process::ChildGroup::spawn(&mut serve).unwrap();
    let read = serde_json::json!({
        "op": "read", "agent": owned(), "thread": "chat", "first": 1,
    });
    let mut stdin = serving.take_stdin().unwrap();
    writeln!(stdin, "{read}").unwrap();
    let mut answer = String::new();
    std::io::BufReader::new(serving.take_stdout().unwrap())
        .read_line(&mut answer)
        .unwrap();
    assert_eq!(answer.matches("Kept afar").count(), 600, "{answer:.300}");
    drop(stdin);
    let within = std::time::Duration::from_secs(60);
    let ended = || serving.try_status().unwrap();
    let status = link_test_kit::wait::eventually("the driver to end", within, ended);
    assert!(status.success());
    let blocks = std::fs::read_dir(chat.join("blocks")).unwrap();
    assert_eq!(blocks.count(), 2);
}

/// Skills left in the agent's bucket once it keeps them in files go in an
/// export too, beside the ones it uses.
#[test]
fn what_an_agent_left_in_its_bucket_goes_beside_what_it_uses() {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return;
    }
    let (home, lnk) = machine("archive-bucket-left");
    let bin = home.join("bin");
    an_agent(&home, "coder", "link");
    let skill = b"---\nname: afar\ndescription: Kept afar\n---\n# Afar\n";
    bucket(&home, &bin)
        .file_write(&owned(), "skills/afar/SKILL.md", skill, 0)
        .unwrap();
    // Which agents have a bucket is the storage module's to say.
    let storage = link_test_kit::programs().join("lnk-storage");
    link_test_kit::link_program(&storage, &bin.join("lnk-storage")).unwrap();
    std::fs::create_dir_all(home.join(".lnk/data/agents/coder")).unwrap();
    let exported = env::command(link_test_kit::programs().join("lnk-archive"), &home)
        .env("LNK_EXE", &lnk)
        .env("LNK_RCLONE", home.join("rclone"))
        .args(["export", "--select", "agent.coder"])
        .output()
        .unwrap();
    let said = in_a_line(&exported);
    assert!(said.contains("coder's skills in bucket"), "{said}");
    let (_there, own) = brought(
        "archive-bucket-left-there",
        &home.join("Link/Archive/coder.tar.gz"),
    );
    let left = own.join("unread-from-bucket/skills/afar/SKILL.md");
    assert!(std::fs::read_to_string(left).unwrap().contains("# Afar"));
    assert!(own.join("skills/review/SKILL.md").is_file());
    // Without the bucket's driver none of it can be read, and it's said.
    std::fs::remove_file(bin.join("lnk-bucket-store")).unwrap();
    std::fs::remove_file(home.join("Link/Archive/coder.tar.gz")).unwrap();
    let said = in_a_line(&archive(
        &home,
        &lnk,
        &["export", "--select", "agent.coder"],
    ));
    assert!(
        said.contains("Whether coder's bucket holds skills"),
        "{said}"
    );
    assert!(said.contains("bucket-store isn't installed"), "{said}");
}

/// A deletion says what stays in the bucket, which its archive doesn't
/// hold.
#[test]
fn a_deletion_names_what_stays_in_the_bucket() {
    let (home, lnk) = machine("archive-bucket-deleted");
    an_agent(&home, "coder", "link");
    let storage = "\n[behavior.storage]\nconversations = \"bucket\"\nskills = \"bucket\"\n";
    settle(&home, |text| text + storage);
    let said = delete(&home, &lnk);
    assert!(
        said.contains("Its settings, files, and memory are in"),
        "{said}"
    );
    assert!(
        said.contains("Any skills and chats it kept in bucket stay there"),
        "{said}"
    );
}

/// A chat kept with a driver this machine doesn't list stops an export,
/// and the command the refusal names works from there: every chat is then
/// a log, and the export goes.
#[test]
fn a_chat_kept_with_an_unlisted_driver_goes_once_its_a_log() {
    use link_store_contract::store::{Agent, Driver, Store as _};
    let (home, lnk) = machine_with_sockets("unlisted");
    let bin = home.join("bin");
    an_agent(&home, "coder", "link");
    // Without its sandbox, so this runs on every machine.
    settle(&home, |text| format!("sandbox = false\n{text}"));
    let programs = link_test_kit::programs();
    for (from, to) in [
        ("lnk-sqlite-store", "lnk-other"),
        ("lnk-sqlite-store", "lnk-sqlite-store"),
        ("lnk-harness", "lnk-harness"),
    ] {
        link_test_kit::copy_program(&programs.join(from), &bin.join(to)).unwrap();
    }
    let chats = home.join(".lnk/data/agents/coder/chats");
    std::fs::create_dir_all(chats.join("telegram-42")).unwrap();
    std::fs::write(chats.join("telegram-42/store.other"), "").unwrap();
    let agent = Agent {
        id: ID.into(),
        owner: link_agent_contract::identity::local_owner().unwrap(),
    };
    let said = serde_json::json!({"schema": 1, "seq": 1, "role": "user", "text": "Kept by another",
        "at": "2026-01-02T03:04:05Z"});
    Driver::at("other", bin.join("lnk-other"), &chats)
        .append(&agent, "telegram:42", &said)
        .unwrap();
    // One nothing was said in yet, which no move takes from its driver.
    std::fs::create_dir_all(chats.join("slack-D1")).unwrap();
    std::fs::write(chats.join("slack-D1/store.other"), "").unwrap();
    let export = ["export", "--select", "agent.coder"];
    let left = in_a_line(&archive(&home, &lnk, &export));
    let named = "lnk agent chat export --agent coder --format log";
    assert!(left.contains("slack-D1 and telegram-42"), "{left}");
    assert!(left.contains(named), "{left}");
    assert!(!left.contains("It holds everything"), "{left}");
    std::fs::remove_file(home.join("Link/Archive/coder.tar.gz")).unwrap();
    let moved = env::command(bin.join("lnk-agent"), &home)
        .env("LNK_EXE", &lnk)
        .args(named.split(' ').skip(2))
        .output()
        .unwrap();
    let moved = ok(&moved);
    assert!(moved.contains("telegram:42: other to log"), "{moved}");
    assert!(moved.contains("slack-D1: left in other"), "{moved}");
    let log = std::fs::read_to_string(chats.join("telegram-42/events.jsonl")).unwrap();
    assert!(log.contains("Kept by another"), "{moved}{log:?}");
    ok(&archive(&home, &lnk, &export));
    let inside = unpacked(&home.join("Link/Archive/coder.tar.gz"));
    assert!(inside.contains("Kept by another"));
}

/// What a refused export said.
fn said_refused(output: &std::process::Output) -> String {
    let text = said(output);
    assert!(!output.status.success(), "{text}");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Files brought to a machine that has every agent keep them in a store
/// aren't read there, and the import says so.
#[test]
fn files_a_machine_keeps_in_a_store_are_said() {
    let (home, lnk) = machine("archive-policy");
    an_agent(&home, "coder", "link");
    let to = home.join("coder.tar.gz").display().to_string();
    ok(&archive(
        &home,
        &lnk,
        &["export", "--select", "agent.coder", "--to", &to],
    ));
    std::fs::create_dir_all(home.join(".lnk/safe/agents")).unwrap();
    std::fs::write(
        home.join(".lnk/safe/agents/policy.toml"),
        "schema = 1\n[storage]\nskills = [\"sqlite\"]\n",
    )
    .unwrap();
    let import = ["import", &to, "--select", "agent.coder=agent.again"];
    let said = ok(&archive(&home, &lnk, &import));
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        said.contains("Its skills came as files") && said.contains("in sqlite"),
        "{said}"
    );
}
