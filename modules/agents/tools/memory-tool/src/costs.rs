//! What memory's background work costs as what it keeps grows, by counts
//! (files looked at, bytes written, bytes sent), never by time.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::*;
use tree::{Files, Found, Read, Tree};

/// A folder with no watch, that counts the files its walks look at.
struct Unwatched {
    folder: tree::Folder,
    looked: Arc<std::sync::atomic::AtomicUsize>,
    /// The notes it lists and can't read.
    shut: &'static [&'static str],
}

impl Tree for Unwatched {
    fn list(
        &mut self,
        known: &dyn Fn(&str) -> Option<(i64, i64)>,
    ) -> Result<BTreeMap<String, Found>> {
        let found = self.folder.list(known)?;
        self.looked
            .fetch_add(found.len(), std::sync::atomic::Ordering::Relaxed);
        Ok(found)
    }
    fn read(&mut self, path: &str, found: &Found) -> Result<Option<Read>> {
        anyhow::ensure!(!self.shut.contains(&path), "permission denied");
        self.folder.read(path, found)
    }
    fn files(&self) -> Arc<dyn Files> {
        self.folder.files()
    }
    fn shown(&self) -> &Path {
        self.folder.shown()
    }
}

/// `root`'s folder, unwatched, with `count` notes, indexed; and how many
/// files its walks looked at since.
fn unwatched(root: &Path, count: usize) -> (Index, Arc<std::sync::atomic::AtomicUsize>) {
    unwatched_with(root, count, &[])
}

/// [`unwatched`], the notes in `shut` never read.
fn unwatched_with(
    root: &Path,
    count: usize,
    shut: &'static [&'static str],
) -> (Index, Arc<std::sync::atomic::AtomicUsize>) {
    std::fs::create_dir_all(root.join("memory")).unwrap();
    for i in 0..count {
        std::fs::write(root.join(format!("memory/{i}.md")), format!("note {i}\n")).unwrap();
    }
    let looked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tree = Unwatched {
        folder: tree::Folder::new(
            link_agent_contract::folder::Folder::flat(root),
            link_store_contract::store::Agent {
                id: "main".into(),
                owner: String::new(),
            },
        ),
        looked: looked.clone(),
        shut,
    };
    let mut index = Index::open_tree(Box::new(tree), Some(&root.join("index.sqlite"))).unwrap();
    index.refresh().unwrap();
    looked.store(0, std::sync::atomic::Ordering::Relaxed);
    (index, looked)
}

/// Over an idle hour a folder no watch reaches is walked nine times, not
/// each minute; a change found brings the walks back to a minute.
#[test]
fn an_idle_folder_is_walked_less_and_less() {
    // A note that can't be read, found at every walk, is no change.
    for (count, shut) in [
        (10, &[][..]),
        (100, &[]),
        (1000, &[]),
        (10, &["memory/3.md"]),
        (100, &["memory/3.md", "memory/7.md"]),
    ] {
        let root = link_test_kit::TempDir::new("walks");
        let (mut index, looked) = unwatched_with(&root, count, shut);
        let mut idle = Duration::ZERO;
        for _ in 0..60 {
            idle += Duration::from_secs(60);
            index.refreshed = Instant::now().checked_sub(idle);
            if index.due() {
                while index.turn().unwrap() {}
                idle = Duration::ZERO;
            }
        }
        let looked = looked.load(std::sync::atomic::Ordering::Relaxed);
        assert!(
            looked <= 9 * count,
            "{count} files: {looked} looked at in an idle hour"
        );
        std::fs::write(root.join("memory/new.md"), "heron\n").unwrap();
        index.common.changed();
        while index.turn().unwrap() {}
        index.refreshed = Instant::now().checked_sub(Duration::from_secs(60));
        assert!(index.due(), "walked a minute after a change");
    }
}

