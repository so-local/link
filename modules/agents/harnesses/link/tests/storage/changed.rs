//! An agent whose `[storage] conversations`, or its machine's, changed: each
//! chat stays where it was first kept, and is read, listed, added to,
//! narrowed, deleted and moved there.

use super::*;
use link_store_contract::storage::{StorageAt, Supported};

/// Keeps `agent`'s machine saying its conversations are at `place`.
pub(super) fn placed(store: &Files, agent: &Agent, place: &str, socket: Option<PathBuf>) {
    let machine: Supported =
        serde_json::from_value(serde_json::json!({"conversations": [place]})).unwrap();
    let config = Config {
        spec: Some(link_agent_spec::link()),
        endpoint_key: Some(link_store_contract::testing::TEST_KEY.to_string().into()),
        storage: Some(StorageAt {
            chats: Vec::new(),
            places: machine.resolve(&Storage::default()),
            socket,
        }),
        ..Config::default()
    };
    store.set_config(agent, &config).unwrap();
}

/// A turn of `thread`'s whose event is `seq`, taken, said and ended.
pub(super) fn turn(store: &Files, agent: &Agent, thread: &Thread, seq: u64) {
    assert_eq!(store.take_turn(agent, thread, "a").unwrap(), Took::Took);
    assert!(store.turn_running(agent, thread));
    let mut event = answer(seq, "Said since");
    event.name_message().unwrap();
    store.append(agent, thread, &event, &[]).unwrap();
    store.renew_turn(agent, thread, "a").unwrap();
    store.end_turn(agent, thread, "a").unwrap();
    assert!(!store.turn_running(agent, thread));
}

pub(super) fn listed(store: &Files, agent: &Agent) -> Vec<String> {
    let names = |threads: Vec<Thread>| -> Vec<String> {
        threads.iter().map(|t| t.name().to_string()).collect()
    };
    let threads = names(store.threads(agent).unwrap());
    assert_eq!(threads, names(store.listed(agent).unwrap()));
    threads
}

fn in_sqlite(store: &Files, agent: &Agent, thread: &Thread) -> usize {
    let (driver, whose) = store.driver(agent, "sqlite").unwrap();
    driver.read(&whose, thread.name(), 1).unwrap().len()
}

/// Chats begun in the agent's folder go on there once its machine keeps
/// new ones in a database, as narrow as they were.
#[test]
fn chats_of_the_folder_go_on_once_new_ones_go_to_a_database() {
    with_sqlite();
    let (root, agent, store) = world("changed-to-database");
    let tools = ["memory__search".to_string()];
    let old = ["log", "compact"].map(|way| {
        keep(&store, &agent, way);
        let thread = Thread::new(&format!("telegram:{way}")).unwrap();
        talk(&store, &agent, &thread, 2);
        store.narrow_tools(&agent, &thread, &tools).unwrap();
        thread
    });
    placed(&store, &agent, "sqlite", None);
    let new = Thread::new("telegram:new").unwrap();
    talk(&store, &agent, &new, 2);
    for thread in &old {
        turn(&store, &agent, thread, 3);
        assert_eq!(store.read(&agent, thread).unwrap().len(), 3);
        assert_eq!(in_sqlite(&store, &agent, thread), 0);
        assert_eq!(store.tools(&agent, thread).unwrap().unwrap(), tools);
        store.interrupt_turn(&agent, thread).unwrap();
        assert!(store.interrupted(&agent, thread));
    }
    assert_eq!(in_sqlite(&store, &agent, &new), 2);
    assert!(!root.join("files/chats/telegram-new").exists());
    assert_eq!(
        listed(&store, &agent),
        ["telegram:compact", "telegram:log", "telegram:new"]
    );
}

