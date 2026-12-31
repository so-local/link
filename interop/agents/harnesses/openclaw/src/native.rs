//! Read-only backfill of native SQLite windows and retained JSONL archives.
//! No native routing identity is inferred from a display title or a file name.

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use link_harness_contract::harness::home_files;
use link_harness_contract::{
    asp::{Kind, acp::schema::v1::SessionUpdate, forms::Session, methods::NotTaken},
    harness::transcript::{self, Records, or_left},
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

#[derive(serde::Deserialize)]
struct Layout {
    agents: String,
    database: String,
    sessions: String,
    max_bytes: u64,
}
static LAYOUT: std::sync::LazyLock<Layout> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("native.toml")).expect("checked native layout")
});

/// Gives `each` conversation OpenClaw in `home` holds as it's read. What
/// can't be read stays there and is named in the answer, a record at a time
/// where it can be.
pub fn export_each(home: &Path, each: &mut dyn FnMut(Session)) -> anyhow::Result<Vec<NotTaken>> {
    let mut omissions = Vec::new();
    // A deleted chat's archive is in its database and a file of its own.
    let (mut once, mut any) = (transcript::Once::default(), false);
    let mut each = |session: Session, omissions: &mut Vec<NotTaken>| {
        if once.is_first(&session, omissions) {
            any = true;
            each(session);
        }
    };
    for agent in entries(&home.join(&LAYOUT.agents), true, &mut omissions) {
        let native = agent.join(&LAYOUT.sessions);
        let path = agent.join(&LAYOUT.database);
        match database(&path, &native, &mut each, &mut omissions) {
            // Another holds it for now: trying again reads it.
            Err(err) if busy(&err) => {
                return Err(err).with_context(|| format!("reading {}", path.display()));
            }
            read => or_left(read, Kind::Sessions, shown(home, &path), &mut omissions),
        };
        // Old JSONL transcripts, including pre-compaction and reset copies,
        // remain archives even after SQLite has become the active store.
        for file in entries(&native, false, &mut omissions) {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            if name.ends_with(".jsonl") || name.contains(".jsonl.") {
                let shown = shown(home, &file);
                let read = transcript(&file, &name, &shown, &mut omissions);
                if let Some(session) = or_left(read, Kind::Sessions, &shown, &mut omissions) {
                    each(session, &mut omissions);
                }
            }
        }
    }
    if any {
        omissions.push(NotTaken {kind:Kind::Sessions,reason:
        "Native routing, active-window selection and runtime-only state remain in the OpenClaw home; raw records and readable text/tool history are archived separately and never replay tool effects".into()});
    }
    Ok(omissions)
}

/// `path` as a person finds it, from home `home`.
fn shown(home: &Path, path: &Path) -> String {
    let path = path.strip_prefix(home).unwrap_or(path);
    path.display().to_string()
}

/// Whether another holds the database `err` is of, for now.
fn busy(err: &anyhow::Error) -> bool {
    let code = err.downcast_ref::<rusqlite::Error>();
    let code = code.and_then(rusqlite::Error::sqlite_error_code);
    matches!(
        code,
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// The conversations of the database at `path`, if there is one, and of
/// the archives it names in `native`, to `each`.
fn database(
    path: &Path,
    native: &Path,
    each: &mut dyn FnMut(Session, &mut Vec<NotTaken>),
    omissions: &mut Vec<NotTaken>,
) -> anyhow::Result<()> {
    if !path.try_exists()? {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file(),
        "native session database is not a regular file"
    );
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("BEGIN")?;
    let windows = db.prepare("SELECT w.session_id, w.session_key, n.current_session_id FROM session_windows w LEFT JOIN session_nodes n ON n.session_key = w.session_key ORDER BY w.created_at, w.session_id")?
        .query_map([], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,Option<String>>(2)?)))?
        .collect::<Result<Vec<_>,_>>()?;
    let compressed = db
        .prepare("PRAGMA table_info(transcript_events)")?
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .any(|name| name == "event_zstd");
    for (id, key, current) in windows {
        let what = format!("Conversation {key} ({id})");
        let read = window(&db, compressed, &id);
        let Some(records) = or_left(read, Kind::Sessions, &what, omissions) else {
            continue;
        };
        // Cold and reset archives are read separately below. An empty
        // hot table never replaces their retained history.
        if records.whole.is_empty() {
            transcript::left_records(&what, records.unread, omissions);
            continue;
        }
        let name = if Some(&id) == current.as_ref() {
            crate::workarounds::acp_session_ids::native_id(&key)
        } else {
            format!("archive:{key}:{id}")
        };
        each(session(&name, records, &what, omissions), omissions);
    }
    // Retained archive blobs include reset/deletion histories. Cold
    // file references are checked through the native archive reader.
    for (table, sql) in [
        (
            "session_transcript_archives",
            "SELECT session_id, archive_name, archive_blob, encoding, archive_sha256 FROM session_transcript_archives ORDER BY created_at",
        ),
        (
            "session_transcript_cold_archives",
            "SELECT session_id, archive_name, archive_blob, 'zstd', archive_sha256 FROM session_transcript_cold_archives ORDER BY archived_at",
        ),
    ] {
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [table],
            |r| r.get(0),
        )?;
        if !exists {
            continue;
        }
        let mut query = db.prepare(sql)?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let what = format!("Archive {name}");
            let read = archive(row, native, &name);
            if let Some(records) = or_left(read, Kind::Sessions, &what, omissions) {
                let id = format!("archive:{id}:{name}");
                each(session(&id, records, &what, omissions), omissions);
            }
        }
    }
    db.execute_batch("ROLLBACK")?;
    Ok(())
}

