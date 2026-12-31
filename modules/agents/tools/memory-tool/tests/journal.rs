//! The change journal: calls never list the folder, and a file written
//! is noted by the folder's watch and found by the next search, with no
//! walk.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use link_memory_tool::index::{Journal, Watch};
use link_memory_tool::serve::Served;
use link_memory_tool::tree::{self, Files, Found, Read, Tree};
use link_memory_tool::{Index, mcp};
use serde_json::{Value, json};

/// A folder whose listings are counted.
struct Counted {
    folder: tree::Folder,
    listed: Arc<AtomicUsize>,
}

impl Tree for Counted {
    fn list(
        &mut self,
        known: &dyn Fn(&str) -> Option<(i64, i64)>,
    ) -> anyhow::Result<BTreeMap<String, Found>> {
        self.listed.fetch_add(1, Ordering::SeqCst);
        self.folder.list(known)
    }

    fn read(&mut self, path: &str, found: &Found) -> anyhow::Result<Option<Read>> {
        self.folder.read(path, found)
    }

    fn files(&self) -> Arc<dyn Files> {
        self.folder.files()
    }

    fn shown(&self) -> &std::path::Path {
        self.folder.shown()
    }

    fn found(&mut self, path: &str) -> Option<anyhow::Result<Option<Found>>> {
        self.folder.found(path)
    }

    fn watch(&self, journal: Arc<Journal>) -> Option<Watch> {
        self.folder.watch(journal)
    }
}

/// The structured answer to tool call `name` with `arguments`.
fn call(session: &mut BufReader<UnixStream>, id: u64, name: &str, arguments: Value) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                         "params": {"name": name, "arguments": arguments}});
    writeln!(session.get_mut(), "{message}").unwrap();
    let mut line = String::new();
    session.read_line(&mut line).unwrap();
    let reply: Value = serde_json::from_str(&line).unwrap();
    reply["result"]["structuredContent"].clone()
}

/// A hundred calls list the folder never; a file written is found by
/// the next search within two seconds, noted by the watch, not walked.
#[test]
fn calls_never_list_and_a_file_written_is_found_soon() {
    let root = link_test_kit::TempDir::new("journal");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    std::fs::write(root.join("memory/boat.md"), "# Boat\n\nNew sails.\n").unwrap();
    let listed = Arc::new(AtomicUsize::new(0));
    let tree = Counted {
        folder: tree::Folder::new(
            link_agent_contract::folder::Folder::flat(&root),
            link_store_contract::store::Agent {
                id: "main".into(),
                owner: String::new(),
            },
        ),
        listed: listed.clone(),
    };
    let index = Index::open_tree(Box::new(tree), Some(&root.join("index.sqlite"))).unwrap();
    let served = Served::start(index, mcp::Options::default());
    let (ours, theirs) = UnixStream::pair().unwrap();
    ours.set_read_timeout(Some(link_test_kit::wait::scaled(Duration::from_secs(10))))
        .unwrap();
    std::thread::scope(|scope| {
        let session = scope.spawn(|| {
            let output = theirs.try_clone().unwrap();
            served.session(BufReader::new(theirs), output)
        });
        let mut session_end = BufReader::new(ours);
        // Its first walk, in the background.
        link_test_kit::wait::eventually("the first walk", Duration::from_secs(10), || {
            let found = call(&mut session_end, 1, "search", json!({"query": "sails"}));
            found["indexing"].is_null().then_some(())
        });
        let walks = listed.load(Ordering::SeqCst);
        assert_eq!(walks, 1);
        for n in 0..100 {
            let (name, arguments) = match n % 3 {
                0 => ("search", json!({"query": "sails"})),
                1 => ("read", json!({"path": "memory/boat.md"})),
                _ => ("list", json!({})),
            };
            let answer = call(&mut session_end, n + 2, name, arguments);
            assert!(answer.is_object(), "{name}: {answer}");
        }
        assert_eq!(listed.load(Ordering::SeqCst), walks, "a call listed");
        std::fs::write(root.join("memory/later.md"), "We fly by zeppelin.\n").unwrap();
        link_test_kit::wait::eventually("the file written found", Duration::from_secs(2), || {
            let found = call(
                &mut session_end,
                200,
                "search",
                json!({"query": "zeppelin"}),
            );
            (found["results"][0]["path"] == "memory/later.md").then_some(())
        });
        assert_eq!(listed.load(Ordering::SeqCst), walks, "found by a walk");
        session_end
            .get_ref()
            .shutdown(std::net::Shutdown::Write)
            .unwrap();
        session.join().unwrap().unwrap();
    });
}