/// Chats a database kept, no folder of theirs here, go on in it once new
/// ones go to the agent's folder, and are listed, opened and as narrow
/// as they were.
#[test]
fn chats_of_a_database_go_on_once_new_ones_go_to_the_folder() {
    with_sqlite();
    let (root, agent, store) = world("changed-to-folder");
    placed(&store, &agent, "sqlite", None);
    let old = Thread::new("chat:mainmainmain").unwrap();
    let quiet = Thread::new("chat:quietquietqu").unwrap();
    for (seq, text) in [(1, "Question 1"), (2, "Answer 2")] {
        let mut event = if seq == 1 {
            said(seq, text)
        } else {
            answer(seq, text)
        };
        event.name_message().unwrap();
        store.append(&agent, &old, &event, &[]).unwrap();
    }
    let tools = ["memory__search".to_string()];
    for thread in [&old, &quiet] {
        store.narrow_tools(&agent, thread, &tools).unwrap();
    }
    let opened = |store: &Files| {
        let chats = store.list_conversations(&agent).unwrap().chats;
        assert!(chats.iter().any(|chat| {
            chat.id.as_str() == old.name()
                && chat
                    .opening
                    .as_ref()
                    .is_some_and(|words| words.as_str() == "Question 1")
        }));
        store.history(&agent, &old).unwrap().messages.len()
    };
    assert_eq!(listed(&store, &agent), [old.name()]);
    assert_eq!(opened(&store), 2);

    keep(&store, &agent, "log");
    assert_eq!(listed(&store, &agent), [old.name()]);
    turn(&store, &agent, &old, 3);
    assert_eq!(in_sqlite(&store, &agent, &old), 3);
    assert_eq!(opened(&store), 3);
    assert!(
        !root
            .join("files/chats/chat-mainmainmain/events.jsonl")
            .exists()
    );
    // Narrowed before its first event, and begun in the folder.
    talk(&store, &agent, &quiet, 2);
    assert_eq!(in_sqlite(&store, &agent, &quiet), 0);
    for thread in [&old, &quiet] {
        assert_eq!(store.tools(&agent, thread).unwrap().unwrap(), tools);
    }
    assert_eq!(listed(&store, &agent), [old.name(), quiet.name()]);
}

/// A turn that died in a chat of the database is found, whatever the
/// setting says now.
#[test]
fn a_dead_turn_of_a_databases_chat_is_found() {
    with_sqlite();
    let (_root, agent, store) = world("changed-turns");
    placed(&store, &agent, "sqlite", None);
    let old = Thread::new("telegram:42").unwrap();
    talk(&store, &agent, &old, 2);
    assert_eq!(store.take_turn(&agent, &old, "gone").unwrap(), Took::Took);
    keep_lapse(&store, &agent, "log", "0s");
    assert_eq!(store.lapsed_turns(&agent), [old]);
}

/// A chat an earlier driver keeps, as its folder says, is read and added to
/// with it once its machine keeps new ones at another place, behind the
/// storage bridge, which runs only that place's driver.
#[test]
fn a_chat_of_an_earlier_driver_goes_on_beside_a_storage_bridge() {
    with_sqlite();
    let (root, agent, store) = world("changed-bridged");
    keep(&store, &agent, "sqlite");
    let old = Thread::new("telegram:42").unwrap();
    talk(&store, &agent, &old, 2);
    placed(&store, &agent, "nowhere", Some(root.join("storage.sock")));
    turn(&store, &agent, &old, 3);
    assert_eq!(store.read(&agent, &old).unwrap().len(), 3);
}

/// A move takes the chats a database kept with no folder here, and a
/// deletion takes one's events from it. One begun again since holds other
/// messages, so neither's are lost.
#[test]
fn a_databases_chats_are_moved_and_deleted() {
    with_sqlite();
    let (_root, agent, store) = world("changed-moved");
    placed(&store, &agent, "sqlite", None);
    let [first, second, gone] =
        ["telegram:1", "telegram:2", "telegram:3"].map(|name| Thread::new(name).unwrap());
    for thread in [&first, &second, &gone] {
        talk(&store, &agent, thread, 2);
    }
    let tools = ["memory__search".to_string()];
    store.narrow_tools(&agent, &first, &tools).unwrap();
    let (driver, whose) = store.driver(&agent, "sqlite").unwrap();
    let kept = driver.read(&whose, first.name(), 1).unwrap();
    keep(&store, &agent, "log");
    store.erase(&agent, &gone).unwrap();
    assert_eq!(in_sqlite(&store, &agent, &gone), 0);

    let database = Way::Driver("sqlite".into());
    let moves = store.move_conversations(&agent, &Way::Log).unwrap();
    assert!(moves.failed.is_empty(), "{:?}", moves.failed);
    let each = [
        (first.clone(), database.clone()),
        (second.clone(), database),
    ];
    assert_eq!(moves.moved, each);
    for thread in [&first, &second] {
        assert_eq!(store.read(&agent, thread).unwrap().len(), 2);
        assert_eq!(in_sqlite(&store, &agent, thread), 0);
    }
    assert_eq!(store.tools(&agent, &first).unwrap().unwrap(), tools);

    // Rows a move cut off left are its folder's, and go with the next. Any
    // others stay, and so does the folder's chat.
    for event in &kept {
        driver.append(&whose, first.name(), event).unwrap();
    }
    let mut other = kept[0].clone();
    other["text"] = "Begun apart".into();
    driver.append(&whose, second.name(), &other).unwrap();
    store.move_conversations(&agent, &Way::Log).unwrap();
    assert_eq!(in_sqlite(&store, &agent, &first), 0);
    assert_eq!(in_sqlite(&store, &agent, &second), 1);
    let database = Way::Driver("sqlite".into());
    let moves = store.move_conversations(&agent, &database).unwrap();
    assert_eq!(moves.failed.len(), 1, "{:?}", moves.failed);
    assert_eq!(in_sqlite(&store, &agent, &second), 1);
    assert_eq!(store.read(&agent, &second).unwrap().len(), 2);
}

