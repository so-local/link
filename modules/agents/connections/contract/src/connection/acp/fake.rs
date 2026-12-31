//! A harness's ACP, faked for a bridge's tests: on a port of its own,
//! each prompt kept with what Link said beside it, told taken, then
//! answered as its script says, a piece at a time, or joined to a turn
//! already running; the answers a crash left given when asked for.

use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::schema::v1::{
    ContentBlock, ContentChunk, Implementation, InitializeRequest, InitializeResponse,
    ListSessionsRequest, ListSessionsResponse, PromptRequest, PromptResponse, ResumeSessionRequest,
    ResumeSessionResponse, SessionInfo, SessionNotification, SessionUpdate, StopReason,
    TextContent, ToolCall, ToolCallId,
};
use agent_client_protocol::{self as sdk, Lines};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use super::{Heard, RecoveredAnswers, Said, Stopping, Taken};
use crate::{Recover, Recovered};

/// A prompt the fake was asked: its thread, what Link said beside it,
/// and its text.
#[derive(Clone, Debug)]
pub struct Prompted {
    pub thread: String,
    pub said: Said,
    pub text: String,
    /// What it does while a turn runs.
    pub busy: Option<link_agent_state_protocol::Busy>,
}

/// A fake harness, serving until its runtime ends.
pub struct Fake {
    /// Its endpoint, as a bridge is given it.
    pub endpoint: String,
    /// The port it's on.
    pub port: u16,
    /// Each prompt, as it came.
    pub asked: Arc<Mutex<Vec<Prompted>>>,
    /// Each time it was asked for the answers a crash left.
    pub recovering: Arc<Mutex<Vec<Recover>>>,
    /// How each connection a bridge opened ended, as it ended.
    pub ends: Arc<Mutex<Vec<Ended>>>,
    /// Each time it was told what its owner did, as it came.
    pub stopped: Arc<Mutex<Vec<Stopping>>>,
    /// What it's told of the harness, changed at any time.
    pub harness: Arc<Mutex<Harness>>,
}

/// What a fake harness says of itself, and how it takes a stop.
pub struct Harness {
    /// The name it gives itself.
    pub name: String,
    /// What it answers [`Stopping`] with: none, it refuses.
    pub heard: Option<fn(&Stopping) -> Heard>,
    /// The conversations it says a turn runs in.
    pub running: Vec<String>,
    /// The conversations it lists.
    pub conversations: Vec<String>,
    /// What it holds, given whole to who asks for its state, each time told
    /// `exporting` first. None: it speaks no agent state.
    pub holds: Option<link_agent_state_protocol::State>,
    pub exporting: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for Harness {
    /// Link Harness, which ends what it's told to and erases what it's
    /// asked to at once.
    fn default() -> Self {
        Self {
            name: super::LINK_HARNESS.into(),
            heard: Some(|told| Heard {
                ended: true,
                erased: told.news.deleting,
                ..Heard::default()
            }),
            running: Vec::new(),
            conversations: Vec::new(),
            holds: None,
            exporting: None,
        }
    }
}

/// How a bridge's connection to the fake ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The bridge closed it with a close frame, as WebSocket's handshake
    /// says.
    Closed,
    /// The bridge dropped it with none: the harness reads a reset.
    Dropped,
}

/// How a prompt's turn goes.
pub enum Turn {
    /// Taken, then answered with each piece as it comes, ended when
    /// they end.
    Answer(futures_util::stream::BoxStream<'static, String>),
    /// Taken, each tool call begun with its name and title, then
    /// answered as [`Turn::Answer`].
    Working(
        Vec<(String, String)>,
        futures_util::stream::BoxStream<'static, String>,
    ),
    /// Joined to a turn already running: answered at once, steered.
    Steered,
    /// Had before, as Link Harness says it.
    Had,
    /// Never started, and why.
    NotStarted(super::NotStarted),
    /// Refused: its delivery was taken before.
    Repeated,
    /// Answered with an error before it's taken, saying this.
    Declined(String),
    /// Never answered: its connection ends.
    Lost,
    /// Never taken: what comes before that is still under way.
    Held,
    /// Taken, each tool call begun as in [`Turn::Working`], one piece told,
    /// then failed as its model was refused.
    Refused(Vec<(String, String)>, String, super::Failed),
    /// Taken, one piece told, then stopped.
    Stopped(String),
}

impl Turn {
    /// Answered whole, once `answer` has it.
    pub fn once(answer: impl Future<Output = String> + Send + 'static) -> Turn {
        Turn::Answer(Box::pin(futures_util::stream::once(answer)))
    }

