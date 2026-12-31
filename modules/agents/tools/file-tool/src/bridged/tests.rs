//! Searches through the files bridge: their time, their reads at once,
//! and what they say of a file they couldn't read.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use link_store_contract::bridge::{Identity, Keyring};
use link_store_contract::files::{self, DirStore, Home, Homes, Store};
use serde_json::json;

use super::*;

/// Every agent's Home, one bucket's, its `work` written.
struct Bucket(Arc<dyn Store>);

impl Homes for Bucket {
    fn home(&self, _who: &Identity) -> anyhow::Result<Home> {
        Ok(Home {
            store: self.0.clone(),
            cap: None,
            write: vec!["work".into()],
        })
    }
}

/// `grep` and `glob` on the bridge stop at their time,
/// `find_time_max_ms`, as the local tool's do: given none, at the
/// first file, saying so; given its own, each looks through.
#[test]
fn find_stops_at_its_time() {
    let dir = link_test_kit::TempDir::short("file-bridged-time");
    let binding = link_store_contract::testing::bound(&dir.join("keys"), "agent0000001");
    let socket = dir.join("files.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let keys = Arc::new(Keyring::at(&dir.join("keys")));
    let bucket = Arc::new(Bucket(Arc::new(
        DirStore::new(&dir.join("bucket")).unwrap(),
    )));
    std::thread::spawn(move || files::serve(listener, keys, bucket));
    let client = files::Client { socket, binding };
    let bridges = Bridges {
        files: &client,
        store: None,
    };
    let write = ["work".to_string()];
    let wrote = bridged(
        &bridges,
        &write,
        &Seen::default(),
        &Caller::default(),
        "write",
        &json!({"file_path": "work/notes.md", "content": "needle\n"}),
    );
    wrote.unwrap();
    // One git would read as a repository's is never written there either.
    for (call, asked) in [
        (
            "write",
            json!({"file_path": "work/HEAD", "content": "ref: refs/heads/main"}),
        ),
        (
            "write",
            json!({"file_path": "work/HEAD", "content": "thread"}),
        ),
        (
            "edit",
            json!({"file_path": "work/HEAD", "old_string": "thread",
                "new_string": "ref: refs/heads/main"}),
        ),
    ] {
        let (seen, caller) = (Seen::default(), Caller::default());
        let done = bridged(&bridges, &write, &seen, &caller, call, &asked);
        match asked["content"] == "thread" {
            true => assert!(done.is_ok(), "{asked}"),
            false => assert!(
                done.unwrap_err().to_string().contains("repository"),
                "{asked}"
            ),
        }
    }
    for (call, asked) in [
        ("grep", json!({"pattern": "needle"})),
        ("glob", json!({"pattern": "*.md", "path": "work"})),
    ] {
        let stopped = find_in(&bridges, call, &asked, std::time::Duration::ZERO).unwrap();
        assert_eq!(stopped["stopped"], "time", "{call}: {stopped}");
        assert_eq!(stopped["more"], true, "{call}: {stopped}");
        assert_eq!(stopped["found"], json!([]), "{call}: {stopped}");
        let through = find_in(&bridges, call, &asked, limits().find_time_max()).unwrap();
        assert!(through.get("stopped").is_none(), "{call}: {through}");
        assert_eq!(
            through["found"][0]["path"], "work/notes.md",
            "{call}: {through}"
        );
    }
}

/// A bucket whose every read takes [`Slow::DELAY`], as one across a
/// network does, counting the reads it answers at once, and refusing
/// those `refuses` names by their file and how many there are.
struct Slow {
    kept: DirStore,
    refuses: fn(&str, usize) -> bool,
    reading: AtomicUsize,
    most: AtomicUsize,
}

impl Slow {
    const DELAY: std::time::Duration = std::time::Duration::from_millis(20);
}

impl Store for Slow {
    fn get(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, files::Version)>> {
        let reading = self.reading.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(reading, Ordering::SeqCst);
        #[expect(
            clippy::disallowed_methods,
            reason = "the stand-in's delay is what the test reads through"
        )]
        std::thread::sleep(Self::DELAY);
        self.reading.fetch_sub(1, Ordering::SeqCst);
        anyhow::ensure!(!(self.refuses)(name, reading), "the bridge is busy");
        self.kept.get(name)
    }
    fn put(
        &self,
        name: &str,
        data: &[u8],
        expect: &files::Expect,
    ) -> anyhow::Result<files::Version> {
        self.kept.put(name, data, expect)
    }
    fn delete(&self, name: &str, expect: &files::Expect) -> anyhow::Result<()> {
        self.kept.delete(name, expect)
    }
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<files::Object>> {
        self.kept.list(prefix)
    }
}

