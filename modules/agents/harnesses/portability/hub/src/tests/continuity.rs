//! Portable handoffs cross the native ACP boundary, including runtimes without
//! native import. These fixtures prove supplied input, not live model behavior.

use super::*;
use link_harness_contract::asp::forms::{By, Message};
use link_harness_contract::harness::{Settings, continuation::Context};

pub(super) fn personal(dir: &std::path::Path, asked: &Asked, adapter: &str) -> Arc<Hub> {
    Context::configure(dir, adapter, &Settings::default()).unwrap();
    super::hub(dir, asked, 1).0.with_continuity(dir).unwrap()
}

/// Where a home's portable history is kept.
pub(super) fn logs(home: &std::path::Path) -> std::path::PathBuf {
    link_harness_contract::harness::continuation::folder(home).join("conversations")
}

/// Each log's name and bytes.
fn kept(home: &std::path::Path) -> Vec<(std::path::PathBuf, u64)> {
    std::fs::read_dir(logs(home))
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.path(), entry.metadata().unwrap().len())
        })
        .collect()
}

/// Make each log in `logs` refuse a write, whoever runs the test: a file
/// with another name too is never written through.
pub(super) fn block(logs: &std::path::Path) {
    let aside = logs.with_extension("blocked");
    std::fs::create_dir(&aside).unwrap();
    for entry in std::fs::read_dir(logs).unwrap() {
        let entry = entry.unwrap();
        std::fs::hard_link(entry.path(), aside.join(entry.file_name())).unwrap();
    }
}

fn unblock(logs: &std::path::Path) {
    std::fs::remove_dir_all(logs.with_extension("blocked")).unwrap();
}

fn example() -> Context {
    Context {
        adapter: "example".into(),
        agent: None,
        max_bytes: 32768,
        rest_after_ms: None,
        memory: Vec::new(),
    }
}

pub(super) fn archive(home: &std::path::Path) -> crate::continuity::Archive {
    crate::continuity::Archive::at(home, example()).unwrap()
}

pub(super) fn asking(text: &str, delivery: Option<&str>) -> PromptRequest {
    let said = Said {
        delivery: delivery.map(|id| serde_json::from_value(serde_json::json!(id)).unwrap()),
        from: delivery.map(|_| "webhook:deploy".into()),
        ..Said::default()
    };
    PromptRequest::new(
        SessionId::new("chat:mainmainmain"),
        vec![ContentBlock::Text(TextContent::new(text))],
    )
    .meta(said.into_meta(Meta::new()))
}

fn piece(message: &str, text: &str) -> SessionUpdate {
    link_harness_contract::harness::transcript::text(false, text, message)
}

pub(super) fn history(thread: &str) -> asp::forms::Session {
    asp::forms::Session::of_messages(
        thread.to_string().into(),
        None,
        &[
            Message {
                by: By::User,
                text: "Prepare the delivery. We decided on blue.".into(),
            },
            Message {
                by: By::Agent,
                text: "I will check the invoice before delivery.".into(),
            },
            Message {
                by: By::User,
                text: "Correction: green replaces blue. The invoice check is unfinished.".into(),
            },
        ],
    )
}

/// A harness with no list of a conversation's tools says which it can't
/// limit, and gives the list back when the conversation leaves.
#[tokio::test]
async fn an_import_names_the_limit_on_tools_it_cannot_keep_and_exports_it_again() {
    let dir = temp("hub-limited");
    let hub = personal(&dir, &Asked::default(), "example");
    let mut limited = history("task:aaaaaaaaaaaa");
    limited.tools = Some(vec!["memory__search".into()]);
    let imported = hub
        .import(asp::State {
            sessions: Some(vec![limited.clone(), history("chat:mainmainmain")]),
            ..Default::default()
        })
        .await
        .unwrap();
    let named =
        |not: &&asp::methods::NotTaken| not.reason.contains("task:aaaaaaaaaaaa was limited");
    assert_eq!(imported.not_taken.iter().filter(named).count(), 1);
    let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let sessions = exported.sessions.unwrap();
    let tools = |id: &str| {
        sessions
            .iter()
            .find(|s| &*s.session_id.0 == id)
            .unwrap()
            .tools
            .clone()
    };
    assert_eq!(tools("task:aaaaaaaaaaaa"), limited.tools);
    assert_eq!(tools("chat:mainmainmain"), None);
}

