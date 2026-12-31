//! A delivery sent again: run again when the harness did nothing with it,
//! refused when it answered it or may have acted on it.

use agent_client_protocol::schema::v1::{ToolCall, ToolCallId};
use link_connection_contract::{TransportEventId, acp::REPEATED};
use link_harness_contract::harness::{Settings, continuation::Context};

use super::*;

/// How the fake harness's turns go, in order; past them, each is answered.
#[derive(Clone, Copy)]
enum Goes {
    /// Its model provider is down: it fails, nothing done.
    Down,
    /// It makes a call, then the harness ends.
    Crash,
    /// The harness ends with nothing said of the message.
    Die,
    /// It never answers.
    Hang,
}

fn scripted(asked: Asked, goes: Arc<Mutex<Vec<Goes>>>) -> Pipes {
    let (hub_end, fake_end) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(fake_end);
    let transport = harness::lines::<sdk::Agent>(Box::new(read), Box::new(write), None);
    let (crash, crashed) = tokio::sync::oneshot::channel::<()>();
    let crash = Mutex::new(Some(crash));
    let made = AtomicUsize::new(1);
    let serving = async move {
        let _ = sdk::Agent
            .builder()
            .on_receive_request(
                async move |_asked: InitializeRequest, responder, _cx| {
                    responder.respond(
                        InitializeResponse::new(ProtocolVersion::V1).agent_capabilities(
                            AgentCapabilities::new().session_capabilities(
                                SessionCapabilities::new().resume(SessionResumeCapabilities::new()),
                            ),
                        ),
                    )
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |_asked: NewSessionRequest, responder, _cx| {
                    let n = made.fetch_add(1, Ordering::SeqCst);
                    responder.respond(NewSessionResponse::new(SessionId::new(format!("s{n}"))))
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |_asked: ResumeSessionRequest, responder, _cx| {
                    responder.respond(ResumeSessionResponse::new())
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |prompt: PromptRequest, responder, cx: ConnectionTo<sdk::Client>| {
                    asked.lock().unwrap().push(text_of(&prompt.prompt));
                    let next = {
                        let mut goes = goes.lock().unwrap();
                        (!goes.is_empty()).then(|| goes.remove(0))
                    };
                    match next {
                        None => responder.respond(PromptResponse::new(StopReason::EndTurn)),
                        Some(Goes::Down) => responder.respond_with_result(Err(
                            sdk::Error::internal_error().data("the provider is down"),
                        )),
                        Some(Goes::Hang) => {
                            tokio::spawn(async move {
                                std::future::pending::<()>().await;
                                drop(responder);
                            });
                            Ok(())
                        }
                        Some(Goes::Die) => {
                            drop(crash.lock().unwrap().take());
                            tokio::spawn(async move {
                                std::future::pending::<()>().await;
                                drop(responder);
                            });
                            Ok(())
                        }
                        Some(Goes::Crash) => {
                            cx.send_notification(SessionNotification::new(
                                prompt.session_id,
                                SessionUpdate::ToolCall(ToolCall::new(
                                    ToolCallId::new("call-1"),
                                    "Send the invoice",
                                )),
                            ))?;
                            // Ended once the call's line is out.
                            let crash = crash.lock().unwrap().take();
                            tokio::spawn(async move {
                                tokio::task::yield_now().await;
                                drop(crash);
                                std::future::pending::<()>().await;
                                drop(responder);
                            });
                            Ok(())
                        }
                    }
                },
                sdk::on_receive_request!(),
            )
            .connect_to(transport)
            .await;
    };
    tokio::spawn(async move {
        tokio::select! {
            () = serving => {}
            _ = crashed => {}
        }
    });
    let (read, write) = tokio::io::split(hub_end);
    Pipes {
        read: Box::new(read),
        write: Box::new(write),
        child: None,
    }
}

/// A hub in `dir` whose harness's turns go as `goes`, with the portable
/// archive when `continuity`.
fn scripted_hub(dir: &std::path::Path, asked: &Asked, goes: &[Goes], continuity: bool) -> Arc<Hub> {
    let (asked, goes) = (asked.clone(), Arc::new(Mutex::new(goes.to_vec())));
    let hub = Hub::new(Config {
        start: Box::new(move || Ok(scripted(asked.clone(), goes.clone()))),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    })
    .with_calls(Duration::from_secs(10));
    match continuity {
        true => {
            Context::configure(dir, "example", &Settings::default()).unwrap();
            hub.with_continuity(dir).unwrap()
        }
        false => hub,
    }
}

/// A schedule's firing, the same however often it's sent.
fn firing() -> Said {
    Said {
        from: Some("schedule:a1b2c3d4e5f6".into()),
        delivery: Some(TransportEventId::new("job:a1b2c3d4e5f6:60").unwrap()),
        ..Said::default()
    }
}

async fn fire(at: &str) -> sdk::Result<()> {
    say(
        at,
        "schedule-a1b2c3d4e5f6-60",
        "Send the invoice.",
        firing(),
    )
    .await
    .1
}

fn is_repeated(ended: sdk::Result<()>) -> bool {
    ended.is_err_and(|err| i32::from(err.code) == REPEATED)
}

/// A provider that's down for the first try did nothing, so the second
/// runs; answered, it isn't run a third time, nor is another delivery held
/// back by it.
#[tokio::test]
async fn a_delivery_that_failed_before_anything_was_done_runs_again() {
    for continuity in [false, true] {
        let dir = temp(&format!("hub-delivery-down-{continuity}"));
        let asked = Asked::default();
        let at = served(scripted_hub(&dir, &asked, &[Goes::Down], continuity)).await;
        assert!(!is_repeated(fire(&at).await));
        fire(&at).await.unwrap();
        assert_eq!(asked.lock().unwrap().len(), 2);
        assert!(is_repeated(fire(&at).await));
        assert_eq!(asked.lock().unwrap().len(), 2, "answered, it ran again");
        let next = Said {
            delivery: Some(TransportEventId::new("job:a1b2c3d4e5f6:120").unwrap()),
            ..firing()
        };
        say(&at, "schedule-a1b2c3d4e5f6-120", "Send the next.", next)
            .await
            .1
            .unwrap();
    }
}

/// A turn that made a call before its harness ended isn't run again, by
/// this hub or the one after it.
#[tokio::test]
async fn a_delivery_that_made_a_call_never_runs_again() {
    for continuity in [false, true] {
        let dir = temp(&format!("hub-delivery-crash-{continuity}"));
        let asked = Asked::default();
        let hub = scripted_hub(&dir, &asked, &[Goes::Crash], continuity);
        let at = served(hub).await;
        let crashed = fire(&at).await;
        let why = crashed.as_ref().unwrap_err().to_string();
        assert!(why.contains("is unknown: check"), "{why}");
        assert!(!is_repeated(crashed));
        assert!(is_repeated(fire(&at).await));
        if !continuity {
            let at = served(scripted_hub(&dir, &asked, &[], false)).await;
            assert!(is_repeated(fire(&at).await));
        }
        assert_eq!(asked.lock().unwrap().len(), 1, "it ran again");
    }
}

/// A gateway goes on with a message whose client ended, so nothing said of
/// it doesn't mean that nothing is done. Without one, nothing is.
#[tokio::test]
async fn a_delivery_whose_gateway_runs_on_never_runs_again() {
    for (gateway, continuity) in [(true, false), (true, true), (false, true)] {
        let dir = temp(&format!("hub-delivery-gateway-{gateway}-{continuity}"));
        let asked = Asked::default();
        let mut hub = scripted_hub(&dir, &asked, &[Goes::Die], continuity);
        if gateway {
            hub = hub.with_gateway(|| true, || true);
        }
        let at = served(hub).await;
        let why = fire(&at).await.unwrap_err().to_string();
        assert_eq!(why.contains("is unknown: check"), gateway, "{why}");
        assert_eq!(why.contains("send the message again"), !gateway, "{why}");
        assert_eq!(is_repeated(fire(&at).await), gateway);
    }
}

/// A delivery is noted before it's sent, so a hub that ended midway,
/// having heard nothing, doesn't run it again either.
#[tokio::test]
async fn a_delivery_cut_off_with_its_hub_never_runs_again() {
    let dir = temp("hub-delivery-cut");
    let asked = Asked::default();
    let at = served(scripted_hub(&dir, &asked, &[Goes::Hang], false)).await;
    let hanging = tokio::spawn(async move { fire(&at).await });
    link_test_kit::wait::eventually_async("the harness was asked", Duration::from_secs(10), || {
        (asked.lock().unwrap().len() == 1).then_some(())
    })
    .await;
    let at = served(scripted_hub(&dir, &asked, &[], false)).await;
    assert!(is_repeated(fire(&at).await));
    assert_eq!(asked.lock().unwrap().len(), 1, "it ran again");
    hanging.abort();
}
