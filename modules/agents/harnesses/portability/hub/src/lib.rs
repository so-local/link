//! The hub: a harness that speaks ACP over stdio, served to Link's
//! bridges as ACP over a WebSocket at its endpoint's `/acp`
//! ([`link_connection_contract::acp::ACP_PATH`]), as Link Harness serves
//! it. It's a package, never a process of its own: each adapter's relay
//! is built on it, in the adapter's own `serve`.
//!
//! One harness runs behind it, started on the first message and again
//! when it stops. Each of Link's threads is a session the harness made,
//! which thread is which session kept in a file, so a thread goes on
//! where it was after a restart; a thread's turns run one at a time. A
//! prompt is told taken (`_link/taken`) as it's forwarded, and its
//! sender, when it isn't the owner, is written into its text, so a
//! harness that reads no `_meta` still knows who it's answering. Link's
//! tools and memory go with each session, as its `mcpServers`
//! ([`Tools`]), at addresses of its conversation's own ([`calls`]). Agent state is carried over ASP, by the harness or its
//! adapter's [`Store`]. What its owner stops, pauses or deletes is told to
//! it, and ends the turns it should.

mod activity;
mod announced;
mod calls;
mod chats;
mod continuity;
mod crossing;
mod fitting;
mod harness;
mod holding;
mod refused;
mod serving;
mod sessions;
mod state;
mod stops;
#[cfg(test)]
mod tests;
mod tools;

use link_format::{Address, Note, Prose, Report, Sentence, aside, sentence};
use std::path::PathBuf;
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use link_connection_contract::acp::Meta;
use link_harness_contract::harness as contract;
use serde_json::json;

pub use chats::{Asked, Chats};
pub use harness::{Child, Pipes};
pub use state::Store;
pub use tools::Tools;

/// The hub's formats, which each harness serving through it owns.
pub const SAVED: [fn() -> link_files::upgrade::Saved; 3] =
    [sessions::saved, tools::saved, chats::saved];

/// Offline personal capture uses the same archive and source routing as a
/// running hub. Native files remain adapter-owned and unchanged.
pub fn export_personal(
    home: &std::path::Path,
    adapter: &str,
    sessions: PathBuf,
    mut state: link_harness_contract::asp::State,
) -> anyhow::Result<link_harness_contract::asp::State> {
    if let Some(incoming) = state.sessions.take() {
        let archive =
            continuity::Archive::at(home, contract::continuation::Context::archival(adapter)?)?;
        let bindings = sessions::Sessions::at(sessions);
        for session in contract::transcript::once(incoming, &mut state.omissions) {
            state.omissions.extend(archive.take_in(session, &bindings)?);
        }
        let (sessions, missing) = archive.export()?;
        state.sessions = Some(sessions);
        state.omissions.extend(missing);
    }
    Ok(state)
}

/// Starts the harness: its ACP's two ends, and the process to stop when
/// they're dropped.
pub type Start = Box<dyn Fn() -> std::io::Result<Pipes> + Send + Sync>;

