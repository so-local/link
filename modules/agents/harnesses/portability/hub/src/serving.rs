//! One bridge's connection, served as an ACP agent: a session is a
//! thread, its id the thread's name (`telegram:42`), as Link Harness
//! names them; the harness's own session behind it is the hub's to keep.
//! `session/new` and `resume` name a thread, `load` replays it if the
//! harness can, `list` lists them; `session/prompt` is forwarded to the
//! thread's session, told taken as it goes, its updates relayed back
//! under the thread's name; `session/cancel` ends it. ASP's agent state
//! is the [`crate::state`]'s.

use link_format::{Note, Sentence, aside, sentence};
use std::sync::Arc;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::schema::v1::{
    CancelNotification, ContentBlock, ContentChunk, ErrorCode, InitializeRequest,
    InitializeResponse, ListSessionsRequest, ListSessionsResponse, LoadSessionRequest,
    LoadSessionResponse, NewSessionRequest, NewSessionResponse, PromptRequest, PromptResponse,
    ResumeSessionRequest, ResumeSessionResponse, SessionCapabilities, SessionId, SessionInfo,
    SessionListCapabilities, SessionNotification, SessionResumeCapabilities, SessionUpdate,
    StopReason, TextContent,
};
use agent_client_protocol::{self as sdk, ConnectionTo, Lines};
use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use link_connection_contract::acp::{REPEATED, Repeated, Said, Stopping, Taken};
use link_harness_contract::asp::methods::{Describe, Export, Import};
use link_harness_contract::asp::{Advertised, AgentState, parts};
use link_harness_contract::harness::continuation::Prepared;
use link_harness_contract::harness::{quoted, sender_line};

use crate::Hub;
use crate::continuity::{CHECK, Cut, FROM_LINK};
use crate::harness::{Route, To, Up};
use crate::sessions::Owed;
use crate::stops::{cancelled, not_started, work};

