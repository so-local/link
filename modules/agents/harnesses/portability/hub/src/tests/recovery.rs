//! Saved native bindings survive refused resumes and failed persistence.

use super::*;

#[derive(Clone, Copy)]
enum Recovery {
    Resume,
    Load,
    Unsupported,
}

fn refused(asked: Asked, recovery: Recovery, why: sdk::Error) -> Pipes {
    let (hub, native) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(native);
    tokio::spawn(async move {
        let resumed = asked.clone();
        let loaded = asked.clone();
        let said = asked.clone();
        let (unresumed, unloaded) = (why.clone(), why);
        let _ = sdk::Agent
            .builder()
            .on_receive_request(
                async move |_asked: InitializeRequest, responder, _cx| {
                    let caps = match recovery {
                        Recovery::Load => AgentCapabilities::new().load_session(true),
                        Recovery::Resume => AgentCapabilities::new().session_capabilities(
                            SessionCapabilities::new().resume(SessionResumeCapabilities::new()),
                        ),
                        Recovery::Unsupported => AgentCapabilities::new(),
                    };
                    responder.respond(
                        InitializeResponse::new(ProtocolVersion::V1).agent_capabilities(caps),
                    )
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |request: ResumeSessionRequest, responder, _cx| {
                    resumed
                        .lock()
                        .unwrap()
                        .push(format!("resume {}", request.session_id.0));
                    responder.respond_with_result(Err(unresumed.clone()))
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |request: LoadSessionRequest, responder, _cx| {
                    loaded
                        .lock()
                        .unwrap()
                        .push(format!("load {}", request.session_id.0));
                    responder.respond_with_result(Err(unloaded.clone()))
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |_request: NewSessionRequest, responder, _cx| {
                    asked.lock().unwrap().push("new".into());
                    responder.respond(NewSessionResponse::new(SessionId::new("replacement")))
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |prompt: PromptRequest, responder, cx: ConnectionTo<sdk::Client>| {
                    let text = text_of(&prompt.prompt);
                    (said.lock().unwrap()).push(format!("{}: {text}", prompt.session_id.0));
                    let answer = ContentChunk::new("answered".into());
                    cx.send_notification(SessionNotification::new(
                        prompt.session_id,
                        SessionUpdate::AgentMessageChunk(answer),
                    ))?;
                    responder.respond(PromptResponse::new(StopReason::EndTurn))
                },
                sdk::on_receive_request!(),
            )
            .connect_to(harness::lines::<sdk::Agent>(
                Box::new(read),
                Box::new(write),
                None,
            ))
            .await;
    });
    let (read, write) = tokio::io::split(hub);
    Pipes {
        read: Box::new(read),
        write: Box::new(write),
        child: None,
    }
}

#[tokio::test]
async fn a_refused_resume_preserves_the_binding_and_never_starts_an_empty_replacement() {
    for recovery in [Recovery::Resume, Recovery::Load, Recovery::Unsupported] {
        let dir = temp("hub-resume-refused");
        let path = dir.join("sessions.json");
        sessions::Sessions::at(path.clone())
            .begin("chat:mainmainmain", "original", None)
            .unwrap();
        let original = std::fs::read(&path).unwrap();
        let asked = Asked::default();
        let hub = Hub::new(Config {
            start: Box::new({
                let asked = asked.clone();
                move || Ok(refused(asked.clone(), recovery, unsure()))
            }),
            cwd: "/agent".into(),
            key: Some(link_secretive::Secret::from(KEY.to_string())),
            agent: Some(AGENT.into()),
            sessions: path.clone(),
            state: None,
            tools: Tools::default(),
        });
        let at = served(hub).await;
        let (heard, result) = say(&at, "chat:mainmainmain", "continue", Said::default()).await;
        let error = result.unwrap_err().to_string();
        assert!(error.contains("binding is preserved"), "{error}");
        assert!(!heard.taken && heard.pieces.is_empty(), "{heard:?}");
        let operations: &[&str] = match recovery {
            Recovery::Load => &["load original"],
            Recovery::Resume => &["resume original"],
            Recovery::Unsupported => &[],
        };
        assert_eq!(*asked.lock().unwrap(), operations);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        // A runtime that accepts the saved session can still resume it exactly.
        let at = served(super::hub(&dir, &asked, 10).0).await;
        say(&at, "chat:mainmainmain", "back", Said::default())
            .await
            .1
            .unwrap();
        assert_eq!(asked.lock().unwrap().last().unwrap(), "original: back");
    }
}

/// A failure that may pass.
fn unsure() -> sdk::Error {
    sdk::Error::invalid_params().data("missing native session")
}

#[tokio::test]
async fn a_session_its_harness_lost_is_begun_again_and_the_person_is_told() {
    use link_harness_contract::harness::{Settings, continuation::Context};
    let thread = "chat:mainmainmain";
    let gone = || sdk::Error::resource_not_found(None);
    let details = serde_json::json!({"details": "no session original"});
    let own = sdk::Error::internal_error().data(details);
    for (recovery, why, kept) in [
        (Recovery::Resume, gone(), false),
        (Recovery::Load, gone(), false),
        (Recovery::Resume, own, false),
        (Recovery::Resume, gone(), true),
    ] {
        let dir = temp("hub-session-lost");
        let path = dir.join("sessions.json");
        used(&dir, thread);
        let asked = Asked::default();
        let mut hub = Hub::new(Config {
            start: Box::new({
                let asked = asked.clone();
                move || Ok(refused(asked.clone(), recovery, why.clone()))
            }),
            cwd: "/agent".into(),
            key: Some(link_secretive::Secret::from(KEY.to_string())),
            agent: Some(AGENT.into()),
            sessions: path.clone(),
            state: None,
            tools: Tools::default(),
        })
        .with_gone("no session {id}");
        if kept {
            Context::configure(&dir, "example", &Settings::default()).unwrap();
            hub = hub.with_continuity(&dir).unwrap();
            let archive = hub.continuity.clone().unwrap();
            let earlier = PromptRequest::new("s", vec!["The door is green.".into()]);
            archive.admit(thread, &earlier, false).unwrap();
            archive.finish(thread).unwrap();
        }
        let at = served(hub).await;
        let (heard, result) = say(&at, thread, "go on", Said::default()).await;
        result.unwrap();
        assert_eq!(heard.pieces.len(), 2, "{heard:?}");
        assert!(heard.pieces[0].contains("lost its copy"), "{heard:?}");
        assert_eq!(heard.pieces[0].contains("what Link kept"), kept);
        assert_eq!(heard.pieces[1], "answered");
        let sent = asked.lock().unwrap().last().unwrap().clone();
        assert!(sent.starts_with("replacement: ") && sent.ends_with("go on"));
        assert_eq!(sent.contains("The door is green."), kept, "{sent}");
        // What it had stays noted, and it's said once.
        let kept = std::fs::read_to_string(&path).unwrap();
        assert!(kept.contains("original") && kept.contains("replacement"));
        let (heard, result) = say(&at, thread, "and on", Said::default()).await;
        result.unwrap();
        assert_eq!(heard.pieces, ["answered"]);
    }
}

/// A hub whose harness says `original`, the session `thread` has, is gone,
/// what it had of the conversation kept by Link when `continuity`.
fn lost(dir: &std::path::Path, asked: &Asked, thread: &str, continuity: &[&str]) -> Arc<Hub> {
    use link_harness_contract::harness::{Settings, continuation::Context};
    let hub = Hub::new(Config {
        start: Box::new({
            let asked = asked.clone();
            let gone = sdk::Error::resource_not_found(None);
            move || Ok(refused(asked.clone(), Recovery::Resume, gone.clone()))
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    });
    if continuity.is_empty() {
        return hub;
    }
    Context::configure(dir, "example", &Settings::default()).unwrap();
    let hub = hub.with_continuity(dir).unwrap();
    let archive = hub.continuity.clone().unwrap();
    for text in continuity {
        let earlier = PromptRequest::new("s", vec![(*text).into()]);
        archive.admit(thread, &earlier, false).unwrap();
        archive.finish(thread).unwrap();
    }
    hub
}

/// `thread`'s session is `original`, and has been used.
fn used(dir: &std::path::Path, thread: &str) {
    let sessions = sessions::Sessions::at(dir.join("sessions.json"));
    sessions.begin(thread, "original", None).unwrap();
    sessions.supplied(thread).unwrap();
}

/// A stop between a new session and its first message leaves the history,
/// and the word of its loss, to the next message.
#[tokio::test]
async fn a_stop_before_a_replacement_has_its_history_leaves_it_to_the_next_message() {
    static STOP: Mutex<Option<Arc<Hub>>> = Mutex::new(None);
    let (dir, thread) = (temp("hub-lost-stopped"), "chat:mainmainmain");
    let asked = Asked::default();
    used(&dir, thread);
    let mut hub = lost(&dir, &asked, thread, &["The door is green."]);
    let archive = Arc::get_mut(&mut hub).unwrap().continuity.as_mut().unwrap();
    Arc::get_mut(archive).unwrap().append = |file, line| {
        if String::from_utf8_lossy(line).contains("stop me")
            && let Some(hub) = STOP.lock().unwrap().take()
        {
            hub.cancel("chat:mainmainmain");
        }
        std::io::Write::write_all(file, line)
    };
    *STOP.lock().unwrap() = Some(hub.clone());
    let at = served(hub).await;
    let (heard, stopped) = say(&at, thread, "stop me", Said::default()).await;
    stopped.unwrap();
    assert!(heard.pieces.is_empty(), "{heard:?}");
    let (heard, answered) = say(&at, thread, "go on", Said::default()).await;
    answered.unwrap();
    assert!(heard.pieces[0].contains("what Link kept"), "{heard:?}");
    let sent = asked.lock().unwrap().last().unwrap().clone();
    assert!(sent.contains("The door is green."), "{sent}");
    // Said and supplied once.
    let (heard, answered) = say(&at, thread, "and on", Said::default()).await;
    answered.unwrap();
    assert_eq!(heard.pieces, ["answered"]);
    let sent = asked.lock().unwrap().last().unwrap().clone();
    assert_eq!(sent, "replacement: and on");
}

/// A conversation too long to give whole loses its oldest messages, and
/// the person is told how many.
#[tokio::test]
async fn a_long_conversation_its_harness_lost_goes_on_without_its_oldest_messages() {
    let (dir, thread) = (temp("hub-lost-long"), "chat:mainmainmain");
    let asked = Asked::default();
    used(&dir, thread);
    let long: Vec<_> = (0..10)
        .map(|n| format!("n{n} {}", "x".repeat(1000)))
        .collect();
    let long: Vec<_> = long.iter().map(String::as_str).collect();
    let at = served(lost(&dir, &asked, thread, &long)).await;
    let (heard, answered) = say(&at, thread, "go on", Said::default()).await;
    answered.unwrap();
    let sent = asked.lock().unwrap().last().unwrap().clone();
    assert!(sent.contains("n9 ") && !sent.contains("n0 "), "{sent}");
    let left = (0..10)
        .filter(|n| !sent.contains(&format!("n{n} ")))
        .count();
    let told = format!("without your {left} oldest messages");
    assert!(heard.pieces[0].contains(&told), "{heard:?}");
    // A message larger than what's allowed for history still goes.
    let (dir, asked) = (temp("hub-lost-large"), Asked::default());
    used(&dir, thread);
    let at = served(lost(&dir, &asked, thread, &["The door is green."])).await;
    let large = "y".repeat(5000);
    say(&at, thread, &large, Said::default()).await.1.unwrap();
    assert!(asked.lock().unwrap().last().unwrap().ends_with(&large));
}

/// A harness that says a session it has is gone only failed to start.
#[tokio::test]
async fn a_session_its_harness_still_has_is_never_replaced() {
    let (dir, thread) = (temp("hub-lost-had"), "chat:mainmainmain");
    used(&dir, thread);
    let asked = Asked::default();
    let hub = lost(&dir, &asked, thread, &[]).with_has(|id| id == "original");
    let at = served(hub).await;
    let (_, refused) = say(&at, thread, "go on", Said::default()).await;
    let why = refused.unwrap_err().to_string();
    assert!(why.contains("binding is preserved"), "{why}");
    assert_eq!(*asked.lock().unwrap(), ["resume original"]);
}

/// A session opened and never sent a message held nothing to lose.
#[tokio::test]
async fn a_session_never_used_isn_t_said_to_be_lost() {
    let (dir, thread) = (temp("hub-lost-unused"), "chat:mainmainmain");
    sessions::Sessions::at(dir.join("sessions.json"))
        .begin(thread, "original", None)
        .unwrap();
    let asked = Asked::default();
    let at = served(lost(&dir, &asked, thread, &[])).await;
    let (heard, answered) = say(&at, thread, "hello", Said::default()).await;
    answered.unwrap();
    assert_eq!(heard.pieces, ["answered"]);
}

#[test]
fn invalid_binding_metadata_is_refused_without_overwriting_it() {
    for invalid in [
        "{",
        "[]",
        r#"{"chat:mainmainmain":null}"#,
        r#"{"chat:mainmainmain":""}"#,
        r#"{"chat:mainmainmain":"same","chat:otherotherot":"same"}"#,
        r#"{"":"native"}"#,
    ] {
        let dir = temp("hub-invalid-bindings");
        let path = dir.join("sessions.json");
        std::fs::write(&path, invalid).unwrap();
        let sessions = sessions::Sessions::at(path.clone());
        assert!(sessions.of("chat:mainmainmain").is_err(), "{invalid}");
        assert!(sessions.threads().is_err(), "{invalid}");
        assert!(sessions.thread_of("native").is_err(), "{invalid}");
        assert!(
            sessions.begin("chat:mainmainmain", "new", None).is_err(),
            "{invalid}"
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), invalid);
    }
}

#[test]
fn an_unreadable_binding_file_is_not_an_empty_map() {
    let dir = temp("hub-unreadable-bindings");
    let path = dir.join("sessions.json");
    std::fs::create_dir(&path).unwrap();
    let sessions = sessions::Sessions::at(path);
    assert!(sessions.of("chat:mainmainmain").is_err());
    assert!(sessions.begin("chat:mainmainmain", "new", None).is_err());
}

#[test]
fn a_failed_write_does_not_publish_a_new_binding_in_memory() {
    let dir = temp("hub-binding-write");
    let path = dir.join("sessions.json");
    let sessions = sessions::Sessions::at(path.clone());
    sessions
        .begin("chat:mainmainmain", "original", None)
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    // Rename onto a directory fails for root and ordinary users alike.
    std::fs::create_dir(&path).unwrap();
    assert!(
        sessions
            .begin("chat:mainmainmain", "replacement", None)
            .is_err()
    );
    assert!(
        sessions
            .begin("chat:otherotherot", "another", None)
            .is_err()
    );
    assert_eq!(
        sessions.of("chat:mainmainmain").unwrap().as_deref(),
        Some("original")
    );
    assert!(sessions.of("chat:otherotherot").unwrap().is_none());
    assert_eq!(sessions.threads().unwrap(), ["chat:mainmainmain"]);
}

#[test]
fn a_native_session_cannot_leak_between_threads() {
    let dir = temp("hub-binding-alias");
    let path = dir.join("sessions.json");
    let sessions = sessions::Sessions::at(path.clone());
    sessions.begin("chat:mainmainmain", "native", None).unwrap();
    let original = std::fs::read(&path).unwrap();
    assert!(sessions.begin("chat:otherotherot", "native", None).is_err());
    assert_eq!(
        sessions.thread_of("native").unwrap().as_deref(),
        Some("chat:mainmainmain")
    );
    assert!(sessions.of("chat:otherotherot").unwrap().is_none());
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[tokio::test]
async fn corrupt_bindings_refuse_a_prompt_before_the_runtime_creates_a_session() {
    let dir = temp("hub-corrupt-prompt");
    let path = dir.join("sessions.json");
    std::fs::write(&path, "{").unwrap();
    let asked = Asked::default();
    let (hub, starts) = super::hub(&dir, &asked, 1);
    assert!(!hub.healthy().await);
    let at = served(hub).await;
    let (heard, result) = say(&at, "chat:mainmainmain", "continue", Said::default()).await;
    assert!(result.is_err());
    assert!(!heard.taken);
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(starts.load(Ordering::SeqCst), 0);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
}

/// A pipe where the hub keeps its files is refused at once, never waited
/// on: the agent can write its home.
#[test]
fn a_pipe_in_place_of_what_the_hub_keeps_is_refused() {
    let dir = temp("hub-pipes");
    let pipe = dir.join("kept.json");
    let made = link_test_kit::env::command("mkfifo", &dir)
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());
    let (told, refused) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        told.send(crate::sessions::Sessions::at(pipe.clone()).check().is_err())
            .unwrap();
        told.send(Tools::kept(&pipe).is_err()).unwrap();
    });
    for what in ["its sessions", "its tools"] {
        let refused = refused
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or_else(|_| panic!("a pipe for {what} was waited on"));
        assert!(refused, "{what}");
    }
}