/// The records of window `id` in `db`, whose events may be `compressed`.
fn window(db: &Connection, compressed: bool, id: &str) -> anyhow::Result<Records> {
    let raw = if compressed {
        "SELECT event_json, event_zstd, event_utf8_bytes FROM transcript_events WHERE session_id = ?1 ORDER BY seq"
    } else {
        "SELECT event_json, NULL, NULL FROM transcript_events WHERE session_id = ?1 ORDER BY seq"
    };
    let mut records = Records::default();
    let mut query = db.prepare(raw)?;
    let mut rows = query.query([id])?;
    let mut at = 0;
    while let Some(row) = rows.next()? {
        match event(row) {
            Ok(event) => records.whole.push((at, event)),
            // The caller names how many.
            Err(_) => records.unread += 1,
        }
        at += 1;
    }
    Ok(records)
}

/// The transcript event `row` holds.
fn event(row: &rusqlite::Row) -> anyhow::Result<Value> {
    let text: Option<String> = row.get(0)?;
    let bytes = match text {
        Some(text) => text.into_bytes(),
        None => {
            let bytes: Vec<u8> = row.get(1)?;
            let decoded = decode(&bytes, true)?;
            ensure!(
                Some(decoded.len() as i64) == row.get::<_, Option<i64>>(2)?,
                "native transcript length mismatch"
            );
            decoded
        }
    };
    serde_json::from_slice(&bytes).context("reading native transcript event")
}

/// The records of the archive `name` that `row` holds, or names in `native`.
fn archive(row: &rusqlite::Row, native: &Path, name: &str) -> anyhow::Result<Records> {
    let blob: Option<Vec<u8>> = row.get(2)?;
    let encoding: String = row.get(3)?;
    let digest: String = row.get(4)?;
    let blob = match blob {
        Some(blob) => blob,
        None => {
            ensure!(
                Path::new(name).components().count() == 1 && !name.starts_with('.'),
                "invalid cold archive name"
            );
            whole(&native.join("cold").join(name))?
        }
    };
    ensure!(
        link_digest::sha256(&blob) == digest,
        "native archive checksum mismatch"
    );
    ensure!(
        matches!(encoding.as_str(), "identity" | "zstd"),
        "unsupported native archive encoding"
    );
    Ok(transcript::records(&decode(&blob, encoding == "zstd")?))
}

/// The conversation of the JSONL transcript `file`, `name` in its folder
/// and `shown` to a person.
fn transcript(
    file: &Path,
    name: &str,
    shown: &str,
    omissions: &mut Vec<NotTaken>,
) -> anyhow::Result<Session> {
    let bytes = whole(file)?;
    let compressed = bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]);
    let records = transcript::records(&decode(&bytes, compressed)?);
    let header = records
        .header()
        .context("its first record, which says whose it is, isn't whole")?;
    let id = header["id"]
        .as_str()
        .or_else(|| header["sessionId"].as_str())
        .context("native transcript has no source session identity")?;
    let id = format!("archive:{id}:{name}");
    Ok(session(&id, records, shown, omissions))
}

