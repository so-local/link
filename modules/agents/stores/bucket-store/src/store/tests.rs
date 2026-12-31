use super::*;
use link_storage::clouds::Kind;
use link_store_contract::store::{Store as _, Written};

mod requests;

/// A cloud's bucket, on the drive at `path` if given.
fn cloud(path: Option<&std::path::Path>) -> Cloud {
    Cloud {
        name: "cloud".into(),
        kind: match path {
            Some(_) => Kind::Drive,
            None => Kind::S3,
        },
        folder: "aaaaaaaaaaaa".into(),
        bucket: "bucket".into(),
        region: None,
        path: path.map(|path| path.display().to_string()),
        drive: path.map(|path| link_storage::drives::identify(path).unwrap()),
        backend: None,
        encrypted: true,
    }
}

struct Here(store::objects::Objects<Bucket>);
impl store::Store for Here {
    fn name(&self) -> &str {
        "bucket"
    }
    fn call(&self, request: &Request) -> anyhow::Result<Reply> {
        self.0.answer(request)
    }
}
fn agent() -> Agent {
    Agent {
        id: "aaaaaaaaaaaa".into(),
        owner: "me@box".into(),
    }
}
fn here() -> Option<(link_test_kit::TempDir, Here)> {
    if !link_test_kit::gate::program("python3", &["--version"]) {
        return None;
    }
    let dir = link_test_kit::TempDir::new("bucket-objects");
    let program = dir.join("rclone");
    link_test_kit::write_program(&program, include_str!("tests/engine.py")).unwrap();
    for folder in ["config", "objects", "segments"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let bucket = Bucket {
        rclone: std::sync::Mutex::new(Rclone::with(program, &dir.join("config")).unwrap()),
        root: format!("{}/", dir.join("objects").display()),
        lock: dir.join("lock"),
        cloud: cloud(None),
    };
    Some((dir, Here(store::objects::Objects::new(bucket, agent()))))
}

#[test]
fn bucket_files_obey_the_shared_contract_with_content_hash_cas() {
    let Some((_dir, here)) = here() else { return };
    store::check_files(&here, &agent());
}

/// A bucket has no folders, so rclone reads an object that isn't there as
/// nothing, with no error: it's none all the same, never an empty one.
#[test]
fn an_object_a_bucket_lacks_is_none() {
    let Some((dir, here)) = here() else { return };
    std::fs::write(dir.join("bucket"), "").unwrap();
    assert_eq!(
        here.append(&agent(), "chat:new", &event(1)).unwrap(),
        store::Appended::Written
    );
    assert_eq!(here.read(&agent(), "chat:new", 1).unwrap(), [event(1)]);
    assert!(here.read(&agent(), "chat:none", 1).unwrap().is_empty());
    store::check_files(&here, &agent());
}

/// Objects read together that didn't all arrive are an error, never the
/// ones that did.
#[test]
fn a_read_that_fails_partly_is_no_shorter_answer() {
    let Some((dir, here)) = here() else { return };
    conversation(&dir, "chat:long", 5);
    std::fs::write(dir.join("fails-partly"), "").unwrap();
    let read = here.read(&agent(), "chat:long", 1);
    let said = format!("{:#}", read.unwrap_err());
    assert!(said.contains("Failed to copy"), "{said}");
}

#[test]
fn equal_bucket_payloads_never_revive_old_file_revisions() {
    let Some((_dir, here)) = here() else { return };
    let agent = agent();
    let path = "instructions/instruction.md";
    let mut seen = std::collections::BTreeSet::new();
    let mut expected = 0;
    for bytes in [b"A", b"B", b"A"] {
        let Written::Version(version) = here.file_write(&agent, path, bytes, expected).unwrap()
        else {
            panic!("not written")
        };
        assert!(seen.insert(version));
        expected = version;
    }
    assert!(here.file_remove(&agent, path, expected).unwrap());
    assert_eq!(here.file_read(&agent, path).unwrap(), None);
    assert_eq!(
        here.file_list(&agent, "instructions/").unwrap(),
        Vec::<String>::new()
    );
    let Written::Version(again) = here.file_write(&agent, path, b"A", 0).unwrap() else {
        panic!("not recreated")
    };
    assert!(seen.insert(again));
    for old in seen.into_iter().filter(|version| *version != again) {
        assert_eq!(
            here.file_write(&agent, path, b"stale", old).unwrap(),
            Written::Stale(again)
        );
        assert!(!here.file_remove(&agent, path, old).unwrap());
    }
}

#[test]
fn maximum_memory_payload_roundtrips_through_the_bucket_envelope() {
    let Some((_dir, here)) = here() else { return };
    let agent = agent();
    let path = "memory/notes.md";
    let body = vec![b'x'; store::MEMORY_FILE_MAX as usize];
    let Written::Version(version) = here.file_write(&agent, path, &body, 0).unwrap() else {
        panic!("not written")
    };
    assert_eq!(
        here.file_read(&agent, path).unwrap(),
        Some((body.clone(), version))
    );
    assert!(here.file_append(&agent, path, b"x").is_err());
    assert_eq!(here.file_read(&agent, path).unwrap(), Some((body, version)));
}

#[test]
fn content_named_files_read_current_revisions_and_tombstones_from_the_backend() {
    let Some((dir, here)) = here() else { return };
    let agent = agent();
    let payload = b"immutable segment";
    let hash = link_digest::sha256(payload);
    let path = format!("memory/engine/seg-{hash}");
    let cached = dir.join("segments").join(hash);
    let Written::Version(first) = here.file_write(&agent, &path, payload, 0).unwrap() else {
        panic!("not written")
    };
    let object = dir.join("objects").join(&path);
    // A valid cached old record authenticates the bytes but cannot prove
    // that its revision is still the backend's current one.
    std::fs::write(&cached, std::fs::read(&object).unwrap()).unwrap();
    let mut current: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&object).unwrap()).unwrap();
    current["revision"] = (first + 1).into();
    std::fs::write(&object, serde_json::to_vec(&current).unwrap()).unwrap();
    assert_eq!(
        here.file_read(&agent, &path).unwrap(),
        Some((payload.to_vec(), first + 1))
    );
    assert_eq!(
        here.file_write(&agent, &path, b"stale", first).unwrap(),
        Written::Stale(first + 1)
    );
    current["revision"] = (first + 2).into();
    current["data"] = serde_json::Value::Null;
    std::fs::write(&object, serde_json::to_vec(&current).unwrap()).unwrap();
    assert_eq!(here.file_read(&agent, &path).unwrap(), None);
    assert_eq!(
        here.file_list(&agent, "memory/engine/").unwrap(),
        Vec::<String>::new()
    );
}

