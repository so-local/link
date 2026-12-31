//! A bridge's side of ACP: a message asked of the harness on a
//! connection of its own, the session its thread, answered as the turn
//! streams; and the answers a crash left, asked for as
//! [`super::RECOVER`].

use link_model_contract::chat::refusal::Keyed;
use link_model_contract::route::account::AccountUrl;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::schema::v1::{
    AudioContent, BlobResourceContents, ContentBlock, EmbeddedResource, EmbeddedResourceResource,
    ImageContent, InitializeRequest, InitializeResponse, ListSessionsRequest, PromptRequest,
    ResumeSessionRequest, SessionId, SessionNotification, SessionUpdate, StopReason, TextContent,
};
use agent_client_protocol::{self as sdk, ConnectionTo, Lines};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

mod closing;
mod life;
use closing::{Handshaken, Heard};
use life::{Life, Ping};

use super::{Meta, RecoveredAnswers, Said, Socket, Taken};
use crate::Recover;
use crate::connection::MAX_WHOLE;
use crate::policy::Activity;
use crate::{Bridge, Part, Speaker};

/// The method a turn's updates come as.
const UPDATE: &str = "session/update";

/// What a turn streams to its asker.
pub(in crate::connection) enum Streamed {
    /// A piece of its answer.
    Piece(String),
    /// A tool it called, told only where its activity shows.
    Called(Call),
    /// Anything else of it: a call, its end.
    Moved,
    /// Its answer is longer than a bridge keeps ([`MAX_WHOLE`]): nothing
    /// more of it is told.
    TooLong,
}

/// A tool call as a line shows it: the call (`run command`), and what
/// it works on, where its harness said (`git commit -m 'a fix'`).
#[derive(Clone, Debug, PartialEq)]
pub(in crate::connection) struct Call {
    pub call: String,
    pub detail: Option<String>,
}

impl Call {
    /// A call by its ACP `name` and `title`: with a name, the call is its
    /// words ([`crate::policy::call_words`]) and the detail what the title
    /// says after them, as Link Harness titles a call; with none, or a
    /// title of its own, the title is the call.
    pub fn of(name: Option<&str>, title: &str) -> Self {
        let Some(words) = name.map(crate::policy::call_words) else {
            return Self {
                call: title.to_string(),
                detail: None,
            };
        };
        match title.strip_prefix(&words) {
            Some(rest) if rest.is_empty() || rest.starts_with(' ') => Self {
                call: words,
                detail: Some(rest.trim().to_string()).filter(|d| !d.is_empty()),
            },
            _ => Self {
                call: title.to_string(),
                detail: None,
            },
        }
    }
}

/// How a call's line looks, as the bridge's spec says: what leads it
/// and what stands between the call and its detail. Its spec saying
/// neither, nothing leads it and a space stands between.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::connection) struct Look {
    pub mark: String,
    pub separator: String,
}

impl Look {
    pub fn of(spec: Option<&crate::policy::Connection>) -> Self {
        Self {
            mark: spec
                .and_then(|spec| spec.activity_mark.clone())
                .unwrap_or_default(),
            separator: spec
                .and_then(|spec| spec.activity_separator.clone())
                .unwrap_or_else(|| " ".into()),
        }
    }
}

/// How a turn ended, once it answered its prompt.
pub(in crate::connection) struct Ended {
    pub steered: bool,
    /// Whether the harness had it before, and answers nothing now.
    pub repeated: bool,
    pub receipts: Vec<String>,
    /// Why it started no turn, if it didn't.
    pub not_started: Option<super::NotStarted>,
    pub along: Option<String>,
    pub own: Option<String>,
    pub for_chat: bool,
    /// Whether it was stopped before it finished.
    pub stopped: bool,
}

/// A message the harness has taken, its answer still streaming. Dropped,
/// its connection closes: the harness keeps the answer nobody took.
pub(in crate::connection) struct Taking {
    /// Why it starts no turn, where that was known as it was taken.
    pub not_started: Option<super::NotStarted>,
    pub streamed: mpsc::Receiver<Streamed>,
    /// Whether its calls stay above its finished answer
    /// ([`Activity::Keep`]).
    pub keep: bool,
    /// How each call's line looks.
    pub look: Look,
    pub ended: oneshot::Receiver<anyhow::Result<Ended>>,
    _connection: Closing,
}

