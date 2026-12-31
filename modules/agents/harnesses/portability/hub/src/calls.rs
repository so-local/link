//! A conversation's own tool addresses, on the hub's endpoint: the
//! harness is given these in place of the tools' (`mcpServers`), so a call
//! says which conversation made it by where it came. The hub passes each
//! on to the tool with what Link said of the message being answered in its
//! `_meta` (the conversation, and how far its sender is let in), in place of
//! anything the harness wrote there. A harness that takes one set of tools
//! for all its conversations ([`crate::Tools::shared`]) has one address of
//! each, the agent's, whose calls are of the conversation being answered.
//!
//! An address is only of whom it was given for. What a turn left running
//! goes on at the address it had, so a message of someone else's, with
//! other tools, or after a stop, has its conversation's session closed and
//! taken up again at a new address, once that session made a call. No address
//! is given twice.
//!
//! A shared address can't tell turns apart. Once anyone but the owner was
//! answered there, a call is the running turn's only when that turn announced
//! it ([`crate::announced`]). The same holds in each conversation of a harness
//! that leaves work running ([`crate::Tools::leaving_work`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use agent_client_protocol::schema::v1::{AgentCapabilities, McpServer};
use anyhow::Context;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use link_connection_contract::access::{
    NUMBER_META, OWNERS_META, STANDING_META, Standing, THREAD_META, standing_from,
};
use link_connection_contract::acp::Said;
use link_harness_contract::harness::tool_limits::PATIENCE;
use link_interactions::stops::Number;
use link_secretive::Secret;
use serde_json::{Map, Value, json};

/// Where a conversation's tools answer: its own secret word, then the
/// tool's name.
pub(crate) const PATH: &str = "/tools/{conversation}/{tool}";

/// What starts each word of a call's `_meta` that's Link's to say.
const LINKS: &str = "link.local/";
/// Whom it's made for, and the tools they may use.
const FROM: &str = "link.local/from";
const TOOLS: &str = "link.local/tools";

/// The headers of MCP's that go each way.
const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");

/// The requests that do something for the conversation, each told whose.
const TOLD: [&str; 3] = ["tools/call", "resources/read", "prompts/get"];

/// The most addresses kept that nothing is answered at.
pub(crate) const KEPT: usize = 1000;

/// The most one message to a tool, or its answer, holds.
pub(crate) const MESSAGE_MAX: usize = 48 << 20;

pub(crate) struct Calls {
    /// The port it's served on: none before it's served, when nothing
    /// answers there.
    port: OnceLock<u16>,
    client: link_fetch::Client,
    /// Each conversation given addresses, by its secret word: every one
    /// being answered, and the [`KEPT`] last used.
    conversations: Mutex<HashMap<String, Conversation>>,
    /// Whether it ever let a conversation go, and who it answered there.
    forgot: AtomicBool,
}

/// Whom a call is made for, and what it may do.
#[derive(Clone, PartialEq)]
struct Rights {
    standing: Standing,
    /// Who, as the message said: a schedule's or a subagent's isn't the
    /// owner's own, whose standing it has.
    from: Option<String>,
    tools: Option<Vec<String>>,
}

impl Rights {
    fn of(said: &Said) -> Self {
        let of = standing_from(said.from.as_deref());
        let standing = said.standing.map_or(of, |most| of.at_most(most));
        Self {
            standing,
            from: said.from.clone(),
            tools: said.tools.clone(),
        }
    }
}

/// The secret word of the agent's own addresses: only what holds the
/// endpoint's `key` can make it, and it's the same after a restart, for a
/// harness whose settings keep it.
pub(crate) fn shared_word(key: &Secret) -> String {
    let signed = link_secretive::hmac::sign(key.expose().as_bytes(), b"link agent tools\0");
    link_secretive::hmac::hex(&signed)
}

/// Where `tool` answers what `word` names, on the hub at `port`.
pub(crate) fn address(port: u16, word: &str, tool: &str) -> String {
    format!("http://127.0.0.1:{port}/tools/{word}/{tool}")
}

