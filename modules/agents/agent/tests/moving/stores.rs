//! What an agent keeps with a store driver, moved.

use super::*;

/// The command line uses the same collection transfer as a hosted service.
#[test]
fn sqlite_conversations_notes_and_schedules_move_to_a_host_and_back() {
    use link_store_contract::store::{Agent, Driver, Job, Place, Store};
    let world = World::new("sqlite-hosted");
    an_agent_with_files(&world);
    let config = world.here.join("Link/Safe/Agents/main/agent.toml");
    crate::common::set_record(
        &world.here,
        "main",
        "identity.toml",
        "owner",
        serde_json::json!({"kind": "machine-user", "user": "tester", "machine": "computer"}),
    );
    let own = world.here.join("Link/Agents/main/agent");
    // A driver keeps what it keeps in the agent's data's `chats/`.
    let data = world.here.join(".lnk/data/agents/main");
    std::fs::create_dir_all(data.join("chats")).unwrap();
    let settings = std::fs::read_to_string(&config).unwrap();
    write(
        &config,
        &link_agent::settings::configuration::with_behavior(
            &settings,
            "schema = 1\n[storage]\nconversations = \"sqlite\"\ninstructions = \"sqlite\"\nschedule = \"sqlite\"\nmemory = \"sqlite\"\n",
        )
        .unwrap(),
    );
    let program = link_test_kit::programs().join("lnk-sqlite-store");
    let source = Driver::at("sqlite", program, &data.join("chats"));
    let whose = Agent {
        id: ID.into(),
        owner: "tester@computer".into(),
    };
    source
        .append(
            &whose,
            "task:1",
            &serde_json::json!({"seq":1,"role":"user","text":"saved in SQLite"}),
        )
        .unwrap();
    source
        .tools_narrow(&whose, "task:1", &["memory__search".into()])
        .unwrap();
    source
        .file_write(&whose, "memory/notes.md", b"Likes tea.", 0)
        .unwrap();
    source
        .job_put(
            &whose,
            Place::Waiting,
            &Job {
                id: "morning".into(),
                due: 1_800_000_000,
                spec: serde_json::json!({"text":"wake"}),
            },
        )
        .unwrap();
    source.job_set_day(&whose, 20_000, 7).unwrap();
    // The receiving machine supports file alone. The preference stays in the spec.
    write(
        &world.here.join(".lnk/safe/agents/policy.toml"),
        "schema = 1\n[storage]\nconversations = [\"sqlite\", \"file\"]\ninstructions = [\"sqlite\", \"file\"]\nschedule = [\"sqlite\", \"file\"]\nmemory = [\"sqlite\", \"file\"]\n",
    );
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    let hosted = world.root.join(format!("host/agents/{ID}"));
    assert!(hosted.join("schedule/waiting/morning.json").exists());
    assert!(!hosted.join("files/chats/events.sqlite").exists());
    // Bring the same data back through the file driver's import.
    write(
        &world.here.join(".lnk/safe/agents/policy.toml"),
        "schema = 1\n[storage]\nconversations = [\"file\"]\ninstructions = [\"file\"]\nschedule = [\"file\"]\nmemory = [\"file\"]\n",
    );
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    let dest = link_store_contract::store::file::Folder::at(&own, &data, ID).unwrap();
    assert_eq!(dest.read(&whose, "task:1", 1).unwrap().len(), 1);
    assert_eq!(
        dest.tools_read(&whose, "task:1").unwrap(),
        Some(vec!["memory__search".into()])
    );
    assert_eq!(
        dest.file_read(&whose, "memory/notes.md")
            .unwrap()
            .unwrap()
            .0,
        b"Likes tea."
    );
    // The schedule lands where its scheduler keeps it, its own folder.
    let kept = data.join(link_store_contract::storage::Collection::Schedule.directory());
    let schedule = link_store_contract::store::file::Folder::at(&kept, &kept, ID).unwrap();
    assert_eq!(
        schedule.job_list(&whose, Place::Waiting).unwrap()[0].id,
        "morning"
    );
    assert_eq!(schedule.job_day(&whose).unwrap(), (20_000, 7));
    let spec =
        std::fs::read_to_string(world.here.join("Link/Safe/Agents/main/agent.toml")).unwrap();
    assert!(spec.contains("sqlite"));
}