/// A folder whose notes are slow to read, as a large build's are: its
/// first note read says the build's first batch has begun, and each later
/// one is held until a change is noted while it's read, or until it's let
/// go. A file written meanwhile is read at once.
struct Slow {
    folder: tree::Folder,
    journal: std::sync::Mutex<Option<Arc<Journal>>>,
    begun: Arc<std::sync::atomic::AtomicBool>,
    let_go: Arc<std::sync::atomic::AtomicBool>,
}

impl Tree for Slow {
    fn list(
        &mut self,
        known: &dyn Fn(&str) -> Option<(i64, i64)>,
    ) -> anyhow::Result<BTreeMap<String, Found>> {
        self.folder.list(known)
    }

    fn read(&mut self, path: &str, found: &Found) -> anyhow::Result<Option<Read>> {
        if path.contains("/note-") && self.begun.swap(true, Ordering::SeqCst) {
            let journal = self.journal.lock().unwrap().clone();
            let before = journal.as_ref().map_or(0, |j| j.waiting());
            // Held: past its deadline it's read anyway, as the test has
            // failed by then.
            let _ = link_test_kit::wait::within("a change noted", Duration::from_secs(10), || {
                let noted = journal.as_ref().is_some_and(|j| j.waiting() > before);
                (noted || self.let_go.load(Ordering::SeqCst)).then_some(())
            });
        }
        self.folder.read(path, found)
    }

    fn files(&self) -> Arc<dyn Files> {
        self.folder.files()
    }

    fn shown(&self) -> &std::path::Path {
        self.folder.shown()
    }

    fn found(&mut self, path: &str) -> Option<anyhow::Result<Option<Found>>> {
        self.folder.found(path)
    }

    fn watch(&self, journal: Arc<Journal>) -> Option<Watch> {
        *self.journal.lock().unwrap() = Some(journal.clone());
        self.folder.watch(journal)
    }
}

/// Lets the slow folder's reads go when dropped, whatever the test did.
struct LetGo(Arc<std::sync::atomic::AtomicBool>);

impl Drop for LetGo {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A file written while a build's batch is being written is found by a
/// search within two seconds, however long the rest of that batch would
/// take: the batch stops at the file it's reading, and the file noted is
/// written next, in a batch of its own.
#[test]
fn a_file_written_during_a_long_batch_is_found_soon() {
    let root = link_test_kit::TempDir::new("journal-batch");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    for i in 0..20 {
        std::fs::write(
            root.join(format!("memory/note-{i}.md")),
            format!("# Note {i}\n\nThe word is word{i}.\n"),
        )
        .unwrap();
    }
    let begun = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let let_go = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let tree = Slow {
        folder: tree::Folder::new(
            link_agent_contract::folder::Folder::flat(&root),
            link_store_contract::store::Agent {
                id: "main".into(),
                owner: String::new(),
            },
        ),
        journal: std::sync::Mutex::new(None),
        begun: begun.clone(),
        let_go: let_go.clone(),
    };
    let index = Index::open_tree(Box::new(tree), Some(&root.join("index.sqlite"))).unwrap();
    let served = Served::start(index, mcp::Options::default());
    let _let_go = LetGo(let_go);
    let (ours, theirs) = UnixStream::pair().unwrap();
    ours.set_read_timeout(Some(link_test_kit::wait::scaled(Duration::from_secs(10))))
        .unwrap();
    std::thread::scope(|scope| {
        let session = scope.spawn(|| {
            let output = theirs.try_clone().unwrap();
            served.session(BufReader::new(theirs), output)
        });
        let mut session_end = BufReader::new(ours);
        link_test_kit::wait::eventually("the build's first batch", Duration::from_secs(10), || {
            begun.load(Ordering::SeqCst).then_some(())
        });
        std::fs::write(root.join("memory/later.md"), "We fly by zeppelin.\n").unwrap();
        link_test_kit::wait::eventually("the file written found", Duration::from_secs(2), || {
            let found = call(&mut session_end, 1, "search", json!({"query": "zeppelin"}));
            (found["results"][0]["path"] == "memory/later.md").then_some(())
        });
        let listed = call(&mut session_end, 2, "list", json!({}));
        assert!(
            listed["total"].as_u64().is_some_and(|total| total < 21),
            "found before the build ends: {listed}"
        );
        drop(_let_go);
        session_end
            .get_ref()
            .shutdown(std::net::Shutdown::Write)
            .unwrap();
        session.join().unwrap().unwrap();
    });
}

/// `served`'s answer to `list` with `since`, in a session of its own.
fn list_since(served: &Served, since: i64) -> Value {
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "list", "arguments": {"since": since.to_string()}}});
    let mut out = Vec::new();
    served
        .session(format!("{call}\n").as_bytes(), &mut out)
        .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    reply["result"]["structuredContent"].clone()
}