    /// Answered in two pieces: `first`, then what comes of `rest`.
    pub fn twice(first: String, rest: impl Future<Output = String> + Send + 'static) -> Turn {
        let first = futures_util::stream::once(std::future::ready(first));
        Turn::Answer(first.chain(futures_util::stream::once(rest)).boxed())
    }
}

/// What the fake was asked, as it comes.
pub enum Seen<'a> {
    Prompted(&'a Prompted),
    Recover(&'a Recover),
    Stopping(&'a Stopping),
}

type Answer = Arc<dyn Fn(&Prompted) -> Turn + Send + Sync>;
type Recovering = Arc<dyn Fn(&Recover) -> Vec<Recovered> + Send + Sync>;
type See = Arc<dyn Fn(Seen<'_>) + Send + Sync>;

/// A fake harness on a port of its own, answering each prompt
/// `answer(text)`, and the answers a crash left `recovered`, when asked
/// in two phases. A look whether it's up is answered.
pub async fn serve(
    answer: impl Fn(&str) -> String + Send + Sync + 'static,
    recovered: Vec<Recovered>,
) -> Fake {
    serve_seen(answer, recovered, |_| {}).await
}

/// [`serve`], each thing asked told `see` as it comes too.
pub async fn serve_seen(
    answer: impl Fn(&str) -> String + Send + Sync + 'static,
    recovered: Vec<Recovered>,
    see: impl Fn(Seen<'_>) + Send + Sync + 'static,
) -> Fake {
    serve_script(
        move |asked| Turn::once(std::future::ready(answer(&asked.text))),
        move |asked| match asked.two_phase {
            true => recovered.clone(),
            false => Vec::new(),
        },
        see,
    )
    .await
}

/// A fake harness whose turns go as `answer` says, and whose answers a
/// crash left are `recover`'s, each thing asked told `see` as it comes.
pub async fn serve_script(
    answer: impl Fn(&Prompted) -> Turn + Send + Sync + 'static,
    recover: impl Fn(&Recover) -> Vec<Recovered> + Send + Sync + 'static,
    see: impl Fn(Seen<'_>) + Send + Sync + 'static,
) -> Fake {
    let (answer, recover, see): (Answer, Recovering, See) =
        (Arc::new(answer), Arc::new(recover), Arc::new(see));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let fake = Fake {
        endpoint: format!("http://127.0.0.1:{port}{}", super::ACP_PATH),
        port,
        asked: Arc::default(),
        recovering: Arc::default(),
        ends: Arc::default(),
        stopped: Arc::default(),
        harness: Arc::default(),
    };
    let (stopped, harness) = (fake.stopped.clone(), fake.harness.clone());
    let (asked, recovering, ends) = (
        fake.asked.clone(),
        fake.recovering.clone(),
        fake.ends.clone(),
    );
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut head = [0u8; 4];
            if stream.peek(&mut head).await.is_ok() && &head == b"HEAD" {
                use tokio::io::AsyncWriteExt;
                let _ = stream.write_all(b"HTTP/1.0 200 OK\r\n\r\n").await;
                continue;
            }
            let Ok(socket) = tokio_tungstenite::accept_async(stream).await else {
                continue;
            };
            let script = Script {
                answer: answer.clone(),
                recover: recover.clone(),
                see: see.clone(),
                asked: asked.clone(),
                recovering: recovering.clone(),
                stopped: stopped.clone(),
                harness: harness.clone(),
            };
            let ends = ends.clone();
            tokio::spawn(async move {
                let ended = connection(socket, script).await;
                ends.lock().unwrap().push(ended);
            });
        }
    });
    fake
}

/// What a connection answers with, and keeps.
#[derive(Clone)]
struct Script {
    answer: Answer,
    recover: Recovering,
    see: See,
    asked: Arc<Mutex<Vec<Prompted>>>,
    recovering: Arc<Mutex<Vec<Recover>>>,
    stopped: Arc<Mutex<Vec<Stopping>>>,
    harness: Arc<Mutex<Harness>>,
}

/// Serves one bridge's connection until it ends: how it did.
async fn connection(
    socket: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
    script: Script,
) -> Ended {
    let (sink, stream) = socket.split();
    let outgoing = sink
        .sink_map_err(std::io::Error::other)
        .with(|line: String| async move { Ok::<_, std::io::Error>(Message::Text(line.into())) });
    let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let told = closed.clone();
    let incoming = stream.filter_map(move |frame| {
        let told = told.clone();
        async move {
            match frame {
                Ok(Message::Text(text)) => Some(Ok(text.to_string())),
                Ok(Message::Close(_)) => {
                    told.store(true, std::sync::atomic::Ordering::SeqCst);
                    None
                }
                Ok(_) => None,
                Err(err) => Some(Err(std::io::Error::other(err))),
            }
        }
    });
    let recovering = script.clone();
    let (named, stopping, listing) = (script.clone(), script.clone(), script.clone());
    let holding = script.clone();
    let lost = Arc::new(tokio::sync::Notify::new());
    let losing = lost.clone();
    let served = sdk::Agent
        .builder()
        .on_receive_request(
            async move |_: InitializeRequest, responder, _cx| {
                let harness = named.harness.lock().unwrap();
                let mut up = InitializeResponse::new(ProtocolVersion::V1);
                if harness.holds.is_some() {
                    let speaks = link_agent_state_protocol::AgentState {
                        export: vec![link_agent_state_protocol::Kind::Sessions],
                        import: Vec::new(),
                    };
                    up.agent_capabilities = speaks.advertised(up.agent_capabilities);
                }
                responder.respond(up.agent_info(Implementation::new(harness.name.clone(), "0")))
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
            async move |prompted: PromptRequest, responder, cx| {
                let said = Said::of(prompted.meta.as_ref())
                    .map_err(|err| sdk::Error::invalid_params().data(format!("{err:#}")))?;
                let busy = link_agent_state_protocol::steering::asked(prompted.meta.as_ref())
                    .map_err(|err| sdk::Error::invalid_params().data(err))?;
                let text: String = prompted
                    .prompt
                    .iter()
                    .filter_map(|block| match block {
                        ContentBlock::Text(text) => Some(text.text.as_str()),
                        _ => None,
                    })
                    .collect();
                let session = prompted.session_id;
                let prompted = Prompted {
                    thread: session.0.to_string(),
                    said,
                    text,
                    busy,
                };
                (script.see)(Seen::Prompted(&prompted));
                let turn = (script.answer)(&prompted);
                script.asked.lock().unwrap().push(prompted);
                let at_once = |said: Said| {
                    PromptResponse::new(StopReason::EndTurn)
                        .meta(said.into_meta(super::Meta::new()))
                };
                let mut stop = StopReason::EndTurn;
                let pieces = match turn {
                    Turn::Declined(why) => {
                        return responder
                            .respond_with_error(sdk::Error::internal_error().data(why));
                    }
                    Turn::Lost => {
                        // Let go only with its runtime: dropped, it answers.
                        tokio::spawn(async move {
                            let _unanswered = responder;
                            std::future::pending::<()>().await;
                        });
                        losing.notify_one();
                        return Ok(());
                    }
                    // Gone unanswered with the connection.
                    Turn::Held => {
                        tokio::spawn(async move {
                            let _held = (cx, responder);
                            std::future::pending::<()>().await;
                        });
                        return Ok(());
                    }
                    Turn::Steered => {
                        return responder.respond(at_once(Said {
                            steered: true,
                            ..Said::default()
                        }));
                    }
                    Turn::Had => {
                        return responder.respond(at_once(Said {
                            steered: true,
                            repeated: true,
                            ..Said::default()
                        }));
                    }
                    Turn::NotStarted(why) => {
                        return responder.respond(at_once(Said {
                            not_started: Some(why),
                            ..Said::default()
                        }));
                    }
                    Turn::Repeated => {
                        return responder.respond_with_result(Err(sdk::Error::new(
                            super::REPEATED,
                            super::Repeated.to_string(),
                        )));
                    }
                    Turn::Answer(pieces) => (Vec::new(), pieces, None),
                    Turn::Working(calls, pieces) => (calls, pieces, None),
                    Turn::Refused(calls, piece, failed) => {
                        let piece = futures_util::stream::once(std::future::ready(piece));
                        (calls, piece.boxed(), Some(failed))
                    }
                    Turn::Stopped(piece) => {
                        stop = StopReason::Cancelled;
                        let piece = futures_util::stream::once(std::future::ready(piece));
                        (Vec::new(), piece.boxed(), None)
                    }
                };
                let (calls, mut pieces, failed) = pieces;
                cx.send_notification(Taken {
                    session_id: session.clone(),
                })?;
                // Its own task: the connection takes more meanwhile.
                tokio::spawn(async move {
                    for ((name, title), id) in calls.into_iter().zip(0..) {
                        let call =
                            ToolCall::new(ToolCallId::new(format!("call-{id}")), title).name(name);
                        let _ = cx.send_notification(SessionNotification::new(
                            session.clone(),
                            SessionUpdate::ToolCall(call),
                        ));
                    }
                    while let Some(piece) = pieces.next().await {
                        let chunk = ContentChunk::new(ContentBlock::Text(TextContent::new(piece)));
                        let _ = cx.send_notification(SessionNotification::new(
                            session.clone(),
                            SessionUpdate::AgentMessageChunk(chunk),
                        ));
                    }
                    let _ = match failed {
                        Some(failed) => responder.respond_with_error(failed.into()),
                        None => responder.respond(PromptResponse::new(stop)),
                    };
                });
                Ok(())
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            async move |asked: Recover, responder, _cx| {
                (recovering.see)(Seen::Recover(&asked));
                let answers = (recovering.recover)(&asked);
                recovering.recovering.lock().unwrap().push(asked);
                let running = recovering.harness.lock().unwrap().running.clone();
                responder.respond(RecoveredAnswers { answers, running })
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            async move |told: Stopping, responder, _cx| {
                (stopping.see)(Seen::Stopping(&told));
                let heard = stopping.harness.lock().unwrap().heard;
                let heard = heard.map(|heard| heard(&told));
                stopping.stopped.lock().unwrap().push(told);
                match heard {
                    Some(heard) => responder.respond(heard),
                    None => responder.respond_with_error(sdk::Error::internal_error()),
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            async move |_: ListSessionsRequest, responder, _cx| {
                let names = listing.harness.lock().unwrap().conversations.clone();
                let sessions = names.into_iter().map(|name| SessionInfo::new(name, "/"));
                responder.respond(ListSessionsResponse::new(sessions.collect()))
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            async move |_: link_agent_state_protocol::methods::Export, responder, _cx| {
                let exporting = holding.harness.lock().unwrap().exporting.clone();
                if let Some(exporting) = exporting {
                    exporting();
                }
                let state = holding.harness.lock().unwrap().holds.clone();
                responder.respond(link_agent_state_protocol::methods::Exported {
                    state: state.unwrap_or_default(),
                    next_cursor: None,
                })
            },
            sdk::on_receive_request!(),
        )
        .connect_to(Lines::new(outgoing, incoming));
    tokio::select! {
        _ = served => {}
        () = lost.notified() => {}
    }
    match closed.load(std::sync::atomic::Ordering::SeqCst) {
        true => Ended::Closed,
        false => Ended::Dropped,
    }
}
