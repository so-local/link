//! The tools route on the bridge: a sandbox's tools and their sessions,
//! and each call, asked about as its tool's rules say, passed on.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, ensure};
use link_sandbox_client::grants::Authority;
use link_sandbox_route::Hangup;
use link_sandbox_route::Verdict;
use link_sandbox_route::Verdicts;
use link_sandbox_route::io::left;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};

use super::handing::Unsent;
use super::left::Left;
use super::metadata::Admission;
use super::reply::{answer, refuse, refuse_call};
use super::room::{self, Part, Room};
use super::session::{Answered, InputGone, Session, Started};
use super::standing;
use super::word::{Word, installed_folder, opens_a_sandbox};
use super::{MAX_MESSAGE, START_TIMEOUT, Tool};
use crate::bridges::reach::Reach;

mod body;
mod ending;
mod head;
mod kept;
mod starts;
mod telling;
use body::read_body;
use head::parse;
use kept::to_end;
use telling::told;

/// The notifications a client sends a server, the only messages without
/// an id passed on.
const NOTIFICATIONS: &[&str] = &[
    "notifications/initialized",
    "notifications/cancelled",
    "notifications/progress",
    "notifications/roots/list_changed",
];

/// Why a call its caller cancelled first isn't made.
const CANCELLED: &str = "its caller cancelled it";
/// How long a request's body may take to arrive.
const BODY_TIMEOUT: Duration = Duration::from_secs(60);

/// A sandbox's tools, on the bridge: the ones it may call, where their
/// definitions are, your desktop session where it asks you, and its
/// sessions.
pub struct Tools {
    /// Its name on its wire, which its pauses are by.
    pub sandbox: String,
    /// The name its questions are asked by ([`link_sandbox_route::asks_as`]).
    pub asks_as: String,
    /// Whose its calls are, by the ID they're proved as on the bridge.
    pub caller: Option<String>,
    /// Its caller's start ([`link_interactions::turns::name_of_start`]).
    pub start: Option<String>,
    pub dir: PathBuf,
    pub runtime: PathBuf,
    /// Where Link's modules are installed, whose word on their own tools
    /// is Link's.
    pub programs: PathBuf,
    pub named: Vec<String>,
    /// The ID each had as the sandbox started, by its name.
    pub ids: std::collections::BTreeMap<String, String>,
    pub desktop: Vec<(String, String)>,
    /// Whom its questions are asked for, and how long each waits.
    pub asking: Option<link_sandbox_client::routes::Asking>,
    /// The keyring its calls are proved against.
    pub keys: link_sandbox_binding::Keyring,
    /// The calls its owner refused, each for the turn it was made in.
    pub(super) refused: Mutex<std::collections::HashSet<(u64, String)>>,
    /// Who makes its calls: the model, unless the owner's own command
    /// line started it ([`super::By`]).
    pub by: super::By,
    /// The owner's network its tools' servers leave through, as the
    /// sandbox's start decided it.
    pub network: link_sandbox_contract::owner_network::OwnerNetwork,
    /// The memory its calls may hold: its caller's part of the bridge's.
    pub room: Part,
    sessions: Mutex<Vec<(String, Arc<Session>)>>,
    /// The providers its namespaces share, while one is served.
    providers: Mutex<std::sync::Weak<super::namespace::Providers>>,
    /// The calls whose callers left, its bridge's.
    pub(in crate::bridges) left: Arc<Left>,
    /// Its servers that start, each in its turn.
    starts: starts::Starts,
}

impl Tools {
    pub fn new(sandbox: &str, dir: PathBuf, named: Vec<String>) -> Self {
        Self {
            sandbox: sandbox.into(),
            asks_as: sandbox.into(),
            caller: None,
            start: None,
            dir,
            runtime: link_files::layout::Root::Runtime.path(),
            programs: installed_folder(),
            named,
            ids: Default::default(),
            desktop: Vec::new(),
            asking: None,
            keys: link_sandbox_binding::Keyring::here(),
            refused: Mutex::default(),
            network: link_sandbox_contract::owner_network::OwnerNetwork::here(),
            by: super::By::Model,
            room: Arc::<Room>::default().part(sandbox),
            sessions: Default::default(),
            providers: Default::default(),
            left: Default::default(),
            starts: starts::Starts::new(crate::settings::get().tool_starts),
        }
    }