#[derive(Default)]
struct Conversation {
    /// None for the whole agent's: only a message being answered names one.
    thread: Option<String>,
    /// When it was last given addresses or answered in, in turn.
    used: u64,
    /// The number of the last message answered here, which what that
    /// turn left running calls under.
    number: Number,
    /// Whose messages are answered here: none before the first.
    rights: Option<Rights>,
    /// Whether it answered anyone but the owner, or may have.
    others: bool,
    /// What Link says of the message being answered: none between turns.
    answering: Option<Map<String, Value>>,
}

impl Conversation {
    /// What's said of a call that answers no one, as of what a turn left
    /// running: it stands as the least.
    fn nobodys(&self) -> Map<String, Value> {
        let mut meta = named(self.thread.as_deref(), self.number);
        meta.insert(STANDING_META.into(), json!(Standing::Stranger));
        if let Some(rights) = &self.rights {
            // At the agent's own address, it's of no one known.
            if let (Some(from), Some(_)) = (&rights.from, &self.thread) {
                meta.insert(FROM.into(), json!(from));
            }
            if let Some(tools) = &rights.tools {
                meta.insert(TOOLS.into(), json!(tools));
            }
        }
        meta
    }
}

/// A message being answered, until it's dropped.
pub(crate) struct Answering<'a> {
    calls: &'a Calls,
    word: String,
}

impl Drop for Answering<'_> {
    fn drop(&mut self) {
        if let Some(kept) = crate::harness::lock(&self.calls.conversations).get_mut(&self.word) {
            kept.answering = None;
        }
    }
}

impl Calls {
    pub fn new() -> Self {
        Self {
            port: OnceLock::new(),
            // A tool takes as long as it takes: only a call that can't be
            // sent is given up.
            client: link_fetch::Client::builder()
                .streaming(PATIENCE)
                .build()
                .expect("a client of this machine's own addresses"),
            conversations: Mutex::default(),
            forgot: AtomicBool::new(false),
        }
    }

    /// It answers on `port` from now on.
    pub fn at(&self, port: u16) {
        self.port.get_or_init(|| port);
    }

    /// `message`'s words, for the calls of the turn that answers it: until
    /// the turn's end, when a call answers no one, and stands as the least.
    /// `own`: `word` is `thread`'s alone, which such a call still names.
    pub(crate) fn answering(
        &self,
        word: String,
        thread: &str,
        own: bool,
        said: &Said,
    ) -> Answering<'_> {
        let rights = Rights::of(said);
        let mut meta = named(Some(thread), said.number);
        meta.insert(STANDING_META.into(), json!(rights.standing));
        meta.insert(format!("{LINKS}hops"), json!(said.hops));
        if let Some(from) = &said.from {
            meta.insert(FROM.into(), json!(from));
        } else {
            meta.insert(OWNERS_META.into(), json!(true));
        }
        if let Some(tools) = &said.tools {
            meta.insert(TOOLS.into(), json!(tools));
        }
        self.used(&word, own.then_some(thread), Some((meta, of_another(said))));
        if let Some(kept) = crate::harness::lock(&self.conversations).get_mut(&word) {
            kept.number = said.number;
            kept.rights = Some(rights);
        }
        Answering { calls: self, word }
    }

    /// The conversation `word` names, `thread`, is used now, `answering` a
    /// message, of another than the owner or not, or as it was: past [`KEPT`] idle ones, the longest unused
    /// goes.
    fn used(
        &self,
        word: &str,
        thread: Option<&str>,
        answering: Option<(Map<String, Value>, bool)>,
    ) {
        let mut conversations = crate::harness::lock(&self.conversations);
        let last = conversations.values().map(|kept| kept.used).max();
        let kept = conversations.entry(word.to_string());
        let kept = kept.or_insert_with(|| Conversation {
            others: self.forgot.load(Ordering::Relaxed),
            ..Conversation::default()
        });
        if let Some(thread) = thread {
            kept.thread = Some(thread.to_string());
        }
        kept.used = last.map_or(0, |last| last + 1);
        if let Some((said, others)) = answering {
            kept.answering = Some(said);
            kept.others |= others;
        }
        let idle = |(_, kept): &(&String, &Conversation)| kept.answering.is_none();
        if conversations.iter().filter(idle).count() > KEPT {
            let oldest = conversations.iter().filter(idle);
            let oldest = oldest.min_by_key(|(_, kept)| kept.used);
            if let Some(word) = oldest.map(|(word, _)| word.clone()) {
                conversations.remove(&word);
                self.forgot.store(true, Ordering::Relaxed);
            }
        }
    }

    /// How many conversations are kept (tests).
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        crate::harness::lock(&self.conversations).len()
    }

    /// Whether the conversation `word` names answered anyone but the owner,
    /// or may have.
    pub(crate) fn others(&self, word: &str) -> bool {
        let conversations = crate::harness::lock(&self.conversations);
        conversations.get(word).is_some_and(|kept| kept.others)
    }

    /// What Link says of a call from the conversation `word` names: none
    /// when it names none.
    pub(crate) fn said_of(&self, word: &str) -> Option<Map<String, Value>> {
        let conversations = crate::harness::lock(&self.conversations);
        let kept = conversations.get(word)?;
        Some(kept.answering.clone().unwrap_or_else(|| kept.nobodys()))
    }

    /// What's said of a call at `word` that answers no one: none when it
    /// names no conversation.
    fn nobodys(&self, word: &str) -> Option<Map<String, Value>> {
        let conversations = crate::harness::lock(&self.conversations);
        conversations.get(word).map(Conversation::nobodys)
    }

    /// Whether the message `said` came with is answered at `word`, its
    /// conversation's last stop being `stopped`: it's of the same person,
    /// with the same rights, and nothing given there was stopped since. One
    /// let go of past [`KEPT`] fits no message.
    fn fits(&self, word: &str, said: &Said, stopped: Number) -> bool {
        let conversations = crate::harness::lock(&self.conversations);
        conversations.get(word).is_some_and(|kept| {
            kept.rights.as_ref() == Some(&Rights::of(said)) && kept.number >= stopped
        })
    }
}

