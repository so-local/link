//! A conversation's folder: its own files only, never through a link.

use super::*;

/// Where an agent's conversations are kept off this machine, nothing
/// of one is written to its disk: a turn asked to end, and an answer
/// of a crashed turn, are held in memory, and the tools it was
/// narrowed to are the store's alone. Its store unreachable, its tools
/// are an error, never every tool.
#[test]
fn a_conversation_kept_off_the_machine_leaves_nothing_on_its_disk() {
    use link_store_contract::storage::{Collection, Place, Places, StorageAt};
    let (root, agents) = world("off");
    let (main, other) = (Agent::new("main").unwrap(), Agent::new("other").unwrap());
    let places = Places(
        [(
            Collection::Conversations,
            Place {
                place: "nowhere".into(),
                overridden: true,
            },
        )]
        .into(),
    );
    let config = Config {
        endpoint_key: Some("key".to_string().into()),
        storage: Some(StorageAt {
            chats: Vec::new(),
            places,
            socket: Some(root.join("storage.sock")),
        }),
        ..Config::default()
    };
    let store = Files::new(agents).holding(&main, config);
    let thread = Thread::new("task:aaaaaaaaaaaa").unwrap();
    let another = Thread::new("telegram:42").unwrap();

    store.interrupt_turn(&main, &thread).unwrap();
    assert!(store.interrupted(&main, &thread));
    assert!(!store.interrupted(&main, &another));
    assert!(!store.interrupted(&other, &thread));

    store.set_recovered(&main, &thread, 3.into()).unwrap();
    assert_eq!(store.recovered(&main), [(thread.clone(), 3.into())]);
    store.drop_recovered(&main, &thread, 2.into()).unwrap();
    assert_eq!(store.recovered(&main), [(thread.clone(), 3.into())]);
    assert_eq!(store.take_recovered(&main), [(thread.clone(), 3.into())]);
    assert!(store.take_recovered(&main).is_empty());
    // Each kept beside the others, once, and let go alone.
    for seq in [9, 4, 7, 4] {
        store.set_recovered(&main, &thread, seq.into()).unwrap();
    }
    store.drop_recovered(&main, &thread, 7.into()).unwrap();
    let both = [(thread.clone(), 4.into()), (thread.clone(), 9.into())];
    assert_eq!(store.recovered(&main), both);
    store.drop_recovered(&main, &thread, 9.into()).unwrap();
    store.drop_recovered(&main, &thread, 4.into()).unwrap();
    assert!(store.recovered(&main).is_empty());
    // As many as a machine's own file keeps, the newest.
    for seq in 1..=RECOVERED_MOST as u64 + 5 {
        store.set_recovered(&main, &thread, seq.into()).unwrap();
    }
    let kept = store.recovered(&main);
    assert_eq!(kept.len(), RECOVERED_MOST);
    assert_eq!(kept[0], (thread.clone(), 6.into()));

    // A store bridge that answers nothing: refused, not widened. (One
    // not there yet is waited for, as it starts beside the harness.)
    std::fs::create_dir_all(&root).unwrap();
    let bridge = std::os::unix::net::UnixListener::bind(root.join("storage.sock")).unwrap();
    std::thread::spawn(move || {
        for call in bridge.incoming() {
            drop(call);
        }
    });
    assert!(store.tools(&main, &thread).is_err());
    // Settings that can't be read: never guessed as on this machine.
    std::fs::create_dir_all(root.join("other/home")).unwrap();
    std::fs::write(root.join("other/home/config.json"), "not settings").unwrap();
    assert!(store.tools(&other, &thread).is_err());
    store.interrupt_turn(&other, &thread).unwrap();
    assert!(!root.join("other/files").exists());
    let tools = ["memory__search".to_string()];
    assert!(store.narrow_tools(&main, &thread, &tools).is_err());

    assert!(
        !root.join("main").exists(),
        "{:?}",
        std::fs::read_dir(&root).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>())
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Nothing planted in a conversation's folder is followed, waited
/// on, or read past its size: a link, a pipe, a huge file.
#[test]
fn a_conversation_reads_only_its_own_files() {
    let (root, agents) = world("planted");
    let store = Files::new(agents);
    let main = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    store.append(&main, &thread, &said(1, "Hi"), &[]).unwrap();
    let folder = root.join("main/data/chats/telegram-42");
    let elsewhere = root.join("elsewhere.json");
    std::fs::write(&elsewhere, serde_json::to_vec(&said(1, "Hi")).unwrap()).unwrap();
    let log = folder.join(LOG);
    let kept = root.join("kept.jsonl");
    std::fs::rename(&log, &kept).unwrap();

    std::os::unix::fs::symlink(&kept, &log).unwrap();
    let err = store.read(&main, &thread).unwrap_err();
    assert!(format!("{err:#}").contains("a link"), "{err:#}");
    // Read on from a number, or written, too.
    let err = store.read_from(&main, &thread, 1).unwrap_err();
    assert!(format!("{err:#}").contains("a link"), "{err:#}");
    let err = store
        .append(&main, &thread, &said(2, "x"), &[])
        .unwrap_err();
    assert!(format!("{err:#}").contains("a link"), "{err:#}");
    assert_eq!(std::fs::read_to_string(&kept).unwrap().lines().count(), 1);
    std::fs::remove_file(&log).unwrap();

    fifo(&log);
    let err = store.read(&main, &thread).unwrap_err();
    assert!(format!("{err:#}").contains("not a regular file"), "{err:#}");
    let err = store
        .append(&main, &thread, &said(2, "x"), &[])
        .unwrap_err();
    assert!(format!("{err:#}").contains("not a regular file"), "{err:#}");
    std::fs::remove_file(&log).unwrap();

    let huge = std::fs::File::create(&log).unwrap();
    huge.set_len(EVENT_MAX + 2).unwrap();
    let err = store.read(&main, &thread).unwrap_err();
    assert!(format!("{err:#}").contains("larger than"), "{err:#}");
    let err = store
        .append(&main, &thread, &said(2, "x"), &[])
        .unwrap_err();
    assert!(format!("{err:#}").contains("larger than"), "{err:#}");
    std::fs::rename(&kept, &log).unwrap();
    let line = link_files::saved::line(&said(1, "Hi")).unwrap();
    std::fs::write(&log, line).unwrap();

    // A link for the copy, in the agent's own folder, is replaced, not
    // written through.
    let folder = root.join("main/own/chats/telegram-42");
    std::fs::remove_file(folder.join(MARKDOWN)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder.join(MARKDOWN)).unwrap();
    let answer = Event {
        seq: 2,
        role: event::ASSISTANT.into(),
        text: "Hello".into(),
        ..Event::default()
    };
    store.append(&main, &thread, &answer, &[]).unwrap();
    assert!(
        !std::fs::symlink_metadata(folder.join(MARKDOWN))
            .unwrap()
            .is_symlink()
    );
    assert!(
        std::fs::read_to_string(folder.join(MARKDOWN))
            .unwrap()
            .contains("Hello")
    );
    let copied: Event = serde_json::from_slice(&std::fs::read(&elsewhere).unwrap()).unwrap();
    assert_eq!(copied.text, "Hi");
    let _ = std::fs::remove_dir_all(&root);
}

/// A conversation's folder that's a link is refused, and what it
/// points to is left as it was.
#[test]
fn a_linked_conversation_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let (root, agents) = world("linked");
    let store = Files::new(agents);
    let main = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let target = root.join("target");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).unwrap();
    let conversations = root.join("main/data/chats");
    std::fs::create_dir_all(&conversations).unwrap();
    std::os::unix::fs::symlink(&target, conversations.join("telegram-42")).unwrap();
    let err = store
        .append(&main, &thread, &said(1, "Hi"), &[])
        .unwrap_err();
    assert!(format!("{err:#}").contains("is a link"), "{err:#}");
    assert!(store.read(&main, &thread).is_err());
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    let mode = std::fs::metadata(&target).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    // The folder of every conversation, too.
    std::fs::remove_file(conversations.join("telegram-42")).unwrap();
    std::fs::remove_dir(&conversations).unwrap();
    std::os::unix::fs::symlink(&target, &conversations).unwrap();
    assert!(store.append(&main, &thread, &said(1, "Hi"), &[]).is_err());
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    // And the agent's data, opened by its path alone (the folder it's in
    // may be one a sandbox doesn't give): its last part a link.
    let data = root.join("main/data");
    std::fs::remove_dir_all(&data).unwrap();
    std::os::unix::fs::symlink(&target, &data).unwrap();
    let err = store
        .append(&main, &thread, &said(1, "Hi"), &[])
        .unwrap_err();
    assert!(format!("{err:#}").contains("is a link"), "{err:#}");
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    // Its own folder a link: the event is kept, and its copy never
    // written through it.
    std::fs::remove_file(&data).unwrap();
    let own = root.join("main/own");
    let _ = std::fs::remove_dir_all(&own);
    std::os::unix::fs::symlink(&target, &own).unwrap();
    store.append(&main, &thread, &said(1, "Hi"), &[]).unwrap();
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// A folder on the way swapped for a link (by a `run` call), the
/// conversation's or the folder of every conversation: a read or a
/// write after the swap is refused, and one through a folder held
/// before it stays in that folder, never reaching the link's target.
#[test]
fn a_folder_swapped_for_a_link_is_never_followed() {
    let (root, agents) = world("swapped");
    let store = Files::new(agents);
    let main = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let target = root.join("target");
    let empty = |target: &Path| std::fs::read_dir(target).unwrap().count() == 0;
    let conversations = root.join("main/data/chats");
    for swapped in [conversations.join("telegram-42"), conversations.clone()] {
        let _ = std::fs::remove_dir_all(&conversations);
        std::fs::create_dir_all(&target).unwrap();
        store.append(&main, &thread, &said(1, "Hi"), &[]).unwrap();
        let held = store.folder(&main, &thread, false).unwrap().unwrap();
        let moved = root.join("moved");
        std::fs::rename(&swapped, &moved).unwrap();
        std::os::unix::fs::symlink(&target, &swapped).unwrap();
        // Held before: written where it was, never through the link.
        held.write(TOOLS, b"[]").unwrap();
        assert!(empty(&target));
        let inside = moved.join(match swapped == conversations {
            true => "telegram-42/tools.json",
            false => "tools.json",
        });
        assert_eq!(std::fs::read(inside).unwrap(), b"[]");
        // Opened after: refused, read or written.
        let err = store.read(&main, &thread).unwrap_err();
        assert!(format!("{err:#}").contains("is a link"), "{err:#}");
        assert!(store.append(&main, &thread, &said(2, "x"), &[]).is_err());
        assert!(store.last_events(&main, &thread, 4).is_err());
        assert!(store.tools(&main, &thread).is_err());
        let tools = ["memory__search".to_string()];
        assert!(store.narrow_tools(&main, &thread, &tools).is_err());
        assert!(store.take_turn(&main, &thread, "a").is_err());
        assert!(store.interrupt_turn(&main, &thread).is_err());
        assert!(store.set_recovered(&main, &thread, 1.into()).is_err());
        assert!(!store.turn_running(&main, &thread));
        assert!(!store.interrupted(&main, &thread));
        assert!(store.recovered(&main).is_empty());
        assert!(store.lapsed_turns(&main).is_empty());
        assert!(empty(&target));
        std::fs::remove_file(&swapped).unwrap();
        std::fs::remove_dir_all(&moved).unwrap();
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// One agent's turn can't read or write another's conversation: the
/// same thread is two conversations, each in its agent's own folder,
/// and no thread names a path out of it.
#[test]
fn one_agent_cannot_reach_anothers_conversation() {
    let (root, agents) = world("apart");
    let store = Files::new(agents);
    let (main, other) = (Agent::new("main").unwrap(), Agent::new("other").unwrap());
    let thread = Thread::new("telegram:42").unwrap();
    store
        .append(&main, &thread, &said(1, "main's secret"), &[])
        .unwrap();
    assert!(store.read(&other, &thread).unwrap().is_empty());
    store
        .append(&other, &thread, &said(1, "other's"), &[])
        .unwrap();
    assert_eq!(store.read(&main, &thread).unwrap()[0].text, "main's secret");
    assert_eq!(store.read(&other, &thread).unwrap()[0].text, "other's");
    for sneaky in ["../../main/own/chats/telegram-42", "..", "a/b"] {
        assert!(Thread::new(sneaky).is_err(), "{sneaky}");
    }
    // An agent this process doesn't answer for has nothing.
    let stranger = Agent::new("stranger").unwrap();
    assert!(store.read(&stranger, &thread).is_err());
    assert!(
        store
            .append(&stranger, &thread, &said(1, "x"), &[])
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A move cut off between any two of its steps is finished by the next
/// one, or by the conversation's next message, whichever comes first:
/// its events, its parts and the tools it was narrowed to are as they
/// were.
#[test]
fn a_move_cut_off_midway_loses_nothing() {
    const ASIDE: &str = ".moved-telegram-42";
    const MAKING: &str = ".moving-telegram-42";
    for in_place in [false, true] {
        for message_first in [true, false] {
            let case = format!("in place {in_place}, message first {message_first}");
            let (root, agents) = world("midway");
            let agent = Agent::new("main").unwrap();
            let thread = Thread::new("telegram:42").unwrap();
            let store = Files::new(agents.clone());
            store
                .append(&agent, &thread, &said(1, "kept"), &[])
                .unwrap();
            let tools = vec!["memory__search".to_string()];
            store.narrow_tools(&agent, &thread, &tools).unwrap();
            let chats = agents.paths(&agent).unwrap().events;
            let folder = chats.join("telegram-42");
            std::fs::create_dir(folder.join("parts")).unwrap();
            std::fs::write(folder.join("parts/1.png"), "png").unwrap();
            // As each step leaves it: the one it was moved aside and the
            // one made beside it, then that one in its place.
            std::fs::rename(&folder, chats.join(ASIDE)).unwrap();
            std::fs::create_dir(chats.join(MAKING)).unwrap();
            if in_place {
                let made = Held::root(&chats.join(MAKING), false).unwrap().unwrap();
                frames::start(&made, thread.name()).unwrap();
                let line = link_files::saved::line(&said(1, "kept")).unwrap();
                frames::append(&made, 1, &line, false).unwrap();
                std::fs::rename(chats.join(MAKING), &folder).unwrap();
            }
            let store = Files::new(agents);
            if message_first {
                let read = store.read(&agent, &thread).unwrap();
                assert_eq!(read.len(), 1, "{case}");
                store
                    .append(&agent, &thread, &said(2, "more"), &[])
                    .unwrap();
            }
            let done = store.move_conversations(&agent, &Way::Compact).unwrap();
            assert!(done.failed.is_empty(), "{:?}", done.failed);
            let read = store.read(&agent, &thread).unwrap();
            assert_eq!(read.len(), 1 + usize::from(message_first), "{case}");
            assert_eq!(store.tools(&agent, &thread).unwrap(), Some(tools), "{case}");
            assert!(folder.join("parts/1.png").exists(), "{case}");
            assert_eq!(store.threads(&agent).unwrap(), [thread], "{case}");
            let left = std::fs::read_dir(&chats).unwrap().count();
            assert_eq!(left, 1, "{case}");
            drop(root);
        }
    }
}

/// A list of conversations leaves out one that can't be read, and what
/// takes them all, a move or an export, fails on it.
#[test]
fn a_list_leaves_out_what_a_move_fails_on() {
    let (root, agents) = world("listed");
    let store = Files::new(agents.clone());
    let main = Agent::new("main").unwrap();
    for name in ["telegram:42", "chat:mainmainmain"] {
        let thread = Thread::new(name).unwrap();
        store.append(&main, &thread, &said(1, "Hi"), &[]).unwrap();
    }
    // No conversation's folder has such a name.
    let chats = root.join("main/data/chats");
    std::fs::create_dir(chats.join("not a thread")).unwrap();
    std::fs::copy(
        chats.join("telegram-42/events.jsonl"),
        chats.join("not a thread/events.jsonl"),
    )
    .unwrap();
    assert!(store.threads(&main).is_err(), "all of them, or an error");
    assert_eq!(store.list_conversations(&main).unwrap().chats.len(), 1);
    let harness = crate::turn::Harness::new(agents.clone(), std::sync::Arc::new(store)).unwrap();
    assert_eq!(harness.threads(&main).unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&root);
}

/// Looking through an agent's conversations holds one of their folders
/// open at a time, however many there are, so none is past the machine's
/// limit of open files.
#[cfg(target_os = "linux")]
#[test]
fn conversations_are_looked_through_one_folder_at_a_time() {
    let (root, agents) = world("each-folder");
    let store = Files::new(agents);
    let main = Agent::new("main").unwrap();
    for n in 0..40 {
        let thread = Thread::new(&format!("telegram:{n}")).unwrap();
        store
            .append(&main, &thread, &said(1, "hello"), &[])
            .unwrap();
    }
    let open = || {
        std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok())
            .filter(|at| at.starts_with(&root))
            .count()
    };
    let (mut looked, mut most) = (0, 0);
    for _held in store.each_folder(&main) {
        looked += 1;
        most = most.max(open());
    }
    assert_eq!(looked, 40);
    // Theirs, and the one looked at.
    assert!(most <= 2, "{most} folders open at once");
    let _ = std::fs::remove_dir_all(&root);
}

/// A move stopped at any of its steps, and in the middle of removing the
/// old folder, is finished by the next: what was said since stays, the
/// narrower of its tools too, and no other conversation waits on it.
#[test]
fn a_move_stopped_at_any_step_is_finished_by_the_next() {
    use super::super::moving::crash;
    for (from, to) in [(Way::Log, Way::Compact), (Way::Compact, Way::Log)] {
        // What of the old folder was removed when it stopped.
        for removed in 0..3 {
            let mut stops = 0;
            loop {
                let case = format!("{from:?}, stopped at {stops}, {removed} removed");
                let (root, agents) = world("stopped");
                let agent = Agent::new("main").unwrap();
                let thread = Thread::new("telegram:42").unwrap();
                let other = Thread::new("telegram:77").unwrap();
                let chats = agents.paths(&agent).unwrap().events;
                let store = Files::new(agents.clone());
                for thread in [&thread, &other] {
                    if from == Way::Compact {
                        let folder = store.made(&agent, thread).unwrap();
                        frames::start(&folder, thread.name()).unwrap();
                    }
                    store.append(&agent, thread, &said(1, "kept"), &[]).unwrap();
                }
                let tools = ["a__a".to_string(), "b__b".to_string()];
                store.narrow_tools(&agent, &thread, &tools).unwrap();
                let folder = chats.join("telegram-42");
                std::fs::create_dir(folder.join("parts")).unwrap();
                std::fs::write(folder.join("parts/1.png"), "png").unwrap();
                crash::at(Some(stops));
                let first = store.move_conversations(&agent, &to).unwrap();
                crash::at(None);
                let old = chats.join(".moved-telegram-42");
                if first.failed.is_empty() {
                    assert!(stops > 6, "{case}");
                    drop(root);
                    break;
                }
                // Removed last of all, its events first or last.
                let whole = folder.exists() && folder.join("parts/1.png").exists();
                if removed > 0 && old.exists() && whole {
                    for name in [LOG, "events.zst"] {
                        let _ = std::fs::remove_file(old.join(name));
                    }
                    if removed > 1 {
                        std::fs::remove_dir_all(&old).unwrap();
                        std::fs::create_dir(&old).unwrap();
                    }
                }
                let store = Files::new(agents);
                store
                    .append(&agent, &thread, &said(2, "more"), &[])
                    .unwrap();
                store.narrow_tools(&agent, &thread, &tools[..1]).unwrap();
                std::fs::create_dir_all(folder.join("parts")).unwrap();
                std::fs::write(folder.join("parts/2.png"), "png").unwrap();
                let next = store.move_conversations(&agent, &to).unwrap();
                assert!(next.failed.is_empty(), "{case}: {:?}", next.failed);
                for (thread, events) in [(&thread, 2), (&other, 1)] {
                    let read = store.read(&agent, thread).unwrap();
                    assert_eq!(read.len(), events, "{case}");
                    let kept = store.folder(&agent, thread, false).unwrap().unwrap();
                    assert_eq!(kept_in(&kept).unwrap().as_ref(), Some(&to), "{case}");
                    assert!(kept.kind("thread.json").is_none() || stops > 6, "{case}");
                }
                let kept = store.tools(&agent, &thread).unwrap().unwrap();
                assert_eq!(kept, tools[..1], "{case}");
                for part in ["parts/1.png", "parts/2.png"] {
                    assert!(folder.join(part).exists(), "{case}: {part}");
                }
                assert_eq!(std::fs::read_dir(&chats).unwrap().count(), 2, "{case}");
                stops += 1;
                drop(root);
            }
        }
    }
}

/// One conversation whose move can't be finished stops no other's.
#[test]
fn a_move_that_cant_be_finished_stops_no_other() {
    let (root, agents) = world("stuck");
    let agent = Agent::new("main").unwrap();
    let chats = agents.paths(&agent).unwrap().events;
    let store = Files::new(agents);
    let thread = Thread::new("telegram:77").unwrap();
    store
        .append(&agent, &thread, &said(1, "kept"), &[])
        .unwrap();
    // Its new folder holds nothing it can be read from.
    std::fs::create_dir(chats.join("telegram-42")).unwrap();
    std::fs::create_dir(chats.join(".moved-telegram-42")).unwrap();
    let done = store.move_conversations(&agent, &Way::Compact).unwrap();
    assert_eq!(done.moved, [(thread, Way::Log)]);
    assert_eq!(done.failed.len(), 1);
    assert_eq!(done.failed[0].0, "telegram-42");
    drop(root);
}

/// A conversation deleted after its move was cut off is gone: nothing the
/// move left beside it is put back.
#[test]
fn a_deletion_takes_what_a_move_left() {
    let (root, agents) = world("deleted");
    let agent = Agent::new("main").unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let chats = agents.paths(&agent).unwrap().events;
    let store = Files::new(agents);
    for left in [".moved-telegram-42", ".moving-telegram-42"] {
        store
            .append(&agent, &thread, &said(1, "secret"), &[])
            .unwrap();
        std::fs::create_dir(chats.join(left)).unwrap();
        let log = chats.join("telegram-42").join(LOG);
        std::fs::copy(log, chats.join(left).join(LOG)).unwrap();
        // As one kept off the machine holds what's still to send.
        let key = (agent.clone(), thread.clone());
        store.marks().recovered.insert(key, vec![1.into()]);
        let sent = Repeat::Delivery("d-1".to_string().try_into().unwrap());
        assert!(store.first_of(&agent, &thread, &sent).unwrap().is_none());
        assert_eq!(store.firsts.held().0, 1, "{left}");
        store.erase(&agent, &thread).unwrap();
        assert!(store.marks().recovered.is_empty(), "{left}");
        assert_eq!(store.firsts.held(), (0, 0), "{left}");
        assert!(store.read(&agent, &thread).unwrap().is_empty(), "{left}");
        assert_eq!(std::fs::read_dir(&chats).unwrap().count(), 0, "{left}");
    }
    drop(root);
}

/// An agent that starts after its move was cut off, the new folder in
/// place, has at once all the old one held: a photo, an answer still to
/// send and its tools, with no other move.
#[test]
fn a_start_finishes_a_move_cut_off() {
    use super::super::moving::crash;
    // Each step after the new folder is in place, up to the last.
    for stop in 3.. {
        let (root, agents) = world("start");
        let agent = Agent::new("main").unwrap();
        let thread = Thread::new("telegram:42").unwrap();
        let store = Files::new(agents.clone());
        store
            .append(&agent, &thread, &said(1, "kept"), &[])
            .unwrap();
        let chats = agents.paths(&agent).unwrap().events;
        let folder = chats.join("telegram-42");
        std::fs::create_dir(folder.join("parts")).unwrap();
        std::fs::write(folder.join("parts/1.png"), "png").unwrap();
        std::fs::write(folder.join("unsent.json"), "{}").unwrap();
        crash::at(Some(stop));
        let first = store.move_conversations(&agent, &Way::Compact).unwrap();
        crash::at(None);
        if first.failed.is_empty() {
            assert!(stop > 6, "stopped at {stop}");
            break;
        }
        let store = Files::new(agents);
        store.finish_cut_moves(&agent);
        for file in ["parts/1.png", "unsent.json"] {
            assert!(folder.join(file).exists(), "stopped at {stop}: {file}");
        }
        assert_eq!(store.read(&agent, &thread).unwrap().len(), 1, "{stop}");
        assert_eq!(std::fs::read_dir(&chats).unwrap().count(), 1, "{stop}");
        drop(root);
    }
}

/// Each list of kept answers that isn't one is put aside under a name of
/// its own, and one that only can't be read now is left where it is.
#[test]
fn a_list_of_kept_answers_is_put_aside_only_when_it_isnt_one() {
    let root = link_test_kit::TempDir::new("kept-aside");
    let main = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(
        main.clone(),
        root.join("home"),
        crate::agent::Folder::flat(&root.join("files")),
    );
    let store = Files::new(agents);
    let thread = Thread::new("telegram:42").unwrap();
    let folder = store.made(&main, &thread).unwrap();
    let named = |start: &str| {
        let names = folder.names().unwrap();
        names.into_iter().filter(|n| n.starts_with(start)).count()
    };
    let too_long = "x".repeat(RECOVERED_MAX as usize + 1);
    let not_ones = ["{", r#"{"thread":"telegram:7","kept":[]}"#, &too_long];
    for (n, not_one) in not_ones.iter().enumerate() {
        folder.write(RECOVERED, not_one.as_bytes()).unwrap();
        store.set_recovered(&main, &thread, 3.into()).unwrap();
        assert_eq!(store.recovered(&main), [(thread.clone(), 3.into())]);
        assert_eq!(named("turn.recovered.unreadable"), n + 1);
    }
    // In its place what can't be read as a file: nothing is moved.
    folder.remove(RECOVERED).unwrap();
    std::fs::create_dir(folder.at(RECOVERED)).unwrap();
    assert!(store.set_recovered(&main, &thread, 4.into()).is_err());
    assert!(store.take_recovered(&main).is_empty());
    assert!(folder.at(RECOVERED).is_dir());
    assert_eq!(named("turn.recovered."), 3);
}