    /// The providers its namespaces share: those of one served now, else
    /// none open yet.
    pub(super) fn providers(&self) -> Arc<super::namespace::Providers> {
        let mut held = self.providers.lock().unwrap_or_else(|e| e.into_inner());
        held.upgrade().unwrap_or_else(|| {
            let providers = Arc::default();
            *held = Arc::downgrade(&providers);
            providers
        })
    }

    fn session(&self, id: &str, tool: &str) -> Option<Arc<Session>> {
        self.sweep();
        let sessions = self.sessions.lock().ok()?;
        let session = sessions
            .iter()
            .find(|(i, s)| i == id && s.tool == tool && !s.ended())
            .map(|(_, s)| s.clone())?;
        session.touch();
        Some(session)
    }

    fn keep(&self, session: Arc<Session>) -> anyhow::Result<String> {
        let id = link_files::random_token()?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| anyhow::anyhow!("sessions' lock"))?;
        let kept: Vec<(&str, std::time::Instant)> = sessions
            .iter()
            .map(|(_, s)| (s.tool.as_str(), s.last_used()))
            .collect();
        if let Some(index) = to_end(&kept, &session.tool, crate::settings::get().tool_sessions) {
            sessions.remove(index);
        }
        sessions.push((id.clone(), session));
        Ok(id)
    }
}