/// Whether a harness took a message, and why it starts no turn, if so.
type Starts = anyhow::Result<Option<super::NotStarted>>;

/// Ends a connection's task when dropped.
struct Closing(tokio::task::AbortHandle);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Asks `text` and `parts` on `thread`, said as `from` with `tools`,
/// once the harness has taken it: refused, and why, when it isn't. `handed`
/// is set right before it goes. A harness that ends before then has none of
/// it, so the next one is asked, for as long as one woken may take.
#[expect(
    clippy::disallowed_methods,
    reason = "retries while the harness starts again"
)]
pub(in crate::connection) async fn asked(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    parts: &[Part],
    sent: crate::connection::endpoint::Sent<'_>,
    handed: Arc<AtomicBool>,
) -> anyhow::Result<Taking> {
    let began = tokio::time::Instant::now();
    loop {
        match asked_once(bridge, thread, text, parts, sent, handed.clone()).await {
            Err(err) if err.is::<NeverHanded>() && began.elapsed() < crate::constants::WAKING => {
                link_format::daemon::debug!("{err:#}: asking again");
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            asked => return asked,
        }
    }
}

/// That the harness ended before a message was sent to it.
#[derive(Debug)]
struct NeverHanded;

impl std::fmt::Display for NeverHanded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the agent's harness ended before the message was sent to it")
    }
}

impl std::error::Error for NeverHanded {}