/// A [`Start`] running `command` with its stdin and stdout as its ACP,
/// ended with the hub.
pub fn spawning(command: impl Fn() -> std::process::Command + Send + Sync + 'static) -> Start {
    Box::new(move || {
        #[cfg(unix)]
        let (read, write, child, pid) = {
            let mut command = command();
            command
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped());
            // Keep exclusive wait ownership until the complete ACP group
            // is stopped. A native launcher may retain its real client in
            // a child process, even after that launcher has exited.
            let mut child =
                link_secretive::process::OwnedChild::spawn(&mut command).map_err(|err| {
                    std::io::Error::new(err.kind(), format!("starting the harness: {err}"))
                })?;
            let process = child.child();
            let pid = process.id();
            let read = process
                .stdout
                .take()
                .ok_or_else(|| std::io::Error::other("the harness's stdout"))?;
            let write = process
                .stdin
                .take()
                .ok_or_else(|| std::io::Error::other("the harness's stdin"))?;
            (
                Box::new(tokio::process::ChildStdout::from_std(read)?)
                    as Box<dyn tokio::io::AsyncRead + Unpin + Send>,
                Box::new(tokio::process::ChildStdin::from_std(write)?)
                    as Box<dyn tokio::io::AsyncWrite + Unpin + Send>,
                Child(child),
                pid,
            )
        };
        #[cfg(not(unix))]
        let (read, write, child, pid) = {
            let mut child = tokio::process::Command::from(command())
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|err| {
                    std::io::Error::new(err.kind(), format!("starting the harness: {err}"))
                })?;
            let (read, write) = (child.stdout.take(), child.stdin.take());
            let (Some(read), Some(write)) = (read, write) else {
                return Err(std::io::Error::other("the harness's pipes"));
            };
            let pid = child.id().unwrap_or_default();
            (
                Box::new(read) as Box<dyn tokio::io::AsyncRead + Unpin + Send>,
                Box::new(write) as Box<dyn tokio::io::AsyncWrite + Unpin + Send>,
                Child(child),
                pid,
            )
        };
        aside(Note(sentence!(
            "Started the harness as process {}.",
            pid.to_string()
        )));
        Ok(Pipes {
            read,
            write,
            child: Some(child),
        })
    })
}

/// What a hub is made of.
pub struct Config {
    /// Starts the harness's ACP.
    pub start: Start,
    /// Where its sessions work: the agent's files.
    pub cwd: String,
    /// What a connection must carry (`Authorization: Bearer <key>`),
    /// and what it proves it holds; none, it takes any.
    pub key: Option<link_secretive::Secret>,
    /// Its agent's name: a connection naming another
    /// ([`link_connection_contract::AGENT_HEADER`]) is refused. None, it
    /// takes any.
    pub agent: Option<String>,
    /// Where each thread's session is kept.
    pub sessions: PathBuf,
    /// The harness's own store of agent state, for a harness whose ACP
    /// speaks none; none, it carries only what the harness speaks.
    pub state: Option<Arc<dyn Store>>,
    /// Link's tools and memory, given to the harness in each session.
    pub tools: Tools,
}

/// Whether a harness has a session, by its ID.
type Has = Box<dyn Fn(&str) -> bool + Send + Sync>;

pub struct Hub {
    harness: harness::Harness,
    sessions: Arc<sessions::Sessions>,
    key: Option<link_secretive::Secret>,
    agent: Option<String>,
    cwd: String,
    activity: activity::Activity,
    state: Option<Arc<dyn Store>>,
    tools: Tools,
    calls: calls::Calls,
    stops: stops::Stops,
    /// How long turns a stop ends are waited for.
    ending: std::time::Duration,
    continuity: Option<Arc<continuity::Archive>>,
    /// What each session's request carries for the harness alone.
    session_meta: Option<Meta>,
    turns: refused::Turns,
    /// Whether the gateway its harness's client passes messages to runs,
    /// for a harness that has one.
    gateway: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    /// Whether that gateway has ever opened.
    opened: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    /// What its harness says for certain that it has no session `{id}`,
    /// where it isn't ACP's own error.
    gone: Option<&'static str>,
    /// Whether its harness takes commands over ACP, and the most bytes an
    /// image it takes holds, where its ACP doesn't say.
    commands: bool,
    /// The harness's own commands that control it ([`Self::with_controls`]).
    controls: &'static [&'static str],
    /// Whether it answers what follows a reset
    /// ([`Self::with_words_after_a_reset`]).
    words_after_a_reset: bool,
    image_most: Option<usize>,
    /// Whether its harness still has a session by an ID, for a harness that
    /// may say it doesn't when it does.
    has: Option<Has>,
    /// Whether the last look found its client without it.
    orphaned: std::sync::atomic::AtomicBool,
}

impl Hub {
    pub fn new(config: Config) -> Arc<Self> {
        Self::configured(config, false)
    }

    /// Serialize foreground native operations across all saved sessions.
    /// Native children and background work still require runtime confinement.
    pub fn single_session(config: Config) -> Arc<Self> {
        Self::configured(config, true)
    }