/// What `call` cost: how many times the engine ran, and how many names
/// it listed.
fn cost<T>(dir: &link_test_kit::TempDir, call: impl FnOnce() -> T) -> (T, usize, usize) {
    let log = dir.join("runs.log");
    std::fs::write(&log, "").unwrap();
    let answer = call();
    let runs = std::fs::read_to_string(&log).unwrap();
    let listed = runs
        .lines()
        .map(|run| run.split(' ').nth(1).unwrap().parse::<usize>().unwrap())
        .sum();
    (answer, runs.lines().count(), listed)
}

fn event(seq: u64) -> serde_json::Value {
    serde_json::json!({"seq": seq, "role": "user", "text": format!("event {seq}")})
}

/// Conversation `thread` with `events` events, put where the store keeps
/// them.
fn conversation(dir: &link_test_kit::TempDir, thread: &str, events: u64) {
    let at = dir
        .join("objects/conversations")
        .join(store::objects::escape(thread))
        .join("events");
    std::fs::create_dir_all(&at).unwrap();
    for seq in 1..=events {
        std::fs::write(
            at.join(format!("{seq:020}")),
            serde_json::to_vec(&event(seq)).unwrap(),
        )
        .unwrap();
    }
}

/// An event is added at the same cost however many came before it: none
/// of them is listed.
#[test]
fn an_append_costs_the_same_at_any_length() {
    let Some((dir, here)) = here() else { return };
    std::fs::write(dir.join("bucket"), "").unwrap();
    for length in [2, 2000] {
        let thread = format!("chat:{length}");
        conversation(&dir, &thread, length);
        let (added, runs, listed) = cost(&dir, || {
            here.append(&agent(), &thread, &event(length + 1)).unwrap()
        });
        assert_eq!(added, store::Appended::Written);
        assert!(
            runs <= 3 && listed == 0,
            "{length}: {runs} runs, {listed} listed"
        );
        // One that isn't the next is refused, with the last there is.
        for wrong in [length, length + 1, length + 3] {
            assert_eq!(
                here.append(&agent(), &thread, &event(wrong)).unwrap(),
                store::Appended::Taken(length + 1)
            );
        }
    }
}

/// Many events are read in one run of the engine, in order, whatever the
/// conversation's name.
#[test]
fn a_long_conversation_is_read_in_one_run() {
    let Some((dir, here)) = here() else { return };
    conversation(&dir, "chat:long", 400);
    let (events, runs, _) = cost(&dir, || here.read(&agent(), "chat:long", 101).unwrap());
    assert_eq!(events, (101..=400).map(event).collect::<Vec<_>>());
    assert!(runs <= 2, "{runs} runs");
    let gathered = std::fs::read_dir(dir.join("config/runs"))
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().file_type().unwrap().is_dir())
        .count();
    assert_eq!(gathered, 0, "the events stayed on the disk");
    assert!(here.read(&agent(), "chat:none", 1).unwrap().is_empty());
}