/// [`asked`], of the harness that answers now.
async fn asked_once(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    parts: &[Part],
    sent: crate::connection::endpoint::Sent<'_>,
    handed: Arc<AtomicBool>,
) -> anyhow::Result<Taking> {
    let blocks = blocks(text, parts)?;
    let mut said = said(sent.from, sent.tools)?;
    said.standing = sent.standing;
    said.occurrence = sent.occurrence.cloned();
    said.parent = sent.parent.map(str::to_string);
    said.delivery = sent.delivery.cloned();
    said.receipts = sent.receipts;
    said.number = sent.number;
    said.made = sent.made.cloned();
    if let Some(model) = sent.model {
        anyhow::ensure!(
            crate::is_model_name(model),
            "{model:?} isn't a model's name"
        );
        said.model = Some(model.into());
    }
    let activity = bridge
        .spec
        .as_ref()
        .and_then(|spec| spec.activity)
        .unwrap_or(Activity::Off);
    let session = SessionId::new(match thread {
        "" => super::DEFAULT_THREAD,
        thread => thread,
    });
    // After the conversations a switch brings, so it goes on in them.
    let delivering = crate::connection::handoff::after_switch(&bridge.agent).await?;
    let socket = super::super::endpoint::upgraded(bridge).await?;
    let (told, streamed) = mpsc::channel(crate::constants::STREAMED_WAITING);
    let (taken, taking) = oneshot::channel::<Starts>();
    let (end, ended) = oneshot::channel();
    let taken = Arc::new(Mutex::new(Some(taken)));
    let tell = taken.clone();
    let unanswered = Arc::new(AtomicBool::new(false));
    let updates = Updates {
        unanswered: unanswered.clone(),
        told,
        taken: taken.clone(),
        shows: activity.shows(),
        whole: 0,
    };
    // Recorded before the harness has a word of it.
    let running = bridge.begins(&session.0, &said, sent.shared)?;
    let prompt = PromptRequest::new(session.clone(), blocks);
    let (busy, stops) = (sent.busy, crate::connection::work::Read::of(bridge, thread));
    let (turn, kept) = (super::super::threads::Turn::current(), bridge.recover);
    let account = Account::of(bridge);
    let has = turn.clone();
    let life = Arc::new(Life::default());
    let connection = tokio::spawn(async move {
        let mut said = said;
        // Until the harness has said the conversation is open.
        let opening = AtomicBool::new(true);
        // Once its harness is given up on, its connection still open.
        let stuck = AtomicBool::new(false);
        let answered = sdk::Client
            .builder()
            .on_receive_notification(
                async move |_taken: Taken, _cx| {
                    if kept {
                        has.kept();
                    }
                    took(&tell);
                    Ok(())
                },
                sdk::on_receive_notification!(),
            )
            .connect_with(
                streaming(socket, Some(updates), life.clone()),
                async |cx: ConnectionTo<sdk::Agent>| {
                    let gone = life.gone(&cx);
                    let answer = async {
                        let opened = async {
                            cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
                                .block_task()
                                .await?;
                            cx.send_request(ResumeSessionRequest::new(session, "/"))
                                .block_task()
                                .await
                        };
                        let opened = opened.await;
                        // Answered, if only to refuse.
                        if !matches!(&opened, Err(err) if sdk::is_incoming_transport_closed(err)) {
                            opening.store(false, Ordering::Release);
                        }
                        opened?;
                        turn.handing()
                            .map_err(|err| sdk::Error::internal_error().data(err.to_string()))?;
                        // Read last, so it's what holds as the message goes.
                        said.stops = stops.news();
                        let meta = said.into_meta(Meta::new());
                        let meta = match busy {
                            Some(busy) => link_agent_state_protocol::steering::asking(busy, meta),
                            None => meta,
                        };
                        unanswered.store(true, Ordering::Release);
                        handed.store(true, Ordering::Release);
                        let answer = cx.send_request(prompt.meta(meta));
                        // On its way: a switch may read what the harness holds.
                        drop(delivering);
                        answer.block_task().await
                    };
                    tokio::select! {
                        biased;
                        answer = answer => answer,
                        gone = gone => {
                            opening.store(false, Ordering::Release);
                            stuck.store(true, Ordering::Release);
                            Err(gone)
                        }
                    }
                },
            )
            .await;
        let ended = answered
            .map_err(|err| {
                if opening.load(Ordering::Acquire) {
                    return anyhow::Error::new(NeverHanded);
                }
                // Handed the message, and never heard to answer it.
                if unanswered.load(Ordering::Acquire) {
                    link_format::daemon::debug!("a harness's answer never came: {err}");
                    return cut_off(stuck.load(Ordering::Acquire));
                }
                refused(err, account)
            })
            .and_then(|answered| {
                let said = Said::of(answered.meta.as_ref())?;
                Ok(Ended {
                    stopped: answered.stop_reason == StopReason::Cancelled
                        && said.not_started.is_none(),
                    steered: said.steered,
                    repeated: said.repeated,
                    along: said.along,
                    own: said.own,
                    for_chat: said.for_chat,
                    receipts: said.result_receipts,
                    not_started: said.not_started,
                })
            });
        // Over once it's answered, with an error too, or was never sent. One
        // that joined another goes on as long as that does, and one nobody
        // heard the end of may still run.
        let steered = matches!(&ended, Ok(ended) if ended.steered);
        if !steered && !unanswered.load(Ordering::Acquire) {
            super::turns::over(running);
        } else {
            // Let go before anyone hears of it, so the next to end there
            // finds that nobody waits for this one.
            drop(running);
        }
        // Ended before it was taken: steered, a command, or refused, which
        // is its asker's to read, as it is.
        let mut ended = Some(ended);
        if let Some(taken) = taken.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // The harness said itself it doesn't take it. One whose
            // connection went may have it all the same.
            if matches!(&ended, Some(Err(_))) && !unanswered.load(Ordering::Acquire) {
                handed.store(false, Ordering::Release);
            }
            let _ = taken.send(match ended.take_if(|ended| ended.is_err()) {
                Some(Err(why)) => Err(why),
                _ => Ok(match &ended {
                    Some(Ok(ended)) => ended.not_started.clone(),
                    _ => None,
                }),
            });
        }
        let Some(ended) = ended else { return };
        let _ = end.send(ended);
    });
    let closing = Closing(connection.abort_handle());
    match taking.await {
        Ok(Ok(not_started)) => Ok(Taking {
            not_started,
            streamed,
            keep: activity == Activity::Keep,
            look: Look::of(bridge.spec.as_ref()),
            ended,
            _connection: closing,
        }),
        Ok(Err(why)) => Err(why),
        Err(_) => anyhow::bail!("the agent's connection ended before it took the message"),
    }
}