/// The plain file at `path`, whole.
fn whole(path: &Path) -> anyhow::Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= LAYOUT.max_bytes,
        "native archive is not a supported regular file"
    );
    home_files::read_at_most(path, LAYOUT.max_bytes)?
        .context("a native archive went as it was read")
}

/// The folders in `path`, or its files, sorted: none when it isn't there.
/// A link is named in `omissions` and never followed.
fn entries(path: &Path, directory: bool, omissions: &mut Vec<NotTaken>) -> Vec<PathBuf> {
    let read = std::fs::read_dir(path).and_then(Iterator::collect::<Result<Vec<_>, _>>);
    let read = match read {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        read => read.map_err(anyhow::Error::from),
    };
    let mut found = Vec::new();
    let entries = or_left(read, Kind::Sessions, path.display(), omissions);
    for entry in entries.into_iter().flatten() {
        let at = entry.path();
        let kind = entry.file_type().map_err(anyhow::Error::from);
        let kind = kind.and_then(|kind| {
            ensure!(!kind.is_symlink(), "it's a link");
            Ok(kind)
        });
        let Some(kind) = or_left(kind, Kind::Sessions, at.display(), omissions) else {
            continue;
        };
        if kind.is_dir() == directory && (kind.is_dir() || kind.is_file()) {
            found.push(at);
        }
    }
    found.sort();
    found
}

fn decode(bytes: &[u8], compressed: bool) -> anyhow::Result<Vec<u8>> {
    let reader: Box<dyn Read + '_> = if compressed {
        Box::new(zstd::stream::read::Decoder::new(bytes)?)
    } else {
        Box::new(bytes)
    };
    let mut raw = Vec::new();
    reader.take(LAYOUT.max_bytes + 1).read_to_end(&mut raw)?;
    ensure!(
        raw.len() as u64 <= LAYOUT.max_bytes,
        "native archive exceeds the supported decode limit"
    );
    Ok(raw)
}

/// Conversation `id` of `records`, `what` naming it: each as it is, then
/// what a person reads of it. Those that can't be read are counted in
/// `omissions`.
fn session(id: &str, records: Records, what: &str, omissions: &mut Vec<NotTaken>) -> Session {
    let mut updates = Vec::new();
    let mut unread = records.unread;
    for (i, raw) in records.whole {
        let event = event_of(&raw);
        let record = event.as_ref().ok().and_then(|event| event["id"].as_str());
        let record = record.map_or_else(|| i.to_string(), str::to_owned);
        updates.push(transcript::original("openclaw", id, &record, raw));
        match event.and_then(|event| readable(&event, &record)) {
            Ok(readable) => updates.extend(readable),
            // It still goes as it is.
            Err(_) => unread += 1,
        }
    }
    transcript::left_records(what, unread, omissions);
    Session {
        evidence: None,
        session_id: id.to_string().into(),
        title: None,
        updates,
        harness: None,
        tools: None,
    }
}

/// The event `raw` holds: itself, or the one a cold archive's row does.
fn event_of(raw: &Value) -> anyhow::Result<Value> {
    if raw["kind"] != "event" {
        return Ok(raw.clone());
    }
    let event = raw["row"]["event_json"].as_str();
    Ok(serde_json::from_str(
        event.context("missing cold archive event")?,
    )?)
}

