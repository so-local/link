use super::*;
use link_store_contract::store::file::Folder;

fn agent() -> Agent {
    Agent {
        id: "aaaaaaaaaaaa".into(),
        owner: "me@box".into(),
    }
}

fn event(seq: u64, role: &str, text: &str) -> Value {
    serde_json::json!({"seq": seq, "role": role, "text": text, "at": "2026-10-14T10:00:00Z"})
}

fn job(id: &str, due: u64) -> Job {
    Job {
        id: id.into(),
        spec: serde_json::json!({"id": id, "kind": "schedule", "text": "hi"}),
        due,
    }
}

fn staged(kept: &Kept, with_jobs: bool) -> BTreeMap<String, Vec<u8>> {
    let mut staged = BTreeMap::new();
    read(kept, with_jobs, |path, bytes| {
        staged.insert(path.to_string(), bytes.to_vec());
        Ok(())
    })
    .unwrap();
    staged
}

/// A folder's every collection read into a stream and put into
/// another folder holds there what it held here, and what the other
/// held that the stream doesn't is gone.
#[test]
fn every_collection_arrives_whole_and_nothing_else_stays() {
    let dir = link_test_kit::TempDir::new("collections-whole");
    let here = Folder::at(&dir.join("here"), &dir.join("here-data"), "aaaaaaaaaaaa").unwrap();
    let there = Folder::at(&dir.join("there"), &dir.join("there-data"), "aaaaaaaaaaaa").unwrap();
    let (here, there): (&dyn Store, &dyn Store) = (&here, &there);
    let a = agent();
    let from = Kept::new(a.clone(), |_| here);
    let to = Kept::new(a.clone(), |_| there);

    here.file_write(&a, "instructions/instruction.md", b"Be kind.", 0)
        .unwrap();
    here.file_write(&a, "skills/web/SKILL.md", b"# Web", 0)
        .unwrap();
    here.append(&a, "telegram:42", &event(1, "user", "Hi"))
        .unwrap();
    here.append(&a, "telegram:42", &event(2, "assistant", "Hello."))
        .unwrap();
    here.tools_narrow(&a, "task:1", &["memory__search".into()])
        .unwrap();
    here.job_put(&a, Place::Waiting, &job("j1", 100)).unwrap();
    here.job_put(&a, Place::Firing, &job("j2", 50)).unwrap();
    // Removed, its narrowing kept: it moves narrow.
    here.append(&a, "task:2", &event(1, "user", "go")).unwrap();
    here.tools_narrow(&a, "task:2", &[]).unwrap();
    here.remove(&a, "task:2").unwrap();

    // What the other end held before: one stale of each.
    there
        .file_write(&a, "instructions/old.md", b"gone", 0)
        .unwrap();
    there
        .append(&a, "slack:D1", &event(1, "user", "old"))
        .unwrap();
    there.job_put(&a, Place::Waiting, &job("j9", 1)).unwrap();
    // And the first of telegram:42, as a move back would find it.
    there
        .append(&a, "telegram:42", &event(1, "user", "Hi"))
        .unwrap();

    let stream = staged(&from, true);
    put(&to, &stream).unwrap();
    assert_eq!(staged(&to, true), stream);
    assert_eq!(
        there.file_list(&a, "instructions/").unwrap(),
        ["instructions/instruction.md"]
    );
    assert_eq!(there.read(&a, "telegram:42", 1).unwrap().len(), 2);
    assert_eq!(
        there.tools_read(&a, "task:1").unwrap(),
        Some(vec!["memory__search".to_string()])
    );
    assert_eq!(there.tools_read(&a, "task:2").unwrap(), Some(Vec::new()));
    assert_eq!(there.last(&a, "task:2").unwrap(), 0);
    assert_eq!(
        there.job_get(&a, Place::Firing, "j2").unwrap(),
        Some(job("j2", 50))
    );
    assert_eq!(there.job_get(&a, Place::Waiting, "j9").unwrap(), None);
    // Put again, nothing changes.
    put(&to, &stream).unwrap();
    assert_eq!(staged(&to, true), stream);
}

/// The smallest bytes taken as a PNG.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nmade up";

/// Message `seq` with one attachment, `file`, of these bytes.
fn sent(seq: u64, file: &str, media: &str, bytes: &[u8]) -> Value {
    let mut event = event(seq, "user", "Look");
    let kind = match media.starts_with("image/") {
        true => "image",
        false => "document",
    };
    event["parts"] = serde_json::json!([
        {"kind": kind, "media": media, "file": file, "bytes": bytes.len()}
    ]);
    event
}