/// The answers a crash left, or forgets those `asked` names, as
/// [`super::RECOVER`] answers.
pub(in crate::connection) async fn recover(
    bridge: &Bridge,
    asked: Recover,
) -> anyhow::Result<RecoveredAnswers> {
    let socket = super::super::endpoint::upgraded(bridge).await?;
    sdk::Client
        .builder()
        .connect_with(lines(socket), async |cx: ConnectionTo<sdk::Agent>| {
            cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
                .block_task()
                .await?;
            cx.send_request(asked).block_task().await
        })
        .await
        .map_err(|err| refused(err, Account::of(bridge)))
}

/// Tells `bridge`'s harness what holds in a conversation now, and waits
/// until what was to end there has ended, [`crate::constants::ENDING_WAIT`] at most. The
/// owner's change is written already, so one that fails here is still a
/// stop: each call looks, and so does the harness as it next starts.
pub async fn stopping(bridge: &Bridge, told: super::Stopping) -> anyhow::Result<super::Heard> {
    self::told(bridge, told).await.map(|(heard, _)| heard)
}

/// [`stopping`], and the name the harness gives itself.
pub(in crate::connection) async fn told(
    bridge: &Bridge,
    told: super::Stopping,
) -> anyhow::Result<(super::Heard, Option<String>)> {
    let telling = async {
        let socket = super::super::endpoint::upgraded(bridge).await?;
        sdk::Client
            .builder()
            .connect_with(lines(socket), async |cx: ConnectionTo<sdk::Agent>| {
                let up = cx
                    .send_request(InitializeRequest::new(ProtocolVersion::V1))
                    .block_task()
                    .await?;
                let heard = cx.send_request(told).block_task().await?;
                Ok((heard, up.agent_info.map(|harness| harness.name)))
            })
            .await
            .map_err(|err| refused(err, Account::of(bridge)))
    };
    tokio::time::timeout(
        crate::constants::ENDING_WAIT + crate::constants::ANSWERING,
        telling,
    )
    .await
    .map_err(|_| anyhow::anyhow!("the harness didn't answer in time"))?
}

/// Every conversation the harness has, by its name.
pub(in crate::connection) async fn conversations(bridge: &Bridge) -> anyhow::Result<Vec<String>> {
    let listing = async {
        let socket = super::super::endpoint::upgraded(bridge).await?;
        sdk::Client
            .builder()
            .connect_with(lines(socket), async |cx: ConnectionTo<sdk::Agent>| {
                cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
                    .block_task()
                    .await?;
                let (mut names, mut asked) = (Vec::new(), ListSessionsRequest::new());
                loop {
                    let page = cx.send_request(asked).block_task().await?;
                    let named = page.sessions.iter().map(|one| one.session_id.to_string());
                    names.extend(named);
                    match page.next_cursor {
                        Some(cursor) => asked = ListSessionsRequest::new().cursor(cursor),
                        None => return Ok(names),
                    }
                }
            })
            .await
            .map_err(|err| refused(err, Account::of(bridge)))
    };
    tokio::time::timeout(crate::constants::LISTING, listing)
        .await
        .map_err(|_| anyhow::anyhow!("the harness didn't list its conversations in time"))?
}

/// The agent's state of `kinds`, in ASP's portable forms, exported by
/// its harness over [`link_agent_state_protocol::methods::Export`], a page at a
/// time, with what its ASP says it takes in: refused by a harness that speaks no
/// agent state, and given up on when it doesn't answer in time. Only the
/// conversations `wanted` are kept, so the rest take no memory.
pub async fn exported(
    bridge: &Bridge,
    kinds: Vec<link_agent_state_protocol::Kind>,
    wanted: impl Fn(&SessionId) -> bool,
) -> anyhow::Result<(
    link_agent_state_protocol::AgentState,
    link_agent_state_protocol::State,
)> {
    let socket = super::super::endpoint::upgraded(bridge).await?;
    sdk::Client
        .builder()
        .connect_with(lines(socket), async |cx: ConnectionTo<sdk::Agent>| {
            let up = started(&cx).await?;
            let Some(speaks) = link_agent_state_protocol::AgentState::of(&up.agent_capabilities)
            else {
                return Err(
                    sdk::Error::method_not_found().data("this harness speaks no agent state")
                );
            };
            let mut state: Option<link_agent_state_protocol::State> = None;
            let mut cursor = None;
            loop {
                let asked = link_agent_state_protocol::methods::Export {
                    kinds: kinds.clone(),
                    cursor,
                };
                let mut page = moved(cx.send_request(asked).block_task()).await?;
                if let Some(sessions) = &mut page.state.sessions {
                    sessions.retain(|session| wanted(&session.session_id));
                }
                match &mut state {
                    Some(state) => state.go_on(page.state),
                    None => state = Some(page.state),
                }
                cursor = page.next_cursor;
                if cursor.is_none() {
                    return Ok((speaks, state.unwrap_or_default()));
                }
            }
        })
        .await
        .map_err(|err| refused(err, Account::of(bridge)))
}