/// Now, in seconds since 1970.
fn now() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.unwrap().as_secs() as i64
}

/// The paths of `list`'s documents or what it says was removed.
fn paths(list: &Value) -> Vec<&str> {
    let items = list.as_array().unwrap();
    items.iter().map(|d| d["path"].as_str().unwrap()).collect()
}

/// `root` served, watched, its notes `a.md` and `b.md` indexed an hour
/// ago as far as memory knows.
fn served_an_hour(root: &std::path::Path) -> Served {
    std::fs::create_dir_all(root.join("memory")).unwrap();
    for name in ["a.md", "b.md"] {
        let path = root.join("memory").join(name);
        std::fs::write(&path, "A note.\n").unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        let file = std::fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
    }
    let kept = root.join("index.sqlite");
    let mut index = Index::open(root, Some(&kept)).unwrap();
    index.refresh().unwrap();
    rusqlite::Connection::open(&kept)
        .unwrap()
        .execute(
            "UPDATE meta SET value = value - 3600 WHERE key = 'first_read'",
            [],
        )
        .unwrap();
    Served::start(index, mcp::Options::default())
}

/// What changed is asked of the folder as it is now: a note added, one
/// changed and one deleted the moment before are all listed, never "none"
/// because the watch's notice of them hadn't been indexed.
#[test]
fn a_list_since_a_time_sees_what_changed_the_moment_before() {
    let root = link_test_kit::TempDir::new("list-now");
    let served = served_an_hour(&root);
    let before = now() - 60;
    // Its writer busy as they change, as it is with another's write.
    let writer = served.writer().lock();
    std::fs::write(root.join("memory/c.md"), "A new note.\n").unwrap();
    std::fs::write(root.join("memory/a.md"), "A note, longer.\n").unwrap();
    std::fs::remove_file(root.join("memory/b.md")).unwrap();
    std::thread::scope(|scope| {
        let list = scope.spawn(|| list_since(&served, before));
        // The list waits for the writer, or answers without it.
        let common = writer.common();
        link_test_kit::wait::eventually("the list asked", Duration::from_secs(10), || {
            (list.is_finished() || common.journal().walk_asked()).then_some(())
        });
        drop(writer);
        let listed = list.join().unwrap();
        let mut changed = paths(&listed["documents"]);
        changed.sort_unstable();
        assert_eq!(changed, ["memory/a.md", "memory/c.md"], "{listed}");
        assert_eq!(paths(&listed["removed"]), ["memory/b.md"], "{listed}");
        assert!(listed["unknown"].is_null(), "{listed}");
    });
}

/// A list the folder isn't read for in time says so: an empty one never
/// reads as nothing changed.
#[test]
fn a_list_the_folder_is_not_read_for_says_so() {
    let root = link_test_kit::TempDir::new("list-late");
    let served = served_an_hour(&root);
    let writer = served.writer().lock();
    std::fs::remove_file(root.join("memory/b.md")).unwrap();
    let listed = list_since(&served, now() - 60);
    drop(writer);
    assert_eq!(listed["indexing"]["walking"], true, "{listed}");
    let unknown = listed["unknown"][0].as_str().unwrap_or_default();
    assert!(unknown.contains("may be missing"), "{listed}");
}

/// Memory that first read the folder after the time asked says what it
/// can't know: a note deleted before it was ever read.
#[test]
fn a_list_since_before_the_first_read_says_what_is_not_known() {
    let root = link_test_kit::TempDir::new("list-first");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    std::fs::write(root.join("memory/a.md"), "A note.\n").unwrap();
    std::fs::write(root.join("memory/gone.md"), "A note.\n").unwrap();
    std::fs::remove_file(root.join("memory/gone.md")).unwrap();
    let index = Index::open(&root, Some(&root.join("index.sqlite"))).unwrap();
    let served = Served::start(index, mcp::Options::default());
    let listed = list_since(&served, now() - 60);
    assert_eq!(paths(&listed["documents"]), ["memory/a.md"], "{listed}");
    let unknown = listed["unknown"][0].as_str().unwrap_or_default();
    assert!(unknown.contains("first read this folder"), "{listed}");
    // Since a time it was reading the folder by, all is known.
    let listed = list_since(&served, now() + 60);
    assert!(listed["unknown"].is_null(), "{listed}");
}
