use super::jobs::{CLAIM_LAPSE, Moving, placed};
use super::*;
use crate::files::DirStore;

mod blocks;

/// Now, in seconds since 1970: a claim's time, as the tests set it.
fn secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A store's driver in a process of its own is what the contract
/// checks; here the objects themselves answer.
struct Here(Objects<DirStore>);

impl super::super::Store for Here {
    fn name(&self) -> &str {
        "objects"
    }

    fn call(&self, request: &Request) -> anyhow::Result<Reply> {
        match self.0.answer(request)? {
            Reply::Error { error } => bail!("{error}"),
            reply => Ok(reply),
        }
    }
}

fn agent() -> Agent {
    Agent {
        id: "aaaaaaaaaaaa".into(),
        owner: "me@box".into(),
    }
}

fn here(name: &str) -> (link_test_kit::TempDir, Here) {
    let dir = link_test_kit::TempDir::new(name);
    let store = DirStore::new(&dir.join("bucket")).unwrap();
    (dir, Here(Objects::new(store, agent())))
}

/// A lease taken a moment before a second turns isn't lapsed a
/// moment after it: its lapse is judged to the millisecond.
#[test]
fn a_lease_lapses_by_its_milliseconds_not_its_second() {
    static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let set = |ms: u64| CLOCK.store(ms, std::sync::atomic::Ordering::SeqCst);
    let dir = link_test_kit::TempDir::new("objects-lapse");
    let store = DirStore::new(&dir.join("bucket")).unwrap();
    let objects =
        Objects::new(store, agent()).with_clock(|| CLOCK.load(std::sync::atomic::Ordering::SeqCst));
    set(100_999);
    assert_eq!(objects.take("t", "a", 1000).unwrap(), Took::Took);
    set(101_004);
    assert_eq!(objects.take("t", "b", 1000).unwrap(), Took::Held);
    set(101_999);
    assert_eq!(objects.take("t", "b", 1000).unwrap(), Took::Lapsed);
}

#[test]
fn the_contract_holds_over_objects() {
    let (_dir, here) = here("objects-contract");
    super::super::check(&here, &agent());
}

#[test]
fn the_jobs_contract_holds_over_objects() {
    let (_dir, here) = here("objects-jobs");
    super::super::check_jobs(&here, &agent());
}

#[test]
fn the_files_contract_holds_over_objects() {
    let (_dir, here) = here("objects-files");
    super::super::check_files(&here, &agent());
}

#[test]
fn a_conversations_tools_narrow_and_never_widen() {
    let (_dir, here) = here("objects-tools");
    super::super::check_narrowing(&here, &agent());
}

#[test]
fn names_escape_and_come_back() {
    for name in ["telegram:42", "a/b", "..", "%", "ünï"] {
        let escaped = escape(name);
        assert!(
            escaped
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_%".contains(&b))
        );
        assert_eq!(unescape(&escaped).as_deref(), Some(name));
    }
    assert_eq!(unescape("%zz"), None);
    // One spelling only: two objects never pass for one conversation.
    assert_eq!(unescape("telegram%3a42"), None);
    assert_eq!(unescape("a%2Db"), None);
}