/// A bridge in `dir` to a slow bucket of `count` files of `content`,
/// and its caller.
fn slow(
    dir: &std::path::Path,
    (count, content): (usize, &str),
    refuses: fn(&str, usize) -> bool,
) -> (Arc<Slow>, files::Client) {
    let slow = Arc::new(Slow {
        kept: DirStore::new(&dir.join("bucket")).unwrap(),
        refuses,
        reading: AtomicUsize::new(0),
        most: AtomicUsize::new(0),
    });
    for n in 0..count {
        let name = format!("{}work/{n:03}.md", files::HOME);
        slow.put(&name, content.as_bytes(), &files::Expect::Absent)
            .unwrap();
    }
    let binding = link_store_contract::testing::bound(&dir.join("keys"), "agent0000001");
    let socket = dir.join("files.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let keys = Arc::new(Keyring::at(&dir.join("keys")));
    let bucket = Arc::new(Bucket(slow.clone()));
    std::thread::spawn(move || files::serve(listener, keys, bucket));
    (slow, files::Client { socket, binding })
}

/// `grep` for `needle` through `client`, looking at most `time_max`.
fn needles(client: &files::Client, time_max: std::time::Duration) -> Value {
    let bridges = Bridges {
        files: client,
        store: None,
    };
    let asked = json!({"pattern": "needle", "path": "work"});
    find_in(&bridges, "grep", &asked, time_max).unwrap()
}

/// [`needles`] in a bucket of its own: its answer, and the most reads
/// the bucket answered at once.
fn slowly(name: &str, files: (usize, &str), time_max: std::time::Duration) -> (Value, usize) {
    let dir = link_test_kit::TempDir::short(name);
    let (slow, client) = slow(&dir, files, |_, _| false);
    let answer = needles(&client, time_max);
    (answer, slow.most.load(Ordering::SeqCst))
}

/// Two of an agent's `grep`s at once read no more between them than
/// one may, so its other calls get through, and each finds all.
#[test]
fn greps_at_once_share_their_reads() {
    let dir = link_test_kit::TempDir::short("file-bridged-shared");
    let (slow, client) = slow(&dir, (20, "needle\n"), |_, _| false);
    let answers = std::thread::scope(|scope| {
        let ask = || scope.spawn(|| needles(&client, limits().find_time_max()));
        [ask(), ask()].map(|asked| asked.join().unwrap())
    });
    for answer in answers {
        assert_eq!(answer["found"].as_array().unwrap().len(), 20, "{answer}");
        assert!(answer.get("stopped").is_none(), "{answer}");
    }
    assert_eq!(slow.most.load(Ordering::SeqCst), limits().reads_max);
}

/// A search that comes while another has every place gets the next one
/// that's free, so both go on together.
#[test]
fn a_long_grep_lets_another_in() {
    let dir = link_test_kit::TempDir::short("file-bridged-turns");
    let (slow, client) = slow(&dir, (60, "needle\n"), |_, _| false);
    let short = format!("{}work/short/one.md", files::HOME);
    slow.put(&short, b"needle\n", &files::Expect::Absent)
        .unwrap();
    std::thread::scope(|scope| {
        let long = scope.spawn(|| needles(&client, limits().find_time_max()));
        link_test_kit::eventually(
            "every place taken",
            std::time::Duration::from_secs(10),
            || slow.reading.load(Ordering::SeqCst) == limits().reads_max,
        );
        let bridges = Bridges {
            files: &client,
            store: None,
        };
        let one = json!({"pattern": "needle", "path": "work/short"});
        let answer = find_in(&bridges, "grep", &one, limits().find_time_max()).unwrap();
        assert_eq!(answer["found"].as_array().unwrap().len(), 1, "{answer}");
        assert!(!long.is_finished(), "it waited for the whole other search");
        long.join().unwrap();
    });
}

/// A file read again waits for a place like any other: another search
/// reading meanwhile, the bucket never answers more at once than one may
/// read.
#[test]
fn a_file_read_again_takes_a_place() {
    let dir = link_test_kit::TempDir::short("file-bridged-again");
    /// Each third file's first read fails.
    fn refuses(name: &str, _: usize) -> bool {
        static READ: [AtomicUsize; 30] = [const { AtomicUsize::new(0) }; 30];
        let n: usize = name[name.len() - 6..name.len() - 3].parse().unwrap();
        n % 3 == 1 && READ[n].fetch_add(1, Ordering::SeqCst) == 0
    }
    let (slow, client) = slow(&dir, (30, "needle\n"), refuses);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let answer = needles(&client, limits().find_time_max());
                assert_eq!(answer["found"].as_array().unwrap().len(), 30, "{answer}");
            });
        }
    });
    assert_eq!(slow.most.load(Ordering::SeqCst), limits().reads_max);
}