/// Whether the message `said` came with is of anyone but the owner.
pub(crate) fn of_another(said: &Said) -> bool {
    Rights::of(said).standing != Standing::Owner
}

/// What says a call is `thread`'s, where that's known, made under `number`.
fn named(thread: Option<&str>, number: Number) -> Map<String, Value> {
    let mut meta = Map::new();
    if let Some(thread) = thread {
        meta.insert(THREAD_META.into(), json!(thread));
    }
    if number != Number::default() {
        meta.insert(NUMBER_META.into(), json!(number));
    }
    meta
}

/// `message` with `said` as Link's words in its `_meta`, and none the
/// harness wrote as Link's.
fn told(message: &mut Value, said: Map<String, Value>) {
    let tells = message["method"]
        .as_str()
        .is_some_and(|method| TOLD.contains(&method));
    let Some(params) = message.get_mut("params").and_then(Value::as_object_mut) else {
        return;
    };
    let mut meta = match params.remove("_meta") {
        Some(Value::Object(meta)) => meta,
        _ => Map::new(),
    };
    meta.retain(|key, _| !key.starts_with(LINKS));
    if tells {
        meta.extend(said);
    }
    if !meta.is_empty() {
        params.insert("_meta".into(), Value::Object(meta));
    }
}

/// The call a turn said it makes, and the harness that said it.
type Tie = (std::sync::Arc<crate::harness::Up>, crate::announced::Found);

impl crate::Hub {
    /// Answers at the agent's own addresses from the start, where its
    /// harness has those: it looks at its tools before any message.
    pub(crate) fn shares_tools(&self) {
        if let (true, Some(key)) = (self.tools.shared, &self.key) {
            self.calls.used(&shared_word(key), None, None);
        }
    }

    /// The MCP servers `thread`'s session is given as it's begun or taken
    /// up: Link's tools, each at an address nothing had before, since what
    /// a turn left running may still call at the last; and whose word that
    /// is. The agent's own addresses, where its harness takes one set of
    /// tools for all, are the same for each.
    pub(crate) fn servers(
        &self,
        caps: &AgentCapabilities,
        thread: &str,
    ) -> anyhow::Result<(Vec<McpServer>, Option<String>)> {
        let word = match (&self.key, self.tools.shared) {
            (None, _) => None,
            (Some(key), true) => Some(shared_word(key)),
            (Some(_), false) => {
                Some(link_files::random_token().context("couldn't make a tool address")?)
            }
        };
        Ok(self.servers_at(caps, thread, word))
    }