    fn configured(config: Config, single_session: bool) -> Arc<Self> {
        // One set of tools for all: a call is told only by which is answered.
        let single_session = single_session || config.tools.shared;
        let hub = Arc::new(Hub {
            harness: harness::Harness::new(config.start, &config.tools.actions),
            sessions: Arc::new(sessions::Sessions::at(config.sessions)),
            key: config.key,
            agent: config.agent,
            cwd: config.cwd,
            activity: activity::Activity::new(single_session),
            state: config.state,
            tools: config.tools,
            calls: calls::Calls::new(),
            stops: stops::Stops::default(),
            ending: link_connection_contract::constants::ENDING_WAIT,
            continuity: None,
            session_meta: None,
            turns: refused::Turns::here(),
            gateway: None,
            opened: None,
            gone: None,
            has: None,
            commands: true,
            controls: &[],
            words_after_a_reset: false,
            image_most: None,
            orphaned: Default::default(),
        });
        hub.shares_tools();
        hub
    }

    /// Personal adapters opt into full portable capture and bounded context
    /// continuation when their native runtime cannot import foreign sessions.
    pub fn with_continuity(self: Arc<Self>, home: &std::path::Path) -> anyhow::Result<Arc<Self>> {
        let mut hub =
            Arc::into_inner(self).expect("continuity is configured before sharing the hub");
        let context = contract::continuation::Context::load(home)?;
        hub.continuity = Some(Arc::new(continuity::Archive::at(home, context)?));
        Ok(Arc::new(hub))
    }