#[tokio::test]
async fn portable_history_reaches_the_next_native_turn_and_survives_a_return() {
    let dir = temp("hub-personal-handoff");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    let initial = history("telegram:account:group:42:topic:1");
    let imported = hub
        .import(asp::State {
            sessions: Some(vec![initial.clone()]),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(imported.sessions[&initial.session_id], initial.session_id);
    assert!(imported.not_taken[0].reason.contains("bounded context"));
    assert!(
        asked.lock().unwrap().is_empty(),
        "import never makes an empty native replacement"
    );
    let at = served(hub.clone()).await;
    say(
        &at,
        &initial.session_id.0,
        "What should you check next?",
        Said::default(),
    )
    .await
    .1
    .unwrap();
    let sent = asked.lock().unwrap().last().unwrap().clone();
    assert!(
        sent.contains("green replaces blue") && sent.contains("invoice check is unfinished"),
        "{sent}"
    );
    let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let continued = exported
        .sessions
        .unwrap()
        .into_iter()
        .find(|s| s.session_id == initial.session_id)
        .unwrap();
    assert!(continued.updates.starts_with(&initial.updates));
    assert!(
        continued
            .messages()
            .iter()
            .any(|m| m.text == "What should you check next?")
    );
    assert!(
        !continued
            .messages()
            .iter()
            .any(|m| m.text.starts_with("[Portable history")),
        "the seed is never captured as a new user instruction"
    );
    // Return to an already bound native session: import adds missing context
    // without deleting or replacing that session's native binding.
    let binding = hub.sessions.of(&initial.session_id.0).unwrap();
    let mut returned = continued;
    returned.updates.extend(history("unused").updates);
    hub.import(asp::State {
        sessions: Some(vec![returned]),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(hub.sessions.of(&initial.session_id.0).unwrap(), binding);
}

#[tokio::test]
async fn groups_topics_and_accounts_never_share_a_continuation() {
    let dir = temp("hub-separated-context");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    let at = served(hub.clone()).await;
    let threads = [
        "telegram:one:group:42:topic:1",
        "telegram:one:group:42:topic:2",
        "telegram:two:group:42:topic:1",
    ];
    for (i, thread) in threads.iter().enumerate() {
        let session = asp::forms::Session::of_messages(
            (*thread).into(),
            None,
            &[Message {
                by: By::User,
                text: format!("private-context-{i}"),
            }],
        );
        hub.import(asp::State {
            sessions: Some(vec![session]),
            ..Default::default()
        })
        .await
        .unwrap();
    }
    for (i, thread) in threads.iter().enumerate() {
        say(&at, thread, "continue", Said::default())
            .await
            .1
            .unwrap();
        let sent = asked.lock().unwrap().last().unwrap().clone();
        for j in 0..threads.len() {
            assert_eq!(
                sent.contains(&format!("private-context-{j}")),
                i == j,
                "{sent}"
            );
        }
    }
}

#[test]
fn portable_capture_replays_exactly_and_corrupt_input_is_set_aside() {
    let dir = temp("hub-capture-replay");
    let context = Context {
        adapter: "example".into(),
        agent: None,
        max_bytes: 32768,
        rest_after_ms: None,
        memory: Vec::new(),
    };
    let initial = history("chat:mainmainmain");
    {
        let archive = crate::continuity::Archive::at(&dir, context.clone()).unwrap();
        archive.import_all(std::slice::from_ref(&initial)).unwrap();
        archive.import_all(std::slice::from_ref(&initial)).unwrap();
        assert_eq!(
            archive.export().unwrap().0.as_slice(),
            std::slice::from_ref(&initial)
        );
    }
    {
        let archive = crate::continuity::Archive::at(&dir, context.clone()).unwrap();
        assert_eq!(archive.export().unwrap().0, [initial]);
        assert!(
            archive
                .prepare("chat:mainmainmain", 10, None)
                .unwrap()
                .is_some()
        );
    }
    // A line that isn't Link's is taken off, and what was there is kept.
    let log = kept(&dir).remove(0).0;
    let whole = std::fs::read(&log).unwrap();
    let mut spoiled = whole.clone();
    spoiled.extend(b"{}\n");
    std::fs::write(&log, &spoiled).unwrap();
    let archive = crate::continuity::Archive::at(&dir, context).unwrap();
    let session = archive.session("chat:mainmainmain").unwrap().unwrap();
    assert_eq!(session, history("chat:mainmainmain"));
    assert_eq!(std::fs::read(&log).unwrap(), whole);
    assert_eq!(set_aside(&dir), [spoiled]);
    archive
        .admit("chat:mainmainmain", &asking("on", None), false)
        .unwrap();
}

/// What each log set aside as damaged holds.
fn set_aside(home: &std::path::Path) -> Vec<Vec<u8>> {
    std::fs::read_dir(logs(home))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_str().unwrap().contains(".damaged-"))
        .map(|path| std::fs::read(path).unwrap())
        .collect()
}

#[test]
fn an_archive_survives_a_home_move_and_gives_a_foreign_agent_or_changed_source_nothing() {
    let root = temp("hub-portable-move");
    let from = root.join("from");
    let to = root.join("to");
    let context = Context {
        adapter: "example".into(),
        agent: Some(link_harness_contract::store::Agent {
            id: "a1b2c3d4e5f6".into(),
            owner: "owner@box".into(),
        }),
        max_bytes: 32768,
        rest_after_ms: None,
        memory: Vec::new(),
    };
    let mut session = history("chat:mainmainmain");
    session
        .updates
        .push(link_harness_contract::harness::transcript::original(
            "example",
            "native-one",
            "r1",
            serde_json::json!({"tool":"invoice","result":"pending"}),
        ));
    {
        let archive = crate::continuity::Archive::at(&from, context.clone()).unwrap();
        archive.import_all(std::slice::from_ref(&session)).unwrap();
    }
    std::fs::rename(&from, &to).unwrap();
    {
        let archive = crate::continuity::Archive::at(&to, context.clone()).unwrap();
        assert_eq!(archive.export().unwrap().0, [session.clone()]);
        let mut changed = session.clone();
        *changed.updates.last_mut().unwrap() = link_harness_contract::harness::transcript::original(
            "example",
            "native-one",
            "r1",
            serde_json::json!({"tool":"invoice","result":"changed"}),
        );
        assert!(archive.backfill(changed, "native-1").is_err());
        assert_eq!(archive.export().unwrap().0, [session]);
    }
    // The same agent on another machine, as a move leaves it, has it all.
    let moved = Context {
        agent: Some(link_harness_contract::store::Agent {
            id: "a1b2c3d4e5f6".into(),
            owner: "ubuntu@box".into(),
        }),
        ..context.clone()
    };
    let archive = crate::continuity::Archive::at(&to, moved).unwrap();
    assert_eq!(archive.export().unwrap().0.len(), 1);
    drop(archive);
    // Signed in since, its local history is the account's.
    let signed_in = Context {
        agent: Some(link_harness_contract::store::Agent {
            id: "a1b2c3d4e5f6".into(),
            owner: "account-1".into(),
        }),
        ..context.clone()
    };
    let archive = crate::continuity::Archive::at(&to, signed_in).unwrap();
    assert_eq!(archive.export().unwrap().0.len(), 1);
    drop(archive);
    let foreign = Context {
        agent: Some(link_harness_contract::store::Agent {
            id: "b1b2c3d4e5f6".into(),
            owner: "owner@box".into(),
        }),
        ..context
    };
    // Another agent is given none of it, it's kept, and it's called what it
    // is.
    let archive = crate::continuity::Archive::at(&to, foreign).unwrap();
    let (sessions, missing) = archive.export().unwrap();
    assert!(sessions.is_empty());
    assert!(set_aside(&to).is_empty());
    assert_eq!(missing.len(), 1);
    assert!(missing[0].reason.contains("another"), "{missing:?}");
    assert_eq!(kept(&to).len(), 1);
}

#[test]
fn a_line_cut_short_is_taken_off_and_the_rest_stands() {
    let dir = temp("hub-torn-line");
    let thread = "chat:mainmainmain";
    let initial = history(thread);
    archive(&dir)
        .import_all(std::slice::from_ref(&initial))
        .unwrap();
    let (log, whole) = kept(&dir).remove(0);
    let mut torn = std::fs::read(&log).unwrap();
    torn.extend(br#"{"adapter":"example","thr"#);
    std::fs::write(&log, torn).unwrap();
    {
        let archive = archive(&dir);
        assert_eq!(archive.export().unwrap().0, std::slice::from_ref(&initial));
        assert_eq!(kept(&dir)[0].1, whole);
        // What comes next is read back after it.
        archive
            .admit(thread, &asking("go on", Some("d1")), false)
            .unwrap();
        archive.finish(thread).unwrap();
    }
    let session = archive(&dir).session(thread).unwrap().unwrap();
    assert_eq!(session.updates.len(), initial.updates.len() + 1);
}

#[test]
fn a_log_cut_short_in_its_first_line_holds_nothing() {
    let dir = temp("hub-torn-first");
    archive(&dir)
        .import_all(&[history("chat:mainmainmain")])
        .unwrap();
    let log = kept(&dir).remove(0).0;
    std::fs::write(&log, r#"{"adapter":"ex"#).unwrap();
    let archive = archive(&dir);
    assert!(archive.threads().is_empty());
    assert!(!log.exists());
}

#[tokio::test]
async fn a_long_answer_is_one_record_in_its_conversations_log() {
    let dir = temp("hub-long-answer");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    let at = served(hub.clone()).await;
    let thread = "chat:mainmainmain";
    let (heard, result) = say(&at, thread, "stream 1000", Said::default()).await;
    result.unwrap();
    // Each piece still reaches the client by itself.
    assert_eq!(heard.pieces.len(), 1000);
    let files = kept(&dir);
    assert_eq!(
        files.len(),
        1,
        "one log for the conversation: {} files",
        files.len()
    );
    let log = std::fs::read_to_string(&files[0].0).unwrap();
    assert_eq!(log.lines().count(), 2, "the message, then its answer");
    let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let said = exported.sessions.unwrap().remove(0);
    assert_eq!(
        *said.updates.last().unwrap(),
        SessionUpdate::AgentMessageChunk(ContentChunk::new(heard.pieces.concat().into()))
    );
}

/// What a log on disk holds now, as a hub started after a crash reads it.
fn after_a_crash(home: &std::path::Path) -> Vec<SessionUpdate> {
    let crashed = temp("hub-crashed");
    std::fs::create_dir_all(logs(&crashed)).unwrap();
    for (path, _) in kept(home) {
        std::fs::copy(&path, logs(&crashed).join(path.file_name().unwrap())).unwrap();
    }
    let session = archive(&crashed).session("chat:mainmainmain").unwrap();
    session.unwrap().updates
}

#[test]
fn an_answer_is_kept_before_a_tool_runs_and_when_its_turn_ends() {
    let dir = temp("hub-gathered");
    let thread = "chat:mainmainmain";
    let archive = archive(&dir);
    archive
        .admit(thread, &asking("hello", None), false)
        .unwrap();
    assert_eq!(after_a_crash(&dir).len(), 1, "the message is kept first");
    archive.gather(thread, piece("one", "a")).unwrap();
    archive.gather(thread, piece("one", "b")).unwrap();
    assert_eq!(
        after_a_crash(&dir).len(),
        1,
        "a piece doesn't wait for the disk"
    );
    let tool: SessionUpdate = serde_json::from_value(serde_json::json!({
        "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Look"
    }))
    .unwrap();
    archive.gather(thread, tool.clone()).unwrap();
    assert_eq!(after_a_crash(&dir)[1..], [piece("one", "ab"), tool.clone()]);
    archive.gather(thread, piece("two", "c")).unwrap();
    archive.settle(thread).unwrap();
    assert_eq!(
        after_a_crash(&dir).len(),
        4,
        "kept before a permission is given"
    );
    archive.gather(thread, piece("three", "d")).unwrap();
    archive.finish(thread).unwrap();
    assert_eq!(after_a_crash(&dir).last().unwrap(), &piece("three", "d"));
}

#[test]
fn a_stopped_hub_keeps_the_start_of_an_answer() {
    let dir = temp("hub-stopped");
    let thread = "chat:mainmainmain";
    {
        let archive = archive(&dir);
        archive
            .admit(thread, &asking("hello", None), false)
            .unwrap();
        archive.gather(thread, piece("one", "a")).unwrap();
    }
    assert_eq!(after_a_crash(&dir).last().unwrap(), &piece("one", "a"));
}

#[test]
fn only_one_messages_pieces_are_joined_and_an_exported_answer_stays_as_it_was() {
    let dir = temp("hub-joined");
    let thread = "chat:mainmainmain";
    let first = {
        let archive = archive(&dir);
        archive
            .admit(thread, &asking("hello", None), false)
            .unwrap();
        for (message, text) in [("one", "a"), ("one", "b"), ("two", "c")] {
            archive.gather(thread, piece(message, text)).unwrap();
        }
        archive.finish(thread).unwrap();
        let first = archive.session(thread).unwrap().unwrap();
        assert_eq!(first.updates[1..], [piece("one", "ab"), piece("two", "c")]);
        // A piece that comes after its turn stands alone, so what was
        // exported is still the start of the conversation.
        archive.gather(thread, piece("two", "d")).unwrap();
        archive.import_all(std::slice::from_ref(&first)).unwrap();
        first
    };
    let again = archive(&dir).session(thread).unwrap().unwrap();
    assert!(again.updates.starts_with(&first.updates));
    assert_eq!(again.updates.last().unwrap(), &piece("two", "d"));
}

#[tokio::test]
async fn a_message_that_cannot_be_kept_fails_alone() {
    let dir = temp("hub-blocked-message");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    let at = served(hub.clone()).await;
    let thread = "chat:mainmainmain";
    say(&at, thread, "one", Said::default()).await.1.unwrap();
    block(&logs(&dir));
    let refused = say(&at, thread, "two", Said::default()).await.1;
    assert!(refused.is_err(), "nothing is forwarded that isn't kept");
    unblock(&logs(&dir));
    let (heard, result) = say(&at, thread, "three", Said::default()).await;
    result.unwrap();
    assert_eq!(heard.pieces, ["echo: three"]);
    let prompts: Vec<_> = asked.lock().unwrap().clone();
    assert_eq!(prompts, ["new", "s1: one", "s1: three"]);
}

#[tokio::test]
async fn an_answer_that_cannot_be_kept_fails_its_message_and_the_next_goes_on() {
    let dir = temp("hub-blocked-answer");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    let at = served(hub.clone()).await;
    let thread = "chat:mainmainmain";
    let logs = logs(&dir);
    let said = |id: &str| Said {
        delivery: Some(serde_json::from_value(serde_json::json!(id)).unwrap()),
        from: Some("webhook:deploy".into()),
        ..Said::default()
    };
    let blocking = format!("block {}", logs.display());
    let (heard, result) = say(&at, thread, &blocking, said("d1")).await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("couldn't be kept"), "{error}");
    assert_eq!(heard.pieces.len(), 1, "a piece never waits for the disk");
    unblock(&logs);
    // The harness had the message: it's never sent again by itself.
    let again = say(&at, thread, &blocking, said("d1")).await.1;
    assert_eq!(
        i32::from(again.unwrap_err().code),
        link_connection_contract::acp::REPEATED
    );
    let (heard, result) = say(&at, thread, "next", Said::default()).await;
    result.unwrap();
    // Neither the person nor the log has an answer to the one before.
    assert!(heard.pieces[0].contains("got no answer"), "{heard:?}");
    assert!(heard.pieces[0].ends_with("next"), "{heard:?}");
    let sent = asked.lock().unwrap();
    assert_eq!(sent.iter().filter(|s| s.contains("block")).count(), 1);
}

#[test]
fn native_backfill_keeps_raw_and_compacted_branches_and_deduplicates_extensions() {
    let dir = temp("hub-native-backfill");
    let context = Context::archival("example").unwrap();
    let archive = crate::continuity::Archive::at(&dir, context).unwrap();
    let mut original = history("chat:mainmainmain");
    original
        .updates
        .push(link_harness_contract::harness::transcript::original(
            "example",
            "native-older-window",
            "r1",
            serde_json::json!({"compacted":true,"unknown":{"evidence":"invoice is pending"}}),
        ));
    archive.backfill(original.clone(), "native-1").unwrap();
    let mut compacted = history("chat:mainmainmain");
    compacted.updates.truncate(1);
    compacted
        .updates
        .push(link_harness_contract::harness::transcript::original(
            "example",
            "native-current-window",
            "r2",
            serde_json::json!({"summary":"green; check invoice before sending"}),
        ));
    archive.backfill(compacted.clone(), "native-1").unwrap();
    let mut extended = compacted.clone();
    extended.updates.extend(history("unused").updates);
    archive.backfill(extended.clone(), "native-1").unwrap();
    archive.backfill(extended.clone(), "native-1").unwrap();
    let sessions = archive.export().unwrap().0;
    assert_eq!(sessions.len(), 2);
    assert_eq!(
        archive.session("chat:mainmainmain").unwrap(),
        Some(original)
    );
    assert!(sessions.iter().any(|s| s.updates == extended.updates));
}

/// A version of a limited conversation kept beside it is limited too, as
/// the harness's own export says nothing of a limit.
#[test]
fn a_branch_keeps_its_conversation_s_limit_on_tools() {
    let dir = temp("hub-native-backfill-limit");
    let context = Context::archival("example").unwrap();
    let archive = crate::continuity::Archive::at(&dir, context).unwrap();
    let only = Some(vec!["memory__search".to_string()]);
    let mut limited = history("chat:mainmainmain");
    limited.tools = only.clone();
    archive.backfill(limited, "native-1").unwrap();
    // Two that parted from it, and from each other.
    for revision in ["r1", "r2"] {
        let mut parted = history("chat:mainmainmain");
        parted.updates.truncate(1);
        let original = link_harness_contract::harness::transcript::original;
        let window = serde_json::json!({"summary": revision});
        parted
            .updates
            .push(original("example", "window", revision, window));
        archive.backfill(parted, "native-1").unwrap();
    }
    let sessions = archive.export().unwrap().0;
    assert_eq!(sessions.len(), 3);
    for session in sessions {
        assert_eq!(session.tools, only, "{:?}", session.session_id);
    }
}

#[tokio::test]
async fn a_tool_whose_call_cannot_be_kept_is_given_no_permission() {
    let dir = temp("hub-unkept-permission");
    let asked = Asked::default();
    let hub = personal(&dir, &asked, "example");
    let at = served(hub.clone()).await;
    let thread = "chat:mainmainmain";
    say(&at, thread, "permit this", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(
        asked.lock().unwrap().last().unwrap(),
        "permission given: true"
    );
    for announced in ["", "unannounced "] {
        let blocking = format!("permit {announced}block {}", logs(&dir).display());
        let ended = say(&at, thread, &blocking, Said::default()).await.1;
        assert!(ended.unwrap_err().to_string().contains("couldn't be kept"));
        unblock(&logs(&dir));
        // It's told no, and to stop: it would go on without the tool.
        let mut asked = asked.lock().unwrap();
        assert!(asked.contains(&"permission given: false".to_string()));
        assert!(asked.contains(&"cancel s1".to_string()), "{asked:?}");
        asked.clear();
    }
}

#[test]
fn a_permission_is_given_only_for_a_call_that_is_kept() {
    let dir = temp("hub-permission-kept");
    let thread = "chat:mainmainmain";
    let mut archive = self::archive(&dir);
    let good = archive.append;
    let call = |id: &str| {
        serde_json::from_value::<agent_client_protocol::schema::v1::ToolCallUpdate>(
            serde_json::json!({"toolCallId": id, "title": "Send the report"}),
        )
        .unwrap()
    };
    let kept = |archive: &crate::continuity::Archive, id: &str| {
        let session = archive.session(thread).unwrap().unwrap();
        serde_json::to_string(&session.updates)
            .unwrap()
            .contains(id)
    };
    // The harness never announced it, in a turn and after one.
    archive.admit(thread, &asking("one", None), false).unwrap();
    archive.permits(thread, call("in-a-turn")).unwrap();
    assert!(kept(&archive, "in-a-turn"));
    archive.finish(thread).unwrap();
    archive.permits(thread, call("after-one")).unwrap();
    assert!(kept(&archive, "after-one"));
    // A turn whose answer couldn't be kept is given none, even once it ended.
    archive.admit(thread, &asking("two", None), false).unwrap();
    archive.append = |_, _| Err(std::io::Error::other("the disk is full"));
    assert!(archive.permits(thread, call("unkept")).is_err());
    archive.append = good;
    assert!(archive.finish(thread).is_err());
    assert!(archive.permits(thread, call("too-late")).is_err());
    archive
        .admit(thread, &asking("three", None), false)
        .unwrap();
    archive.permits(thread, call("the-next")).unwrap();
}

#[tokio::test]
async fn a_log_that_cannot_be_read_yet_refuses_its_conversation_alone() {
    let thread = "chat:mainmainmain";
    // A newer Link wrote its second line, or its first.
    for first_too in [false, true] {
        let dir = temp("hub-newer-log");
        let asked = Asked::default();
        Context::configure(&dir, "example", &Settings::default()).unwrap();
        archive(&dir).import_all(&[history(thread)]).unwrap();
        let log = kept(&dir).remove(0).0;
        let first = std::fs::read_to_string(&log).unwrap();
        let mut record: serde_json::Value = serde_json::from_str(&first).unwrap();
        record["schema"] = 1000.into();
        let held = match first_too {
            true => format!("{record}\n"),
            false => format!("{first}{record}\n"),
        };
        std::fs::write(&log, &held).unwrap();
        let hub = Hub::with_continuity(super::hub(&dir, &asked, 9).0, &dir).unwrap();
        let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
            .await
            .unwrap()
            .state;
        assert_eq!(exported.omissions.len(), 1, "{:?}", exported.omissions);
        let at = served(hub).await;
        let refused = say(&at, thread, "on", Said::default()).await.1;
        assert!(refused.is_err(), "it would be written after what's newer");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), held);
        assert!(set_aside(&dir).is_empty());
        let other = say(&at, "telegram:2", "on", Said::default()).await.1;
        other.unwrap();
    }
}

#[test]
fn a_log_that_cannot_be_opened_is_not_damaged() {
    let error = std::io::Error::from_raw_os_error;
    assert!(!crate::continuity::no_log(&error(libc::EACCES)));
    assert!(!crate::continuity::no_log(&error(libc::EMFILE)));
    assert!(crate::continuity::no_log(&error(libc::ELOOP)));
}

#[test]
fn a_damaged_log_that_cannot_be_copied_leaves_no_part_of_a_copy() {
    let dir = temp("hub-copy-full");
    let thread = "chat:mainmainmain";
    archive(&dir).import_all(&[history(thread)]).unwrap();
    let log = kept(&dir).remove(0).0;
    let mut spoiled = std::fs::read(&log).unwrap();
    spoiled.extend(b"{}\n");
    std::fs::write(&log, &spoiled).unwrap();
    let mut archive = archive(&dir);
    let good = archive.copy;
    archive.copy = |_, to| {
        std::io::Write::write_all(to, b"part")?;
        Err(std::io::Error::other("the disk is full"))
    };
    assert!(archive.session(thread).is_err());
    assert_eq!(kept(&dir), [(log.clone(), spoiled.len() as u64)]);
    archive.copy = good;
    assert!(archive.session(thread).unwrap().is_some());
    assert_eq!(set_aside(&dir), [spoiled]);
}

#[test]
fn a_last_line_that_lost_only_its_end_is_kept() {
    let dir = temp("hub-lost-newline");
    let thread = "chat:mainmainmain";
    let initial = history(thread);
    archive(&dir)
        .import_all(std::slice::from_ref(&initial))
        .unwrap();
    let log = kept(&dir).remove(0).0;
    let whole = std::fs::read(&log).unwrap();
    std::fs::write(&log, &whole[..whole.len() - 1]).unwrap();
    let archive = archive(&dir);
    assert_eq!(archive.session(thread).unwrap().unwrap(), initial);
    assert_eq!(std::fs::read(&log).unwrap(), whole);
    archive.admit(thread, &asking("on", None), false).unwrap();
    archive.finish(thread).unwrap();
    let session = archive.session(thread).unwrap().unwrap();
    assert_eq!(session.updates.len(), initial.updates.len() + 1);
}

#[tokio::test]
async fn a_damaged_log_is_set_aside_and_the_rest_is_exported() {
    let dir = temp("hub-damaged-log");
    let asked = Asked::default();
    let thread = "chat:mainmainmain";
    let logs = logs(&dir);
    Context::configure(&dir, "example", &Settings::default()).unwrap();
    {
        let archive = archive(&dir);
        for thread in ["telegram:1", "telegram:2", thread] {
            archive.admit(thread, &asking("one", None), false).unwrap();
            archive.gather(thread, piece("one", "a")).unwrap();
            archive.finish(thread).unwrap();
        }
    }
    let log = |thread: &str| logs.join(format!("{}.jsonl", link_digest::sha256(thread.as_bytes())));
    // One's first line, and another's last.
    std::fs::write(log("telegram:1"), "not Link's\n").unwrap();
    let mut spoiled = std::fs::read(log("telegram:2")).unwrap();
    let whole = spoiled.len() as u64;
    spoiled.extend(b"{}\n");
    std::fs::write(log("telegram:2"), &spoiled).unwrap();
    let hub = Hub::with_continuity(super::hub(&dir, &asked, 9).0, &dir).unwrap();
    let state = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let mut given: Vec<_> = (state.sessions.unwrap().iter())
        .map(|session| (session.session_id.0.to_string(), session.updates.len()))
        .collect();
    given.sort();
    assert_eq!(given, [(thread.into(), 2), ("telegram:2".into(), 2)]);
    assert_eq!(state.omissions.len(), 2, "{:#?}", state.omissions);
    assert_eq!(std::fs::metadata(log("telegram:2")).unwrap().len(), whole);
    let aside = set_aside(&dir);
    assert_eq!(aside.len(), 2);
    assert!(aside.contains(&spoiled), "what was there stays whole");
    // Each conversation goes on.
    let at = served(hub).await;
    for thread in ["telegram:1", "telegram:2"] {
        say(&at, thread, "two", Said::default()).await.1.unwrap();
    }
}

#[test]
fn a_tools_output_as_it_runs_is_not_synced_piece_by_piece() {
    let dir = temp("hub-tool-output");
    let thread = "chat:mainmainmain";
    let archive = archive(&dir);
    archive
        .admit(thread, &asking("hello", None), false)
        .unwrap();
    let update = |kind: &str, status: &str, text: &str| -> SessionUpdate {
        serde_json::from_value(serde_json::json!({
            "sessionUpdate": kind, "toolCallId": "t1", "title": "Run", "status": status,
            "content": [{"type": "content", "content": {"type": "text", "text": text}}]
        }))
        .unwrap()
    };
    archive
        .gather(thread, update("tool_call", "pending", ""))
        .unwrap();
    for n in 0..100 {
        let more = update("tool_call_update", "in_progress", &n.to_string());
        archive.gather(thread, more).unwrap();
    }
    archive.finish(thread).unwrap();
    let log = std::fs::read_to_string(&kept(&dir)[0].0).unwrap();
    assert_eq!(
        log.lines().count(),
        4,
        "the message, the call, its start and its output"
    );
}

#[tokio::test]
async fn an_import_is_continued_by_a_hub_started_after_it() {
    let dir = temp("hub-import-restart");
    let asked = Asked::default();
    let initial = history("telegram:42");
    let import = asp::State {
        sessions: Some(vec![initial.clone()]),
        ..Default::default()
    };
    personal(&dir, &asked, "example")
        .import(import)
        .await
        .unwrap();
    let at = served(personal(&dir, &asked, "example")).await;
    say(&at, "telegram:42", "go on", Said::default())
        .await
        .1
        .unwrap();
    let sent = asked.lock().unwrap().last().unwrap().clone();
    assert!(sent.contains("green replaces blue"), "{sent}");
}

#[test]
fn a_write_that_fails_partway_or_unsynced_leaves_no_trace() {
    let dir = temp("hub-partial-write");
    let thread = "chat:mainmainmain";
    let mut archive = self::archive(&dir);
    let good = archive.append;
    let partway: crate::continuity::Append = |file, line| {
        std::io::Write::write_all(file, &line[..line.len() / 2])?;
        Err(std::io::Error::other("the disk is full"))
    };
    let unsynced: crate::continuity::Append = |file, line| {
        std::io::Write::write_all(file, line)?;
        Err(std::io::Error::other("the sync failed"))
    };
    let mut said = 0;
    for bad in [partway, unsynced] {
        // The first message of a conversation, then one more.
        for _ in 0..2 {
            let before = kept(&dir);
            archive.append = bad;
            let delivery = format!("d-{said}");
            let asked = asking("hello", Some(&delivery));
            assert!(archive.admit(thread, &asked, false).is_err());
            archive.append = good;
            let session = archive.session(thread).unwrap();
            assert_eq!(session.map_or(0, |s| s.updates.len()), said);
            assert_eq!(kept(&dir), before);
            // It wasn't taken, so it may come again.
            archive.admit(thread, &asked, false).unwrap();
            archive.finish(thread).unwrap();
            said += 1;
        }
    }
    drop(archive);
    let session = self::archive(&dir).session(thread).unwrap().unwrap();
    assert_eq!(session.updates.len(), said);
    assert_eq!(set_aside(&dir).len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_log_being_written_holds_up_no_other_conversation() {
    let dir = temp("hub-one-log-held");
    let mut archive = self::archive(&dir);
    let (began, begins) = std::sync::mpsc::channel::<()>();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    *HELD.lock().unwrap() = Some((began, wait));
    archive.append = |file, line| {
        if String::from_utf8_lossy(line).contains("hold this") {
            let (began, wait) = HELD.lock().unwrap().take().expect("held once");
            began.send(()).map_err(std::io::Error::other)?;
            wait.recv().map_err(std::io::Error::other)?;
        }
        std::io::Write::write_all(file, line)
    };
    let archive = Arc::new(archive);
    let soon = Duration::from_secs(10);
    let slow = archive.clone();
    let slow = tokio::task::spawn_blocking(move || {
        slow.admit("telegram:1", &asking("hold this", None), false)
    });
    begins.recv_timeout(soon).unwrap();
    let other = archive.clone();
    let other = tokio::task::spawn_blocking(move || {
        other.admit("telegram:2", &asking("hello", None), false)?;
        other.finish("telegram:2")?;
        other.prepare("telegram:2", 10, None)
    });
    let other = tokio::time::timeout(soon, other).await;
    go.send(()).unwrap();
    other
        .expect("it waited for the other's log")
        .unwrap()
        .unwrap();
    slow.await.unwrap().unwrap();
}

/// What the write above says as it begins, and what it waits for.
static HELD: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>> =
    Mutex::new(None);