/// A search finds what changed since the last walk where no watch
/// reaches, however long the next walk is off.
#[test]
fn a_search_walks_first_where_no_watch_reaches() {
    let root = link_test_kit::TempDir::new("walk-first");
    let (index, _) = unwatched(&root, 3);
    let common = index.common();
    let served = serve::Served::start(
        index,
        mcp::Options {
            tokens: mcp::tokens_max(),
        },
    );
    std::fs::write(root.join("memory/new.md"), "The heron is back.\n").unwrap();
    let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "search", "arguments": {"query": "heron"}}});
    let search = || {
        let mut out = Vec::new();
        served
            .session(format!("{call}\n").as_bytes(), &mut out)
            .unwrap();
        String::from_utf8(out).unwrap()
    };
    // Walked a moment ago: answered from what's indexed.
    assert!(!search().contains("memory/new.md"));
    common.walks.age(Duration::from_secs(120));
    let found = search();
    assert!(found.contains("memory/new.md"), "{found}");
}

/// A conversation whose copy memory makes, `text` so far.
struct Growing {
    text: Arc<std::sync::Mutex<Vec<String>>>,
}

const THREAD: &str = "chats/one/conversation.md";

impl Growing {
    fn read_from(&self, from: usize) -> Read {
        let text = self.text.lock().unwrap();
        Read {
            bytes: text[from..].concat().into_bytes(),
            since: Some(tree::Since::Event(text.len() as u64)),
            unreadable: None,
            derived: true,
        }
    }
}

struct Nowhere;

