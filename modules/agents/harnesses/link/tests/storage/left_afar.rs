//! Chats kept off this machine, reached through the storage bridge alone,
//! once `[storage] conversations` leaves their place.

use super::changed::{listed, turn};
use super::*;
use link_store_contract::storage::{StorageAt, Supported};
use link_store_contract::store::{BridgedAt, Driver, Store as _};

/// An agent, its storage bridge, and a place named `afar` it alone
/// reaches: a database in a folder of its own, as a bucket is no folder of
/// the agent's.
fn world_afar(name: &str) -> (TempDir, Agent, Files, PathBuf) {
    let root = TempDir::new(name);
    let agent = Agent::with_identity("main", "aaaaaaaaaaaa", "me@box").unwrap();
    let mut agents = Agents::default();
    agents.add(
        agent.clone(),
        root.join("home"),
        common::flat(root.join("files")),
    );
    let afar = root.join("afar");
    std::fs::create_dir_all(&afar).unwrap();
    let driver = Driver::at("sqlite", common::sqlite(), &afar);
    let keys = root.join("keys");
    link_store_contract::testing::bound(&keys, agent.id());
    let socket = root.join("storage.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        link_store_contract::store::serve_storage(
            listener,
            std::sync::Arc::new(link_sandbox_binding::Keyring::at(&keys)),
            std::sync::Arc::new(
                move |_: &link_sandbox_binding::Identity,
                      _,
                      place: Option<&str>,
                      _: &link_store_contract::store::Request| {
                    anyhow::ensure!(place.is_none_or(|place| place == "afar"), "{place:?}");
                    Ok(driver.clone())
                },
            ),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    });
    (root, agent, Files::new(agents), socket)
}

/// Hands `agent` new chats' place `now`, and `before`, as a start does.
fn handed(store: &Files, agent: &Agent, now: &str, before: &[&str], socket: &Path) {
    let machine: Supported =
        serde_json::from_value(serde_json::json!({"conversations": [now]})).unwrap();
    let config = Config {
        spec: Some(link_agent_spec::link()),
        endpoint_key: Some(link_store_contract::testing::TEST_KEY.to_string().into()),
        storage: Some(StorageAt {
            places: machine.resolve(&Storage::default()),
            chats: before.iter().map(|place| place.to_string()).collect(),
            socket: Some(socket.to_path_buf()),
        }),
        ..Config::default()
    };
    store.set_config(agent, &config).unwrap();
}

/// Each is still listed, read, said to, moved and deleted there, and one
/// deleted never comes back.
#[test]
fn chats_kept_afar_go_on_there_once_new_ones_go_to_the_folder() {
    let (root, agent, store, socket) = world_afar("left-afar");
    handed(&store, &agent, "afar", &[], &socket);
    let [old, gone] = ["chat:mainmainmain", "telegram:2"].map(|name| Thread::new(name).unwrap());
    for thread in [&old, &gone] {
        for mut event in [said(1, "Question 1"), answer(2, "Answer 2")] {
            event.name_message().unwrap();
            store.append(&agent, thread, &event, &[]).unwrap();
        }
    }
    handed(&store, &agent, "file", &["afar"], &socket);
    let new = Thread::new("telegram:3").unwrap();
    talk(&store, &agent, &new, 2);
    assert!(root.join("files/chats/telegram-3/events.jsonl").is_file());
    assert_eq!(
        listed(&store, &agent),
        [old.name(), gone.name(), new.name()]
    );
    turn(&store, &agent, &old, 3);
    assert_eq!(store.history(&agent, &old).unwrap().messages.len(), 3);
    assert!(
        !root
            .join("files/chats/chat-mainmainmain/events.jsonl")
            .exists()
    );

    store.erase(&agent, &gone).unwrap();
    assert_eq!(listed(&store, &agent), [old.name(), new.name()]);
    // The setting back at its place: what was deleted stays so.
    handed(&store, &agent, "afar", &[], &socket);
    assert_eq!(listed(&store, &agent), [old.name(), new.name()]);
    assert!(store.read(&agent, &gone).unwrap().is_empty());

    handed(&store, &agent, "file", &["afar"], &socket);
    let moves = store.move_conversations(&agent, &Way::Log).unwrap();
    assert_eq!(moves.moved, [(old.clone(), Way::Driver("afar".into()))]);
    assert_eq!(store.read(&agent, &old).unwrap().len(), 3);
    let whose = link_store_contract::store::Agent {
        id: agent.id().into(),
        owner: "me@box".into(),
    };
    let binding = link_store_contract::testing::bound(&root.join("keys"), agent.id());
    let place = "afar".to_string();
    let bridge = link_store_contract::store::Bridged { socket, binding };
    let there = BridgedAt { bridge, place };
    assert!(there.threads(&whose).unwrap().is_empty());
}