/// One connection on the verb (the head already read, and `rest` of what
/// came after it): one request, answered, then closed. `call` is logged
/// with the tool, and a tool call's name. The caller has `authority` as it
/// comes; `reach` says it again before a call that waited is made.
pub async fn serve<S>(
    mut client: S,
    head: &[u8],
    rest: Vec<u8>,
    tools: &Tools,
    authority: &Authority,
    reach: &Reach,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Hangup + Unpin,
{
    // Said before its answer, as the log keeps it: the tool, and a tool
    // call's name.
    let mut call = Verdict::default();
    let call = &mut call;
    let head = match parse(head) {
        Ok(head) => head,
        Err(why) => return refuse(&mut client, call, "400 Bad Request", &why).await,
    };
    call.to = head.tool.clone();
    if !authority.tool(&head.tool, &tools.named) {
        return refuse(
            &mut client,
            call,
            "403 Forbidden",
            &format!("{} isn't a tool this sandbox is granted now", head.tool),
        )
        .await;
    }
    let tool = match super::given(&tools.dir, &head.tool, tools.ids.get(&head.tool)) {
        Ok(tool) => tool,
        Err(err) => {
            tools.end_tool(&head.tool);
            return refuse(&mut client, call, "403 Forbidden", &format!("{err:#}")).await;
        }
    };
    match head.method.as_str() {
        "POST" => {}
        "DELETE" => {
            let ended = head.session.as_deref().is_some_and(|id| tools.end(id));
            let status = if ended { "200 OK" } else { "404 Not Found" };
            return answer(&mut client, call, status, None, None).await;
        }
        // No stream from the server: its requests and notifications stay
        // outside.
        _ => return answer(&mut client, call, "405 Method Not Allowed", None, None).await,
    }
    // Its room taken whole before any of it is read, and once more before
    // it's parsed: as it comes, parsed, and as it's sent on.
    let mut held = match tools.room.take(head.length) {
        Ok(held) => held,
        Err(full) => return refuse(&mut client, call, full.status(), &full.to_string()).await,
    };
    let body =
        match tokio::time::timeout(BODY_TIMEOUT, read_body(&mut client, rest, head.length)).await {
            Ok(Ok(body)) => body,
            _ => {
                return refuse(
                    &mut client,
                    call,
                    "400 Bad Request",
                    "the request's body didn't arrive whole",
                )
                .await;
            }
        };
    if let Err(full) = held.more(room::parsed(&body) + body.len()) {
        return refuse(&mut client, call, full.status(), &full.to_string()).await;
    }
    let mut message = match serde_json::from_slice::<Value>(&body) {
        Ok(message @ Value::Object(_)) => message,
        other => {
            let why = match other {
                Ok(_) => "one JSON-RPC message per request, not a batch",
                Err(_) => "a body that isn't JSON",
            };
            return refuse(&mut client, call, "400 Bad Request", why).await;
        }
    };
    drop(body);
    let method = message
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let is_request = message.get("id").is_some() && !method.is_empty();

    if method == "initialize" && is_request {
        // A session of its own, and the client's capabilities kept from
        // the server: nothing asks the sandbox for its folders or a model.
        let mut message = message;
        if let Some(params) = message.get_mut("params").and_then(Value::as_object_mut) {
            params.insert("capabilities".into(), json!({}));
        }
        // A client that leaves while its server waits its turn or starts
        // (it gave up) gets none: the server is stopped, and never takes
        // the place of a session in use.
        let started = tokio::select! {
            started = start(tools, &tool, &message) => started,
            () = left(&mut client) => bail!("the client left before tool {} started", tool.name),
        };
        let (session, result) = match started {
            Ok(started) => started,
            Err((status, why)) => return refuse(&mut client, call, status, &why).await,
        };
        let id = tools.keep(session)?;
        if let Err(err) = answer(&mut client, call, "200 OK", Some(&result), Some(&id)).await {
            // Nobody heard of it.
            tools.end(&id);
            return Err(err);
        }
        return Ok(());
    }
    let Some(id) = head.session.as_deref() else {
        return refuse(
            &mut client,
            call,
            "400 Bad Request",
            "no Mcp-Session-Id: initialize first",
        )
        .await;
    };
    let Some(session) = tools.session(id, &tool.name) else {
        // MCP's word for a session that's gone: the client starts another.
        return answer(&mut client, call, "404 Not Found", None, None).await;
    };
    let _using = session.in_flight();
    if session.started != Started::of(&tool) {
        // Changed since it started: gone too, and the next one runs as
        // the tool is now.
        tools.end(id);
        return answer(&mut client, call, "404 Not Found", None, None).await;
    }
    if !is_request {
        // Only MCP's own notifications are passed on: a server that
        // dispatches on the method alone would run a `tools/call` sent
        // without an id, and nobody would be asked.
        if message.get("id").is_some() || !NOTIFICATIONS.contains(&method.as_str()) {
            return refuse(
                &mut client,
                call,
                "400 Bad Request",
                "only a request with an id, or one of MCP's notifications",
            )
            .await;
        }
        if let Err(err) = told(&session, message, &mut client).await {
            return gone_session(tools, &session, &mut client, call, err).await;
        }
        return answer(&mut client, call, "202 Accepted", None, None).await;
    }
    // What hands the sandbox something of the server's, each asked as a
    // call: a tool's call, by its name, and reading a resource or getting
    // a prompt, by the method, which `--allow` names alike.
    let asked = match method.as_str() {
        "tools/call" => Some(
            message
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        "resources/read" | "prompts/get" => Some(method.clone()),
        "ping" | "tools/list" | "resources/list" | "resources/templates/list" | "prompts/list" => {
            None
        }
        _ => {
            return refuse(
                &mut client,
                call,
                "403 Forbidden",
                "unsupported MCP request method",
            )
            .await;
        }
    };
    // Until its server has it, its caller's cancel ends it here.
    let arrived = session.calls.arrived(&mut message);
    let whose = match standing::hold(tools, &tool, &mut message) {
        Ok(whose) => whose,
        Err(err) => {
            let why = err.context("whose call it is couldn't be told");
            return refuse_call(&mut client, call, &arrived.theirs, why).await;
        }
    };
    let mut approval = None;
    if let Some(name) = &asked {
        call.to = format!(
            "{}/{}",
            tool.name,
            name.chars().take(128).collect::<String>()
        );
        if !authority.call(&tool.name, name) {
            let why = anyhow::anyhow!(
                "{name} isn't a call of tool {} this sandbox is granted now",
                tool.name
            );
            return refuse_call(&mut client, call, &arrived.theirs, why).await;
        }
        // A client that leaves or cancels its call while it asks takes the
        // question with it: checked first, so a yes that comes as it does
        // runs nothing.
        let (gone, cancelled) = (AtomicBool::new(false), AtomicBool::new(false));
        let unwanted = async {
            let how = tokio::select! {
                () = left(&mut client) => &gone,
                () = arrived.is_cancelled() => &cancelled,
            };
            how.store(true, Ordering::Relaxed);
        };
        let gated = gate(tools, &tool, &session, name, &mut message, unwanted, &whose).await;
        ensure!(
            !gone.load(Ordering::Relaxed),
            "the client left while tool {} asked its owner",
            tool.name
        );
        match gated {
            Ok(reviewed) => approval = reviewed,
            Err(why) => {
                let why = match cancelled.into_inner() {
                    true => anyhow::anyhow!("{}'s {name} wasn't called: {CANCELLED}", tool.name),
                    false => why,
                };
                return refuse_call(&mut client, call, &arrived.theirs, why).await;
            }
        }
    }
    let what = format!("tool {}", tool.name);
    let still = || {
        reach.still(&what, |now| {
            now.tool(&tool.name, &tools.named)
                && asked
                    .as_deref()
                    .is_none_or(|name| now.call(&tool.name, name))
        })
    };
    let admission = Admission {
        tools,
        tool: &tool,
        started: &session.started,
        asked: asked.as_deref(),
        others: whose.asks,
        message: &message,
        reviewed: approval,
        granted: Box::new(move || Box::pin(still())),
        since: reach.since(),
    };
    // A client that leaves or cancels before its call is made takes it
    // along: checked first, so nothing is made for one that's gone.
    let handed = tokio::select! {
        biased;
        () = left(&mut client) => {
            bail!("the client left before its call to tool {} was made", tool.name)
        }
        () = arrived.is_cancelled() => {
            Err(Unsent::Refused(anyhow::anyhow!("{} wasn't called: {CANCELLED}", tool.name)))
        }
        handed = session.hand(&message, Some(admission)) => handed,
    };
    // A first page of its tools replaces what the server said before; a next
    // page (its cursor) adds to it.
    let fresh = message["params"]["cursor"].is_null();
    let result = match handed {
        Ok(handed) => {
            // Its server has it whole: nothing of it is held while that works.
            drop((message, held));
            // Until it's answered, or its client leaves: a call that never
            // answers holds the connection only as long as the client waits.
            // One answered as its client leaves was answered.
            tokio::select! {
                biased;
                result = session.answered(handed) => result,
                () = left(&mut client) => {
                    session.cancel(&arrived.own, "client disconnected").await;
                    bail!("the client left before tool {} answered", tool.name);
                }
            }
        }
        Err(Unsent::Refused(err)) => {
            return refuse_call(&mut client, call, &arrived.theirs, err).await;
        }
        Err(Unsent::Failed(err)) => Err(err),
    };
    let result = match result {
        Ok(result) => result.of(arrived.theirs.clone()),
        Err(err) => {
            if err.is::<InputGone>() {
                return gone_session(tools, &session, &mut client, call, err).await;
            }
            // The server ended: the client hears why, and starts again.
            tools.end_tool_session(&session);
            let failed = json!({"jsonrpc": "2.0", "id": arrived.theirs, "error": {
                "code": -32603,
                "message": format!("Link's sandbox: {err:#}")
            }});
            answer(&mut client, call, "200 OK", Some(&failed), None).await?;
            return Err(err);
        }
    };
    if method == "tools/list" {
        session.keep_hints(&result, fresh);
    }
    answer(&mut client, call, "200 OK", Some(&result), None).await
}

/// A call whose session's server took nothing (its input is gone, though
/// its end isn't seen yet): the session is forgotten and the call
/// answered 404, MCP's word for a session that's gone, so the client
/// starts another and sends its call there once. A failure that isn't
/// that is `err`, returned.
async fn gone_session<S: AsyncWrite + Verdicts + Unpin>(
    tools: &Tools,
    session: &Arc<Session>,
    client: &mut S,
    call: &Verdict,
    err: anyhow::Error,
) -> anyhow::Result<()> {
    if !err.is::<InputGone>() {
        return Err(err);
    }
    link_format::daemon::warn!("{err:#}: a new session is started for its next call");
    tools.end_tool_session(session);
    answer(client, call, "404 Not Found", None, None).await
}

/// A session of `tool`, one of `tools`, started for their sandbox, and
/// its answer to `initialize` (`message`); or the status and why not.
pub(super) async fn start(
    tools: &Tools,
    tool: &Tool,
    message: &Value,
) -> Result<(Arc<Session>, Answered), (&'static str, String)> {
    // A few of a sandbox's servers start at once, each within its time: a
    // sandbox can't have hundreds start, outside, with your logins. The
    // rest of its own wait their turn; another sandbox's don't.
    let started = tools.starts.run(started(tools, tool, message)).await;
    started.unwrap_or_else(|| {
        Err((
            "429 Too Many Requests",
            "tools are starting already: try again in a moment".into(),
        ))
    })
}

/// [`start`], once it's its turn.
async fn started(
    tools: &Tools,
    tool: &Tool,
    message: &Value,
) -> Result<(Arc<Session>, Answered), (&'static str, String)> {
    // Held before its server starts, so a stop never misses one starting.
    let serving = serving(tools).map_err(|err| ("502 Bad Gateway", format!("{err:#}")))?;
    let session = match (tool.shared, super::namespace::of(tool)) {
        (true, _) => {
            // A run's tools are the next run's too, for `shared_idle`.
            let run = link_sandbox_client::grants::RUN_PREFIX;
            let caller = tools.caller.as_deref().filter(|id| !id.starts_with(run));
            Session::connect(&tools.runtime, &tools.dir, tool, &tools.network, caller).await
        }
        (false, Some(file)) => Session::inside(tool, file, tools),
        (false, None) => crate::bridges::asks::installation(&tools.dir).and_then(|installation| {
            // The sandbox whose session it is, whose its calls are, and
            // the installation folder whose modules say what they reach.
            let sandbox = [(super::CALLER, tools.sandbox.as_ref())];
            // A sandbox its definition opens is the owner's own word, not
            // one that caller typed: told the folder alone.
            let opens = opens_a_sandbox(&tool.argv);
            let caller = tools.caller.iter().flat_map(|id| {
                let id = (!opens).then_some((super::CALLER_ID, id.as_ref()));
                let folder = (link_files::INSTALLATION_DIR_VAR, installation.as_os_str());
                id.into_iter().chain([folder])
            });
            let told: Vec<_> = sandbox.into_iter().chain(caller).collect();
            Session::start(tool, &told, &tools.network)
        }),
    };
    let session = session.map_err(|err| ("502 Bad Gateway", format!("{err:#}")))?;
    if let Some(serving) = serving {
        session.serves(serving);
    }
    session.takes(Word::of(&tool.argv, &tools.programs));
    session.serves_client(message);
    session.answers_in(&tools.room);
    match tokio::time::timeout(START_TIMEOUT, session.request(message)).await {
        Ok(Ok(result)) => {
            session.keep_describes(&result);
            Ok((session, result))
        }
        _ => Err((
            "502 Bad Gateway",
            format!("tool {} didn't start", tool.name),
        )),
    }
}

/// The lock of the agent these tools serve, shared by each of its servers
/// ([`link_files::layout::Runtime::ToolServers`]); none for a run, which
/// no stop waits for.
fn serving(tools: &Tools) -> anyhow::Result<Option<std::fs::File>> {
    let run = link_sandbox_client::grants::RUN_PREFIX;
    let Some(caller) = tools.caller.as_deref().filter(|id| !id.starts_with(run)) else {
        return Ok(None);
    };
    let locks = link_files::layout::Runtime::ToolServers.at(&tools.runtime);
    link_files::create_private_dir(&locks)?;
    link_files::share_lock_of(&locks.join(caller)).map(Some)
}

pub(super) use super::gating::gate;
pub use super::gating::question;

/// One connection refused because what its sandbox may reach couldn't
/// be learned (`why`, the keeper's own words, which name the step that
/// helps): the tool named and that reason alone, never a step guessed for
/// another cause, so the agent's log says what happened rather than that
/// the tool isn't granted.
pub async fn unanswered<S>(mut client: S, head: &[u8], why: &str) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Unpin,
{
    let mut call = Verdict::default();
    let tool = parse(head).map(|head| head.tool).unwrap_or_default();
    call.to = tool.clone();
    let said = format!(
        "{tool} wasn't checked: Link couldn't learn what this sandbox may reach, so it reaches \
         nothing: {why}."
    );
    refuse(&mut client, &mut call, "403 Forbidden", &said).await
}

#[cfg(test)]
pub(super) mod tests;