/// Serves ACP over `socket` until either side closes it.
pub(crate) async fn serve(hub: Arc<Hub>, socket: WebSocket) {
    let (sink, stream) = socket.split();
    let outgoing = sink
        .sink_map_err(std::io::Error::other)
        .with(|line: String| async move { Ok::<_, std::io::Error>(Message::Text(line.into())) });
    let incoming = stream.filter_map(|frame| async move {
        match frame {
            Ok(Message::Text(text)) => Some(Ok(text.to_string())),
            Ok(_) => None,
            Err(err) => Some(Err(std::io::Error::other(err))),
        }
    });
    let ended = hub.clone();
    let served = sdk::Agent
        .builder()
        .name("link-hub")
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |_asked: InitializeRequest, responder, _cx| {
                    hub.before_a_message().await;
                    let up = hub.up().await?;
                    let advertised = hub.advertised(&up);
                    let mut answer = initialized(&up, advertised);
                    if hub.continuity.is_some() {
                        answer.agent_capabilities.load_session = true;
                    }
                    responder.respond(answer)
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |asked: NewSessionRequest, responder, _cx| {
                    let said = Said::of(asked.meta.as_ref()).map_err(invalid)?;
                    let thread = match said.thread {
                        Some(thread) => thread,
                        None => fresh().map_err(internal)?,
                    };
                    thread_of(&SessionId::new(thread.clone()))?;
                    let hub = hub.clone();
                    tokio::spawn(async move {
                        let opened = hub
                            .open(&thread)
                            .await
                            .map(|()| NewSessionResponse::new(SessionId::new(thread)));
                        link_format::Reported::reported(
                            responder.respond_with_result(opened.map_err(internal)),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |asked: ResumeSessionRequest, responder, _cx| {
                    let thread = hub.named(thread_of(&asked.session_id)?)?;
                    let hub = hub.clone();
                    tokio::spawn(async move {
                        let opened = hub
                            .open(&thread)
                            .await
                            .map(|()| ResumeSessionResponse::new());
                        link_format::Reported::reported(
                            responder.respond_with_result(opened.map_err(internal)),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |asked: LoadSessionRequest, responder, cx| {
                    let thread = hub.named(thread_of(&asked.session_id)?)?;
                    let hub = hub.clone();
                    tokio::spawn(async move {
                        let loaded = hub.load(&thread, asked.session_id, cx).await;
                        link_format::Reported::reported(
                            responder.respond_with_result(loaded.map_err(internal)),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |_asked: ListSessionsRequest, responder, _cx| {
                    let mut threads = hub.sessions.threads().map_err(internal)?;
                    if let Some(archive) = &hub.continuity {
                        threads.extend(archive.threads());
                        threads.sort();
                        threads.dedup();
                    }
                    let sessions = threads
                        .into_iter()
                        .map(|thread| SessionInfo::new(SessionId::new(thread), hub.cwd.clone()))
                        .collect();
                    responder.respond(ListSessionsResponse::new(sessions))
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |mut asked: PromptRequest, responder, cx| {
                    let thread = hub.named(thread_of(&asked.session_id)?)?;
                    let said = Said::of(asked.meta.as_ref()).map_err(invalid)?;
                    // First, so another's file is quoted as their words are.
                    let left = crate::fitting::texts(&mut asked.prompt);
                    let prompt = told(asked, &said);
                    // Its own task, never the connection's: a bridge gone
                    // ends the connection, and the turn runs on.
                    let hub = hub.clone();
                    tokio::spawn(async move {
                        let answered = hub.prompt(&thread, prompt, left, cx).await;
                        link_format::Reported::reported(
                            responder.respond_with_result(answered.map_err(|err| {
                                match err.downcast::<sdk::Error>() {
                                    Ok(err) => err,
                                    Err(err) => internal(err),
                                }
                            })),
                            "answer the client's request",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |asked: Stopping, responder, _cx| {
                    thread_of(&SessionId::new(asked.thread.clone()))?;
                    let hub = hub.clone();
                    // Its own task: the connection goes on while it waits.
                    tokio::spawn(async move {
                        let heard = hub.stopping(asked.thread, asked.news).await;
                        link_format::Reported::reported(
                            responder.respond(heard),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                async move |_asked: Describe, responder, _cx| {
                    let hub = hub.clone();
                    tokio::spawn(async move {
                        let described = hub.describe().await;
                        link_format::Reported::reported(
                            responder.respond_with_result(described.map_err(internal)),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                // Goes with the connection, so the harness goes on.
                let held = Arc::new(tokio::sync::Mutex::new(None));
                async move |asked: Export, responder, _cx| {
                    let (hub, held) = (hub.clone(), held.clone());
                    tokio::spawn(async move {
                        let exported = hub.export(asked, &mut *held.lock().await).await;
                        link_format::Reported::reported(
                            responder.respond_with_result(exported.map_err(internal)),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_request(
            {
                let hub = hub.clone();
                let mut arriving = parts::Arriving::default();
                async move |asked: Import, responder, _cx| {
                    let hub = hub.clone();
                    let state = arriving.take(asked);
                    tokio::spawn(async move {
                        let imported = hub.import(state).await;
                        link_format::Reported::reported(
                            responder.respond_with_result(imported.map_err(internal)),
                            "answer a peer that's gone",
                        );
                    });
                    Ok(())
                }
            },
            sdk::on_receive_request!(),
        )
        .on_receive_notification(
            {
                let hub = hub.clone();
                async move |cancelled: CancelNotification, _cx| {
                    let thread = hub.named(thread_of(&cancelled.session_id)?)?;
                    hub.cancel(&thread);
                    Ok(())
                }
            },
            sdk::on_receive_notification!(),
        )
        .connect_to(Lines::new(outgoing, incoming))
        .await;
    if let Err(err) = served {
        crate::warned(sentence!("An ACP connection ended."), &err);
    }
    if let Some(archive) = &ended.continuity {
        archive.let_go();
    }
}

impl Hub {
    /// The stored name of the thread `asked` names, which may be the chat
    /// ID a carried conversation is listed by.
    fn named(&self, asked: String) -> sdk::Result<String> {
        if !link_connection_contract::is_chat(&asked) {
            return Ok(asked);
        }
        let mut stored = self.sessions.threads().map_err(internal)?;
        if let Some(archive) = &self.continuity {
            stored.extend(archive.threads());
        }
        Ok(crate::chats::stored(&stored, asked))
    }

    pub(crate) async fn up(&self) -> sdk::Result<Arc<Up>> {
        // Refuse damaged routing before a runtime can do startup recovery.
        self.sessions.check().map_err(internal)?;
        self.harness
            // A start ends by itself, however it ends.
            .up_within(std::time::Duration::MAX)
            .await
            .map_err(internal)
    }

    /// Where `thread` stands with `up`: the session it had is taken up again,
    /// at tool addresses of its own for the message `said` came with, where
    /// those it was given aren't that message's.
    async fn bound(&self, up: &Up, thread: &str, said: Option<&Said>) -> anyhow::Result<Bound> {
        let Some(id) = self.sessions.of(thread)? else {
            return Ok(Bound::Never);
        };
        let caps = &up.initialized.agent_capabilities;
        if up.opened(&id) {
            // One that made no call left nothing running.
            let had = up.given(&id).filter(|_| up.has_called(&id));
            let moves = |had: &String| said.is_some_and(|said| self.moves(thread, had, said));
            if had.filter(moves).is_none() {
                return Ok(Bound::Open(id));
            }
            // One that can't be freed goes on at the addresses it has.
            match up.close(&id).await {
                Ok(true) => {}
                Ok(false) => return Ok(Bound::Open(id)),
                Err(err) => anyhow::bail!(
                    "couldn't free thread {thread}'s session {id} of what it runs for \
                     someone else, or since before a stop: {err}"
                ),
            }
        }
        let session = SessionId::new(id.clone());
        let (servers, word) = self.servers(caps, thread)?;
        let taken_up = if caps.session_capabilities.resume.is_some() {
            let asked = ResumeSessionRequest::new(session, self.cwd.clone())
                .mcp_servers(servers)
                .meta(self.session_meta.clone());
            up.cx.send_request(asked).block_task().await.map(drop)
        } else if caps.load_session {
            // Its replay goes nowhere: no route is set for it yet.
            let asked = LoadSessionRequest::new(session, self.cwd.clone())
                .mcp_servers(servers)
                .meta(self.session_meta.clone());
            up.cx.send_request(asked).block_task().await.map(drop)
        } else {
            Err(sdk::Error::method_not_found())
        };
        match taken_up {
            Ok(()) => {
                up.open(&id, word);
                Ok(Bound::Open(id))
            }
            Err(err) if self.is_gone(&id, &err) => Ok(Bound::Gone(id)),
            Err(err) => Err(anyhow::anyhow!(
                "couldn't resume thread {thread}'s saved session {id}; its binding is preserved: {err}"
            )),
        }
    }

    /// Whether the harness says for certain that it has no session `id`. Any
    /// other failure to take one up may pass, and its binding stays.
    fn is_gone(&self, id: &str, err: &sdk::Error) -> bool {
        let says = |words: &str| {
            let words = words.replace("{id}", id);
            let data = err.data.as_ref().map(ToString::to_string);
            err.message.contains(&words) || data.is_some_and(|data| data.contains(&words))
        };
        let said = err.code == ErrorCode::ResourceNotFound || self.gone.is_some_and(says);
        said && !self.has.as_ref().is_some_and(|has| has(id))
    }

    /// A new session for `thread`, kept as its own in place of `gone`, which
    /// stays noted.
    async fn begin(&self, up: &Up, thread: &str, gone: Option<&str>) -> anyhow::Result<String> {
        // Named for its thread, for a harness that reads Link's `_meta`.
        let named = Said {
            thread: Some(thread.to_string()),
            ..Said::default()
        };
        let caps = &up.initialized.agent_capabilities;
        if let Some(unserved) = self.tools.unserved(caps) {
            aside(Note(Sentence::adopt(&unserved)));
        }
        let (servers, word) = self.servers(caps, thread)?;
        let asked = NewSessionRequest::new(self.cwd.clone())
            .mcp_servers(servers)
            .meta(named.into_meta(self.session_meta.clone().unwrap_or_default()));
        let made = up.cx.send_request(asked).block_task().await?;
        let id = made.session_id.0.to_string();
        self.sessions.begin(thread, &id, gone)?;
        up.open(&id, word);
        Ok(id)
    }

    /// A successful open acknowledges a persisted native binding, even
    /// when the owner has not sent the first prompt yet. A session that's
    /// gone is begun again by the next message, which says so.
    async fn open(self: &Arc<Self>, thread: &str) -> anyhow::Result<()> {
        // Open already: a turn under way never holds up another client of
        // its conversation, one come to stop it among them.
        if let (Some(up), Some(id)) = (self.harness.running(), self.sessions.of(thread)?)
            && up.opened(&id)
        {
            return Ok(());
        }
        self.before_a_message().await;
        let _operation = self.activity.enter(thread).await;
        let up = self.up().await?;
        if let Bound::Never = self.bound(&up, thread, None).await? {
            self.begin(&up, thread, None).await?;
        }
        Ok(())
    }

    /// One turn of `thread`, after any before it: `prompt` forwarded to
    /// its session, told taken as it goes, its updates sent to `to`.
    async fn prompt(
        self: &Arc<Self>,
        thread: &str,
        mut prompt: PromptRequest,
        mut left: Vec<String>,
        to: ConnectionTo<sdk::Client>,
    ) -> anyhow::Result<PromptResponse> {
        let said = Said::of(prompt.meta.as_ref())?;
        self.brought(thread, &said);
        if said.from.is_none() && asks_to_stop(&prompt.prompt) {
            return self.stop(thread, prompt.session_id, &to).await;
        }
        let (mut operation, stop) = self.activity.turn(thread, work(&said));
        let named = prompt.session_id.clone();
        // A turn stopped before the harness has it never reaches it.
        let ended = || match self.stops.holds(thread, &said) {
            Some(why) => Ok(not_started(why)),
            None => {
                taken(&to, &named);
                Ok(PromptResponse::new(StopReason::Cancelled))
            }
        };
        let admitted = async {
            self.before_a_message().await;
            operation.admitted().await;
        };
        if stop.unless(admitted).await.is_none() {
            return ended();
        }
        // What held it as it arrived may not now, and the other way round.
        if let Some(why) = self.stops.holds(thread, &said) {
            return Ok(not_started(why));
        }
        if said.from.is_none()
            && let [ContentBlock::Text(text)] = prompt.prompt.as_slice()
            && let Some((path, arguments)) =
                link_agent_contract::namespace::client::parsed(&self.tools.actions, &text.text)
        {
            anyhow::ensure!(
                self.tools.actions.actions.contains(&path),
                "action is outside the grant"
            );
            taken(&to, &named);
            let answer = link_agent_contract::namespace::client::command(
                &self.tools.actions,
                &path,
                &arguments,
                link_agent_contract::namespace::client::Told {
                    thread,
                    number: said.number.0,
                },
            )
            .await?;
            told_client(&to, &named, serde_json::to_string(&answer)?);
            return Ok(PromptResponse::new(StopReason::EndTurn));
        }
        if !self.commands
            && let [ContentBlock::Text(text)] = prompt.prompt.as_slice()
            && crate::crossing::Names::link().recognizes(&text.text)
        {
            taken(&to, &named);
            let typed = text.text.split_whitespace().next().unwrap_or_default();
            let none = format!("This harness takes no commands here, so {typed} did nothing.");
            told_client(&to, &named, none);
            return Ok(PromptResponse::new(StopReason::EndTurn));
        }
        if let Some(delivery) = &said.delivery
            && self.sessions.took(delivery)?
        {
            return Err(sdk::Error::new(REPEATED, Repeated.to_string()).into());
        }
        let Some(up) = stop.unless(self.up()).await else {
            return ended();
        };
        let up = up?;
        let caps = &up.initialized.agent_capabilities;
        left.extend(crate::fitting::taken(
            &mut prompt.prompt,
            caps,
            self.image_most,
        ));
        if !left.is_empty() {
            let told = format!("{FROM_LINK}{}", &crate::fitting::told(&left)[1..]);
            (prompt.prompt).push(ContentBlock::Text(TextContent::new(told)));
        }
        let within = |err| anyhow::anyhow!("taking up thread {thread}'s session: {err:#}");
        let bound = self.bound(&up, thread, Some(&said)).await.map_err(within)?;
        let gone = matches!(bound, Bound::Gone(_));
        let owed = self.sessions.owed(thread, gone)?;
        let session = match bound {
            Bound::Open(id) => id,
            Bound::Never => self.begin(&up, thread, None).await.map_err(within)?,
            Bound::Gone(old) => {
                aside(Note(sentence!(
                    "The harness no longer has session {}. A new one takes its place.",
                    link_format::Foreign::new(&old)
                )));
                self.begin(&up, thread, Some(&old)).await.map_err(within)?
            }
        };
        up.route(
            &session,
            Route {
                to: match &self.continuity {
                    Some(archive) => To::Archived(to.clone(), archive.clone(), thread.into()),
                    None => To::Bridge(to.clone()),
                },
                session: named.clone(),
            },
        );
        let names = crate::crossing::Names::link();
        let mut offered = up.offered(&session);
        let mut clears = false;
        if let [ContentBlock::Text(text)] = prompt.prompt.as_slice()
            && names.recognizes(&text.text)
        {
            // ACP may publish the list after session/new has answered.
            // Wait for this session's list, never another session's.
            let listed = up.commands(&session, self.harness.calls);
            let Some(listed) = stop.unless(listed).await else {
                return ended();
            };
            offered = listed?;
            clears = names.clears(&text.text);
            names.cross(&mut prompt, &offered);
        }
        // A command is only one by itself: what the harness is owed, and what
        // it's to be told, wait for the next message. One that asks its model
        // something is kept as the message it is.
        let alone = match prompt.prompt.as_slice() {
            [ContentBlock::Text(text)] if crate::crossing::offers(&offered, &text.text) => {
                Some(names.controls(&text.text, self.controls))
            }
            _ => None,
        };
        let (alone, command) = (alone.is_some(), alone == Some(true));
        let prepared = match &self.continuity {
            Some(archive) => {
                // An image isn't text, which is what history is measured by.
                let texts = prompt.prompt.iter().map(|block| match block {
                    ContentBlock::Text(text) => text.text.len(),
                    _ => 0,
                });
                let bytes = texts.sum();
                let (archive, thread) = (archive.clone(), thread.to_string());
                // It may read the whole of a long conversation.
                tokio::task::spawn_blocking(move || archive.prepare(&thread, bytes, owed)).await??
            }
            None => None,
        };
        clears &= command;
        let waits = alone && prepared.is_some();
        let unheard = !command
            && waits
            && (prepared.as_ref())
                .is_some_and(|given| !given.selected.is_empty() || given.unsaid > 0);
        let prepared = prepared.filter(|_| !alone);
        if stop.asked() {
            return ended();
        }
        let mut cut = None;
        if let Some(archive) = &self.continuity {
            cut = archive.cut_off(thread);
            // Cleared, by the name every harness's history has for it.
            let named = clears.then(|| crate::crossing::cleared(&prompt, self.words_after_a_reset));
            archive.admit(thread, named.as_ref().unwrap_or(&prompt), alone)?;
        }
        if let (false, Some(told)) = (alone, cut.as_ref().map(cut_off)) {
            prompt
                .prompt
                .insert(0, ContentBlock::Text(TextContent::new(told)));
        }
        if let Some(prepared) = &prepared {
            prompt.prompt.insert(
                0,
                ContentBlock::Text(TextContent::new(prepared.text.clone())),
            );
            aside(Note(Sentence::adopt(&format!(
                "Continuing from portable history: {} updates supplied, {} omitted from context; the complete archive is retained.",
                prepared.selected.len(),
                prepared.omitted.len()
            ))));
        }
        // Stopped as it was kept: the harness has none of it, nor of the
        // history before it.
        if stop.asked() {
            if let Some(archive) = &self.continuity {
                archive.finish(thread)?;
                archive.ended(thread)?;
            }
            return ended();
        }
        if self.tools.shared && crate::calls::of_another(&said) {
            self.sessions.answers_others()?;
        }
        up.turning(&session, self.turns.asks());
        prompt.session_id = SessionId::new(session.clone());
        if let Some(delivery) = &said.delivery {
            self.sessions.handing(delivery)?;
        }
        taken(&to, &named);
        if !left.is_empty() {
            let told = format!("{}\n\n", crate::fitting::told(&left));
            told_client(&to, &named, told);
        }
        if unheard {
            told_client(&to, &named, WITHOUT_HISTORY);
        }
        if let Some(Owed {
            lost: true,
            told: false,
        }) = owed
            && !alone
        {
            told_client(&to, &named, begun_again(prepared.as_ref()));
            self.sessions.told(thread)?;
        } else if let Some(left) = prepared.as_ref().and_then(left_out) {
            told_client(&to, &named, left);
        }
        if let (Some(archive), Some(more)) =
            (&self.continuity, prepared.as_ref().and_then(remembers_more))
            && !archive.told_of_more(thread)?
        {
            told_client(&to, &named, more);
        }
        let _answering = self.answering(up.given(&session), thread, &said);
        let turn = self.turns.begin();
        let asked = up.cx.send_request(prompt);
        // Stopped as it went: its cancel may have gone before it did.
        let at_once = stop.asked();
        if at_once {
            cancelled(&up, session.clone());
        }
        let answered = asked.block_task().await;
        let answered = match up.own(&session) {
            Some(own) => crate::refused::in_its_own_words(answered, own, stop.asked()),
            None => answered,
        };
        let mut held = up.held(&session);
        let holds = held.is_some();
        let answered = self.turns.ended(turn, answered, &mut held).await;
        up.said(&session, holds && held.is_none());
        let ran = answered
            .as_ref()
            .is_ok_and(|answer| command && !at_once && answer.stop_reason != StopReason::Cancelled);
        // Cleared, it's owed nothing.
        if owed.is_some() && (!waits || ran && clears) && answered.is_ok() && !at_once {
            self.sessions.supplied(thread)?;
        }
        // A gateway may go on with a message whose client ended, its calls
        // not said yet.
        let begun = up.called(&session);
        let unsure = begun || up.closed() && self.gateway.is_some();
        if let Some(delivery) = &said.delivery
            && answered.is_err()
            && !unsure
        {
            self.sessions.untaken(delivery)?;
        }
        if let Some(archive) = &self.continuity {
            archive.finish(thread)?;
            if command {
                archive.commanded(thread, ran, clears)?;
            }
            if answered.is_ok() || !up.closed() {
                archive.ended(thread)?;
            }
        }
        let answer = match answered {
            // What its SDK says then is about a connection nobody sees.
            Err(_) if up.closed() => anyhow::bail!(match (begun, unsure) {
                (true, _) => {
                    "the harness stopped in the middle of this message, after it had begun to use \
                     a tool. Whether that was done is unknown: check before you ask for it again"
                }
                (false, true) => {
                    "the harness stopped before it answered this message. Whether anything was \
                     done for it is unknown: check before you ask for it again"
                }
                (false, false) => {
                    "the harness stopped before it answered this message, and Link saw it use no \
                     tool: send the message again"
                }
            }),
            answered => answered?,
        };
        // Stopped at once, the harness may have kept none of it.
        if at_once {
            return Ok(answer);
        }
        if let (Some(archive), Some(prepared)) = (&self.continuity, prepared) {
            archive.supplied(thread, prepared)?;
        }
        Ok(answer)
    }

    /// `thread`'s history replayed to `to`, as the harness keeps it.
    async fn load(
        &self,
        thread: &str,
        named: SessionId,
        to: ConnectionTo<sdk::Client>,
    ) -> anyhow::Result<LoadSessionResponse> {
        let _operation = self.activity.enter(thread).await;
        let kept = match self.continuity.clone() {
            Some(archive) => {
                let thread = thread.to_string();
                tokio::task::spawn_blocking(move || archive.session(&thread)).await??
            }
            None => None,
        };
        if let Some(session) = kept {
            for update in session.updates {
                to.send_notification(agent_client_protocol::schema::v1::SessionNotification::new(
                    named.clone(),
                    update,
                ))?;
            }
            return Ok(LoadSessionResponse::new());
        }
        let up = self.up().await?;
        let Some(id) = self.sessions.of(thread)? else {
            return Ok(LoadSessionResponse::new());
        };
        if !up.initialized.agent_capabilities.load_session {
            return Ok(LoadSessionResponse::new());
        }
        let to = To::Bridge(to);
        let _routing = up.replay_route(&id, Route { to, session: named });
        let caps = &up.initialized.agent_capabilities;
        let (servers, word) = match up.given(&id) {
            Some(word) => self.servers_at(caps, thread, Some(word)),
            None => self.servers(caps, thread)?,
        };
        let asked = LoadSessionRequest::new(SessionId::new(id.clone()), self.cwd.clone())
            .mcp_servers(servers)
            .meta(self.session_meta.clone());
        match up.cx.send_request(asked).block_task().await {
            Ok(loaded) => {
                up.open(&id, word);
                Ok(loaded)
            }
            // The next message begins it again, and says so.
            Err(err) if self.is_gone(&id, &err) => Ok(LoadSessionResponse::new()),
            Err(err) => Err(err.into()),
        }
    }
}

/// Where a thread stands with its harness.
enum Bound {
    /// Its session is open.
    Open(String),
    /// It never had one.
    Never,
    /// The harness has no session by the id it once gave.
    Gone(String),
}

/// What a person reads before the answer to a command that asks the agent
/// something, where the history given with a message still waits: put
/// before a command it would keep the harness from knowing it as one, and
/// after it, it would be read as the command's own words.
const WITHOUT_HISTORY: &str = "Your agent answers this command without what was said before in \
                               this conversation, which it's given with your next message.\n\n";

/// What a person reads before the answer when the harness lost its copy of
/// the conversation, and was `given` what Link kept of it.
fn begun_again(given: Option<&Prepared>) -> String {
    let goes_on = match given.map(Prepared::without) {
        Some(None) => "it goes on from what Link kept".to_string(),
        Some(Some(without)) => format!("it goes on from what Link kept, {without}"),
        None => "it starts again here, without what was said before".to_string(),
    };
    format!("The harness lost its copy of this conversation, so {goes_on}.\n\n")
}

/// What a person reads before the answer when the conversation was too long
/// to be `given` whole to a harness that hadn't all of it.
fn left_out(given: &Prepared) -> Option<String> {
    let without = given.without()?;
    Some(format!(
        "This conversation is too long to give the agent whole, so it goes on {without}. \
         Link keeps them.\n\n"
    ))
}

/// What a person reads once when the agent remembers more than fits in what
/// it was `given`.
fn remembers_more(given: &Prepared) -> Option<String> {
    let notes = match given.unremembered {
        0 => return None,
        1 => "one of its notes is".to_string(),
        n => format!("{n} of its notes are"),
    };
    Some(format!(
        "Your agent remembers more than it can be given at once: {notes} left out or cut. \
         See them whole with: lnk agent notepad show\n\n"
    ))
}

/// The most calls a message names as cut off, and how much of each.
const CUT_MOST: usize = 3;
const CUT_CHARS: usize = 80;

/// What the harness is told when the turn before this one was `cut` off: its
/// own history may not say.
fn cut_off(cut: &Cut) -> String {
    let what = match cut {
        Cut::Unanswered => "a message before this one got no answer. Whether anything was done \
                            for it is"
            .into(),
        Cut::During(calls) => {
            let named: Vec<_> = (calls.iter().take(CUT_MOST))
                .map(|call| {
                    let call: String = link_format::clean(call).chars().take(CUT_CHARS).collect();
                    format!("{call:?}")
                })
                .collect();
            format!(
                "a turn before this one was cut off during {}. Whether that was done is",
                named.join(", ")
            )
        }
    };
    format!("{FROM_LINK}{what} unknown. {CHECK}\n\n")
}

/// Tells the client its prompt was taken.
pub(crate) fn taken(to: &ConnectionTo<sdk::Client>, session: &SessionId) {
    link_format::Reported::reported(
        to.send_notification(Taken {
            session_id: session.clone(),
        }),
        "tell the client the prompt was taken",
    );
}

/// Shows the client `text`, the hub's own answer.
pub(crate) fn told_client(
    to: &ConnectionTo<sdk::Client>,
    session: &SessionId,
    text: impl Into<String>,
) {
    let chunk = ContentChunk::new(ContentBlock::Text(TextContent::new(text)));
    link_format::Reported::reported(
        to.send_notification(SessionNotification::new(
            session.clone(),
            SessionUpdate::AgentMessageChunk(chunk),
        )),
        "show the client the answer",
    );
}

/// What it answers `initialize` with: ACP's first version, and the
/// harness's own capabilities, with sessions resumed and listed by
/// thread, as the hub does whatever the harness can, and the agent state
/// it carries.
fn initialized(up: &Up, state: Option<AgentState>) -> InitializeResponse {
    let mut capabilities = up.initialized.agent_capabilities.clone();
    if let Some(state) = state {
        let mut asp = Advertised::of(&capabilities);
        asp.agent_state = Some(state);
        capabilities = asp.on(capabilities);
    }
    capabilities.session_capabilities = SessionCapabilities::new()
        .list(SessionListCapabilities::new())
        .resume(SessionResumeCapabilities::new());
    let mut answer = InitializeResponse::new(ProtocolVersion::V1).agent_capabilities(capabilities);
    answer.agent_info = up.initialized.agent_info.clone();
    answer
}

/// The command that stops an answer.
const STOP: &str = "chat:stop";

/// Whether `prompt` is the command that stops an answer, by any of its
/// names (`/chat:stop`, `/stop`).
fn asks_to_stop(prompt: &[ContentBlock]) -> bool {
    let [ContentBlock::Text(text)] = prompt else {
        return false;
    };
    crate::crossing::Names::link().typed(&text.text) == Some(STOP)
}

/// `asked`, its sender written into its text when it isn't the owner: a
/// line of its own saying who ([`sender_line`]), each line of theirs in
/// every block quoted, so none reads as the owner's.
pub(crate) fn told(mut asked: PromptRequest, said: &Said) -> PromptRequest {
    let Some(header) = sender_line(said) else {
        return asked;
    };
    let mut told = false;
    for block in &mut asked.prompt {
        if let ContentBlock::Text(text) = block {
            text.text = match std::mem::replace(&mut told, true) {
                false => format!("{header}\n{}", quoted(&text.text)),
                true => quoted(&text.text),
            };
        }
    }
    if !told {
        asked
            .prompt
            .insert(0, ContentBlock::Text(TextContent::new(header)));
    }
    asked
}

/// A session's thread, by its id: refused when it isn't a thread's name.
pub(crate) fn thread_of(session: &SessionId) -> sdk::Result<String> {
    let thread = &*session.0;
    let named = !thread.is_empty() && thread.len() <= 128 && link_format::clean(thread) == thread;
    match named {
        true => Ok(thread.to_string()),
        false => Err(invalid("that session isn't a thread's name")),
    }
}

/// A new conversation's thread, for a session nobody named.
pub(crate) fn fresh() -> anyhow::Result<String> {
    Ok(format!(
        "{}:{}",
        link_connection_contract::ACP,
        link_id::candidate()?
    ))
}

fn invalid(why: impl std::fmt::Display) -> sdk::Error {
    sdk::Error::invalid_params().data(format!("{why:#}"))
}

fn internal(why: impl std::fmt::Display) -> sdk::Error {
    sdk::Error::internal_error().data(format!("{why:#}"))
}