/// What a person reads of event `raw`, `record` naming it.
fn readable(raw: &Value, record: &str) -> anyhow::Result<Vec<SessionUpdate>> {
    let mut updates = Vec::new();
    let message = raw.get("message").unwrap_or(raw);
    let role = message["role"].as_str().unwrap_or_default();
    let text = transcript::text_content(&message["content"]);
    if matches!(role, "user" | "assistant") && !text.is_empty() {
        updates.push(transcript::text(role == "user", &text, record));
    }
    if role == "assistant" {
        for block in message["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["type"] == "toolCall")
        {
            updates.push(serde_json::from_value(
                json!({"sessionUpdate":"tool_call","toolCallId":block["id"],
                "title":block["name"],"name":block["name"],"rawInput":block["arguments"]}),
            )?);
        }
    }
    if role == "toolResult" {
        updates.push(serde_json::from_value(json!({"sessionUpdate":"tool_call_update","toolCallId":message["toolCallId"],
            "status":if message["isError"]==true {"failed"} else {"completed"},"rawOutput":message["content"]}))?);
    }
    Ok(updates)
}

#[cfg(test)]
mod tests {
    use super::*;

    use link_harness_contract::asp::State;

    /// Every conversation OpenClaw in `home` holds, together.
    fn export(home: &Path) -> anyhow::Result<State> {
        let mut sessions = Vec::new();
        let omissions = export_each(home, &mut |session| sessions.push(session))?;
        Ok(State {
            sessions: Some(sessions),
            omissions,
            ..Default::default()
        })
    }

    #[test]
    fn sqlite_backfill_preserves_compacted_windows_raw_extensions_and_tool_results() {
        let home = link_test_kit::TempDir::new("openclaw-backfill");
        let database = home
            .join(&LAYOUT.agents)
            .join("main")
            .join(&LAYOUT.database);
        std::fs::create_dir_all(database.parent().unwrap()).unwrap();
        let db = Connection::open(&database).unwrap();
        db.execute_batch("CREATE TABLE session_nodes(session_key TEXT,current_session_id TEXT);
            CREATE TABLE session_windows(session_id TEXT,session_key TEXT,created_at INTEGER);
            CREATE TABLE transcript_events(session_id TEXT,seq INTEGER,event_json TEXT,event_zstd BLOB,event_utf8_bytes INTEGER);
            INSERT INTO session_nodes VALUES('agent:main:telegram:account:group:42:topic:1','current');
            INSERT INTO session_windows VALUES('old','agent:main:telegram:account:group:42:topic:1',1);
            INSERT INTO session_windows VALUES('current','agent:main:telegram:account:group:42:topic:1',2);
            INSERT INTO session_windows VALUES('inactive','agent:main:telegram:second:group:42:topic:1',3);").unwrap();
        let user=json!({"id":"r1","message":{"role":"user","content":"Correction: use green; check the invoice next"},"unknown":{"kept":true}}).to_string();
        db.execute(
            "INSERT INTO transcript_events VALUES('old',1,?1,NULL,NULL)",
            [&user],
        )
        .unwrap();
        let tool=json!({"id":"r2","message":{"role":"toolResult","toolCallId":"c1","content":[{"type":"text","text":"invoice pending"}]}}).to_string();
        let compressed = zstd::stream::encode_all(tool.as_bytes(), 0).unwrap();
        db.execute(
            "INSERT INTO transcript_events VALUES('current',1,NULL,?1,?2)",
            rusqlite::params![compressed, tool.len() as i64],
        )
        .unwrap();
        db.execute(
            "INSERT INTO transcript_events VALUES('inactive',1,?1,NULL,NULL)",
            [&user],
        )
        .unwrap();
        let state = export(&home).unwrap();
        let sessions = state.sessions.unwrap();
        assert_eq!(sessions.len(), 3);
        assert!(sessions.iter().any(|s| {
            s.messages()
                .iter()
                .any(|m| m.text.contains("check the invoice next"))
        }));
        let raw = serde_json::to_string(&sessions).unwrap();
        assert!(
            raw.contains("unknown")
                && raw.contains("invoice pending")
                && raw.contains("tool_call_update")
        );
        assert_eq!(export(&home).unwrap().sessions.unwrap(), sessions);
        assert!(!state.omissions.is_empty());
        let envelope = json!({"kind":"event","unknownHeader":true,
            "row":{"event_json":user,"seq":7}});
        let records = transcript::records(envelope.to_string().as_bytes());
        let cold = session("cold", records, "cold", &mut Vec::new());
        assert_eq!(cold.messages().len(), 1);
        assert_eq!(transcript::source(&cold.updates[0]).unwrap().1, &envelope);
    }

    /// A chat deleted in OpenClaw stands twice, in its database and as a
    /// file under the same name: it comes once, and one that says something
    /// else is named.
    #[test]
    fn a_deleted_chat_kept_twice_comes_once() {
        let home = link_test_kit::TempDir::new("openclaw-deleted");
        let agent = home.join(&LAYOUT.agents).join("main");
        let folder = agent.join(&LAYOUT.sessions);
        std::fs::create_dir_all(&folder).unwrap();
        let database = agent.join(&LAYOUT.database);
        std::fs::create_dir_all(database.parent().unwrap()).unwrap();
        let db = Connection::open(&database).unwrap();
        db.execute_batch(
            "CREATE TABLE session_nodes(session_key TEXT,current_session_id TEXT);
             CREATE TABLE session_windows(session_id TEXT,session_key TEXT,created_at INTEGER);
             CREATE TABLE transcript_events(session_id TEXT,seq INTEGER,event_json TEXT);
             CREATE TABLE session_transcript_archives(session_id TEXT,archive_name TEXT,
               archive_blob BLOB,encoding TEXT,archive_sha256 TEXT,created_at INTEGER);",
        )
        .unwrap();
        for (id, there) in [("same", "Hello"), ("other", "Bye")] {
            let chat = |text: &str| {
                let head = json!({"type": "session", "id": id});
                let said = json!({"id": "m", "message": {"role": "user", "content": text}});
                format!("{head}\n{said}\n").into_bytes()
            };
            let name = format!("{id}.jsonl.deleted.2026-12-01");
            let blob = chat("Hello");
            let digest = link_digest::sha256(&blob);
            db.execute(
                "INSERT INTO session_transcript_archives VALUES(?1,?2,?3,'identity',?4,1)",
                rusqlite::params![id, name, blob, digest],
            )
            .unwrap();
            std::fs::write(folder.join(name), chat(there)).unwrap();
        }
        let state = export(&home).unwrap();
        let texts: Vec<String> = state
            .sessions
            .unwrap()
            .iter()
            .flat_map(Session::messages)
            .map(|message| message.text)
            .collect();
        assert_eq!(texts, ["Hello", "Hello"]);
        let named: Vec<&str> = state.omissions.iter().map(|o| o.reason.as_str()).collect();
        let named = named.join("\n");
        assert!(named.contains("other.jsonl.deleted"), "{named}");
        assert!(!named.contains("same.jsonl.deleted"), "{named}");
    }

    /// What can't be read stays where it is and is named, a record at a
    /// time, and the rest comes.
    #[test]
    fn what_cannot_be_read_is_named_and_the_rest_comes() {
        let home = link_test_kit::TempDir::new("openclaw-unread");
        let agent = home.join(&LAYOUT.agents).join("main");
        let folder = agent.join(&LAYOUT.sessions);
        std::fs::create_dir_all(&folder).unwrap();
        let head = json!({"type": "session", "id": "one"});
        let said = |text: &str| json!({"id": "m", "message": {"role": "user", "content": text}});
        let cut = format!(
            "{head}\n{}\nnot json\n{}\n{{\"id\":",
            said("Hello"),
            said("Bye")
        );
        std::fs::write(folder.join("cut.jsonl"), cut).unwrap();
        std::fs::write(folder.join("noise.jsonl"), [0xff, 0x00, 0xfe]).unwrap();
        std::fs::write(
            folder.join("whole.jsonl"),
            format!("{head}\n{}\n", said("Whole")),
        )
        .unwrap();
        std::os::unix::fs::symlink("whole.jsonl", folder.join("linked.jsonl")).unwrap();
        let database = agent.join(&LAYOUT.database);
        std::fs::create_dir_all(database.parent().unwrap()).unwrap();
        std::fs::write(
            &database,
            "not a database, and long enough to be read as one",
        )
        .unwrap();

        let state = export(&home).unwrap();
        let sessions = state.sessions.unwrap();
        let texts: Vec<String> = sessions
            .iter()
            .flat_map(Session::messages)
            .map(|message| message.text)
            .collect();
        assert_eq!(texts, ["Hello", "Bye", "Whole"]);
        let named: Vec<&str> = state.omissions.iter().map(|o| o.reason.as_str()).collect();
        let named = named.join("\n");
        for what in [
            "cut.jsonl comes without 2",
            "noise.jsonl",
            "linked.jsonl",
            &LAYOUT.database,
        ] {
            assert!(named.contains(what), "{what}: {named}");
        }
        assert!(!named.contains("whole.jsonl"), "{named}");
    }
}