    /// `meta` carried, as its `_meta`, by each request that makes, takes up
    /// or loads a session: how a harness is told what holds for a session
    /// from outside its home.
    pub fn with_session_meta(self: Arc<Self>, meta: Meta) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("set before sharing the hub");
        hub.session_meta = Some(meta);
        Arc::new(hub)
    }

    /// The harness says `words` when it has no session `{id}`, rather than
    /// ACP's "resource not found". A failure that may pass never says them.
    pub fn with_gone(self: Arc<Self>, words: &'static str) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.gone = Some(words);
        Arc::new(hub)
    }

    /// The harness says why a turn ended as its model's answer, in words that
    /// open with `opening`: such words are never shown as an answer, and
    /// the turn fails with them.
    pub fn with_own_words(self: Arc<Self>, opening: &'static str) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.harness = hub.harness.with_own_words(opening);
        Arc::new(hub)
    }

    /// Which of the harness's own commands control it, by their names without
    /// `/`: any other it offers that no action of Link's has asks its model
    /// something, and is kept as a message.
    pub fn with_controls(self: Arc<Self>, controls: &'static [&'static str]) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.controls = controls;
        Arc::new(hub)
    }

    /// The harness answers what's typed after a command that begins its
    /// conversation anew (`/new fix the invoice`) as the new one's first
    /// message, so it's kept as one.
    pub fn with_words_after_a_reset(self: Arc<Self>) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.words_after_a_reset = true;
        Arc::new(hub)
    }

    /// The harness's ACP has no commands, and never says so: one is answered
    /// here at once, rather than read by the model as words.
    pub fn without_commands(self: Arc<Self>) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.commands = false;
        Arc::new(hub)
    }

    /// The harness fails a message whose image holds over `most` bytes, none
    /// at 0, whatever its ACP says: such an image is left out, and that said.
    pub fn with_image_most(self: Arc<Self>, most: usize) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.image_most = Some(most);
        Arc::new(hub)
    }

    /// The harness may say that a session is gone when it only failed to
    /// start: it's believed unless `has` finds the session, by its ID.
    pub fn with_has(
        self: Arc<Self>,
        has: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("the hub is configured before it's shared");
        hub.has = Some(Box::new(has));
        Arc::new(hub)
    }

    /// The harness's ACP is only a client of a gateway that runs without it,
    /// `running` or not. A gateway that stops is started again with its
    /// client. A client unused for as long as the agent's `[run] rest_after`
    /// is ended until the next message, and the gateway runs on.
    ///
    /// Whether it has ever `opened`, asked at each of the endpoint's own
    /// answers and told at once, says when what the harness starts for
    /// itself ends and work may begin: true from when it takes a message, or
    /// goes on with one of its own, whichever is first.
    pub fn with_gateway(
        self: Arc<Self>,
        running: impl Fn() -> bool + Send + Sync + 'static,
        opened: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Arc<Self> {
        let mut hub =
            Arc::into_inner(self).expect("the gateway is configured before sharing the hub");
        hub.gateway = Some(Box::new(running));
        hub.opened = Some(Box::new(opened));
        Arc::new(hub)
    }

    /// End the gateway's client if nothing has used it for `idle`: never in
    /// a message, an export or an import, which can't begin meanwhile.
    fn rest(&self, idle: std::time::Duration) {
        if self.gateway.is_some()
            && let Some(_unused) = self.activity.unused(idle)
        {
            self.harness.rest(idle);
        }
    }

    /// How long the client may go unused before it's ended: never, unless
    /// the agent's specification says.
    fn idle(&self) -> Option<std::time::Duration> {
        self.continuity.as_ref()?.rest_after()
    }

    /// Look now and then after a gateway and its client.
    async fn tends(self: Arc<Self>, look: std::time::Duration) {
        let mut look = tokio::time::interval(look);
        // The first is at once, before the harness has had its start.
        look.tick().await;
        loop {
            look.tick().await;
            self.clone().tend(self.idle()).await;
        }
    }

    /// End a client unused for `idle`, if it ever is, and start again a
    /// gateway that stopped by itself: its own schedules run with no
    /// message, and nothing else would notice.
    async fn tend(self: Arc<Self>, idle: Option<std::time::Duration>) {
        use std::sync::atomic::Ordering;
        let hub = self.clone();
        // Ending the client waits for its processes.
        let looked = tokio::task::spawn_blocking(move || {
            // A message under way when it stopped may still answer: until the
            // next look, and no longer, since nothing else would end it.
            let again = hub.orphaned.load(Ordering::SeqCst);
            hub.orphaned.store(!hub.end_orphan(again), Ordering::SeqCst);
            if let Some(idle) = idle {
                hub.rest(idle);
            }
        })
        .await;
        link_format::Reported::reported(looked, "look after the gateway's client");
        // The hub keeps why a start failed, says it once, and waits longer
        // each time.
        self.healthy().await;
    }

    /// End the client of a gateway that's gone, so that the next start starts
    /// both: while a message is under way in it, only if `anyway`. Whether
    /// what's left can take a message.
    fn end_orphan(&self, anyway: bool) -> bool {
        let gone = self.harness.running().is_some()
            && self.gateway.as_ref().is_some_and(|running| !running());
        if !gone {
            return true;
        }
        let unused = self.activity.unused(std::time::Duration::ZERO);
        if unused.is_none() && !anyway {
            return false;
        }
        self.harness.end_orphan();
        true
    }

    /// Look at the gateway before a message goes to its client, which would
    /// take the message and lose it. The caller has no operation under way.
    #[expect(
        clippy::disallowed_methods,
        reason = "a message under way when the gateway stopped is given a moment to end"
    )]
    async fn before_a_message(self: &Arc<Self>) {
        if self.gateway.is_none() {
            return;
        }
        for anyway in [false, true] {
            let hub = self.clone();
            // It connects, and ending the client waits for its processes.
            let looked = tokio::task::spawn_blocking(move || hub.end_orphan(anyway)).await;
            match looked {
                Ok(false) => tokio::time::sleep(harness::REST.again()).await,
                looked => {
                    link_format::Reported::reported(looked, "look at the gateway");
                    return;
                }
            }
        }
    }

    /// Less time for the harness to start and answer (tests).
    #[cfg(test)]
    fn with_calls(self: Arc<Self>, calls: std::time::Duration) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("not shared yet");
        hub.harness = hub.harness.with_calls(calls);
        Arc::new(hub)
    }

    /// Less time for turns a stop ends (tests).
    #[cfg(test)]
    fn with_ending(self: Arc<Self>, ending: std::time::Duration) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("not shared yet");
        hub.ending = ending;
        Arc::new(hub)
    }

    /// Its agent's models at `url`, asked why a turn failed (tests).
    #[cfg(test)]
    fn with_models(self: Arc<Self>, url: String) -> Arc<Self> {
        let mut hub = Arc::into_inner(self).expect("not shared yet");
        hub.turns = refused::Turns::at(Some(url));
        Arc::new(hub)
    }

    /// Whether the harness runs and answers, waiting a little for one
    /// starting. While its client rests, its gateway answers for it, and a
    /// client without its gateway answers nothing.
    pub async fn healthy(&self) -> bool {
        let running = || self.gateway.as_ref().is_none_or(|running| running());
        self.sessions.check().is_ok()
            && (self.harness.resting() && running()
                || self.harness.up_within(harness::HEALTH_WAIT).await.is_ok() && running())
    }

    /// Its endpoint: `/health`, the key's proof, its turns and `/acp`.
    pub fn router(self: Arc<Self>) -> Router {
        Router::new()
            .route("/health", get(health))
            .route(contract::PROOF_PATH, get(prove))
            .route(contract::TURNS_PATH, get(turns))
            .route(link_connection_contract::acp::ACP_PATH, get(acp))
            .route(
                calls::PATH,
                post(calls::pass)
                    .delete(calls::pass)
                    .layer(DefaultBodyLimit::max(calls::MESSAGE_MAX))
                    .layer(axum::middleware::map_response(calls::ended)),
            )
            .fallback(nothing)
            .with_state(self)
    }

    /// Serves its endpoint on `127.0.0.1:port` until the process is
    /// stopped (`SIGINT`, `SIGTERM`, `SIGHUP`), each answer sent at once
    /// (`TCP_NODELAY`), as the contract asks. Stopped, it stops the
    /// harness with it, which a signal's default end would leave running.
    pub fn serve(self: Arc<Self>, port: u16) -> anyhow::Result<()> {
        use tokio::signal::unix::{SignalKind, signal};
        let runtime = tokio::runtime::Runtime::new()?;
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
                .await
                .map_err(|err| anyhow::anyhow!("listening on 127.0.0.1:{port}: {err}"))?;
            self.calls.at(port);
            aside(Note(sentence!(
                "The harness answers on {}.",
                Address::new(format!("127.0.0.1:{port}"))
            )));
            let (mut interrupt, mut term, mut hangup) = (
                signal(SignalKind::interrupt())?,
                signal(SignalKind::terminate())?,
                signal(SignalKind::hangup())?,
            );
            let stop = async move {
                tokio::select! {
                    _ = interrupt.recv() => {}
                    _ = term.recv() => {}
                    _ = hangup.recv() => {}
                }
            };
            self.serve_on(listener, harness::REST.look(), stop).await
        })?;
        runtime.shutdown_timeout(std::time::Duration::from_secs(2));
        Ok(())
    }

    /// Serves its endpoint on `listener` until `stop`, looking after a
    /// gateway every `look`.
    async fn serve_on(
        self: Arc<Self>,
        listener: tokio::net::TcpListener,
        look: std::time::Duration,
        stop: impl Future<Output = ()>,
    ) -> anyhow::Result<()> {
        use std::future::IntoFuture;
        let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
            let _ = tcp.set_nodelay(true);
        });
        // A task of its own: a look may wait for a whole start.
        let mut looks = tokio::task::JoinSet::new();
        if self.gateway.is_some() {
            looks.spawn(self.clone().tends(look));
        }
        // Returning drops every task, and with them the harness.
        tokio::select! {
            served = axum::serve(listener, self.clone().router()).into_future() => served?,
            Some(ended) = looks.join_next() => ended?,
            () = stop => aside(Note(sentence!("Stopping the harness."))),
        }
        if let Some(archive) = &self.continuity {
            archive.settle_all();
        }
        Ok(())
    }

    /// Whether `headers` carry its key: never where it has none.
    fn keyed(&self, headers: &HeaderMap) -> bool {
        let Some(key) = &self.key else {
            return false;
        };
        let sent = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or_default();
        // `Secret`'s own comparison, in constant time.
        link_secretive::Secret::from(sent.to_string()) == *key
    }

    /// Refused, and why, when `headers` name an agent that isn't its own.
    fn its_agent(&self, headers: &HeaderMap) -> Result<(), (StatusCode, &'static str)> {
        let (Some(own), Some(named)) = (
            &self.agent,
            headers.get(link_connection_contract::AGENT_HEADER),
        ) else {
            return Ok(());
        };
        match named.to_str() {
            Ok(named) if named == own => Ok(()),
            Ok(_) => Err((StatusCode::NOT_FOUND, "no such agent here")),
            Err(_) => Err((StatusCode::BAD_REQUEST, "that Link-Agent isn't a name")),
        }
    }
}