/// Looking at the leases lists no event, and one there is none of costs a
/// run. Names a disk may take for one another stay two.
#[test]
fn leases_are_seen_without_the_events() {
    let Some((dir, here)) = here() else { return };
    for thread in ["chat:a", "chat:A", "chat:b"] {
        conversation(&dir, thread, 200);
    }
    let hour = std::time::Duration::from_secs(3600);
    let (none, runs, listed) = cost(&dir, || here.leases(&agent(), hour).unwrap());
    assert!(
        none.is_empty() && runs == 1 && listed == 0,
        "{runs}, {listed}"
    );
    for thread in ["chat:a", "chat:A"] {
        here.take(&agent(), thread, thread, hour).unwrap();
    }
    let (leases, runs, listed) = cost(&dir, || here.leases(&agent(), hour).unwrap());
    let held: Vec<_> = leases
        .iter()
        .map(|lease| (lease.thread.as_str(), lease.holder.as_str()))
        .collect();
    assert_eq!(held, [("chat:A", "chat:A"), ("chat:a", "chat:a")]);
    assert!(runs <= 3 && listed == 2, "{runs} runs, {listed} listed");
    let (_, _, listed) = cost(&dir, || here.tools_list(&agent()).unwrap());
    assert!(listed <= 3, "{listed} listed");
}

/// Files are listed without reading each: only those small enough to be
/// a removed file's mark are, together.
#[test]
fn files_are_listed_without_reading_each() {
    let Some((dir, here)) = here() else { return };
    let (agent, mut kept) = (agent(), Vec::new());
    for n in 0..12 {
        let path = format!("skills/s{n:02}/SKILL.md");
        // An empty file is small too, and no mark.
        let text = match n {
            0 | 1 => String::new(),
            _ => format!("Skill {n}, and what it does for whoever asks it to."),
        };
        let Written::Version(version) = here.file_write(&agent, &path, text.as_bytes(), 0).unwrap()
        else {
            panic!("not written")
        };
        match n % 4 {
            3 => assert!(here.file_remove(&agent, &path, version).unwrap()),
            _ => kept.push(path),
        }
    }
    let (files, runs, _) = cost(&dir, || here.file_list(&agent, "skills/").unwrap());
    assert_eq!(files, kept);
    assert!(runs <= 2, "{runs} runs");
}

/// Of writers that add one number at once, one does; and of those that
/// take one lease at once, one has it.
#[test]
fn one_of_many_writers_at_once_wins() {
    let Some((dir, here)) = here() else { return };
    conversation(&dir, "chat:race", 5);
    // Each write waits, so without the lock every writer has read before
    // the first has written.
    std::fs::write(dir.join("slow"), "").unwrap();
    let start = std::sync::Barrier::new(6);
    let (mut wrote, mut took) = (0, 0);
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..6)
            .map(|n| {
                let bucket = Bucket {
                    rclone: std::sync::Mutex::new(
                        Rclone::with(dir.join("rclone"), &dir.join("config")).unwrap(),
                    ),
                    root: here.0.store().root.clone(),
                    lock: here.0.store().lock.clone(),
                    cloud: cloud(None),
                };
                let here = Here(store::objects::Objects::new(bucket, agent()));
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    let wrote = here.append(&agent(), "chat:race", &event(6)).unwrap();
                    let hour = std::time::Duration::from_secs(3600);
                    let took = here
                        .take(&agent(), "chat:race", &format!("holder {n}"), hour)
                        .unwrap();
                    (wrote == store::Appended::Written, took == store::Took::Took)
                })
            })
            .collect();
        for writer in writers {
            let (one, other) = writer.join().unwrap();
            wrote += usize::from(one);
            took += usize::from(other);
        }
    });
    assert_eq!((wrote, took), (1, 1));
}

/// A long conversation is removed many events at a time, and an event
/// that's being added meanwhile is never left alone.
#[test]
fn an_append_and_a_removal_at_once_leave_all_or_nothing() {
    let Some((dir, here)) = here() else { return };
    conversation(&dir, "chat:race", 5);
    std::fs::write(dir.join("slow"), "").unwrap();
    std::fs::write(dir.join("runs.log"), "").unwrap();
    let adding = Bucket {
        rclone: std::sync::Mutex::new(
            Rclone::with(dir.join("rclone"), &dir.join("config")).unwrap(),
        ),
        root: here.0.store().root.clone(),
        lock: here.0.store().lock.clone(),
        cloud: cloud(None),
    };
    let adding = Here(store::objects::Objects::new(adding, agent()));
    std::thread::scope(|scope| {
        let added = scope.spawn(|| adding.append(&agent(), "chat:race", &event(6)).unwrap());
        // Its write has begun, and what it stands on was read.
        link_test_kit::wait::eventually(
            "the event being written",
            std::time::Duration::from_secs(20),
            || {
                std::fs::read_to_string(dir.join("runs.log"))
                    .unwrap()
                    .contains("rcat")
            },
        );
        here.remove(&agent(), "chat:race").unwrap();
        assert_eq!(added.join().unwrap(), store::Appended::Written);
    });
    assert!(here.threads(&agent()).unwrap().is_empty());
}

