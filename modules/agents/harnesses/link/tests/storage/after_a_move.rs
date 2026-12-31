//! The owner's chats once a move wrote them.

use super::*;

/// A chat that came with no record, or with one saying only its title, as
/// a cloud's does, is listed and opened by what was said in it.
#[test]
fn a_chat_is_listed_by_its_events_where_its_record_doesnt_say() {
    use link_store_contract::store::folder;
    let (root, agent, store) = world("chat-by-events");
    keep(&store, &agent, "log");
    let id = store.create_chat(&agent, Some("Trip")).unwrap().id;
    let thread = Thread::new(id.as_str()).unwrap();
    for mut event in [said(1, "Where to?"), answer(2, "Rome")] {
        event.name_message().unwrap();
        store.append(&agent, &thread, &event, &[]).unwrap();
    }
    let listed = || store.list_conversations(&agent).unwrap().chats;
    let had = serde_json::to_value(&listed()[0]).unwrap();
    let record = root
        .join("files/chats")
        .join(folder::folder_of(thread.name()))
        .join(folder::CHAT);
    let title = serde_json::json!({"id": id, "title": "Trip", "made": had["made"]});
    std::fs::write(&record, title.to_string()).unwrap();
    assert_eq!(serde_json::to_value(&listed()[0]).unwrap(), had);
    // Its history was read once for it, and what it said written down.
    let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(
        (&kept["title"], &kept["opening"], &kept["last"]),
        (&had["title"], &had["opening"], &had["last"])
    );
    std::fs::remove_file(&record).unwrap();
    let now = serde_json::to_value(&listed()[0]).unwrap();
    assert_eq!(now.get("title"), None);
    assert_eq!(
        (&now["opening"], &now["last"]),
        (&had["opening"], &had["last"])
    );
    let opened = store.history(&agent, &thread).unwrap();
    assert_eq!(opened.messages.len(), 2);
    // Said to again, it's still the chat it was.
    let mut event = answer(3, "Said since");
    event.name_message().unwrap();
    store.append(&agent, &thread, &event, &[]).unwrap();
    assert_eq!(listed().len(), 1);
    assert_eq!(
        serde_json::to_value(&listed()[0]).unwrap()["opening"],
        had["opening"]
    );
}

/// The owner's chats that a move wrote at its other end are still listed
/// and opened there, by the titles they had.
#[test]
fn an_owners_chat_is_listed_and_opened_after_a_move() {
    use link_store_contract::store::{Agent as Whose, ChatRecords as _, Store as _, file, folder};
    let made = |name: &str| {
        let root = TempDir::new(name);
        let agent = Agent::with_identity("main", "aaaaaaaaaaaa", "me@box").unwrap();
        let mut agents = Agents::default();
        agents.add(
            agent.clone(),
            root.join("home"),
            common::flat(root.join("files")),
        );
        let store = Files::new(agents);
        keep(&store, &agent, "log");
        (root, agent, store)
    };
    let (from, agent, here) = made("chat-moves-from");
    let (to, _, there) = made("chat-moves-to");
    let id = here.create_chat(&agent, Some("Trip")).unwrap().id;
    let thread = Thread::new(id.as_str()).unwrap();
    talk(&here, &agent, &thread, 2);
    // As a move does it: read whole through one end's store, each file of
    // the conversation sent, and written through the other end's.
    let whose = Whose {
        id: agent.id().into(),
        owner: "me@box".into(),
    };
    let at = |root: &TempDir| {
        let files = root.join("files");
        std::fs::create_dir_all(&files).unwrap();
        file::Folder::at(&files, &files, agent.id()).unwrap()
    };
    let sent = folder::Conversation {
        thread: thread.name().to_string(),
        events: at(&from)
            .read(&whose, thread.name(), 1)
            .unwrap()
            .iter()
            .map(|e| e.to_string())
            .collect(),
        tools: None,
        chat: at(&from).all().unwrap().pop(),
    };
    let sent = sent
        .files()
        .unwrap()
        .into_iter()
        .map(|(n, b)| (n.to_string(), b))
        .collect();
    let came = folder::Conversation::from_files(&folder::folder_of(thread.name()), &sent)
        .unwrap()
        .unwrap();
    for event in &came.events {
        let event = serde_json::from_str(event).unwrap();
        at(&to).append(&whose, &came.thread, &event).unwrap();
    }
    at(&to).keep(came.chat.as_ref().unwrap()).unwrap();
    assert_eq!(
        texts(&there.read(&agent, &thread).unwrap()),
        ["Question 1", "Answer 2"]
    );
    assert_eq!(
        there.threads(&agent).unwrap(),
        std::slice::from_ref(&thread)
    );
    let listed =
        |store: &Files| serde_json::to_string(&store.list_conversations(&agent).unwrap()).unwrap();
    assert_eq!(listed(&there), listed(&here));
}

/// The owner's chat, begun where new ones are kept in a database, is
/// listed by its opening words and opened once its conversations are moved
/// to its folder, however it's kept there.
#[test]
fn an_owners_chat_moved_out_of_a_database_is_listed_and_opened() {
    with_sqlite();
    for to in [Way::Log, Way::Compact, Way::Driver("sqlite".into())] {
        let (_root, agent, store) = world(&format!("chat-out-{}", to.name()));
        super::changed::placed(&store, &agent, "sqlite", None);
        let thread = Thread::new("chat:mainmainmain").unwrap();
        for mut event in [said(1, "Where to?"), answer(2, "Rome")] {
            event.name_message().unwrap();
            store.append(&agent, &thread, &event, &[]).unwrap();
        }
        let listed = || {
            let chats = store.list_conversations(&agent).unwrap().chats;
            serde_json::to_value(&chats).unwrap()
        };
        let had = listed();
        assert_eq!(had[0]["opening"], "Where to?");
        keep(&store, &agent, "log");
        let moves = store.move_conversations(&agent, &to).unwrap();
        assert!(moves.failed.is_empty(), "{:?}", moves.failed);
        assert_eq!(listed(), had, "{}", to.name());
        let opened = store.history(&agent, &thread).unwrap();
        assert_eq!(opened.messages.len(), 2, "{}", to.name());
    }
}
