//! DeepSeek Harness's agent state, for the hub's ASP ([`link_harness_hub::Store`]):
//! its retained session generations backfilled without changing native
//! logs, native format upgrades and runtime reconstruction remaining
//! DSH's own; and who it is, as [`crate::identity`] reads and writes it.

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use link_harness_contract::harness::home_files;
use link_harness_contract::{
    asp::{
        AgentState, Kind, State,
        forms::Session,
        methods::{Imported, NotTaken},
    },
    harness::transcript::{self, or_left},
};
use serde_json::{Value, json};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    pub home: String,
    max_bytes: u64,
    current_version: u64,
    max_depth: usize,
    pub instructions: String,
    pub skills: String,
}
pub(crate) static LAYOUT: std::sync::LazyLock<Layout> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("native.toml")).expect("checked native session layout")
});

pub struct DeepSeek {
    pub home: PathBuf,
}

/// The kinds it gives and takes of its own, besides its sessions.
const KINDS: [Kind; 2] = [Kind::Instructions, Kind::Skills];

/// What Link takes from it and never writes back: its scheduled tasks.
const GIVEN: [Kind; 1] = [Kind::Schedules];

/// What its hub gives and takes, as its contract says: its sessions read
/// from its logs and its identity both ways. Sessions come in through the
/// hub's portable continuation, never into its native logs.
pub fn kinds() -> AgentState {
    AgentState {
        export: [Kind::Sessions]
            .into_iter()
            .chain(KINDS)
            .chain(GIVEN)
            .collect(),
        import: [Kind::Sessions].into_iter().chain(KINDS).collect(),
    }
}

impl link_harness_hub::Store for DeepSeek {
    fn kinds(&self) -> AgentState {
        AgentState {
            export: kinds().export,
            import: KINDS.to_vec(),
        }
    }
    fn export(&self, kinds: &[Kind]) -> anyhow::Result<State> {
        let mut sessions = Vec::new();
        let state = self.export_each(kinds, &mut |session| sessions.push(session))?;
        Ok(State {
            sessions: kinds.contains(&Kind::Sessions).then_some(sessions),
            ..state
        })
    }
    fn export_each(&self, kinds: &[Kind], each: &mut dyn FnMut(Session)) -> anyhow::Result<State> {
        let mut state = crate::identity::export(&self.home)?;
        if !kinds.contains(&Kind::Instructions) {
            state.instructions = None;
        }
        if !kinds.contains(&Kind::Skills) {
            state.skills = None;
        }
        if kinds.contains(&Kind::Schedules) {
            // An unreadable schedule file never keeps the rest of the agent
            // from leaving: the schedules are named not-carried, with the
            // file's path, and the export goes on.
            let store = self.home.join(&LAYOUT.home).join(crate::schedules::STORE);
            state.schedules = or_left(
                crate::schedules::export(&self.home.join(&LAYOUT.home)),
                Kind::Schedules,
                store.display(),
                &mut state.omissions,
            );
        }
        if !kinds.contains(&Kind::Sessions) {
            return Ok(state);
        }
        let mut any = false;
        let mut omissions = std::mem::take(&mut state.omissions);
        let root = self.home.join(&LAYOUT.home);
        for path in logs(&root, &mut omissions) {
            let shown = path.strip_prefix(&root).unwrap_or(&path).display();
            let log = read(&path, &shown, &mut omissions);
            if let Some(session) = or_left(log, Kind::Sessions, shown, &mut omissions) {
                any = true;
                each(session);
            }
        }
        if any {
            omissions.push(NotTaken {kind:Kind::Sessions,reason:
            "DeepSeek native execution, provider streams and surface rewrites remain archival; portable continuation uses exposed text/tool history and never runs historical tools".into()});
        }
        state.omissions = omissions;
        Ok(state)
    }
    fn import(&self, state: State) -> anyhow::Result<Imported> {
        let mut imported = Imported::default();
        crate::identity::import(&self.home, &state, &mut imported)?;
        Ok(imported)
    }
}