/// A removal is counted for every writer here, by a bucket opened after it
/// too, whether or not it's held.
#[test]
fn a_removal_is_counted_in_the_buckets_lock() {
    let Some((dir, here)) = here() else { return };
    let bucket = here.0.store();
    assert_eq!(bucket.removals().unwrap(), 0);
    bucket.removing().unwrap();
    let held = bucket.hold().unwrap().unwrap();
    held.removing().unwrap();
    assert_eq!(held.removals().unwrap(), 2);
    drop(held);
    let again = Bucket {
        rclone: std::sync::Mutex::new(
            Rclone::with(dir.join("rclone"), &dir.join("config")).unwrap(),
        ),
        root: bucket.root.clone(),
        lock: bucket.lock.clone(),
        cloud: cloud(None),
    };
    assert_eq!(again.removals().unwrap(), 2);
    here.remove(&agent(), "chat:none").unwrap();
    assert_eq!(again.removals().unwrap(), 3);
    // One that holds no count is given one never seen, which goes on.
    for spoiled in [&b"not a count"[..], b"00000000000000000003x", b"\xff"] {
        std::fs::write(&bucket.lock, spoiled).unwrap();
        let anew = again.removals().unwrap();
        assert!(anew > 1_000_000, "{anew}");
        assert_eq!(bucket.removals().unwrap(), anew);
        conversation(&dir, "chat:long", 3);
        here.remove(&agent(), "chat:long").unwrap();
        assert!(again.removals().unwrap() > anew);
        assert_eq!(here.last(&agent(), "chat:long").unwrap(), 0);
    }
}

/// What the engine started to write an object holds the bucket's lock until
/// it ends, after the write's own process let go of it: no other writer's
/// change comes before the end of it.
#[test]
fn a_write_left_running_keeps_the_lock() {
    use std::os::fd::AsRawFd;
    let dir = link_test_kit::TempDir::new("bucket-left-running");
    let program = dir.join("rclone");
    // One that goes on by itself after its answer, until told to end.
    link_test_kit::write_program(
        &program,
        format!(
            "#!/bin/sh\ncat >/dev/null\n(n=0; while [ ! -e '{0}/end' ] && [ $n -lt 600 ]; do \
             sleep 0.05; n=$((n+1)); done) </dev/null >/dev/null 2>&1 &\n",
            dir.display()
        ),
    )
    .unwrap();
    std::fs::create_dir(dir.join("config")).unwrap();
    let bucket = Bucket {
        rclone: std::sync::Mutex::new(Rclone::with(program, &dir.join("config")).unwrap()),
        root: "b:".into(),
        lock: dir.join("lock"),
        cloud: cloud(None),
    };
    bucket.put("a", b"held", &Expect::Any).unwrap();
    let lock = std::fs::File::open(&bucket.lock).unwrap();
    // SAFETY: flock on a descriptor this test owns.
    let taken = || unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    assert!(!taken());
    std::fs::write(dir.join("end"), "").unwrap();
    let within = std::time::Duration::from_secs(20);
    link_test_kit::wait::eventually("the lock let go", within, || taken().then_some(()));
}
/// A copy whose upload goes on for too long is given up, and the lock with
/// it, so an event that waited is written. It's stopped, not left to write.
#[test]
fn a_copy_that_takes_too_long_lets_the_lock_go() {
    use std::os::fd::AsRawFd;
    let dir = link_test_kit::TempDir::new("bucket-slow-copy");
    let program = dir.join("rclone");
    // One that never reads what it's sent, so its writer waits as well.
    link_test_kit::write_program(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
    std::fs::create_dir(dir.join("config")).unwrap();
    let bucket = Bucket {
        rclone: std::sync::Mutex::new(Rclone::with(program, &dir.join("config")).unwrap()),
        root: "b:".into(),
        lock: dir.join("lock"),
        cloud: cloud(None),
    };
    let given_up = bucket.put_copy("a", &vec![b'x'; 1 << 20]).unwrap_err();
    assert!(given_up.to_string().contains("too long"), "{given_up:#}");
    let lock = std::fs::File::open(&bucket.lock).unwrap();
    // SAFETY: flock on a descriptor this test owns.
    let taken = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    assert_eq!(taken, 0);
}