impl Files for Nowhere {
    fn read(&self, _: &str, _: u64) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

impl Tree for Growing {
    fn list(&mut self, _: &dyn Fn(&str) -> Option<(i64, i64)>) -> Result<BTreeMap<String, Found>> {
        let text = self.text.lock().unwrap();
        let found = Found {
            kind: Kind::Conversation,
            size: text.iter().map(String::len).sum::<usize>() as i64,
            modified: text.len() as i64,
            copy: None,
            thread: None,
        };
        Ok([(THREAD.to_string(), found)].into())
    }
    fn read(&mut self, _: &str, _: &Found) -> Result<Option<Read>> {
        Ok(Some(self.read_from(0)))
    }
    fn read_since(&mut self, _: &str, _: &Found, since: tree::Since) -> Result<Option<Read>> {
        Ok(match since {
            tree::Since::Event(from) => Some(self.read_from(from as usize)),
            tree::Since::Byte(_) => None,
        })
    }
    fn files(&self) -> Arc<dyn Files> {
        Arc::new(Nowhere)
    }
    fn shown(&self) -> &Path {
        Path::new("growing")
    }
}

/// A conversation memory keeps the text of writes what it grew by, not
/// the whole of it at each step: twice as long, twice the bytes. And what's
/// kept in pieces reads as it was written.
#[test]
fn a_kept_conversation_writes_only_what_it_grew_by() {
    let mut written = Vec::new();
    for steps in [16, 32, 64] {
        let root = link_test_kit::TempDir::new("grown");
        let file = root.join("index.sqlite");
        let text = Arc::new(std::sync::Mutex::new(vec!["# One\n\n".to_string()]));
        let tree = Growing { text: text.clone() };
        let mut index = Index::open_tree(Box::new(tree), Some(&file)).unwrap();
        index.refresh().unwrap();
        // Each write to the database stays in its log, to be counted.
        index
            .db
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA wal_autocheckpoint = 0;")
            .unwrap();
        for step in 0..steps {
            let line = format!("step {step} says héron and more words. ");
            text.lock()
                .unwrap()
                .push(format!("## Step {step}\n\n{}\n\n", line.repeat(100)));
            index.refresh().unwrap();
        }
        written.push(
            std::fs::metadata(root.join("index.sqlite-wal"))
                .unwrap()
                .len(),
        );
        let whole = text.lock().unwrap().concat().into_bytes();
        let kept = |from, to| source::kept(&index.db, 1, from, to).unwrap().unwrap();
        assert_eq!(kept(0, u64::MAX), whole);
        for from in (0..whole.len()).step_by(24_001) {
            for length in [1, 100, 5000, 20_000] {
                let to = (from + length).min(whole.len());
                assert_eq!(
                    kept(from as u64, to as u64),
                    whole[from..to],
                    "{from}..{to}"
                );
            }
        }
    }
    for pair in written.windows(2) {
        assert!(
            pair[1] < pair[0] * 5 / 2,
            "bytes written at 16, 32 and 64 steps: {written:?}"
        );
    }
}

/// A person's message before its answer adds nothing to a conversation's
/// copy: the answer after it is still read by what it adds.
#[test]
fn a_conversation_that_grew_by_nothing_goes_on_in_pieces() {
    let root = link_test_kit::TempDir::new("grown-empty");
    let text = Arc::new(std::sync::Mutex::new(vec!["# One\n\n".to_string()]));
    let tree = Growing { text: text.clone() };
    let mut index = Index::open_tree(Box::new(tree), Some(&root.join("index.sqlite"))).unwrap();
    index.refresh().unwrap();
    let pieces = |index: &Index| -> i64 {
        index
            .db
            .query_row("SELECT count(*) FROM derived", [], |row| row.get(0))
            .unwrap()
    };
    let mut answers = 0;
    for turn in 0..3 {
        for added in ["".to_string(), format!("## Turn {turn}\n\nA heron.\n\n")] {
            let answered = !added.is_empty();
            text.lock().unwrap().push(added);
            assert_eq!(index.refresh().unwrap().indexed, 1);
            if answered {
                answers += 1;
                // Read whole again, it would be one piece.
                assert_eq!(pieces(&index), 1 + answers, "at turn {turn}");
            }
        }
    }
    let whole = text.lock().unwrap().concat().into_bytes();
    let kept = source::kept(&index.db, 1, 0, u64::MAX).unwrap().unwrap();
    assert_eq!(kept, whole);
}

/// A tree listed only when it's told of a change, as one behind a bridge,
/// whose listings fail while `down`.
struct Told {
    folder: tree::Folder,
    down: Arc<std::sync::atomic::AtomicBool>,
    listed: Arc<std::sync::atomic::AtomicUsize>,
}

impl Tree for Told {
    fn list(
        &mut self,
        known: &dyn Fn(&str) -> Option<(i64, i64)>,
    ) -> Result<BTreeMap<String, Found>> {
        self.listed
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        anyhow::ensure!(
            !self.down.load(std::sync::atomic::Ordering::SeqCst),
            "the bridge is away"
        );
        self.folder.list(known)
    }
    fn read(&mut self, path: &str, found: &Found) -> Result<Option<Read>> {
        self.folder.read(path, found)
    }
    fn on_change(&self) -> bool {
        true
    }
    fn files(&self) -> Arc<dyn Files> {
        self.folder.files()
    }
    fn shown(&self) -> &Path {
        self.folder.shown()
    }
}

/// A change told of is found though the listing for it failed: listed
/// again after a while, never at each turn.
#[test]
fn a_change_whose_listing_failed_is_listed_again() {
    use std::sync::atomic::Ordering::SeqCst;
    let root = link_test_kit::TempDir::new("told");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let listed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tree = Told {
        folder: tree::Folder::new(
            link_agent_contract::folder::Folder::flat(&root),
            link_store_contract::store::Agent {
                id: "main".into(),
                owner: String::new(),
            },
        ),
        down: down.clone(),
        listed: listed.clone(),
    };
    let mut index = Index::open_tree(Box::new(tree), Some(&root.join("index.sqlite"))).unwrap();
    while index.turn().unwrap() {}
    std::fs::write(root.join("memory/new.md"), "The heron is back.\n").unwrap();
    down.store(true, SeqCst);
    listed.store(0, SeqCst);
    index.common.noted("memory/new.md");
    index.common.changed();
    assert!(index.turn().is_err());
    let waiting = index.status().unwrap().indexing.map(|left| left.waiting);
    assert_eq!(waiting, Some(1), "said to be indexed");
    for _ in 0..5 {
        index.turn().unwrap();
    }
    assert_eq!(listed.load(SeqCst), 1, "listed again at once");
    down.store(false, SeqCst);
    link_test_kit::eventually("listed again", Duration::from_secs(10), || {
        index.turn().unwrap();
        !index.search("heron", None, 5).unwrap().is_empty()
    });
    assert_eq!(listed.load(SeqCst), 2);
    assert!(index.status().unwrap().indexing.is_none());
}