/// What's sent with a conversation arrives with it, the same bytes,
/// where its events name it: what no event names stays behind, and
/// what the other end held that the stream doesn't goes.
#[test]
fn a_conversation_arrives_with_what_was_sent_in_it() {
    let dir = link_test_kit::TempDir::new("collections-parts");
    let here = Folder::at(&dir.join("here"), &dir.join("here-data"), "aaaaaaaaaaaa").unwrap();
    let there = Folder::at(&dir.join("there"), &dir.join("there-data"), "aaaaaaaaaaaa").unwrap();
    let (here, there): (&dyn Store, &dyn Store) = (&here, &there);
    let a = agent();
    here.append(&a, "telegram:42", &sent(1, "parts/a.png", "image/png", PNG))
        .unwrap();
    // Gone from here, as a deleted message's is: its event still moves.
    here.append(&a, "telegram:42", &sent(2, "parts/b.png", "image/png", PNG))
        .unwrap();
    // No longer what its event says it is.
    here.append(&a, "telegram:42", &sent(3, "parts/c.png", "image/png", PNG))
        .unwrap();
    let parts = |end: &str| dir.join(end).join("chats/telegram-42/parts");
    std::fs::create_dir_all(parts("here-data")).unwrap();
    std::fs::write(parts("here-data").join("a.png"), PNG).unwrap();
    std::fs::write(parts("here-data").join("c.png"), "another file").unwrap();
    std::fs::write(parts("here-data").join("unnamed.png"), PNG).unwrap();
    there
        .append(&a, "telegram:42", &sent(1, "parts/a.png", "image/png", PNG))
        .unwrap();
    std::fs::create_dir_all(parts("there-data")).unwrap();
    std::fs::write(parts("there-data").join("a.png"), "half").unwrap();
    std::fs::write(parts("there-data").join("old.png"), PNG).unwrap();
    // And a conversation of its own there, with one: it goes whole.
    there
        .append(&a, "slack:D1", &sent(1, "parts/x.png", "image/png", PNG))
        .unwrap();
    let old = dir.join("there-data/chats/slack-D1");
    std::fs::create_dir_all(old.join("parts")).unwrap();
    std::fs::write(old.join("parts/x.png"), PNG).unwrap();

    let from = Kept::new(a.clone(), |_| here);
    let to = Kept::new(a.clone(), |_| there);
    let stream = staged(&from, true);
    put(&to, &stream).unwrap();
    assert_eq!(
        std::fs::read(parts("there-data").join("a.png")).unwrap(),
        PNG
    );
    let names: Vec<_> = std::fs::read_dir(parts("there-data"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.png"]);
    assert_eq!(there.read(&a, "telegram:42", 1).unwrap().len(), 3);
    assert!(!old.exists());
    assert_eq!(staged(&to, true), stream);
}

/// A store that keeps messages alone.
struct Alone(Folder);

impl Store for Alone {
    fn name(&self) -> &str {
        "alone"
    }
    fn call(
        &self,
        request: &link_store_contract::store::Request,
    ) -> anyhow::Result<link_store_contract::store::Reply> {
        Store::call(&self.0, request)
    }
}

/// What a store that keeps messages alone leaves behind is counted for
/// who moved the agent, and one that keeps it all leaves nothing.
#[test]
fn what_a_store_leaves_behind_is_counted() {
    let dir = link_test_kit::TempDir::new("collections-behind");
    let folder = |end: &str| {
        Folder::at(
            &dir.join(end),
            &dir.join(format!("{end}-data")),
            "aaaaaaaaaaaa",
        )
    };
    let (whole, alone) = (folder("whole").unwrap(), Alone(folder("alone").unwrap()));
    let event = sent(1, "parts/a.png", "image/png", PNG);
    let stream = BTreeMap::from([
        (
            "files/chats/telegram-42/events.jsonl".to_string(),
            format!("{event}\n").into_bytes(),
        ),
        ("files/chats/telegram-42/parts/a.png".into(), PNG.to_vec()),
    ]);
    let left = |store: &dyn Store| put(&Kept::new(agent(), |_| store), &stream).unwrap();
    assert_eq!(left(&whole), None);
    let behind = Unkept {
        attachments: 1,
        store: "alone".into(),
    };
    assert_eq!(left(&alone), Some(behind));
    assert_eq!(alone.read(&agent(), "telegram:42", 1).unwrap(), [event]);
}

/// An attachment is taken only as an event of its conversation names
/// it: its size, its type and its name, and nothing else in a folder.
#[test]
fn an_attachment_no_event_vouches_for_is_refused() {
    let dir = link_test_kit::TempDir::new("collections-parts-refused");
    let there = Folder::at(&dir.join("there"), &dir.join("there-data"), "aaaaaaaaaaaa").unwrap();
    let to = Kept::new(agent(), |_| &there as &dyn Store);
    let stream = |event: &Value, file: &str, bytes: &[u8]| {
        BTreeMap::from([
            (
                "files/chats/telegram-42/events.jsonl".to_string(),
                format!("{event}\n").into_bytes(),
            ),
            (format!("files/chats/telegram-42/{file}"), bytes.to_vec()),
        ])
    };
    let named = sent(1, "parts/a.png", "image/png", PNG);
    let html = b"<script>x</script>";
    let mut many = named.clone();
    many["parts"] = (0..=link_model_contract::chat::media::PARTS_MAX)
        .map(|n| {
            serde_json::json!(
                {"kind": "image", "media": "image/png", "file": format!("parts/{n}.png"),
                 "bytes": PNG.len()}
            )
        })
        .collect();
    for (why, stream) in [
        ("named by none", stream(&named, "parts/b.png", PNG)),
        (
            "longer",
            stream(&named, "parts/a.png", &[PNG, b"more"].concat()),
        ),
        (
            "another type",
            stream(
                &sent(1, "parts/a.png", "image/png", html),
                "parts/a.png",
                html,
            ),
        ),
        (
            "a type no message holds",
            stream(
                &sent(1, "parts/a.html", "text/html", html),
                "parts/a.html",
                html,
            ),
        ),
        (
            "past the most a message holds",
            stream(&many, "parts/8.png", PNG),
        ),
        ("another folder", stream(&named, "other/a.png", PNG)),
        ("deeper", stream(&named, "parts/deep/a.png", PNG)),
        ("hidden", stream(&named, "parts/.a.png", PNG)),
    ] {
        assert!(check(&stream).is_err(), "{why}");
        assert!(put(&to, &stream).is_err(), "{why}");
    }
    assert!(!dir.join("there-data/chats").exists());
    put(&to, &stream(&named, "parts/a.png", PNG)).unwrap();
}

/// An event and a job are sent in one form, their keys in order at
/// every depth, whatever order they're kept in and whichever features
/// `serde_json` was built with: two builds of `lnk` hash them the same.
#[test]
fn an_event_and_a_job_are_sent_as_the_same_bytes_by_every_build() {
    let dir = link_test_kit::TempDir::new("collections-bytes");
    let here = Folder::at(&dir.join("here"), &dir.join("here-data"), "aaaaaaaaaaaa").unwrap();
    let here: &dyn Store = &here;
    let a = agent();
    let kept: Value = serde_json::from_str(
        r#"{"seq":1,"text":"Hi","role":"user","said":{"z":1,"a":[{"y":2,"b":"é"}]}}"#,
    )
    .unwrap();
    here.append(&a, "telegram:42", &kept).unwrap();
    here.job_put(&a, Place::Waiting, &job("j1", 100)).unwrap();
    let stream = staged(&Kept::new(a, |_| here), true);
    assert_eq!(
        String::from_utf8_lossy(&stream["files/chats/telegram-42/events.jsonl"]),
        "{\"role\":\"user\",\"said\":{\"a\":[{\"b\":\"é\",\"y\":2}],\"z\":1},\"seq\":1,\"text\":\"Hi\"}\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&stream["schedule/waiting/j1.json"]),
        r#"{"due":100,"id":"j1","spec":{"id":"j1","kind":"schedule","text":"hi"}}"#
    );
}

/// A copy carries no jobs: the agent still runs, and they're its
/// scheduler's until it's paused.
#[test]
fn jobs_are_carried_in_a_switch_alone() {
    let dir = link_test_kit::TempDir::new("collections-jobs");
    let here = Folder::at(&dir.join("here"), &dir.join("here-data"), "aaaaaaaaaaaa").unwrap();
    let here: &dyn Store = &here;
    let a = agent();
    here.job_put(&a, Place::Waiting, &job("j1", 100)).unwrap();
    let from = Kept::new(a, |_| here);
    assert!(
        staged(&from, false)
            .keys()
            .all(|p| !p.starts_with("schedule/"))
    );
    assert_eq!(
        staged(&from, true).keys().collect::<Vec<_>>(),
        ["schedule/day.json", "schedule/waiting/j1.json"]
    );
}

/// Files staged, each read noted with what the store held of the first
/// conversation then.
struct Watched<'a> {
    files: BTreeMap<String, Vec<u8>>,
    store: &'a dyn Store,
    reads: std::sync::Mutex<Vec<(String, u64)>>,
}

impl Staged for Watched<'_> {
    fn list(&self, prefix: &str) -> anyhow::Result<Vec<String>> {
        self.files.list(prefix)
    }

    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        let held = self.store.last(&agent(), "a")?;
        self.reads.lock().unwrap().push((path.into(), held));
        self.files.read(path)
    }
}