/// Proves to Link's connection that this is the agent's endpoint, before it
/// sends the key: the challenge signed with the key
/// ([`contract::endpoint_proof`]), never the key itself.
async fn prove(State(hub): State<Arc<Hub>>, headers: HeaderMap) -> Response {
    let challenge = headers
        .get(contract::CHALLENGE_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|c| contract::is_challenge(c));
    let Some(challenge) = challenge else {
        return refuse(StatusCode::BAD_REQUEST, "no challenge");
    };
    let Some(key) = &hub.key else {
        return refuse(StatusCode::NOT_FOUND, "no key to prove");
    };
    let proof = contract::endpoint_proof(key, challenge);
    ([(contract::PROOF_HEADER, proof)], "").into_response()
}

/// What a path it has nothing at is answered, as a bridge asks whether it
/// listens: that the gateway behind it hasn't opened, while that's so.
async fn nothing(State(hub): State<Arc<Hub>>) -> Response {
    let mut answer = StatusCode::NOT_FOUND.into_response();
    if hub.opened.as_ref().is_some_and(|opened| !opened()) {
        answer.headers_mut().insert(
            contract::STARTING_HEADER,
            header::HeaderValue::from_static("1"),
        );
    }
    answer
}

/// How many turns are open, for the bridge, which stops an idle agent: one
/// goes on when its caller leaves.
async fn turns(State(hub): State<Arc<Hub>>) -> Response {
    let open = hub.activity.open().to_string();
    ([(contract::TURNS_HEADER, open)], "").into_response()
}