/// `state` imported by the agent's harness over
/// [`link_agent_state_protocol::methods::Import`], a part at a time: into
/// `taken`, what it took, what it couldn't and why, and each session's thread
/// by its id in `state`. A session `taken` has already isn't sent, so a try
/// after one that was cut off goes on from there. As each part is answered,
/// `each` is told how many sessions `taken` has, and an error of it ends the
/// import there.
pub async fn imported(
    bridge: &Bridge,
    state: &link_agent_state_protocol::State,
    taken: &mut link_agent_state_protocol::methods::Imported,
    mut each: impl FnMut(usize) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let socket = super::super::endpoint::upgraded(bridge).await?;
    let before: std::collections::HashSet<SessionId> = taken.sessions.keys().cloned().collect();
    sdk::Client
        .builder()
        .connect_with(lines(socket), async |cx: ConnectionTo<sdk::Agent>| {
            started(&cx).await?;
            let sent = |session: &link_agent_state_protocol::forms::Session| {
                before.contains(&session.session_id)
            };
            for part in link_agent_state_protocol::parts::parts(state, sent) {
                taken.go_on(moved(cx.send_request(part).block_task()).await?);
                each(taken.sessions.len())
                    .map_err(|err| sdk::Error::internal_error().data(format!("{err:#}")))?;
            }
            Ok(())
        })
        .await
        .map_err(|err| refused(err, Account::of(bridge)))
}

/// What the harness speaks, on a connection that moves its state.
async fn started(cx: &ConnectionTo<sdk::Agent>) -> Result<InitializeResponse, sdk::Error> {
    let asked = cx.send_request(InitializeRequest::new(ProtocolVersion::V1));
    within(crate::constants::STATE_STARTS, asked.block_task()).await
}

/// The harness's answer to a request that moves its state.
async fn moved<T>(answer: impl Future<Output = Result<T, sdk::Error>>) -> Result<T, sdk::Error> {
    within(crate::constants::STATE_MOVES, answer).await
}

/// `answer`, or that the harness gave none within `most`.
async fn within<T>(
    most: std::time::Duration,
    answer: impl Future<Output = Result<T, sdk::Error>>,
) -> Result<T, sdk::Error> {
    tokio::time::timeout(most, answer)
        .await
        .unwrap_or_else(|_| {
            let why = format!("it didn't answer within {}s", most.as_secs());
            Err(sdk::Error::internal_error().data(why))
        })
}

/// Whether the harness has a message, told whoever waits to know, once.
type Told = Arc<Mutex<Option<oneshot::Sender<Starts>>>>;

/// Says the harness has the message, unless that was said.
fn took(taken: &Told) {
    if let Some(taken) = taken.lock().unwrap_or_else(|e| e.into_inner()).take() {
        // Whoever asked may have gone.
        let _ = taken.send(Ok(None));
    }
}

/// A turn's updates, told as their frames are read: a frame waits until
/// its update has room, so the socket, and the harness writing to it,
/// wait too. The SDK would read on whether or not one was taken.
struct Updates {
    /// Whether its message was sent and has no answer yet.
    unanswered: Arc<AtomicBool>,
    told: mpsc::Sender<Streamed>,
    taken: Told,
    /// Whether its calls show, unless its conversation chose.
    shows: bool,
    /// The bytes of its answer and its calls so far.
    whole: usize,
}