/// A reader that read a shift's claim before the shift finished never
/// writes the job back: the shift moved it, its runner then removed
/// it, and the reader's late settle leaves it gone, not fired twice.
/// A claim whose shift stopped is finished by a reader once it's
/// [`CLAIM_LAPSE`] old, the job where it was going, once.
#[test]
fn a_late_reader_never_brings_a_shifted_job_back() {
    let (_dir, here) = here("objects-late");
    let objects = &here.0;
    let job = Job {
        id: "j1".into(),
        spec: serde_json::json!({"id": "j1"}),
        due: 1,
    };
    let waiting = objects.job(Place::Waiting, "j1");
    let firing = objects.job(Place::Firing, "j1");
    // A shift's claim, as a reader reads it mid-shift.
    let claim = serde_json::to_vec(&Moving {
        moving_to: Place::Firing,
        job: job.clone(),
        claimed: secs(),
    })
    .unwrap();
    let version = objects
        .store
        .put(&waiting, &claim, &Expect::Absent)
        .unwrap();
    // Read while young: in neither place yet, never finished by it.
    assert!(objects.job_at(Place::Waiting, "j1").unwrap().is_none());
    assert!(objects.store.get(&firing).unwrap().is_none());
    // The shift finishes; its runner fires the job and removes it.
    objects.settle(&waiting, &claim, version.clone()).unwrap();
    assert!(objects.store.get(&firing).unwrap().is_some());
    objects.store.delete(&firing, &Expect::Any).unwrap();
    // The reader, late, with what it read: nothing comes back.
    objects.settle_stopped(&waiting, &claim, &version).unwrap();
    assert!(objects.store.get(&firing).unwrap().is_none());
    assert!(objects.store.get(&waiting).unwrap().is_none());

    // A shift that stopped after claiming: finished once it's old.
    let stopped = serde_json::to_vec(&Moving {
        moving_to: Place::Firing,
        job: job.clone(),
        claimed: secs() - CLAIM_LAPSE,
    })
    .unwrap();
    objects
        .store
        .put(&waiting, &stopped, &Expect::Absent)
        .unwrap();
    let listed: Vec<String> = objects
        .jobs(Place::Firing)
        .unwrap()
        .into_iter()
        .map(|j| j.id)
        .collect();
    assert!(listed.is_empty());
    assert!(objects.jobs(Place::Waiting).unwrap().is_empty());
    assert_eq!(
        objects
            .jobs(Place::Firing)
            .unwrap()
            .into_iter()
            .map(|j| j.id)
            .collect::<Vec<_>>(),
        ["j1"]
    );
    assert!(objects.store.get(&waiting).unwrap().is_none());
}

/// A shift that died after placing its job, before removing its
/// claim: the job's runner removes it, which removes the claim too,
/// so a reader meeting the claim later never brings the job back.
#[test]
fn a_shift_that_died_after_placing_its_job_never_brings_it_back() {
    let (_dir, here) = here("objects-died");
    let objects = &here.0;
    let job = Job {
        id: "j2".into(),
        spec: serde_json::json!({"id": "j2"}),
        due: 1,
    };
    let waiting = objects.job(Place::Waiting, "j2");
    let firing = objects.job(Place::Firing, "j2");
    // Claimed long ago, the job placed, and the shift gone.
    let claim = serde_json::to_vec(&Moving {
        moving_to: Place::Firing,
        job: job.clone(),
        claimed: secs() - CLAIM_LAPSE,
    })
    .unwrap();
    let version = objects
        .store
        .put(&waiting, &claim, &Expect::Absent)
        .unwrap();
    objects
        .store
        .put(
            &firing,
            &placed(&job, &waiting, &version).unwrap(),
            &Expect::Absent,
        )
        .unwrap();
    // Its runner, done with it, removes it: the claim goes with it.
    let removed = super::super::Store::call(
        &here,
        &Request::JobRemove {
            agent: agent(),
            place: Place::Firing,
            id: "j2".into(),
        },
    )
    .unwrap();
    assert_eq!(removed, Reply::Found { found: true });
    assert!(objects.store.get(&waiting).unwrap().is_none());
    // A reader after: nothing to finish, nothing back.
    assert!(objects.jobs(Place::Waiting).unwrap().is_empty());
    assert!(objects.jobs(Place::Firing).unwrap().is_empty());
    assert!(objects.store.get(&firing).unwrap().is_none());
}

/// The numbers of conversation `t`'s events.
fn seqs<S: Store>(objects: &Objects<S>) -> Vec<u64> {
    let listing = objects.listing(&objects.store, "t").unwrap();
    listing.entries.into_keys().collect()
}

/// A bucket whose removals fail after `left` of them.
struct Stops {
    store: DirStore,
    left: std::sync::atomic::AtomicUsize,
}

impl Store for Stops {
    fn get(&self, name: &str) -> anyhow::Result<Option<(Vec<u8>, Version)>> {
        self.store.get(name)
    }
    fn put(&self, name: &str, data: &[u8], expect: &Expect) -> anyhow::Result<Version> {
        self.store.put(name, data, expect)
    }
    fn delete(&self, name: &str, expect: &Expect) -> anyhow::Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        let left = self.left.load(SeqCst);
        anyhow::ensure!(left > 0, "the network went away");
        self.left.store(left - 1, SeqCst);
        self.store.delete(name, expect)
    }
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<crate::files::Object>> {
        self.store.list(prefix)
    }
}

