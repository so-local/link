//! The asking of a harness: what is accepted, answered and closed.

use super::*;

/// A sender is a kind Link knows and an ID: a background command's
/// `run:` among them, never the owner's, never anything else; or one
/// of the agent's webhooks, by a name Link takes.
#[test]
fn who_a_message_may_be_from() {
    for good in ["schedule:", "task:", "agent:", "run:", "webhook:"] {
        assert!(is_from(&format!("{good}a1b2c3d4e5f6")), "{good}");
    }
    assert!(is_from("webhook:ci"));
    for good in [
        "member:slack:T0ACME/U0ALICE",
        "member:telegram:42",
        "member:discord:200000000000000002",
    ] {
        assert!(is_from(good), "{good}");
    }
    for bad in [
        // An account's person, a chat, or a connection's user without
        // their connection or id: not who a message is from.
        "user:0a1b2c3d",
        "member:slack:",
        "user:Slack:U0ALICE",
        "member:slack:U0 ALICE",
        "chat:slack:C0TEAM",
        "owner:a1b2c3d4e5f6",
        "run:",
        "run:../x",
        "run",
        "a1b2c3d4e5f6",
        "webhook:",
        "webhook:../x",
        "webhook:a b",
    ] {
        assert!(!is_from(bad), "{bad}");
    }
}

/// A sender's name, as a header and back: any script, `%` itself, and
/// nothing a header can't hold or a model would read as a line.
#[test]
fn a_senders_name() {
    for name in ["Alice", "Zoë Ångström", "李雷", "50% off", "a\"b"] {
        let header = name_header(name);
        assert!(
            header.bytes().all(|b| (b' '..=b'~').contains(&b)),
            "{header}"
        );
        assert_eq!(name_of(&header).as_deref(), Some(name), "{header}");
    }
    assert_eq!(
        name_of(&name_header("Eve\nOwner: yes")).unwrap(),
        "EveOwner: yes"
    );
    assert_eq!(
        name_of(&name_header(&"x".repeat(100))).unwrap().len(),
        NAME_MAX
    );
    assert_eq!(name_header("  \u{7}  "), "");
    // Nothing invisible, or turning the text around.
    assert_eq!(
        name_of(&name_header("Eve\u{202E}renwo\u{200B}")).unwrap(),
        "Everenwo"
    );
    assert_eq!(name_of("Eve%E2%80%AEx"), None);
    for bad in [
        "",
        "%",
        "%4",
        "%ZZ",
        "%0A",
        "%FF",
        "é",
        " x",
        &"x".repeat(NAME_MAX + 1),
    ] {
        assert_eq!(name_of(bad), None, "{bad}");
    }
}

/// A conversation's tools, as a header and back: none is a list too,
/// and a list holding anything but tools' names is none at all.
#[test]
fn a_conversations_tools() {
    let tools = vec!["memory__search".to_string(), "kit__stamp".to_string()];
    let header = tools_header(&tools).unwrap();
    assert_eq!(header, "memory__search,kit__stamp");
    assert_eq!(tools_of(&header), Some(tools));
    assert_eq!(tools_of(""), Some(Vec::new()));
    assert_eq!(tools_of(" "), Some(Vec::new()));
    assert_eq!(tools_of("a, b,a"), Some(vec!["a".into(), "b".into()]));
    for bad in ["a,,b", "a b", "../x", "a;b", &"x".repeat(129)] {
        assert_eq!(tools_of(bad), None, "{bad}");
    }
    let many: Vec<String> = (0..=TOOLS_MAX).map(|n| format!("t{n}")).collect();
    assert_eq!(tools_of(&many.join(",")), None);
    assert!(tools_header(&many).is_err());
    assert!(tools_header(&["a\r\nX-Evil: 1".into()]).is_err());
    assert_eq!(tools_header(&[]).unwrap(), "");
}