/// The settings row that keeps `dsh`, in home `dsh`, writing its session
/// logs as that home's are. One plain log among compressed ones, or the
/// other way, makes it refuse the whole folder, and it compresses unless
/// told not to.
pub(crate) fn persistence(dsh: &Path) -> anyhow::Result<Option<serde_json::Value>> {
    let sessions = dsh.join("sessions");
    let mut unread = Vec::new();
    let logs = logs(&sessions, &mut unread);
    for left in unread {
        link_format::aside_failed("read dsh's session logs", &left.reason);
    }
    let plain = !logs.is_empty()
        && logs
            .iter()
            .all(|log| log.extension() != Some("zstd".as_ref()));
    Ok(plain.then(|| {
        serde_json::json!({
            "id": "session-persistence-jsonl",
            "config": {"root": sessions, "compression": "none"}
        })
    }))
}

fn canonical(name: &str) -> bool {
    let name = name.strip_suffix(".zstd").unwrap_or(name);
    if name == "session.jsonl" {
        return true;
    }
    name.strip_prefix("session.v")
        .and_then(|s| s.strip_suffix(".jsonl"))
        .is_some_and(|v| !v.starts_with('0') && v.parse::<u64>().is_ok())
}

/// Every session log under `root`: what can't be listed, or isn't a plain
/// file, is named in `omissions`.
fn logs(root: &Path, omissions: &mut Vec<NotTaken>) -> Vec<PathBuf> {
    let mut stack = vec![(root.to_path_buf(), 0)];
    let mut logs = Vec::new();
    while let Some((folder, depth)) = stack.pop() {
        let entries = std::fs::read_dir(&folder).and_then(Iterator::collect::<Result<Vec<_>, _>>);
        let entries = match entries {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            entries => or_left(
                entries.map_err(anyhow::Error::from),
                Kind::Sessions,
                folder.display(),
                omissions,
            ),
        };
        for entry in entries.into_iter().flatten() {
            let name = entry.file_name();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if depth < LAYOUT.max_depth {
                    stack.push((entry.path(), depth + 1));
                }
            } else if name.to_str().is_some_and(canonical) {
                logs.push(entry.path());
            }
        }
    }
    logs.sort();
    logs
}

/// The conversation log `path` holds, `shown` naming it, but the records
/// that can't be read, which `omissions` counts.
fn read(
    path: &Path,
    shown: impl std::fmt::Display,
    omissions: &mut Vec<NotTaken>,
) -> anyhow::Result<Session> {
    let meta = std::fs::symlink_metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= LAYOUT.max_bytes,
        "native session log is not a supported regular file"
    );
    let bytes = home_files::read_at_most(path, LAYOUT.max_bytes)?
        .context("a native session log went as it was read")?;
    let reader: Box<dyn Read + '_> = if path.extension().is_some_and(|s| s == "zstd") {
        Box::new(zstd::stream::read::Decoder::new(&bytes[..])?)
    } else {
        Box::new(&bytes[..])
    };
    let mut raw = Vec::new();
    reader.take(LAYOUT.max_bytes + 1).read_to_end(&mut raw)?;
    ensure!(
        raw.len() as u64 <= LAYOUT.max_bytes,
        "native history exceeds the supported decode limit"
    );
    let mut records = transcript::records(&raw);
    let header = records.header().context("native session has no header")?;
    ensure!(
        header["type"] == "session",
        "native session has an unsupported header"
    );
    let id = header["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .context("native session has no stable identity")?
        .to_string();
    let version = header["version"]
        .as_u64()
        .context("native session has no format version")?;
    let current = version == LAYOUT.current_version;
    let source = if current {
        id.clone()
    } else {
        format!("archive:{id}:v{version}")
    };
    let mut session = Session {
        evidence: None,
        session_id: source.clone().into(),
        title: None,
        updates: Vec::new(),
        harness: None,
        tools: None,
    };
    for (index, record) in records.whole {
        let at = index.to_string();
        let original = transcript::original("deepseek", &source, &at, record.clone());
        session.updates.push(original);
        // One with no readable projection still goes as it is, and counts.
        if current && project(&mut session, &record).is_err() {
            records.unread += 1;
        }
    }
    transcript::left_records(shown, records.unread, omissions);
    if !current {
        omissions.push(NotTaken {kind:Kind::Sessions,reason:format!(
        "DeepSeek session {id} format {version} is retained as raw history; only format {} has a readable projection, and no native format is rewritten",LAYOUT.current_version)});
    }
    Ok(session)
}