/// Chats kept another way than the agent's settings say now move too, each
/// read where it is, whichever way that is, and come back with what was said
/// since.
#[test]
fn chats_kept_another_way_than_the_setting_move_too() {
    use link_store_contract::store::{Agent, Driver, Store};
    for set in ["file", "sqlite"] {
        let world = World::new(&format!("old-ways-{set}"));
        an_agent_with_files(&world);
        crate::common::set_record(
            &world.here,
            "main",
            "identity.toml",
            "owner",
            serde_json::json!({"kind": "machine-user", "user": "tester", "machine": "computer"}),
        );
        let config = world.here.join("Link/Safe/Agents/main/agent.toml");
        let settings = std::fs::read_to_string(&config).unwrap();
        let storage = format!("schema = 1\n[storage]\nconversations = \"{set}\"\n");
        write(
            &config,
            &link_agent::settings::configuration::with_behavior(&settings, &storage).unwrap(),
        );
        let chats = world.here.join(".lnk/data/agents/main/chats");
        write(&chats.join("telegram-7/store.sqlite"), "");
        // Its copy for people names its thread, which its folder's can't.
        write(
            &world
                .here
                .join("Link/Agents/main/agent/chats/telegram-42/conversation.md"),
            "# telegram:42\n",
        );
        let rows = Driver::at(
            "sqlite",
            link_test_kit::programs().join("lnk-sqlite-store"),
            &chats,
        );
        let whose = Agent {
            id: ID.into(),
            owner: "tester@computer".into(),
        };
        let said =
            |seq: u64, text: &str| serde_json::json!({"seq": seq, "role": "user", "text": text});
        rows.append(&whose, "telegram:7", &said(1, "kept in rows"))
            .unwrap();
        // Its owner's, by its record, with nothing said in it yet.
        let record = r#"{"id":"chat:a1b2c3d4e5f6","title":"Trip","made":"2026-11-29T00:00:00Z"}"#;
        write(&chats.join("chat-a1b2c3d4e5f6/chat.json"), record);
        ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
        let there = world.root.join(format!("host/agents/{ID}/files/chats"));
        let sent = there.join("chat-a1b2c3d4e5f6/chat.json");
        assert_eq!(std::fs::read_to_string(sent).unwrap(), record, "{set}");
        let log = |folder: &str| {
            std::fs::read_to_string(there.join(folder).join("events.jsonl")).unwrap_or_default()
        };
        assert!(log("telegram-7").contains("kept in rows"), "{set}");
        assert!(log("telegram-42").contains("\"seq\":1"), "{set}");
        // Said to it there, and back here.
        for folder in ["telegram-7", "telegram-42"] {
            let more = format!("{}{}\n", log(folder), said(2, "said there"));
            write(&there.join(folder).join("events.jsonl"), &more);
        }
        ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
        // Landed anew, every one is kept the way it's set.
        let own = link_store_contract::store::file::Folder::at(
            &world.here.join("Link/Agents/main/agent"),
            chats.parent().unwrap(),
            ID,
        )
        .unwrap();
        let set_way: &dyn Store = if set == "file" { &own } else { &rows };
        for thread in ["telegram:7", "telegram:42"] {
            let back = set_way.read(&whose, thread, 1).unwrap();
            assert_eq!(back.len(), 2, "{set}, {thread}: {back:?}");
        }
        let back = own.chat_records().unwrap().all().unwrap();
        assert_eq!(back.len(), 1, "{set}: {back:?}");
        assert_eq!(back[0].title.as_deref(), Some("Trip"), "{set}");
    }
}

/// Every chat goes with the agent to its box, whichever way each is kept
/// and whatever the setting says now.
#[test]
fn a_move_takes_chats_kept_another_way_than_the_setting() {
    use link_store_contract::store::{Agent, Driver, Store};
    for (test, way) in [("chatslog", "log"), ("chatssqlite", "sqlite")] {
        let world = World::new(test);
        an_agent_with_files(&world);
        let (here, there) = (&world.here, &world.there);
        let config = here.join("Link/Safe/Agents/main/agent.toml");
        let text = std::fs::read_to_string(&config).unwrap();
        let behavior = format!("schema = 1\n[storage]\nconversations = \"{way}\"\n");
        let text = link_agent::settings::configuration::with_behavior(&text, &behavior).unwrap();
        write(&config, &text);
        let owner = serde_json::json!({
            "kind": "machine-user", "user": "tester", "machine": "computer"
        });
        crate::common::set_record(here, "main", "identity.toml", "owner", owner);
        // Beside its log, `telegram-42`, a chat kept in SQLite, marked so.
        let chats = here.join(".lnk/data/agents/main/chats");
        write(&chats.join("web-9/store.sqlite"), "");
        let program = link_test_kit::programs().join("lnk-sqlite-store");
        let whose = Agent {
            id: ID.into(),
            owner: "tester@computer".into(),
        };
        let event = serde_json::json!({"seq": 1, "role": "user", "text": "IN-SQLITE"});
        Driver::at("sqlite", program, &chats)
            .append(&whose, "web:9", &event)
            .unwrap();
        let moved = world.lnk_agent(&["move", "b1", "--yes", "--no-start"]);
        let said = String::from_utf8_lossy(&moved.stderr);
        assert!(moved.status.success(), "{said}");
        for held in ["IN-SQLITE", "\"event\":1"] {
            let found = link_test_kit::env::command("grep", there)
                .args(["-rqa", held])
                .arg(there.join(".lnk/data/agents/main/chats"))
                .status()
                .unwrap();
            assert!(found.success(), "{way}: {held} stayed behind: {said}");
        }
    }
}