impl Updates {
    /// Tells `frame` when it's an update; whether it was one.
    async fn take(&mut self, frame: &str) -> bool {
        #[derive(serde::Deserialize)]
        struct Update {
            params: SessionNotification,
        }
        // Not an object, or no message of its own: the SDK answers it.
        let named = serde_json::from_str::<Named>(frame);
        if !named.is_ok_and(|named| named.method.as_deref() == Some(UPDATE)) {
            // Its message is the last thing it asks: what answers now
            // answers that.
            if super::turns::answer(frame).is_some() {
                self.unanswered.store(false, Ordering::Release);
            }
            return false;
        }
        let update = match serde_json::from_str::<Update>(frame) {
            Ok(update) => update.params.update,
            Err(err) => {
                link_format::daemon::debug!("an update of the harness's not read: {err}");
                return true;
            }
        };
        let streamed = self.streamed(update);
        let streamed = match self.told.try_send(streamed) {
            Ok(()) => return true,
            Err(mpsc::error::TrySendError::Full(streamed)) => streamed,
            // Nobody reads the answer any more.
            Err(mpsc::error::TrySendError::Closed(_)) => return true,
        };
        // A harness this far into an answer has the message, whether or
        // not it said so: whoever waits to know is who reads these.
        took(&self.taken);
        // Closed: nobody reads the answer any more.
        let _ = self.told.send(streamed).await;
        true
    }

    fn streamed(&mut self, update: SessionUpdate) -> Streamed {
        let streamed = match update {
            SessionUpdate::AgentMessageChunk(chunk) => match chunk.content {
                ContentBlock::Text(text) => Streamed::Piece(text.text),
                _ => Streamed::Moved,
            },
            // As its conversation chose, else as the spec says.
            SessionUpdate::ToolCall(call)
                if Said::of(call.meta.as_ref())
                    .ok()
                    .and_then(|said| said.activity)
                    .unwrap_or(self.shows) =>
            {
                Streamed::Called(Call::of(call.name.as_deref(), &call.title))
            }
            _ => Streamed::Moved,
        };
        self.whole += match &streamed {
            Streamed::Piece(piece) => piece.len(),
            Streamed::Called(call) => call.call.len() + call.detail.as_ref().map_or(0, String::len),
            Streamed::Moved | Streamed::TooLong => 0,
        };
        match self.whole > MAX_WHOLE {
            true => Streamed::TooLong,
            false => streamed,
        }
    }
}

/// ACP's lines over `socket`, a text frame each.
fn lines(socket: Socket) -> impl sdk::ConnectTo<sdk::Client> {
    streaming(socket, None, Arc::default())
}

/// [`lines`], a turn's updates told `updates`, never the SDK, and what the
/// harness is heard to say told `life`. Closed as WebSocket's
/// handshake says ([`Handshaken`]): its close frame sent, then the
/// harness's read before the socket goes.
fn streaming(
    socket: Socket,
    updates: Option<Updates>,
    life: Arc<Life>,
) -> impl sdk::ConnectTo<sdk::Client> {
    let (sink, stream) = socket.split();
    let heard = Arc::new(Heard::default());
    let unread = Arc::new(Unread::default());
    let answered = unread.clone();
    let outgoing = Handshaken {
        sink: sink.sink_map_err(std::io::Error::other),
        sent: false,
        heard: heard.clone(),
        wait: None,
    }
    .with(move |line: String| {
        let message = match Ping::is(&line) {
            true => Message::Ping(Default::default()),
            false => {
                answered.sent(&line);
                Message::Text(line.into())
            }
        };
        async move { Ok::<_, std::io::Error>(message) }
    });
    let incoming = futures_util::stream::unfold(
        (stream, updates, heard, unread, life),
        async |(mut stream, mut updates, heard, unread, life)| {
            loop {
                let frame = stream.next().await?;
                // Until it's taken: its asker may read the answer slowly.
                let _taking = life.heard();
                let line = match frame {
                    Ok(Message::Text(text)) => {
                        if let Some(updates) = &mut updates
                            && updates.take(&text).await
                        {
                            continue;
                        }
                        unread.asked(&text).map(|()| text.to_string())
                    }
                    // The harness's close frame, or the socket failing:
                    // nothing more to wait for.
                    Ok(Message::Close(_)) => {
                        heard.close();
                        continue;
                    }
                    Ok(_) => continue,
                    Err(err) => {
                        heard.close();
                        Err(std::io::Error::other(err))
                    }
                };
                return Some((line, (stream, updates, heard, unread, life)));
            }
        },
    );
    Lines::new(outgoing, incoming)
}