/// A bridge too busy for several reads at once is read one at a time,
/// and all is still found.
#[test]
fn grep_reads_one_at_a_time_from_a_busy_bridge() {
    let dir = link_test_kit::TempDir::short("file-bridged-busy");
    let (_, client) = slow(&dir, (20, "needle\n"), |_, reading| reading > 1);
    let answer = needles(&client, limits().find_time_max());
    assert_eq!(answer["found"].as_array().unwrap().len(), 20, "{answer}");
    assert!(answer.get("stopped").is_none(), "{answer}");
}

/// A file that can't be read even alone ends a `grep` with what it
/// found before, said to be partial and why.
#[test]
fn grep_keeps_what_it_found_before_a_file_it_cant_read() {
    let dir = link_test_kit::TempDir::short("file-bridged-unread");
    let refuses = |name: &str, _| name.ends_with("010.md");
    let (_, client) = slow(&dir, (20, "needle\n"), refuses);
    let answer = needles(&client, limits().find_time_max());
    assert_eq!(answer["found"].as_array().unwrap().len(), 10, "{answer}");
    assert_eq!(answer["stopped"], "unread", "{answer}");
    let said = crate::find::listed("grep", &answer);
    assert!(
        said.ends_with(
            "[partial, 10 of 20 files looked at; stopped at work/010.md, which couldn't be \
             read: try again, or name a folder in 'path' without it]"
        ),
        "{said}"
    );
}

/// A first file that can't be read, with no time left to read it again,
/// is the call's error: never nothing found in the time there was.
#[test]
fn grep_says_why_it_read_nothing_when_out_of_time() {
    const TIME: std::time::Duration = std::time::Duration::from_millis(500);
    #[expect(clippy::disallowed_methods, reason = "a read longer than the search")]
    fn refuses(_: &str, _: usize) -> bool {
        std::thread::sleep(TIME);
        true
    }
    let dir = link_test_kit::TempDir::short("file-bridged-late");
    let (_, client) = slow(&dir, (1, "needle\n"), refuses);
    let bridges = Bridges {
        files: &client,
        store: None,
    };
    let asked = json!({"pattern": "needle", "path": "work"});
    let err = find_in(&bridges, "grep", &asked, TIME).unwrap_err();
    assert!(format!("{err:#}").contains("busy"), "{err:#}");
}

/// `grep` reads several of a bucket's files at once, as many as its
/// limit and no more, and still gives what it finds in the order of
/// their paths.
#[test]
fn grep_reads_several_at_once_in_order() {
    let (answer, most) = slowly(
        "file-bridged-many",
        (40, "needle\n"),
        limits().find_time_max(),
    );
    assert_eq!(most, limits().reads_max, "{answer}");
    let paths: Vec<&str> = answer["found"]
        .as_array()
        .unwrap()
        .iter()
        .map(|found| found["path"].as_str().unwrap())
        .collect();
    let every: Vec<String> = (0..40).map(|n| format!("work/{n:03}.md")).collect();
    assert_eq!(paths, every, "{answer}");
    assert!(answer.get("stopped").is_none(), "{answer}");
    assert!(answer.get("looked").is_none(), "{answer}");
}

/// The bytes `grep` holds of the files it reads at once stay within
/// `held_max`: of files as large as it reads, fewer are read at once.
#[test]
fn grep_holds_only_so_many_bytes() {
    let large = "x".repeat(limits().searched_max as usize);
    let (answer, most) = slowly("file-bridged-large", (5, &large), limits().find_time_max());
    assert_eq!(
        most as u64,
        limits().held_max / limits().searched_max,
        "{answer}"
    );
    assert!(answer.get("stopped").is_none(), "{answer}");
}

/// A `grep` out of time says its answer is partial, and how many of
/// the files it was to search it did.
#[test]
fn grep_out_of_time_says_how_much_it_searched() {
    // Time for a few of them: read as many at once as may be, they
    // take over twice as long.
    let (answer, _) = slowly("file-bridged-part", (40, "needle\n"), Slow::DELAY * 5);
    assert_eq!(answer["stopped"], "time", "{answer}");
    assert_eq!(answer["more"], true, "{answer}");
    assert_eq!(answer["of"], 40, "{answer}");
    let looked = answer["looked"].as_u64().unwrap();
    assert!(looked < 40, "{answer}");
    assert_eq!(
        answer["found"].as_array().unwrap().len() as u64,
        looked,
        "{answer}"
    );
    let said = crate::find::listed("grep", &answer);
    assert!(
        said.ends_with(&format!(
            "[partial, {looked} of 40 files looked at; stopped at its time; \
             name a folder in 'path', or a 'glob', to look in less]"
        )),
        "{said}"
    );
}