/// Chats of a database and of a place afar are all there once the setting
/// went from the one to the other and back.
#[test]
fn chats_of_two_places_are_listed_once_the_setting_went_there_and_back() {
    with_sqlite();
    let (_root, agent, store, socket) = world_afar("there-and-back");
    // SQLite's file is read here, as `without_bridge` reads it.
    let rows = Thread::new("telegram:1").unwrap();
    super::changed::placed(&store, &agent, "sqlite", None);
    talk(&store, &agent, &rows, 2);
    let far = Thread::new("telegram:2").unwrap();
    handed(&store, &agent, "afar", &[], &socket);
    talk(&store, &agent, &far, 2);
    turn(&store, &agent, &rows, 3);
    assert_eq!(listed(&store, &agent), [rows.name(), far.name()]);
    handed(&store, &agent, "file", &["afar"], &socket);
    turn(&store, &agent, &far, 3);
    turn(&store, &agent, &rows, 4);
    assert_eq!(listed(&store, &agent), [rows.name(), far.name()]);
    assert_eq!(store.read(&agent, &rows).unwrap().len(), 4);
}

/// A place left behind that no longer answers: the other chats are listed
/// and moved, and one that place may hold isn't begun beside it, which says
/// how to go on without it.
#[test]
fn a_place_that_is_gone_leaves_out_its_own_chats_alone() {
    let (_root, agent, store, socket) = world_afar("place-gone");
    handed(&store, &agent, "file", &[], &socket);
    let old = Thread::new("telegram:1").unwrap();
    talk(&store, &agent, &old, 2);
    handed(&store, &agent, "file", &["lost"], &socket);
    assert_eq!(store.listed(&agent).unwrap(), std::slice::from_ref(&old));
    turn(&store, &agent, &old, 3);
    // Whole or nothing for one that carries them off.
    assert!(store.threads(&agent).is_err());

    let new = Thread::new("telegram:2").unwrap();
    let refused = store
        .append(&agent, &new, &said(1, "Anyone there?"), &[])
        .unwrap_err();
    let way_on = "lnk agent chat-place remove lost --agent main";
    assert!(format!("{refused:#}").contains(way_on), "{refused:#}");

    let moves = store.move_conversations(&agent, &Way::Compact).unwrap();
    assert_eq!(moves.moved, [(old.clone(), Way::Log)]);
    let [(place, why)] = &moves.failed[..] else {
        panic!("{:?}", moves.failed)
    };
    assert_eq!(place, "lost");
    assert!(format!("{why:#}").contains(way_on), "{why:#}");
    assert_eq!(store.read(&agent, &old).unwrap().len(), 3);

    handed(&store, &agent, "file", &[], &socket);
    store
        .append(&agent, &new, &said(1, "Anyone there?"), &[])
        .unwrap();
    assert_eq!(listed(&store, &agent), [old.name(), new.name()]);
}

/// A chat made with an ID of its own begins while a place left behind
/// doesn't answer, and is found where it began once the setting changes.
#[test]
fn a_new_chat_begins_past_a_place_that_is_gone() {
    let (_root, agent, store, socket) = world_afar("new-past-gone");
    let made = || {
        let chat = store.create_chat(&agent, None).unwrap();
        Thread::new(&chat.id.to_string()).unwrap()
    };
    handed(&store, &agent, "file", &["lost"], &socket);
    let (here, later) = (made(), made());
    let mut first = said(1, "Anyone there?");
    first.name_message().unwrap();
    store.append(&agent, &here, &first, &[]).unwrap();
    turn(&store, &agent, &here, 2);
    let forked = first.id.unwrap();
    store.fork_conversation(&agent, &here, &forked).unwrap();
    // Made for this machine's folder, and begun afar.
    handed(&store, &agent, "afar", &[], &socket);
    talk(&store, &agent, &later, 2);
    let far = made();
    talk(&store, &agent, &far, 2);
    handed(&store, &agent, "file", &["afar"], &socket);
    for thread in [&here, &later, &far] {
        assert_eq!(store.read(&agent, thread).unwrap().len(), 2);
        turn(&store, &agent, thread, 3);
    }
}

/// Tools narrowed at another place than the chat was made for, before its
/// first message, stay so once the setting is back.
#[test]
fn tools_narrowed_elsewhere_stay_so() {
    let (_root, agent, store, socket) = world_afar("narrowed-elsewhere");
    let only = ["memory__search".to_string()];
    handed(&store, &agent, "file", &[], &socket);
    let chat = store.create_chat(&agent, None).unwrap();
    let made = Thread::new(&chat.id.to_string()).unwrap();
    handed(&store, &agent, "afar", &[], &socket);
    store.narrow_tools(&agent, &made, &only).unwrap();
    handed(&store, &agent, "file", &["afar"], &socket);
    let narrowed = store.tools(&agent, &made).unwrap();
    assert_eq!(narrowed.as_deref(), Some(&only[..]));
}

/// A chat one place holds is read and added to there while another place
/// doesn't answer.
#[test]
fn a_chat_is_found_past_a_place_that_is_gone() {
    let (_root, agent, store, socket) = world_afar("past-gone");
    handed(&store, &agent, "afar", &[], &socket);
    let far = Thread::new("telegram:1").unwrap();
    talk(&store, &agent, &far, 2);
    handed(&store, &agent, "file", &["lost", "afar"], &socket);
    assert_eq!(store.read(&agent, &far).unwrap().len(), 2);
    let next = said(3, "Still there?");
    let before = store.read(&agent, &far).unwrap();
    store.append(&agent, &far, &next, &before).unwrap();
    assert_eq!(store.read(&agent, &far).unwrap().len(), 3);
}
