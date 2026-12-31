//! The bridge's pushed way in: posts from outside for one agent, each to
//! `/h/<hook id>` on a port of 127.0.0.1, and nowhere else. Each is
//! capped before it's read, checked by its hook's connection module
//! (`lnk-<connection> sift`, [`link_connection_contract::pushed`]), checked for
//! a replay, and handed to the agent by the bridge itself, through its way
//! in ([`crate::bridge::WayIn`]): as from whom the hook says, never what
//! the module says, so with a stranger's standing and a stranger's tools
//! (`[tools] strangers`). The module holds neither the endpoint nor its
//! secret.
//! It names no connection: what a hook is, and which module checks it, is
//! its [`Hook`]'s.

use link_format::WithinExt;
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use link_connection_contract::pushed::{Sifting, UPDATE_MAX, Verdict};
use link_secretive::Duplicate;
use link_secretive::inbound::{LONGEST_KEEP, Refused};
use serde::{Deserialize, Serialize};

use link_connection_contract::acp::NotStarted;

use crate::constants::{POST_CUT_OFF, POST_NOT_STARTED, webhook_failed, webhook_waits};

/// What the pushed way in takes at once, and waits for: as many posts at
/// once as the way in takes messages ([`crate::bridge::WAY_IN`]), each
/// counted from when its connection is let in, its head and then its body
/// read within its wait, and each `sift` answered within its.
const LIMITS: link_sandbox_binding::Limits = crate::bridge::WAY_IN;

/// A hook: which connection's module checks its posts, what `sift` is handed
/// of it ([`Sifting::settings`]: none of it secret), the secret its posts
/// are signed with, and the one before it while it rolls; and how each
/// post it takes reaches the agent: from whom (`Said::from`, never the
/// owner), in which conversation.
#[derive(Duplicate, Debug)]
pub struct Hook {
    pub connection: String,
    pub settings: serde_json::Value,
    #[duplicate]
    pub secret: link_secretive::Secret,
    #[duplicate]
    pub previous: Option<link_secretive::Secret>,
    pub from: String,
    pub thread: String,
    /// How many questions it asks the owner a day, at most.
    pub questions_per_day: u32,
}

impl Hook {
    /// Its webhook's name: what its messages are from, after `webhook:`.
    pub fn name(&self) -> &str {
        name_of(&self.from)
    }
}

/// The agent's hooks, by id, as they are when a post comes: read at each
/// post, so a secret rolled is taken with no restart.
pub type Hooks = Arc<dyn Fn(&str) -> Option<Hook> + Send + Sync>;

/// Where a connection's module is, by the connection's name.
pub type Find = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// How a post a hook took reaches the agent: a message from someone who
/// isn't its owner, answered nowhere; done once the harness has taken it,
/// never waiting for its turn to end.
pub type Deliver = Arc<
    dyn Fn(
            link_connection_contract::Firing,
        )
            -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<()>> + Send>>
        + Send
        + Sync,
>;

/// Hands each post to `way_in`: delivered once its harness has taken it,
/// the turn running on and its answer (sent nowhere) read apart. So is one
/// its harness has already, sent again as nobody heard it was taken. Its
/// poster hears nothing more, so the owner is told of a turn that fails.
pub(crate) fn delivering(way_in: Arc<crate::bridge::WayIn>) -> Deliver {
    Arc::new(move |firing| {
        let way_in = way_in.clone();
        Box::pin(async move {
            let from = firing.from.clone();
            let taken = match way_in.take(firing).await {
                Err(err) if err.is::<link_connection_contract::acp::Repeated>() => {
                    link_format::daemon::warn!("a hook's post, sent again: {err:#}");
                    tell_failed(&way_in, from, POST_CUT_OFF.into());
                    return Ok(());
                }
                taken => way_in.unless_refused(taken?)?,
            };
            tokio::spawn(async move {
                match way_in.finish(taken).await {
                    Ok(fired) => match fired.not_started {
                        None => way_in.worked(&from),
                        // Its harness starts it by itself.
                        Some(NotStarted::Kept(_)) => {}
                        Some(NotStarted::Unsettled) => tell_waiting(&way_in, from),
                        Some(why) => {
                            link_format::daemon::warn!("a hook's post started no turn: {why:?}");
                            tell_failed(&way_in, from, POST_NOT_STARTED.into());
                        }
                    },
                    Err(err) => {
                        link_format::daemon::warn!("a hook's post, taken: its turn: {err:#}");
                        tell_failed(&way_in, from, format!("{err:#}"));
                    }
                }
            });
            Ok(())
        })
    })
}