/// A removal that stopped partway leaves the first events, never a gap an
/// append would fill, and removing again finishes it.
#[test]
fn a_removal_that_stopped_leaves_no_gap_among_the_numbers() {
    let dir = link_test_kit::TempDir::new("objects-stopped-removal");
    let objects = Objects::new(
        Stops {
            store: DirStore::new(&dir.join("bucket")).unwrap(),
            left: 2.into(),
        },
        agent(),
    );
    let event = |seq: u64| serde_json::json!({"seq": seq, "role": "user", "text": "hi"});
    for seq in 1..=5 {
        assert_eq!(objects.append("t", &event(seq)).unwrap(), Reply::Done);
    }
    let remove = Request::Remove {
        agent: agent(),
        thread: "t".into(),
    };
    assert!(objects.answer(&remove).is_err());
    assert_eq!(seqs(&objects), [1, 2, 3]);
    objects
        .store
        .left
        .store(9, std::sync::atomic::Ordering::SeqCst);
    objects.answer(&remove).unwrap();
    assert!(seqs(&objects).is_empty());
}

/// Conversation `t` of `events` in a bucket in `dir`.
fn conversation(dir: &link_test_kit::TempDir, events: &[u64]) -> Objects<DirStore> {
    let objects = Objects::new(DirStore::new(&dir.join("bucket")).unwrap(), agent());
    for seq in events {
        let event = serde_json::json!({"seq": seq, "role": "user", "text": "hi"});
        objects
            .store
            .put(
                &objects.event("t", *seq),
                &serde_json::to_vec(&event).unwrap(),
                &Expect::Any,
            )
            .unwrap();
    }
    objects
}

/// Events with one missing among them are never read as if they were all,
/// nor begun again at the first, and removing them works.
#[test]
fn a_gap_is_said_and_can_be_removed() {
    let dir = link_test_kit::TempDir::new("objects-gap");
    let objects = conversation(&dir, &[1, 2, 4]);
    let said = format!("{:#}", objects.read("t", 1).unwrap_err());
    assert!(said.contains("event 3"), "{said}");
    assert_eq!(objects.read("t", 4).unwrap().len(), 1);
    assert_eq!(objects.last("t").unwrap(), 4);
    objects
        .store
        .delete(&objects.event("t", 1), &Expect::Any)
        .unwrap();
    let first = serde_json::json!({"seq": 1, "role": "user", "text": "hi"});
    assert_eq!(
        objects.append("t", &first).unwrap(),
        Reply::Taken { last: 4 }
    );
    objects.remove("t").unwrap();
    assert!(objects.threads().unwrap().is_empty());
    assert_eq!(objects.append("t", &first).unwrap(), Reply::Done);
}

/// An event's object holding the next one too is refused by an append and
/// a read, and neither says that the next one's number is free.
#[test]
fn an_object_of_two_events_is_refused() {
    let dir = link_test_kit::TempDir::new("objects-lines");
    let objects = conversation(&dir, &[1, 2]);
    let two = b"{\"seq\":2,\"role\":\"user\"}\n{\"seq\":3,\"role\":\"user\"}";
    objects
        .store
        .put(&objects.event("t", 2), two, &Expect::Any)
        .unwrap();
    let third = serde_json::json!({"seq": 3, "role": "user", "text": "hi"});
    for refused in [
        objects.append("t", &third).unwrap_err(),
        objects.read("t", 1).unwrap_err(),
    ] {
        assert!(format!("{refused:#}").contains("event 2 is kept with others"));
    }
}

/// A removal with more to do than its time allows says what's left, the
/// first events, and the next goes on from there.
#[test]
fn a_removal_out_of_time_says_what_is_left() {
    let dir = link_test_kit::TempDir::new("objects-long-removal");
    let events: Vec<u64> = (1..=REMOVED_AT_ONCE as u64 + 80).collect();
    let mut objects = conversation(&dir, &events);
    objects.remove_within = Duration::ZERO;
    let said = format!("{:#}", objects.remove("t").unwrap_err());
    assert!(said.contains("400 of its events are left"), "{said}");
    objects.remove_within = REMOVED_WITHIN;
    objects.remove("t").unwrap();
    assert!(objects.threads().unwrap().is_empty());
}