/// The method a line names, if any.
#[derive(serde::Deserialize)]
struct Named<'a> {
    #[serde(borrow, default)]
    method: Option<std::borrow::Cow<'a, str>>,
}

/// The answers a harness is owed and hasn't read: how many each of its
/// lines asked for, and the line's length, oldest first. The SDK keeps
/// each until the socket takes it, however many there are.
#[derive(Default)]
struct Unread(Mutex<std::collections::VecDeque<(usize, usize)>>);

impl Unread {
    fn lines(&self) -> std::sync::MutexGuard<'_, std::collections::VecDeque<(usize, usize)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The harness said `line`: an error once too many answers wait
    /// ([`crate::constants::ACP_UNREAD`]).
    fn asked(&self, line: &str) -> std::io::Result<()> {
        let asks = asks(line);
        if asks == 0 {
            return Ok(());
        }
        let mut lines = self.lines();
        lines.push_back((asks, line.len()));
        let (count, bytes) = lines.iter().fold((0, 0), |(count, bytes), line| {
            (count + line.0, bytes + line.1)
        });
        // One alone, however long, is a line it may send.
        let long = lines.len() > 1 && bytes > crate::constants::ACP_LINE_MAX;
        if count > crate::constants::ACP_UNREAD || long {
            return Err(std::io::Error::other(format!(
                "the harness reads no answer to what it asks ({count} wait), so its connection \
                 was closed"
            )));
        }
        Ok(())
    }

    /// The socket took `line`: an answer, unless it asks or tells something.
    fn sent(&self, line: &str) {
        let tells = match sdk::TransportFrame::parse_json(line) {
            sdk::TransportFrame::Single(message) => {
                !matches!(message, sdk::RawJsonRpcMessage::Response(_))
            }
            _ => false,
        };
        if !tells {
            self.lines().pop_front();
        }
    }
}

/// How many answers the SDK gives `line`: one for each request in it, and
/// for each thing that's neither a message nor shaped as an answer.
fn asks(line: &str) -> usize {
    let answer = |raw: &serde_json::Value| {
        raw.get("method").is_none() && (raw.get("result").is_some() || raw.get("error").is_some())
    };
    let request = |message: &_| matches!(message, sdk::RawJsonRpcMessage::Request(_));
    match sdk::TransportFrame::parse_json(line) {
        sdk::TransportFrame::Single(message) => usize::from(request(&message)),
        sdk::TransportFrame::Malformed { raw, .. } => {
            let answer = serde_json::from_str(&raw).is_ok_and(|raw| answer(&raw));
            usize::from(!answer)
        }
        sdk::TransportFrame::Batch(batch) => batch
            .into_entries()
            .filter(|entry| match entry {
                sdk::TransportBatchEntry::Message(message) => request(message),
                sdk::TransportBatchEntry::Malformed { raw, .. } => !answer(raw),
            })
            .count(),
    }
}

/// What the agent's harness answered instead of an answer, such as its
/// model refusing or failing partway: the agent's outcome, never a fault
/// of Link's, so a caller offers the owner to ask again.
#[derive(Debug)]
pub struct Answered {
    /// Why, for the owner's terminal: in the harness's words, cleaned, or
    /// Link's where its model was refused.
    pub why: String,
    /// The refusal, where that's what it was, with what the harness said
    /// of it.
    pub failed: Option<Box<super::Failed>>,
    /// What its model answered before it was refused, if anything.
    pub answer: Option<String>,
    /// Whether its harness ended, or got stuck, before any answer: it has the message,
    /// may have acted on it, and may still finish, so it's never to be
    /// asked again unseen.
    pub cut: bool,
}

impl std::fmt::Display for Answered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.cut {
            true => write!(f, "the agent was cut off while it answered: {}", self.why),
            false => write!(f, "the agent couldn't answer: {}", self.why),
        }
    }
}

impl std::error::Error for Answered {}

