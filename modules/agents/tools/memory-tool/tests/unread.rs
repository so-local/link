//! What memory can't read: said, tried again, and never taken as deleted.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use link_memory_tool::Index;

use super::index::{folder, memory, write};

/// A folder memory can't read now isn't one that was deleted: what it
/// indexed there is still found, memory says which folder and why, and
/// the rest is brought up to date.
#[test]
fn a_folder_that_cant_be_read_is_never_taken_as_deleted() {
    let root = memory("unreadable");
    write(&root, "memory/top.md", "A shed for the bicycles.\n");
    ordinarily(&root, |root| {
        let mut index = Index::open(root, None).unwrap();
        index.refresh().unwrap();
        // Not opened at all, or opened and nothing in it looked at (0o400).
        for (closed, shut, named) in [
            ("memory/notes", 0o000, "memory/notes"),
            ("memory/notes", 0o400, "memory/notes"),
            ("memory", 0o000, "memory"),
            ("chats", 0o000, "chats"),
            ("chats/telegram-42", 0o400, "chats/telegram-42"),
        ] {
            let mode = |mode| {
                std::fs::set_permissions(root.join(closed), std::fs::Permissions::from_mode(mode))
                    .unwrap()
            };
            mode(shut);
            let refreshed = index.refresh();
            let status = index.status();
            mode(0o700);
            assert_eq!(refreshed.unwrap().removed, 0, "{closed}");
            for (word, found) in [("tomatoes", 2), ("accountant", 1), ("bicycles", 1)] {
                assert_eq!(index.search(word, None, 10).unwrap().len(), found, "{word}");
            }
            let said = format!("{:?}", status.unwrap().notices);
            assert!(said.contains(&format!("{named} can't be read")), "{said}");
        }
        // Read again, nothing is said, and what's gone is gone.
        std::fs::remove_file(root.join("memory/top.md")).unwrap();
        assert_eq!(index.refresh().unwrap().removed, 1);
        assert!(index.status().unwrap().notices.is_empty());
    });
}

/// `test` as a user whose right to `root` its modes say, root or not.
fn ordinarily(root: &Path, test: impl FnOnce(&Path)) {
    #[cfg(target_os = "linux")]
    link_test_kit::users::as_ordinary(root, || test(root));
    #[cfg(not(target_os = "linux"))]
    if link_test_kit::gate::ordinary() {
        test(root);
    }
}

/// Many folders that can't be read are counted, not each named, with a
/// long name's middle left out; what was indexed in every one stays.
#[test]
fn many_unread_folders_are_counted_and_the_first_named() {
    let root = folder("many-unread");
    let long = "n".repeat(200);
    let at = |n: usize| format!("memory/{n:03}-{long}");
    for n in 0..60 {
        write(
            &root,
            &format!("{}/a.md", at(n)),
            &format!("Shed {n} is for the bicycles.\n"),
        );
    }
    ordinarily(&root, |root| {
        let mut index = Index::open(root, None).unwrap();
        index.refresh().unwrap();
        let mode = |mode| {
            for n in 0..60 {
                std::fs::set_permissions(root.join(at(n)), std::fs::Permissions::from_mode(mode))
                    .unwrap();
            }
        };
        mode(0o000);
        let refreshed = index.refresh();
        let status = index.status();
        // What it says counts in a search's size: fewer results beside it.
        let found = |tokens: usize| {
            let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "search",
                    "arguments": {"query": "bicycles", "limit": 50, "tokens": tokens}}});
            let said = link_memory_tool::mcp::answer(&index, &call.to_string()).unwrap();
            assert_eq!(said["result"]["isError"], serde_json::Value::Null, "{said}");
            let said = &said["result"]["structuredContent"];
            (
                said["results"].as_array().unwrap().len(),
                said.to_string().len() / 4,
            )
        };
        let (every, _) = found(6000);
        let (some, size) = found(1500);
        mode(0o700);
        assert_eq!(refreshed.unwrap().removed, 0);
        let notices = status.unwrap().notices;
        assert_eq!(notices.len(), 6, "{notices:?}");
        assert!(notices.iter().all(|said| said.len() < 300), "{notices:?}");
        assert!(notices[5].starts_with("each of 55 more can't be read"));
        // Each is found as it was, its text not read.
        assert!(every > 20, "{every} found");
        assert!(some > 1 && size <= 1600, "{some} results in {size} tokens");
    });
}

/// A file that can't be read now is indexed once it can, and isn't tried
/// again at every turn until then.
#[test]
fn a_file_that_cant_be_read_is_tried_again_later() {
    let root = memory("file-unread");
    ordinarily(&root, |root| {
        let mut index = Index::open(root, None).unwrap();
        index.refresh().unwrap();
        let shed = root.join("memory/shed.md");
        std::fs::write(&shed, "A shed for the bicycles.\n").unwrap();
        let mode = |mode| {
            std::fs::set_permissions(&shed, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o000);
        index.refresh().unwrap();
        assert!(!index.waiting(), "tried again at once");
        let status = index.status().unwrap();
        assert_eq!(status.indexing.map(|left| left.waiting), Some(1));
        mode(0o600);
        index.refresh().unwrap();
        assert_eq!(index.search("bicycles", None, 10).unwrap().len(), 1);
    });
}