async fn health(State(hub): State<Arc<Hub>>) -> Response {
    match hub.healthy().await {
        true => "ok".into_response(),
        false => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "the harness isn't answering",
        ),
    }
}

/// An ACP connection, opened with the agent's headers and its key.
async fn acp(
    State(hub): State<Arc<Hub>>,
    headers: HeaderMap,
    upgrade: axum::extract::ws::WebSocketUpgrade,
) -> Response {
    if let Err((status, why)) = hub.its_agent(&headers) {
        return refuse(status, why);
    }
    // With no key set, it serves nothing, as Link Harness does: an
    // endpoint any program of the machine could open.
    if hub.key.is_none() {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, "no key is set");
    }
    if !hub.keyed(&headers) {
        return refuse(StatusCode::UNAUTHORIZED, "wrong or missing key");
    }
    upgrade
        .max_message_size(link_connection_contract::constants::ACP_MESSAGE_MOST)
        .max_frame_size(link_connection_contract::constants::ACP_MESSAGE_MOST)
        .on_upgrade(move |socket| serving::serve(hub, socket))
}

fn refuse(status: StatusCode, why: &str) -> Response {
    (status, Json(json!({"error": {"message": why}}))).into_response()
}

/// Says a fact about the run, `err`'s words as its why: the hub holds no
/// `Out`.
pub(crate) fn warned(headline: Sentence, err: &dyn std::fmt::Display) {
    aside(Report::warning(headline).why(Prose::from(Sentence::adopt(&err.to_string()))));
}

#[cfg(test)]
link_test_kit::program!(system);