/// Conversations are read one at a time: each is checked before the
/// next is read, and put before the next is read again.
#[test]
fn conversations_are_read_one_at_a_time() {
    let dir = link_test_kit::TempDir::new("collections-one");
    let there = Folder::at(&dir.join("there"), &dir.join("there-data"), "aaaaaaaaaaaa").unwrap();
    let there: &dyn Store = &there;
    there
        .append(&agent(), "z", &event(1, "user", "old"))
        .unwrap();
    let log = |seq| format!("{}\n", event(seq, "user", "Hi")).into_bytes();
    let reads = |first: Vec<u8>| {
        let watched = Watched {
            files: BTreeMap::from([
                ("files/chats/a/events.jsonl".into(), first),
                ("files/chats/b/events.jsonl".into(), log(1)),
            ]),
            store: there,
            reads: Default::default(),
        };
        let put = put(&Kept::new(agent(), |_| there), &watched);
        (put.is_ok(), watched.reads.into_inner().unwrap())
    };
    let (a, b) = (
        "files/chats/a/events.jsonl".to_string(),
        "files/chats/b/events.jsonl".to_string(),
    );
    assert_eq!(reads(log(2)), (false, vec![(a.clone(), 0)]));
    assert_eq!(there.last(&agent(), "z").unwrap(), 1, "nothing changed");
    assert_eq!(
        reads(log(1)),
        (true, vec![(a.clone(), 0), (b.clone(), 0), (a, 0), (b, 1)])
    );
    assert_eq!(there.last(&agent(), "z").unwrap(), 0);
}