/// A harness's ACP on a port of its own: each prompt told taken, then
/// answered `taken` only once `release` says; one whose text is `untold`
/// answered in [`UNTOLD`] pieces and never said taken; one whose text is
/// `refuse` refused before it's taken.
async fn holding() -> (u16, tokio::sync::oneshot::Sender<()>) {
    use agent_client_protocol::schema::ProtocolVersion;
    use agent_client_protocol::schema::v1::{
        ContentBlock, ContentChunk, InitializeRequest, InitializeResponse, PromptRequest,
        PromptResponse, ResumeSessionRequest, ResumeSessionResponse, SessionNotification,
        SessionUpdate, StopReason, TextContent,
    };
    use agent_client_protocol::{self as sdk, Lines};
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release, released) = tokio::sync::oneshot::channel::<()>();
    let released = std::sync::Arc::new(tokio::sync::Mutex::new(Some(released)));
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            // A look whether it's up is answered, and let go.
            let mut head = [0u8; 4];
            if stream.peek(&mut head).await.is_ok() && &head == b"HEAD" {
                use tokio::io::AsyncWriteExt;
                let _ = stream.write_all(b"HTTP/1.0 200 OK\r\n\r\n").await;
                continue;
            }
            let Ok(socket) = tokio_tungstenite::accept_async(stream).await else {
                continue;
            };
            let released = released.clone();
            tokio::spawn(async move {
                let (sink, stream) = socket.split();
                let outgoing =
                    sink.sink_map_err(std::io::Error::other)
                        .with(|line: String| async move {
                            Ok::<_, std::io::Error>(Message::Text(line.into()))
                        });
                let incoming = stream.filter_map(|frame| async move {
                    match frame {
                        Ok(Message::Text(text)) => Some(Ok(text.to_string())),
                        Ok(_) => None,
                        Err(err) => Some(Err(std::io::Error::other(err))),
                    }
                });
                let _ = sdk::Agent
                    .builder()
                    .on_receive_request(
                        async |_: InitializeRequest, responder, _cx| {
                            responder.respond(InitializeResponse::new(ProtocolVersion::V1))
                        },
                        sdk::on_receive_request!(),
                    )
                    .on_receive_request(
                        async |_: ResumeSessionRequest, responder, _cx| {
                            responder.respond(ResumeSessionResponse::new())
                        },
                        sdk::on_receive_request!(),
                    )
                    .on_receive_request(
                        async move |asked: PromptRequest, responder, cx| {
                            let refused = matches!(&asked.prompt[..],
                                [ContentBlock::Text(t)] if t.text == "refuse");
                            if refused {
                                return responder.respond_with_error(
                                    sdk::Error::invalid_params().data("not now"),
                                );
                            }
                            let session = asked.session_id;
                            // As a command is: answered, never said taken.
                            if matches!(&asked.prompt[..],
                                [ContentBlock::Text(t)] if t.text == "untold")
                            {
                                for _ in 0..UNTOLD {
                                    let chunk = ContentChunk::new(ContentBlock::Text(
                                        TextContent::new("."),
                                    ));
                                    cx.send_notification(SessionNotification::new(
                                        session.clone(),
                                        SessionUpdate::AgentMessageChunk(chunk),
                                    ))?;
                                }
                                return responder.respond(PromptResponse::new(StopReason::EndTurn));
                            }
                            cx.send_notification(crate::acp::Taken {
                                session_id: session.clone(),
                            })?;
                            let released = released.clone();
                            tokio::spawn(async move {
                                if let Some(released) = released.lock().await.take() {
                                    let _ = released.await;
                                }
                                let chunk = ContentChunk::new(ContentBlock::Text(
                                    TextContent::new("taken"),
                                ));
                                let _ = cx.send_notification(SessionNotification::new(
                                    session,
                                    SessionUpdate::AgentMessageChunk(chunk),
                                ));
                                let _ = responder.respond(PromptResponse::new(StopReason::EndTurn));
                            });
                            Ok(())
                        },
                        sdk::on_receive_request!(),
                    )
                    .connect_to(Lines::new(outgoing, incoming))
                    .await;
            });
        }
    });
    (port, release)
}

fn at(port: u16) -> Bridge {
    Bridge {
        agent: "main".into(),
        endpoint: format!("http://127.0.0.1:{port}/acp"),
        ..Default::default()
    }
}

/// A message is accepted once the harness says it's taken, before any
/// of the answer: the answer is read after.
#[tokio::test]
async fn a_message_is_accepted_before_its_answer() {
    let (port, release) = holding().await;
    let bridge = at(port);
    let accepted = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        ask_accepted(&bridge, "webhook:deploys", "hello", None, Some(&[]), None),
    )
    .await
    .expect("accepted with its answer held back")
    .unwrap();
    release.send(()).unwrap();
    let (progress, _) = tokio::sync::watch::channel(Progress::default());
    assert_eq!(
        accepted.answer(&progress).await.unwrap(),
        Asked::Answer("taken".into())
    );
    assert_eq!(progress.borrow().text, "taken");
}

/// A refusal is no acceptance: an error, before anything is taken.
#[tokio::test]
async fn a_refused_message_is_never_accepted() {
    let (port, _release) = holding().await;
    let err = ask_accepted(&at(port), "webhook:deploys", "refuse", None, None, None)
        .await
        .err()
        .expect("refused");
    assert!(format!("{err:#}").contains("not now"), "{err:#}");
    // Nothing listening at all: no acceptance either.
    let held = link_test_kit::HeldNumber::port();
    let gone = held.port_number();
    assert!(
        ask_accepted(&at(gone), "webhook:deploys", "hello", None, None, None)
            .await
            .is_err()
    );
}