fn project(session: &mut Session, raw: &Value) -> anyhow::Result<()> {
    let kind = raw["type"].as_str().unwrap_or_default();
    let data = &raw["data"];
    let record = raw["seq"].to_string();
    let message = data.get("message").unwrap_or(data);
    // `dsh` puts what it tells its model about the run among the person's
    // messages, and says whose each is.
    let theirs = data["source"]["kind"]
        .as_str()
        .is_none_or(|by| by == "user");
    if matches!(kind, "user/message" | "assistant/message") && (kind != "user/message" || theirs) {
        let text = transcript::text_content(&message["content"]);
        if !text.is_empty() {
            session
                .updates
                .push(transcript::text(kind == "user/message", &text, &record));
        }
    }
    if kind == "tool/call" {
        let arguments = data["arguments"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or_else(|| data["arguments"].clone());
        session.updates.push(serde_json::from_value(
            json!({"sessionUpdate":"tool_call","toolCallId":data["callId"],
            "title":data["name"],"name":data["name"],"rawInput":arguments}),
        )?);
    }
    if kind == "tool/result" {
        let id = message
            .get("toolCallId")
            .or_else(|| message.get("callId"))
            .context("native tool result has no call identity")?;
        session.updates.push(serde_json::from_value(json!({"sessionUpdate":"tool_call_update","toolCallId":id,
            "status":if message["isError"]==true {"failed"} else {"completed"},"rawOutput":message["content"]}))?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_harness_hub::Store;

    /// An unreadable schedule file doesn't stop the rest of the agent from
    /// leaving: the export names the schedules not-carried, with the file's
    /// path, and still carries what it can read.
    #[test]
    fn an_unreadable_schedule_file_doesnt_stop_the_export() {
        let home = link_test_kit::TempDir::new("deepseek-schedules-unreadable");
        let dsh = home.join(&LAYOUT.home);
        let agents = crate::identity::instructions(&home);
        std::fs::create_dir_all(agents.parent().unwrap()).unwrap();
        std::fs::write(&agents, "Be brief.\n").unwrap();
        // A schedule store of a version Link doesn't read.
        std::fs::create_dir_all(dsh.join("storages")).unwrap();
        std::fs::write(
            dsh.join(crate::schedules::STORE),
            r#"{"unit":{"name":"schedule","version":9},"tables":{"tasks":{}}}"#,
        )
        .unwrap();
        let store = DeepSeek {
            home: home.to_path_buf(),
        };
        let state = store
            .export(&[Kind::Instructions, Kind::Schedules])
            .expect("an unreadable schedule file doesn't fail the whole export");
        assert!(
            state.schedules.is_none(),
            "the unreadable schedules aren't carried"
        );
        assert_eq!(
            state.instructions.as_deref(),
            Some("Be brief."),
            "the rest of the agent still comes"
        );
        let omitted: Vec<&str> = state
            .omissions
            .iter()
            .filter(|o| o.kind == Kind::Schedules)
            .map(|o| o.reason.as_str())
            .collect();
        assert_eq!(
            omitted.len(),
            1,
            "the schedules are named not-carried: {:?}",
            state.omissions
        );
        assert!(
            omitted[0].contains("schedule.json"),
            "names the file's path: {}",
            omitted[0]
        );
    }

    /// What `dsh` tells its model about the run is kept as a record, never
    /// as something the person said.
    #[test]
    fn what_dsh_adds_of_its_own_is_no_message_of_the_persons() {
        let mut session = Session {
            evidence: None,
            session_id: "native-one".into(),
            title: None,
            updates: Vec::new(),
            harness: None,
            tools: None,
        };
        for (seq, kind, text) in [
            (0, "user", "first thing"),
            (1, "runtime-context", "Current working directory: here."),
        ] {
            let record = json!({"type":"user/message","seq":seq,
                "data":{"source":{"kind":kind},"content":text}});
            project(&mut session, &record).unwrap();
        }
        let said: Vec<String> = session.messages().into_iter().map(|m| m.text).collect();
        assert_eq!(said, ["first thing"]);
    }

    #[test]
    fn native_backfill_keeps_generations_tools_and_unknown_extensions_without_rewriting_sources() {
        let home = link_test_kit::TempDir::new("deepseek-native-backfill");
        let folder = home.join(&LAYOUT.home).join("sessions/project/session");
        std::fs::create_dir_all(&folder).unwrap();
        let records = [
            json!({"type":"session","version":4,"id":"native-one","createdAt":1,"isSeeded":false,"delegationDepth":0}),
            json!({"type":"user/message","seq":0,"time":1,"data":{"content":"Correction: green; invoice still needs checking"},"surfaceOp":"append","extra":"retained"}),
            json!({"type":"tool/call","seq":1,"time":2,"data":{"callId":"c1","name":"file__read","arguments":"{}"}}),
            json!({"type":"tool/result","seq":2,"time":3,"data":{"message":{"toolCallId":"c1","content":"invoice pending"}},"surfaceOp":"append"}),
        ];
        let bytes = records
            .iter()
            .map(|r| format!("{r}\n"))
            .collect::<String>()
            .into_bytes();
        let compressed = zstd::stream::encode_all(&bytes[..], 0).unwrap();
        let path = folder.join("session.v4.jsonl.zstd");
        std::fs::write(&path, &compressed).unwrap();
        let old = folder.join("session.v3.jsonl");
        std::fs::write(
            &old,
            "{\"type\":\"session\",\"version\":3,\"id\":\"native-one\"}\n",
        )
        .unwrap();
        let state = DeepSeek {
            home: home.to_path_buf(),
        }
        .export(&[Kind::Sessions])
        .unwrap();
        let sessions = state.sessions.unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().any(|s| {
            s.messages()
                .iter()
                .any(|m| m.text.contains("invoice still needs checking"))
        }));
        let raw = serde_json::to_string(&sessions).unwrap();
        assert!(
            raw.contains("retained")
                && raw.contains("invoice pending")
                && raw.contains("tool_call_update")
        );
        assert!(!state.omissions.is_empty());
        assert_eq!(std::fs::read(path).unwrap(), compressed);
    }

    #[test]
    fn a_home_of_plain_session_logs_is_kept_plain() {
        let home = link_test_kit::TempDir::new("deepseek-persistence");
        let folder = home.join("sessions/project/one");
        assert_eq!(persistence(&home).unwrap(), None, "a new home");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("session.v4.jsonl"), "{}\n").unwrap();
        let row = persistence(&home).unwrap().expect("plain logs");
        assert_eq!(row["id"], "session-persistence-jsonl");
        assert_eq!(row["config"]["compression"], "none");
        assert_eq!(
            row["config"]["root"],
            home.join("sessions").to_str().unwrap()
        );
        std::fs::write(folder.join("session.v4.jsonl.zstd"), "").unwrap();
        assert_eq!(
            persistence(&home).unwrap(),
            None,
            "compressed ones are dsh's way"
        );
    }

    /// What can't be read stays where it is and is named, a record at a
    /// time, and the rest comes.
    #[test]
    fn what_cannot_be_read_is_named_and_the_rest_comes() {
        let home = link_test_kit::TempDir::new("deepseek-unread");
        let sessions = home.join(&LAYOUT.home).join("sessions/project");
        let write = |name: &str, text: &[u8]| {
            std::fs::create_dir_all(sessions.join(name)).unwrap();
            std::fs::write(sessions.join(name).join("session.v4.jsonl"), text).unwrap();
        };
        let head = |id: &str| json!({"type": "session", "version": 4, "id": id});
        let said =
            |text: &str| json!({"type": "user/message", "seq": 1, "data": {"content": text}});
        let cut = format!("{}\n{}\n{{\"type\":", head("cut"), said("Hello"));
        write("cut", cut.as_bytes());
        write("noise", &[0xff, 0x00, 0xfe]);
        write(
            "whole",
            format!("{}\n{}\n", head("whole"), said("Whole")).as_bytes(),
        );
        std::fs::create_dir_all(sessions.join("linked")).unwrap();
        let link = sessions.join("linked/session.v4.jsonl");
        std::os::unix::fs::symlink("../whole/session.v4.jsonl", link).unwrap();
        std::fs::create_dir_all(crate::identity::instructions(&home)).unwrap();

        let store = DeepSeek {
            home: home.to_path_buf(),
        };
        let state = store.export(&[Kind::Sessions]).unwrap();
        let found = state.sessions.unwrap();
        let texts: Vec<String> = found
            .iter()
            .flat_map(Session::messages)
            .map(|message| message.text)
            .collect();
        assert_eq!(texts, ["Hello", "Whole"]);
        let named: Vec<&str> = state.omissions.iter().map(|o| o.reason.as_str()).collect();
        let named = named.join("\n");
        for what in [
            "cut/session.v4.jsonl comes without 1",
            "noise",
            "linked",
            "AGENTS.md",
        ] {
            assert!(named.contains(what), "{what}: {named}");
        }
        assert!(!named.contains("whole/session"), "{named}");
    }
}