/// An agent whose chats are kept as a log, and what hands Link Harness the
/// `sqlite` place, as `lnk agent start` does once its settings say so.
fn turned_to_sqlite(root: &TempDir) -> (Files, Agent, Config) {
    let agent = Agent::with_identity("main", "aaaaaaaaaaaa", "me@box").unwrap();
    let mut agents = Agents::default();
    agents.add(
        agent.clone(),
        root.join("home"),
        common::flat(root.join("files")),
    );
    let store = Files::new(agents);
    keep(&store, &agent, "log");
    let mut spec: Spec = link_agent_spec::link();
    spec.storage = Some(Storage {
        conversations: Some("sqlite".into()),
        ..Storage::default()
    });
    let places =
        link_store_contract::storage::Supported::default().resolve(spec.storage.as_ref().unwrap());
    let sqlite = link_store_contract::store::Driver::at(
        "sqlite",
        common::sqlite(),
        &root.join("files/chats"),
    );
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
                      _: Option<&str>,
                      _: &link_store_contract::store::Request| Ok(sqlite.clone()),
            ),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    });
    let config = Config {
        spec: Some(spec),
        endpoint_key: Some(link_store_contract::testing::TEST_KEY.to_string().into()),
        storage: Some(link_store_contract::storage::StorageAt {
            chats: Vec::new(),
            places,
            socket: Some(socket),
        }),
        ..Config::default()
    };
    (store, agent, config)
}

/// A chat kept as a log goes on once the agent's setting says `sqlite`.
#[test]
fn a_chat_goes_on_once_the_setting_names_another_place() {
    let root = TempDir::new("storage-goes-on");
    let (store, agent, config) = turned_to_sqlite(&root);
    let thread = Thread::new("telegram:1").unwrap();
    talk(&store, &agent, &thread, 2);
    store.set_config(&agent, &config).unwrap();
    store
        .append(&agent, &thread, &said(3, "Question 3"), &[])
        .unwrap();
    let read = store.read(&agent, &thread).unwrap();
    assert_eq!(texts(&read), ["Question 1", "Answer 2", "Question 3"]);
}

/// A chat begun while the setting says `sqlite` is listed, and is still
/// there once the setting says `log` again.
#[test]
fn a_chat_begun_in_another_place_is_listed_and_read_after_the_setting_changes_back() {
    with_sqlite();
    let root = TempDir::new("storage-changes-back");
    let (store, agent, config) = turned_to_sqlite(&root);
    store.set_config(&agent, &config).unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    talk(&store, &agent, &thread, 2);
    let threads = || -> Vec<String> {
        let threads = store.threads(&agent).unwrap();
        threads.iter().map(|t| t.name().to_string()).collect()
    };
    let listed = threads();
    keep(&store, &agent, "log");
    let read = store.read(&agent, &thread).unwrap();
    assert_eq!(
        (listed, texts(&read)),
        (
            vec!["telegram:42".to_string()],
            vec!["Question 1".to_string(), "Answer 2".to_string()]
        )
    );
}

/// Tools taken from a chat not begun yet stay taken from it, whichever
/// place its settings named each time and wherever it begins.
#[test]
fn a_chat_narrowed_under_two_settings_keeps_only_what_both_left() {
    with_sqlite();
    let (_root, agent, store) = world("changed-narrowed");
    let thread = Thread::new("telegram:1").unwrap();
    let [first, second] = ["memory__search", "web__search"].map(String::from);
    placed(&store, &agent, "file", None);
    let both = [first.clone(), second];
    store.narrow_tools(&agent, &thread, &both).unwrap();
    placed(&store, &agent, "sqlite", None);
    let one = [first];
    store.narrow_tools(&agent, &thread, &one).unwrap();
    placed(&store, &agent, "file", None);
    talk(&store, &agent, &thread, 2);
    assert_eq!(store.tools(&agent, &thread).unwrap().unwrap(), one);
}