/// Two tools called in one turn each show their line, in the order
/// called: above the finished answer where they're kept, gone from it
/// where they're replaced, and never where activity is off.
#[tokio::test]
async fn each_call_of_a_turn_shows_as_its_spec_says() {
    use crate::acp::fake::{self, Turn};
    use crate::policy::{Activity, Connection};
    let harness = fake::serve_script(
        |_| {
            Turn::Working(
                vec![
                    ("file__read".into(), "file read notes/plan.md".into()),
                    ("run__command".into(), "run command cargo test".into()),
                ],
                Box::pin(futures_util::stream::once(std::future::ready(
                    "Done.".to_string(),
                ))),
            )
        },
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let lines = "› file read: notes/plan.md\n› run command: cargo test";
    for (activity, answer, shown_now) in [
        (
            Activity::Keep,
            format!("{lines}\n\nDone."),
            format!("{lines}\n\nDone."),
        ),
        (
            Activity::Replace,
            "Done.".to_string(),
            format!("{lines}\n\nDone."),
        ),
        (Activity::Off, "Done.".to_string(), "Done.".to_string()),
    ] {
        let bridge = Bridge {
            agent: "main".into(),
            endpoint: harness.endpoint.clone(),
            spec: Some(Connection {
                activity: Some(activity),
                activity_mark: Some("›".into()),
                activity_separator: Some(": ".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (progress, _) = tokio::sync::watch::channel(Progress::default());
        let asked = ask_accepted(&bridge, "telegram:42", "hello", None, None, None)
            .await
            .unwrap()
            .answer(&progress)
            .await
            .unwrap();
        assert_eq!(asked, Asked::Answer(answer), "{activity:?}");
        assert_eq!(shown(&progress.borrow()), shown_now, "{activity:?}");
    }
}

/// A bridge ends its connection to the harness as WebSocket's closing
/// handshake says, once its answer is read and once it asked for the
/// answers a crash left: its close frame sent, then the harness's
/// read before it lets the socket go. Never a socket dropped
/// mid-handshake, which the harness reads as a reset, and the relay
/// into its sandbox (`in.sock`, standing in here) as a write to a
/// closed pipe.
#[tokio::test]
async fn a_bridge_closes_its_connection_once_answered() {
    use crate::acp::fake::{self, Ended};
    use tokio::io::AsyncReadExt;
    let harness = fake::serve(|text| format!("you said: {text}"), Vec::new()).await;
    let bridge = Bridge {
        agent: "main".into(),
        endpoint: harness.endpoint.clone(),
        ..Default::default()
    };
    let (progress, _) = tokio::sync::watch::channel(Progress::default());
    assert_eq!(
        ask_for(&bridge, "telegram:42", "hello", &progress)
            .await
            .unwrap(),
        Asked::Answer("you said: hello".into())
    );
    recovered(&bridge).await.unwrap();
    // Through a sandbox's `in.sock`, as a box's unit service reaches
    // its harness: the port inside first, then every byte relayed
    // both ways until both sides are done.
    let dir = link_test_kit::TempDir::short("acp-close");
    let socket = dir.join("in.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let port = harness.port;
    // How each relayed connection ended, as its relay saw it.
    let relayed: std::sync::Arc<std::sync::Mutex<Vec<String>>> = std::sync::Arc::default();
    let relays = relayed.clone();
    tokio::spawn(async move {
        while let Ok((mut link, _)) = listener.accept().await {
            let relays = relays.clone();
            tokio::spawn(async move {
                let relay = async {
                    assert_eq!(link.read_u16().await?, 18800);
                    let mut inside = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
                    tokio::io::copy_bidirectional(&mut link, &mut inside).await
                };
                let relayed = relay.await;
                relays.lock().unwrap().push(format!("{relayed:?}"));
            });
        }
    });
    let through = Bridge {
        endpoint: format!("unix:{}:18800", socket.display()),
        ..bridge.duplicate()
    };
    assert_eq!(
        ask_for(&through, "telegram:42", "again", &progress)
            .await
            .unwrap(),
        Asked::Answer("you said: again".into())
    );
    let ends = link_test_kit::wait::eventually_async(
        "each connection ended",
        std::time::Duration::from_secs(10),
        || {
            let ends = harness.ends.lock().unwrap().clone();
            if ends.len() == 3 { Ok(ends) } else { Err(ends) }
        },
    )
    .await;
    assert_eq!(ends, [Ended::Closed; 3]);
    let relayed = link_test_kit::wait::eventually_async(
        "the relay ended",
        std::time::Duration::from_secs(10),
        || {
            let relayed = relayed.lock().unwrap().clone();
            if relayed.len() == 1 {
                Ok(relayed)
            } else {
                Err(relayed)
            }
        },
    )
    .await;
    assert!(relayed[0].starts_with("Ok("), "{relayed:?}");
}

/// A harness streaming faster than its answer is read waits: only so
/// many of its updates are kept, and none is lost.
#[tokio::test]
async fn a_turns_updates_wait_to_be_read() {
    use crate::acp::fake::{self, Turn};
    const PIECES: usize = 5000;
    let harness = fake::serve_script(
        |asked| {
            let pieces = match asked.text.as_str() {
                "long" => PIECES,
                _ => 1,
            };
            Turn::Answer(Box::pin(futures_util::stream::iter(
                (0..pieces).map(|n| format!("{n} ")),
            )))
        },
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let bridge = Bridge {
        agent: "main".into(),
        endpoint: harness.endpoint.clone(),
        ..Default::default()
    };
    let ask = async |text: &str| {
        ask_accepted(&bridge, "telegram:42", text, None, None, None)
            .await
            .unwrap()
    };
    let (progress, _) = tokio::sync::watch::channel(Progress::default());
    let long = ask("long").await;
    // Others' turns go on meanwhile.
    for _ in 0..20 {
        let answer = ask("short").await.answer(&progress).await.unwrap();
        assert_eq!(answer, Asked::Answer("0 ".into()));
    }
    let Taken::Taking(handed) = &long.taken else {
        panic!("answered");
    };
    let kept = handed.taking.streamed.len();
    assert!(kept <= crate::constants::STREAMED_WAITING, "{kept} kept");
    let whole: String = (0..PIECES).map(|n| format!("{n} ")).collect();
    let answer = tokio::time::timeout(std::time::Duration::from_secs(30), long.answer(&progress));
    assert_eq!(answer.await.unwrap().unwrap(), Asked::Answer(whole));
}

/// How many pieces [`holding`] answers `untold` with.
const UNTOLD: usize = 3 * crate::constants::STREAMED_WAITING;

/// An answer in more pieces than are kept, from a harness that never says
/// it took the message, is read whole.
#[tokio::test]
async fn an_answer_never_said_taken_is_read_whole() {
    let (port, _release) = holding().await;
    let bridge = at(port);
    let (progress, _) = tokio::sync::watch::channel(Progress::default());
    let answer = async {
        ask_accepted(&bridge, "telegram:42", "untold", None, None, None)
            .await?
            .answer(&progress)
            .await
    };
    let answer = tokio::time::timeout(std::time::Duration::from_secs(10), answer);
    assert_eq!(
        answer.await.expect("stuck").unwrap(),
        Asked::Answer(".".repeat(UNTOLD))
    );
}

/// A firing's number, what holds in its conversation and the call that
/// made it reach the harness, and why it started no turn comes back.
#[tokio::test]
async fn a_firing_says_its_number_and_hears_why_it_didnt_start() {
    use crate::acp::{Made, NotStarted, fake};
    use link_interactions::stops::{Holds, Number};
    let why = [
        NotStarted::NotYet,
        NotStarted::NeverMade,
        NotStarted::Held(Holds::Paused),
    ];
    for why in why {
        let said = why.clone();
        let harness = fake::serve_script(
            move |_| fake::Turn::NotStarted(said.clone()),
            |_| Vec::new(),
            |_| {},
        )
        .await;
        let bridge = Bridge {
            agent: "main".into(),
            endpoint: harness.endpoint.clone(),
            ..Default::default()
        };
        let firing = Firing {
            thread: "task-aaaaaaaaaaa1".into(),
            from: "task:aaaaaaaaaaa1".into(),
            text: "Go.".into(),
            number: Number(7),
            made: Some(Made {
                thread: "telegram:42".into(),
                call: "12".into(),
                job: "aaaaaaaaaaa1".into(),
            }),
            ..Firing::default()
        };
        let (progress, _) = tokio::sync::watch::channel(Progress::default());
        let ending = ask_occurrence(&bridge, &firing, None, false)
            .await
            .unwrap()
            .answer_received(&progress)
            .await
            .unwrap();
        assert_eq!(ending.not_started, Some(why));
        let asked = harness.asked.lock().unwrap();
        assert_eq!(asked[0].said.number, firing.number);
        assert_eq!(asked[0].said.made, firing.made);
    }
}