/// What the agent's settings say of its model's account, for its owner to
/// be told in place of anything its harness names.
#[derive(Default)]
struct Account {
    /// Where its owner buys more.
    page: Option<AccountUrl>,
    /// The model its own key is for.
    keyed: Option<Keyed>,
}

impl Account {
    fn of(bridge: &Bridge) -> Self {
        Self {
            page: bridge.account_url.clone(),
            keyed: bridge.keyed.clone(),
        }
    }
}

/// That a harness which was handed a message is `stuck`, or else ended or
/// started again, before it answered.
fn cut_off(stuck: bool) -> anyhow::Error {
    let how = match stuck {
        true => "stopped answering",
        false => "stopped or started again",
    };
    anyhow::Error::new(Answered {
        why: format!(
            "its harness {how}. It has your message, and an answer it finishes shows in this chat"
        ),
        failed: None,
        answer: None,
        cut: true,
    })
}

/// What the harness refused, in its words, or Link's where its model was
/// refused, whose `account` is told.
fn refused(err: sdk::Error, account: Account) -> anyhow::Error {
    if i32::from(err.code) == super::REPEATED {
        return super::Repeated.into();
    }
    if let Some(mut failed) = super::Failed::of(&err) {
        failed.refusal.account_url = account.page;
        failed.refusal.keyed = account.keyed.map(Box::new);
        let now = std::time::SystemTime::now();
        return anyhow::Error::new(Answered {
            why: failed.refusal.terminal("its provider's", now),
            failed: Some(Box::new(failed)),
            answer: None,
            cut: false,
        });
    }
    let why = super::Failed::said(&err);
    // A provider's refusal for credit is said in Link's words, as its chat
    // says it, not the provider's, which name a URL to visit.
    let why = match link_model_contract::chat::credit::relays_no_credit(&why) {
        true => link_model_contract::chat::refusal::owner(
            link_model_contract::chat::Failure::NoCredit,
            &Default::default(),
            "its provider's",
            std::time::SystemTime::now(),
        ),
        false => why,
    };
    anyhow::Error::new(Answered {
        why: link_format::clean(&why),
        failed: None,
        answer: None,
        cut: false,
    })
}

/// A message's blocks: its text, then each part, an image's as an
/// image, a voice note's as audio, a document's as an embedded
/// resource, in base64.
fn blocks(text: &str, parts: &[Part]) -> anyhow::Result<Vec<ContentBlock>> {
    use base64::Engine;
    anyhow::ensure!(
        parts.len() <= crate::PARTS_MAX,
        "a message holds at most {} images and documents",
        crate::PARTS_MAX
    );
    let mut blocks = Vec::with_capacity(parts.len() + 1);
    if !text.is_empty() || parts.is_empty() {
        blocks.push(ContentBlock::Text(TextContent::new(text)));
    }
    for part in parts {
        let data = base64::engine::general_purpose::STANDARD.encode(&part.bytes);
        blocks.push(match part.media.split('/').next() {
            Some("image") => ContentBlock::Image(ImageContent::new(data, part.media.clone())),
            Some("audio") => ContentBlock::Audio(AudioContent::new(data, part.media.clone())),
            _ => {
                let name = part.name.as_deref().unwrap_or("document");
                ContentBlock::Resource(EmbeddedResource::new(
                    EmbeddedResourceResource::BlobResourceContents(
                        BlobResourceContents::new(data, format!("file:///{name}"))
                            .mime_type(part.media.clone()),
                    ),
                ))
            }
        });
    }
    Ok(blocks)
}

/// What Link says beside a message: who it's from, and the tools its
/// conversation narrows to, checked before anything is sent.
fn said(from: Option<Speaker<'_>>, tools: Option<&[String]>) -> anyhow::Result<Said> {
    if let Some(tools) = tools {
        crate::tools_header(tools)?;
    }
    let mut said = Said {
        tools: tools.map(<[String]>::to_vec),
        ..Said::default()
    };
    if let Some(Speaker { from, name, hops }) = from {
        anyhow::ensure!(
            crate::is_from(from),
            "{from:?} isn't who a message may be from"
        );
        said.from = Some(from.into());
        said.hops = hops;
        said.from_name = name
            .filter(|name| crate::is_sender_name(from, name))
            .map(str::to_string);
    }
    Ok(said)
}

#[cfg(test)]
mod tests;