/// A stream whose job's file names another job, or a place that isn't
/// one, is refused.
#[test]
fn a_job_the_stream_misnames_is_refused() {
    let dir = link_test_kit::TempDir::new("collections-misnamed");
    let there = Folder::at(&dir.join("there"), &dir.join("there-data"), "aaaaaaaaaaaa").unwrap();
    let to = Kept::new(agent(), |_| &there as &dyn Store);
    let bytes = serde_json::to_vec(&job("j1", 1)).unwrap();
    for path in ["schedule/waiting/j2.json", "schedule/later/j1.json"] {
        let stream = BTreeMap::from([(path.to_string(), bytes.clone())]);
        assert!(put(&to, &stream).is_err(), "{path}");
    }
}

/// An owner's chats go by their records too, one nothing was said in yet
/// among them, and one the stream doesn't hold goes.
#[test]
fn an_owners_chats_go_with_their_records() {
    use link_store_contract::store::folder::ChatRecord;
    let dir = link_test_kit::TempDir::new("collections-records");
    let folder = |end: &str| {
        Folder::at(
            &dir.join(end),
            &dir.join(format!("{end}-data")),
            "aaaaaaaaaaaa",
        )
        .unwrap()
    };
    let (here, there) = (folder("here"), folder("there"));
    let record = |id: &str, title: &str| ChatRecord {
        id: id.into(),
        title: Some(title.into()),
        made: "2026-11-29T00:00:00Z".into(),
        ..ChatRecord::default()
    };
    let kept = |store: &Folder| store.chat_records().unwrap().all().unwrap();
    let keep = |store: &Folder, id, title| {
        let records = store.chat_records().unwrap();
        records.keep(&record(id, title)).unwrap();
    };
    keep(&here, "chat:a1b2c3d4e5f6", "Trip");
    keep(&here, "chat:k7m2p9q4r8s3", "Nothing yet");
    keep(&there, "chat:m1m2m3m4m5m6", "Gone since");
    let event = serde_json::json!({"seq": 1, "role": "user", "text": "Where to?"});
    here.append(&agent(), "chat:a1b2c3d4e5f6", &event).unwrap();
    let mut stream = BTreeMap::new();
    read(&Kept::new(agent(), |_| &here), false, |path, bytes| {
        stream.insert(path.to_string(), bytes.to_vec());
        Ok(())
    })
    .unwrap();
    put(&Kept::new(agent(), |_| &there), &stream).unwrap();
    assert_eq!(kept(&there), kept(&here));
    assert_eq!(kept(&there).len(), 2);
    let said = Store::read(&there, &agent(), "chat:a1b2c3d4e5f6", 1).unwrap();
    assert_eq!(said, [event]);
}