    /// Whether the session given `had` has to be freed and given another
    /// address before the message `said` came with is answered.
    pub(crate) fn moves(&self, thread: &str, had: &str, said: &Said) -> bool {
        let own = !self.tools.shared && self.key.is_some();
        own && !self.calls.fits(had, said, self.stops.stopped(thread))
    }

    /// Those `thread`'s session was given already, by the word `given`.
    pub(crate) fn servers_at(
        &self,
        caps: &AgentCapabilities,
        thread: &str,
        given: Option<String>,
    ) -> (Vec<McpServer>, Option<String>) {
        let mut servers = self.tools.servers(caps);
        let (Some(port), Some(word)) = (self.calls.port.get(), given) else {
            return (servers, None);
        };
        for server in &mut servers {
            if let McpServer::Http(http) = server {
                http.url = address(*port, &word, &http.name);
            }
        }
        let thread = (!self.tools.shared).then_some(thread);
        self.calls.used(&word, thread, None);
        (servers, Some(word))
    }

    /// `said`, what Link says of a call of `tool` at the address `word`
    /// names that sent `body`, or [`Calls::nobodys`] when the call may be of what
    /// another's turn left running: once anyone but the owner was answered
    /// there, it's the running turn's only when that turn says it makes it,
    /// and then which it is.
    async fn tied(
        &self,
        word: &str,
        tool: &str,
        said: Map<String, Value>,
        body: &[u8],
    ) -> anyhow::Result<(Map<String, Value>, Option<Tie>)> {
        let (Some(thread), Some(nobodys)) = (
            said.get(THREAD_META).and_then(Value::as_str),
            self.calls.nobodys(word),
        ) else {
            return Ok((said, None));
        };
        let others = match self.tools.shared {
            true => self.sessions.others()?,
            false => self.tools.leaves_work && self.calls.others(word),
        };
        // Between turns it's no one's already.
        if !others || said == nobodys {
            return Ok((said, None));
        }
        // What isn't a message is refused as it's passed on.
        let Ok(message) = serde_json::from_slice::<Value>(body) else {
            return Ok((nobodys, None));
        };
        let method = message["method"].as_str().unwrap_or_default();
        if !TOLD.contains(&method) {
            return Ok((said, None));
        }
        let name = message["params"]["name"].as_str().unwrap_or_default();
        if let ("tools/call", Some(session), Some(up)) =
            (method, self.sessions.of(thread)?, self.harness.running())
        {
            let arguments = &message["params"]["arguments"];
            let found = up.announced.find(&session, tool, name, arguments).await;
            // Another turn may have begun as it waited.
            if let Some(found) = found
                && self.calls.said_of(word).as_ref() == Some(&said)
            {
                return Ok((said, Some((up, found))));
            }
        }
        crate::warned(
            link_format::sentence!(
                "A call to the tool {} was taken for no one's.",
                link_format::Name::new("tool", tool)
            ),
            &"the message being answered didn't say it makes this call",
        );
        Ok((nobodys, None))
    }

    /// `thread` answers the message `said` came with, until this is
    /// dropped, its session `given` the addresses of that word.
    pub(crate) fn answering(
        &self,
        given: Option<String>,
        thread: &str,
        said: &Said,
    ) -> Option<Answering<'_>> {
        let own = !self.tools.shared;
        let word = match own {
            true => given?,
            false => shared_word(self.key.as_ref()?),
        };
        Some(self.calls.answering(word, thread, own, said))
    }
}