/// Tells the owner, apart from the turns running, that a post `from` one of
/// their webhooks wasn't finished with.
fn tell_failed(way_in: &Arc<crate::bridge::WayIn>, from: String, why: String) {
    let text = webhook_failed(name_of(&from), &way_in.endpoint().agent, &why);
    tell(way_in, from, text);
}

/// Tells the owner that the posts `from` one of their webhooks wait for
/// their word: apart from one that failed, which they may know of already.
fn tell_waiting(way_in: &Arc<crate::bridge::WayIn>, from: String) {
    let text = webhook_waits(name_of(&from), &way_in.endpoint().agent);
    tell(way_in, crate::bridge::waiting_of(&from), text);
}

fn tell(way_in: &Arc<crate::bridge::WayIn>, of: String, text: String) {
    let way_in = way_in.clone();
    tokio::task::spawn_blocking(move || {
        if let Err(err) = way_in.tell_failed(&of, &text, |text| way_in.tell_owner(text)) {
            link_format::daemon::warn!("telling the owner a hook's post failed: {err:#}");
        }
    });
}

/// The webhook whose posts are `from` it.
fn name_of(from: &str) -> &str {
    from.strip_prefix("webhook:").unwrap_or(from)
}

/// Whether `id` is the shape of a hook's id: hex, at least 128 bits of
/// it. Anything else is no hook's, looked up nowhere.
pub fn is_hook_id(id: &str) -> bool {
    (32..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The pushed way in of one agent.
pub struct PushedIn {
    hooks: Hooks,
    /// How a post it took reaches the agent: the bridge's own way in,
    /// never a module.
    deliver: Deliver,
    /// Where each connection's module is.
    find: Find,
    seen: Arc<Seen>,
    /// Posts sifted or handed to the agent now, at most
    /// [`LIMITS`]`.calls`.
    calls: Arc<tokio::sync::Semaphore>,
    /// Where its webhooks' questions are asked of the owner; None: a
    /// question is a message like any other.
    questions: Option<questions::Questions>,
    /// Gives the number a post has that is received now.
    number: Numbering,
}

/// Gives the number of a message that's received now, if it can be read.
type Numbering = Arc<dyn Fn() -> Option<link_interactions::stops::Number> + Send + Sync>;

impl PushedIn {
    /// Agent `agent`'s, each post it takes handed to its `way_in`
    /// ([`crate::bridge::WayIn`], whose checks a stranger's message
    /// passes), its hooks as `hooks` finds them, and what it took kept in
    /// its settings' folder.
    pub fn new(
        agent: &crate::settings::Settings,
        way_in: crate::bridge::WayIn,
        hooks: Hooks,
    ) -> Self {
        let way_in = Arc::new(way_in);
        let numbers = way_in.clone();
        let taking = Self::with(
            delivering(way_in),
            hooks,
            Arc::new(link_core::find_module),
            Seen::at(crate::settings::config_of(&agent.name).join(SEEN_FILE)),
        );
        Self {
            number: Arc::new(move || link_connection_contract::work::number(numbers.endpoint())),
            ..taking.asking(questions::Questions::of(agent))
        }
    }

    /// The same, its webhooks' questions asked as `question list` says.
    pub fn asking(self, questions: Option<questions::Questions>) -> Self {
        Self { questions, ..self }
    }

    /// One handing what it takes to `deliver`, with `hooks`, each
    /// connection's module found by `find`, and what it took kept in `seen`.
    pub fn with(deliver: Deliver, hooks: Hooks, find: Find, seen: Seen) -> Self {
        Self {
            hooks,
            deliver,
            find,
            seen: Arc::new(seen),
            calls: Arc::new(tokio::sync::Semaphore::new(LIMITS.calls)),
            questions: None,
            number: Arc::new(|| None),
        }
    }

    /// Takes posts at `at`, which must be 127.0.0.1 (any other address,
    /// `0.0.0.0` among them, is refused: what reaches it from outside is a
    /// tunnel), until `stop` says. Bound before it returns the listener's
    /// thread, so a post right after is taken.
    pub fn listen(
        self,
        at: SocketAddr,
        stop: Arc<AtomicBool>,
    ) -> anyhow::Result<std::thread::JoinHandle<()>> {
        anyhow::ensure!(
            at.ip() == std::net::IpAddr::V4(Ipv4Addr::LOCALHOST),
            "the pushed way in listens on 127.0.0.1 alone, never {}",
            at.ip()
        );
        let listener = std::net::TcpListener::bind(at)
            .within(format!("listening on {at} for the agent's webhooks"))?;
        self.serve(listener, stop)
    }

    /// Takes posts on `listener`, bound already, which must be on
    /// 127.0.0.1, until `stop` says.
    #[expect(clippy::disallowed_methods, reason = "polls the stop flag")]
    pub fn serve(
        self,
        listener: std::net::TcpListener,
        stop: Arc<AtomicBool>,
    ) -> anyhow::Result<std::thread::JoinHandle<()>> {
        let at = listener.local_addr()?;
        anyhow::ensure!(
            at.ip() == std::net::IpAddr::V4(Ipv4Addr::LOCALHOST),
            "the pushed way in listens on 127.0.0.1 alone, never {}",
            at.ip()
        );
        listener.set_nonblocking(true)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let app = self
            .router()
            .layer(axum::middleware::from_fn(listening::answering))
            .into_make_service_with_connect_info::<listening::Requests>();
        Ok(std::thread::spawn(move || {
            runtime.block_on(async move {
                let listener = match tokio::net::TcpListener::from_std(listener) {
                    Ok(listener) => listener,
                    Err(err) => {
                        return link_format::daemon::warn!("the pushed way in: {err:#}");
                    }
                };
                let listener = listening::Limited::new(listener, LIMITS.calls, LIMITS.action_wait);
                let stopped = async move {
                    while !stop.load(Ordering::Relaxed) {
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                };
                if let Err(err) = axum::serve(listener, app)
                    .with_graceful_shutdown(stopped)
                    .await
                {
                    link_format::daemon::warn!("the pushed way in: {err:#}");
                }
            })
        }))
    }

    /// Its routes: `POST /h/<hook id>`, and `GET /h/<hook id>/questions/<id>`,
    /// a question's status; nothing else.
    pub fn router(self) -> Router {
        Router::new()
            .route("/h/{id}", post(posted))
            .route(
                "/h/{id}/questions/{question}",
                axum::routing::get(question_status),
            )
            .with_state(Arc::new(self))
    }
}

/// Question `question`'s status, for its webhook's poster: a `GET` signed
/// as its posts are.
async fn question_status(
    State(way_in): State<Arc<PushedIn>>,
    Path((id, question)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let (Some(questions), Some(hook)) = (
        &way_in.questions,
        Some(&id)
            .filter(|id| is_hook_id(id))
            .and_then(|id| (way_in.hooks)(id)),
    ) else {
        return status(404);
    };
    let headers: BTreeMap<String, String> = headers
        .iter()
        .filter_map(|(name, value)| Some((name.as_str().to_string(), value.to_str().ok()?.into())))
        .collect();
    if let Err(code) = questions::signed(&hook, &headers) {
        return status(code);
    }
    match questions.status(&hook, &question) {
        Some(asked) => axum::Json(asked).into_response(),
        None => status(404),
    }
}

/// One post to hook `id`.
async fn posted(
    State(way_in): State<Arc<PushedIn>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    // Which hook, before the post's body is read or it counts among those
    // answered at once: a stranger's guess holds its connection's place
    // alone, and no longer than any other.
    let Some(hook) = Some(&id)
        .filter(|id| is_hook_id(id))
        .and_then(|id| (way_in.hooks)(id))
    else {
        return status(404);
    };
    // Under the number any stop from here on comes after.
    let number = (way_in.number)();
    // Capped before anything else is read of it.
    let declared = headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|len| len > UPDATE_MAX as u64) {
        return status(Refused::TooBig.status());
    }
    let Ok(permit) = way_in.calls.clone().try_acquire_owned() else {
        return status(503);
    };
    let body = match tokio::time::timeout(
        LIMITS.action_wait,
        axum::body::to_bytes(body, UPDATE_MAX),
    )
    .await
    {
        Ok(Ok(body)) => body,
        Ok(Err(_)) => return status(Refused::TooBig.status()),
        Err(_) => return status(408),
    };
    let Ok(body) = String::from_utf8(body.to_vec()) else {
        return status(Refused::Malformed.status());
    };
    let Some(program) = (way_in.find)(&hook.connection) else {
        link_format::daemon::info!(
            "a post to a hook of {}: its module (lnk-{}) isn't installed",
            link_format::clean(&hook.connection),
            link_format::clean(&hook.connection)
        );
        return status(Refused::Unconfigured.status());
    };
    // Its headers, their names in lowercase (as `HeaderMap` holds them).
    let headers: BTreeMap<String, String> = headers
        .iter()
        .filter_map(|(name, value)| Some((name.as_str().to_string(), value.to_str().ok()?.into())))
        .collect();
    let verdict = match sift(&program, &hook, &headers, &body).await {
        Ok(verdict) => verdict,
        Err(err) => {
            link_format::daemon::warn!(
                "sifting a post with lnk-{}: {err:#}",
                link_format::clean(&hook.connection)
            );
            return status(503);
        }
    };
    match verdict {
        Verdict::Drop { status: code } => status(code),
        Verdict::Answer {
            status: code,
            content_type,
            body,
        } => (
            StatusCode::from_u16(code).unwrap_or(StatusCode::OK),
            [(axum::http::header::CONTENT_TYPE, content_type)],
            body,
        )
            .into_response(),
        // A bridge pairs no chat by a code: nothing for the agent.
        Verdict::Pair { .. } | Verdict::Unpair { .. } => status(200),
        // Who it's from and where it goes are the hook's, never what the
        // module says.
        Verdict::Take { dedupe, .. } => {
            // A post with no id would never be seen again: a module can't
            // turn the check of replays off.
            if dedupe.is_empty() {
                link_format::daemon::info!(
                    "lnk-{} took a post with no id: it isn't taken",
                    link_format::clean(&hook.connection)
                );
                return status(Refused::Unavailable.status());
            }
            // Pending while it's handed to the agent, so the same post at
            // once is refused; seen only once the agent has it.
            let pending = match Seen::begin(&way_in.seen, &id, &dedupe, now()) {
                Ok(Some(pending)) => pending,
                Ok(None) => return status(Refused::Replayed.status()),
                Err(err) => {
                    link_format::daemon::warn!("reading what a hook took: {err:#}");
                    return status(Refused::Unavailable.status());
                }
            };
            // A question asks the owner, the agent never woken.
            if let Some(questions) = &way_in.questions
                && questions::is_question(&body)
            {
                drop(permit);
                return match questions.ask(&hook, &body) {
                    Ok(asked) => {
                        if let Err(err) = pending.settle(now()) {
                            link_format::daemon::warn!("keeping what a hook took: {err:#}");
                        }
                        (StatusCode::ACCEPTED, axum::Json(asked)).into_response()
                    }
                    Err(code) => status(code),
                };
            }
            let delivery = match pending.delivery() {
                Ok(delivery) => delivery,
                Err(err) => {
                    link_format::daemon::warn!("naming a hook's post: {err:#}");
                    return status(503);
                }
            };
            // From the hook's sender, in its own conversation, answered
            // nowhere: the poster is told only that it was taken.
            let firing = link_connection_contract::Firing {
                parent: None,
                delivery: Some(delivery),
                occurrence: None,
                thread: hook.thread.clone(),
                from: hook.from.clone(),
                text: body,
                answer: link_connection_contract::AnswerTo::Nowhere,
                hops: 0,
                tools: None,
                model: None,
                standing: link_connection_contract::access::standing_from(Some(&hook.from)),
                number: number.unwrap_or_default(),
                made: None,
            };
            // Its own task: a poster that stops waiting ends this one, and
            // the agent may have the post by then.
            let handing = tokio::spawn(async move {
                let delivered = (way_in.deliver)(firing).await;
                drop(permit);
                match delivered {
                    Ok(()) => {
                        // The agent has it: a failure to keep it now only
                        // lets a redelivery in, which is said.
                        if let Err(err) = pending.settle(now()) {
                            link_format::daemon::warn!("keeping what a hook took: {err:#}");
                        }
                        202
                    }
                    // Not delivered: let go, so the sender's redelivery is
                    // taken.
                    Err(err) => {
                        link_format::daemon::warn!(
                            "a post to a hook of {}: {err:#}",
                            link_format::clean(&hook.connection)
                        );
                        503
                    }
                }
            });
            status(handing.await.unwrap_or_else(|err| {
                link_format::daemon::warn!("handing a hook's post over: {err}");
                503
            }))
        }
    }
}

fn status(code: u16) -> Response {
    StatusCode::from_u16(code)
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
        .into_response()
}

/// `hook`'s module's verdict on a post, sifted with its secret and, while
/// it rolls, the one before it.
async fn sift(
    program: &std::path::Path,
    hook: &Hook,
    headers: &BTreeMap<String, String>,
    body: &str,
) -> anyhow::Result<Verdict> {
    let line = Sifting {
        settings: hook.settings.clone(),
        secret: hook.secret.duplicate(),
        previous: hook
            .previous
            .as_ref()
            .map(link_secretive::Secret::duplicate)
            .unwrap_or_default(),
        headers: headers.clone(),
        body: body.to_string(),
        say: None,
        // A webhook is shared with no chat: its posts are a stranger's.
        shared: Vec::new(),
    };
    // One line of the connection protocol, stating its version.
    let input = link_connection_contract::stated(&line)?.into_bytes();
    // Handed nothing: it reads the hook's own secret on its stdin, and no
    // token or secret of this process's.
    let mut command = tokio::process::Command::from(link_secretive::process::command(program));
    command
        .arg("sift")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .within(format!("running {}", program.display()))?;
    let mut stdin = child.stdin.take().within("no stdin")?;
    let output = tokio::time::timeout(LIMITS.answer_wait, async move {
        use tokio::io::AsyncWriteExt as _;
        stdin.write_all(&input).await?;
        drop(stdin);
        child.wait_with_output().await
    })
    .await
    .within("sift took too long")??;
    let line = output
        .stdout
        .split(|b| *b == b'\n')
        .find(|line| !line.is_empty())
        .within("sift gave no verdict")?;
    serde_json::from_slice(line).within("reading sift's verdict")
}

/// Seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Where what an agent's hooks took is kept, in its settings' folder.
pub const SEEN_FILE: &str = "hooks-seen.json";

/// What an agent's hooks took, by the id each post's module gave it
/// ([`Verdict::Take`]'s `dedupe`), each kept for [`LONGEST_KEEP`] from when
/// it reached the agent: a repeat inside it is refused, and so is one
/// while the first is being handed to the agent ([`Pending`]). One that
/// may not have reached it is kept from when it first came, and taken
/// again as the same delivery ([`Pending::delivery`]). Kept in a
/// file of mode 600, read without following a link and written whole (a
/// file beside it renamed over it), the expired ones dropped as it's
/// written.
pub struct Seen {
    path: PathBuf,
    /// The posts being handed to the agent now, by hook and id.
    pending: Mutex<std::collections::BTreeSet<(String, String)>>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SeenList {
    posts: Vec<Post>,
}

link_files::specification!(SeenList, include_str!("pushed/seen.schema.toml"));

/// The hook posts taken, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<SeenList>()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Post {
    hook: String,
    id: String,
    /// When it first came.
    begun: u64,
    /// Whether it reached the agent.
    taken: bool,
    until: u64,
}

/// A post being handed to the agent ([`Seen::begin`]): kept by
/// [`Pending::settle`] once it reached it, else let go as it's dropped,
/// so a redelivery is taken.
pub struct Pending {
    seen: Arc<Seen>,
    /// Its hook and id, until it's settled or let go.
    post: Option<(String, String)>,
    begun: u64,
}

impl Pending {
    /// Its delivery's ID, by which its harness knows one it has: the same
    /// each time the post is sent within its keep. The same post past it is
    /// a new one, and so is its ID.
    pub fn delivery(&self) -> anyhow::Result<link_connection_contract::TransportEventId> {
        let (hook, id) = self.post.as_ref().within("a post settled already")?;
        let post = link_digest::sha256(format!("{hook}\0{id}\0{}", self.begun).as_bytes());
        link_connection_contract::TransportEventId::new(format!("hook:{post}"))
            .map_err(anyhow::Error::msg)
    }

    /// It reached the agent at `now`: kept, so a repeat is refused.
    pub fn settle(mut self, now: u64) -> anyhow::Result<()> {
        let Some((hook, id)) = self.post.take() else {
            return Ok(());
        };
        let mut pending = self.seen.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.remove(&(hook.clone(), id.clone()));
        let mut list = self.seen.read()?;
        list.posts
            .retain(|p| p.until > now && (&p.hook, &p.id) != (&hook, &id));
        list.posts.push(Post {
            hook,
            id,
            begun: self.begun,
            taken: true,
            until: now + LONGEST_KEEP,
        });
        self.seen.write(&list)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(post) = self.post.take() {
            let mut pending = self.seen.pending.lock().unwrap_or_else(|e| e.into_inner());
            pending.remove(&post);
        }
    }
}

impl Seen {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            pending: Mutex::new(Default::default()),
        }
    }

    /// Hook `hook`'s post `id` at `now`, pending while it's handed to the
    /// agent, and written down as begun before; none when it was taken
    /// inside its keep, or is being handed now. An empty id is refused:
    /// every post has one.
    pub fn begin(
        seen: &Arc<Self>,
        hook: &str,
        id: &str,
        now: u64,
    ) -> anyhow::Result<Option<Pending>> {
        anyhow::ensure!(!id.is_empty(), "a post with no id");
        let post = (hook.to_string(), id.to_string());
        let mut pending = seen.pending.lock().unwrap_or_else(|e| e.into_inner());
        if pending.contains(&post) {
            return Ok(None);
        }
        let mut list = seen.read()?;
        list.posts.retain(|p| p.until > now);
        let known = list.posts.iter().find(|p| p.hook == hook && p.id == id);
        let begun = match known {
            Some(known) if known.taken => return Ok(None),
            Some(known) => known.begun,
            None => {
                list.posts.push(Post {
                    hook: hook.into(),
                    id: id.into(),
                    begun: now,
                    taken: false,
                    until: now + LONGEST_KEEP,
                });
                seen.write(&list)?;
                now
            }
        };
        pending.insert(post.clone());
        Ok(Some(Pending {
            seen: seen.clone(),
            post: Some(post),
            begun,
        }))
    }

    fn write(&self, list: &SeenList) -> anyhow::Result<()> {
        link_files::write_private(&self.path, &link_files::saved::print_json(list)?)
            .within(format!("writing {}", self.path.display()))
    }

    fn read(&self) -> anyhow::Result<SeenList> {
        use std::io::Read as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut file = match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.path)
        {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(SeenList::default());
            }
            Err(err) => {
                return Err(err).within(format!("reading {}", self.path.display()));
            }
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        link_files::saved::parse_json(&bytes).within(format!("reading {}", self.path.display()))
    }
}

mod listening;
pub(crate) mod questions;
pub use questions::PER_DAY as QUESTIONS_PER_DAY;

#[cfg(test)]
mod tests;