/// One MCP message of a conversation's, passed on to its tool, and the
/// tool's answer.
pub(crate) async fn pass(
    State(hub): State<std::sync::Arc<crate::Hub>>,
    Path((word, tool)): Path<(String, String)>,
    method: Method,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let (Some(said), Some(url)) = (hub.calls.said_of(&word), hub.tools.url(&tool)) else {
        return crate::refuse(StatusCode::NOT_FOUND, "no such tool here");
    };
    let passed = async {
        let (said, tie) = hub.tied(&word, &tool, said, &body).await?;
        let answer = hub.calls.passed(&url, said, &method, &headers, &body).await;
        // A harness makes a call again that its tool didn't take, as when
        // the tool's session is gone.
        if let Some((up, found)) = tie
            && !answer
                .as_ref()
                .is_ok_and(|answer| answer.status().is_success())
        {
            up.announced.untaken(&found);
        }
        answer
    };
    match passed.await {
        Ok(answer) => answer,
        Err(err) => {
            crate::warned(
                link_format::sentence!(
                    "A call of the harness's to the tool {} failed.",
                    link_format::Name::new("tool", &tool)
                ),
                &format!("{err:#}"),
            );
            crate::refuse(StatusCode::BAD_GATEWAY, &format!("{err:#}"))
        }
    }
}

/// `answer`, its connection ended with it: one a harness kept for its next
/// call would be a connection to the agent's own port, and an agent with
/// one open isn't idle.
pub(crate) async fn ended(mut answer: Response) -> Response {
    let close = axum::http::HeaderValue::from_static("close");
    let headers = answer.headers_mut();
    headers.insert(axum::http::header::CONNECTION, close);
    answer
}

impl Calls {
    async fn passed(
        &self,
        url: &Secret,
        said: Map<String, Value>,
        method: &Method,
        headers: &HeaderMap,
        body: &[u8],
    ) -> anyhow::Result<Response> {
        let mut request = self
            .client
            .secret_url(method.clone(), url, "a tool's MCP server")
            .limit(MESSAGE_MAX as u64)
            .header("accept", "application/json, text/event-stream");
        for name in [SESSION, VERSION] {
            if let Some(value) = headers.get(&name) {
                let value = value.to_str().context("an MCP header that isn't text")?;
                request = request.header(name.as_str(), value);
            }
        }
        if *method == Method::POST {
            let mut message: Value = match serde_json::from_slice(body) {
                Ok(message @ Value::Object(_)) => message,
                _ => {
                    return Ok(crate::refuse(
                        StatusCode::BAD_REQUEST,
                        "a tool is sent one JSON-RPC message at a time",
                    ));
                }
            };
            told(&mut message, said);
            request = request.json(&message);
        }
        let mut answer = match request.stream().await {
            Ok(answer) => answer,
            // The tool's own answer: one it's gone (404) starts another.
            Err(err) => match err.refusal() {
                Some(refusal) => {
                    let status = StatusCode::from_u16(refusal.status)?;
                    return Ok((status, refusal.reason()).into_response());
                }
                None => return Err(err.into()),
            },
        };
        let kind = answer.header("content-type").map(str::to_string);
        let session = answer.header(SESSION.as_str()).map(str::to_string);
        // A notification is taken with nothing said back.
        let first = answer.chunk().await?;
        let status = match first.is_none() && *method == Method::POST {
            true => StatusCode::ACCEPTED,
            false => StatusCode::OK,
        };
        // Passed on as it comes, never held whole.
        let rest = futures_util::stream::try_unfold(answer, |mut answer| async move {
            let chunk = answer.chunk().await.inspect_err(|err| {
                crate::warned(
                    link_format::sentence!("A tool's answer to the harness was cut short."),
                    err,
                );
            })?;
            Ok::<_, link_fetch::Error>(chunk.map(|chunk| (chunk, answer)))
        });
        let first = futures_util::stream::iter(first.map(Ok));
        let body = Body::from_stream(futures_util::StreamExt::chain(first, rest));
        let mut response = (status, body).into_response();
        let kept = response.headers_mut();
        kept.remove(axum::http::header::CONTENT_TYPE);
        for (name, value) in [(axum::http::header::CONTENT_TYPE, kind), (SESSION, session)] {
            if let Some(value) = value {
                kept.insert(name, value.parse()?);
            }
        }
        Ok(response)
    }
}
