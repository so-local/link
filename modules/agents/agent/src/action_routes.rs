//! Agent-owned actions, served on the shared proved bridge protocol.
use crate::reach::Calling;
use anyhow::{Context, ensure};
use link_agent::settings::Settings;
use link_agent_contract::{
    action_registry::{self, Caller, Surface},
    namespace as forms,
};
use link_format::WithinExt;
use link_sandbox_client::routes::TOOL_MESSAGE_MAX;
use link_sandbox_route::{Bridge, Call, Route, To, Verdict, Verdicts, http::RequestHead};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

mod serving;
use serving::Serving;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    agent: String,
    action: String,
    /// Whether nothing but the agent's harness is where the route is
    /// reached from, and it vouches for its calls ([`routes`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    vouches: bool,
}

fn bridge() -> anyhow::Result<Bridge> {
    Ok(actions(Bridge::of("agent", None)?))
}

/// The agent module's bridge, as its action bridge: `lnk-agent
/// action-bridge` on its own socket. `lnk-agent` never reads its
/// namespace, so the bridge names no group.
fn actions(mut bridge: Bridge) -> Bridge {
    bridge.socket.set_file_name("agent-actions.sock");
    if !bridge.start.is_empty() {
        bridge.start[1] = "action-bridge".into();
        bridge.start[3] = bridge.socket.display().to_string();
    }
    bridge
}

/// The routes agent `agent`'s sandbox reaches its actions on. `vouches`,
/// said by what starts the proxy that has them: whether only a harness
/// that vouches for its calls reaches it ([`crate::confine::isolated`]).
pub(crate) fn routes(agent: &Settings, vouches: bool) -> anyhow::Result<Vec<Route>> {
    let bridge = bridge()?;
    let mut routes = Vec::new();
    for (path, action) in link_agent_contract::actions() {
        if !action.allows(Caller::Program, Surface::Route)
            || action.bridge.as_deref() != Some("agent")
        {
            continue;
        }
        let Some((namespace, name)) = path.split_once(' ') else {
            continue;
        };
        let context = matches!(path.as_str(), "agent show" | "notepad show" | "tool list");
        if !context {
            let file = crate::namespaces::file(agent, namespace);
            let Ok(bytes) = std::fs::read(file) else {
                continue;
            };
            let definition: link_sandbox_client::namespace::Namespace =
                link_files::saved::parse_json(&bytes)?;
            if !definition.actions.contains_key(name) {
                continue;
            }
        }
        let given = serde_json::to_string(&Grant {
            agent: agent.name.clone(),
            action: path.clone(),
            vouches,
        })?;
        routes.push(Route {
            name: format!("agent-action-{}", path.replace(' ', "-")),
            prefix: format!("/_link/{}", path.replace(' ', "/")),
            bridge: bridge.clone(),
            given: given.into(),
            needs_url_secret: true,
            ..Default::default()
        });
    }
    if let Some(route) = routes.first_mut() {
        route
            .env
            .insert("LNK_ACTION_URL".into(), "{proxy}/_link/url/{secret}".into());
    }
    Ok(routes)
}
/// The work route's name, as the proxy's log keeps it, and where it is.
const WORK_ROUTE: &str = "agent-work";
const WORK_PREFIX: &str = "/_link/work";

/// The most a call on the work route is: every input it names at its
/// most.
const WORK_CALL_MAX: usize = 1 << 20;

/// Agent `agent`'s work route, for its sandboxed harness and scheduler
/// alone: at `$LNK_WORK_URL`, what the agent's owner stopped
/// ([`link_interactions::reached`]), answered by this bridge as the agent
/// the proxy proves, whose name its grant names.
pub(crate) fn work(agent: &Settings) -> anyhow::Result<Route> {
    work_route(&agent.name, bridge()?)
}

fn work_route(agent: &str, bridge: Bridge) -> anyhow::Result<Route> {
    Ok(Route {
        name: WORK_ROUTE.into(),
        prefix: WORK_PREFIX.into(),
        bridge,
        given: serde_json::to_string(&Grant {
            agent: agent.into(),
            action: WORK_ROUTE.into(),
            vouches: false,
        })?
        .into(),
        needs_url_secret: true,
        env: [(
            link_interactions::WORK_URL_VAR.to_string(),
            link_sandbox_route::url_of(WORK_PREFIX, true),
        )]
        .into(),
        ..Default::default()
    })
}

pub(crate) fn endpoints(
    agent: &Settings,
) -> anyhow::Result<link_sandbox_client::namespace::Endpoints> {
    let mut endpoints = link_sandbox_client::namespace::Endpoints::default();
    let secret = agent.url_secret()?;
    for route in routes(agent, false)? {
        let path = route
            .prefix
            .strip_prefix("/_link/")
            .within("action prefix")?;
        let (namespace, name) = path.split_once('/').within("action prefix")?;
        endpoints.urls.insert(
            namespace.into(),
            format!(
                "http://127.0.0.1:{}/_link/url/{secret}/{namespace}",
                agent.proxy_port()
            ),
        );
        endpoints.actions.push(format!("{namespace} {name}"));
    }
    // Owner reads load settings without provider credentials. Describing
    // the client endpoint must not rebuild the credential-bearing backend
    // grant; the running proxy authenticates and enforces that grant.
    if models_unreachable(agent).is_none() {
        endpoints.urls.insert(
            "model".into(),
            link_model_contract::route::actions::url(agent.proxy_port(), &secret, false),
        );
        endpoints.actions.extend(
            link_model_contract::actions()
                .into_iter()
                .filter(|(_, action)| action.allows(Caller::Program, Surface::Route))
                .map(|(path, _)| path),
        );
    }
    Ok(endpoints)
}
/// Why the owner's `model` commands (`lnk agent model list`) can't reach
/// agent `agent`'s models, in Link's words with what fixes it, or none
/// when [`endpoints`] grants them: its proxy carries them, behind it or
/// beside it, but for a hosted model whose key its harness holds, whose
/// calls Link never sees.
pub(crate) fn models_unreachable(agent: &Settings) -> Option<link_format::Report> {
    if let Some(model) = agent.model.as_ref().filter(|model| !model.is_local()) {
        match agent.keys_wired() {
            Ok(true) => {}
            Ok(false) => return Some(held_by_its_harness(&agent.name, &model.provider)),
            Err(why) => return Some(why.into()),
        }
    }
    unreachable(&agent.name, agent.model.is_some())
}

/// Why agent `name`'s `model` commands have nothing to answer with: its
/// harness holds `provider`'s key and asks it directly.
fn held_by_its_harness(name: &str, provider: &str) -> link_format::Report {
    use link_format::{Name, Report, cmd, prose, sentence};
    let agent = Name::new("agent", name);
    Report::error(sentence!(
        "Link doesn't see the model calls {} makes.",
        &agent
    ))
    .why(prose!(
        "It holds its {} key itself and asks the provider directly, so its usage is on the \
             provider's own page. Link can answer once its proxy adds the key.",
        provider
    ))
    .next(
        cmd!("lnk agent secret wire --agent {}", &agent),
        "have the proxy add the key",
    )
    .next(cmd!("lnk agent show {}", &agent), "see its model")
}

/// [`models_unreachable`] for agent `name`, whether it has a model
/// (`model`).
fn unreachable(name: &str, model: bool) -> Option<link_format::Report> {
    use link_format::{Name, Report, cmd, prose, sentence};
    let agent = Name::new("agent", name);
    match model {
        true => None,
        false => Some(
            Report::error(sentence!("{} has no model yet.", &agent))
                .why(prose!(
                    "Its models are reached through the model it thinks with, which none is \
                     set for."
                ))
                .next(cmd!("lnk agent model set <model>"), "choose its model"),
        ),
    }
}

/// The answer of agent `agent`'s `model` action `path`, asked of its
/// proxy by the owner.
pub(crate) async fn of_model(
    agent: &Settings,
    path: &str,
    input: Value,
) -> Result<Value, link_format::Report> {
    use link_agent_contract::namespace::client;
    if let Some(unreachable) = models_unreachable(agent) {
        return Err(unreachable);
    }
    let endpoints = endpoints(agent)?;
    let answer = if agent.proxy_is_here() {
        client::call(&endpoints, path, input).await
    } else {
        let socket = agent.net_dir(agent.harness()).join("out.sock");
        // Its proxy makes the socket and starts with the agent: none there is
        // an agent that isn't running. Any other fault is the call's to say.
        if let Err(err) = std::fs::symlink_metadata(&socket)
            && err.kind() == std::io::ErrorKind::NotFound
        {
            let err = anyhow::Error::new(err).context("reaching its proxy's socket");
            return Err(crate::conversations::not_running(&err, &agent.name));
        }
        client::call_via_socket(&endpoints, path, input, &socket).await
    };
    answer.map_err(|err| unanswered(err, &agent.name))
}

/// `err` as the owner reads it: agent `name`'s proxy, which starts and
/// stops with the agent, answering no call is an agent that isn't running,
/// never a fault of Link's to report.
fn unanswered(err: anyhow::Error, name: &str) -> link_format::Report {
    let unreached = err.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<link_fetch::Error>(),
            Some(link_fetch::Error::Unreachable { sent: false, .. })
        )
    });
    match unreached {
        true => crate::conversations::not_running(&err, name),
        false => err.into(),
    }
}

pub(crate) async fn serve(started: &link_sandbox_route::bridge::Started) -> anyhow::Result<()> {
    let limits = link_sandbox_binding::Limits {
        name: "the agent action bridge",
        calls: 128,
        per_agent: 16,
        per_owner: 64,
        action_max: 1 << 20,
        action_wait: Duration::from_secs(10),
        answer_wait: Duration::from_secs(10),
    };
    link_sandbox_route::bridge::serve(
        started,
        &limits,
        Duration::from_secs(600),
        |who, call, stream| handle(who.agent, call, stream),
    )
    .await
}
async fn handle(
    identity: String,
    call: Call,
    mut stream: link_sandbox_binding::stream::Stream,
) -> anyhow::Result<()> {
    let grant: Grant = call.read_given(&identity)?;
    let To::Request { head } = call.to else {
        anyhow::bail!("agent actions take requests");
    };
    let request = RequestHead::parse(head.as_bytes()).map_err(anyhow::Error::msg)?;
    if call.route == WORK_ROUTE {
        return serve_work(identity, grant, request, stream).await;
    }
    let actions = link_agent_contract::actions();
    let (path, action) = action_registry::route(&actions, request.path(), Caller::Program)
        .within("unknown action route")?;
    ensure!(
        path == grant.action && action.bridge.as_deref() == Some("agent"),
        "wrong action grant"
    );
    let limits = action.limits.within("action has no limits")?;
    let acting = async {
        let input = body(&request, &mut stream, TOOL_MESSAGE_MAX).await?;
        let read = matches!(path, "agent show" | "notepad show" | "tool list");
        ensure!(
            request.method == if read { "GET" } else { "POST" },
            "wrong action method"
        );
        let input = if read {
            ensure!(input.is_empty(), "read actions have no body");
            match request.target.split_once('?') {
                None => json!({}),
                Some((_, "instructions=true")) if path == "agent show" => {
                    json!({"instructions":true})
                }
                _ => anyhow::bail!("unknown query"),
            }
        } else {
            ensure!(request.target == request.path(), "unexpected query");
            serde_json::from_slice(&input)?
        };
        // Asked at each call, never taken from the route, which is as
        // the agent's last start made it.
        let key = stream.proved_with();
        let mut calling = crate::reach::action(&grant.agent, &identity, &call.sandbox, key, path)?;
        if let Some(calling) = &mut calling {
            calling.vouches = grant.vouches;
        }
        let agent = Settings::load_without_keys(&grant.agent)?;
        ensure!(agent.key() == identity, "caller is another agent");
        // A program that leaves while its call asks takes the question with
        // it: checked first, so a yes that comes as it leaves runs nothing.
        let answer = tokio::select! {
            biased;
            () = link_sandbox_route::io::left(&mut stream) => {
                anyhow::bail!("the caller left before its action was done")
            }
            answer = execute(&agent, path, input, calling.as_ref()) => answer?,
        };
        let bytes = serde_json::to_vec(&answer)?;
        ensure!(bytes.len() <= limits.bytes, "answer too large");
        Ok::<_, anyhow::Error>(bytes)
    };
    let answer = match time_of(&grant.agent, limits.time_ms) {
        Ok(time) => tokio::time::timeout(time, acting).await,
        // Its settings can't be read, so its call is read whole and refused
        // by them, as any other: one left unread would cut its caller off.
        Err(err) => {
            link_format::daemon::warn!("reading how long an action has: {err:#}");
            tokio::time::timeout(Duration::from_millis(limits.time_ms), acting).await
        }
    };
    match answer {
        Ok(Ok(body)) => {
            stream.say(&Verdict::allowed(grant.action)).await?;
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",body.len()).as_bytes()).await?;
            stream.write_all(&body).await?;
            Ok(())
        }
        failed => {
            stream.say(&Verdict::refused(grant.action)).await?;
            // Only what it isn't granted is said to the sandbox.
            let why = match &failed {
                Ok(Err(err)) => err
                    .downcast_ref::<crate::reach::Refused>()
                    .map(|refused| format!("Link: {refused}\n")),
                _ => None,
            }
            .unwrap_or_default();
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{why}",
                        why.len()
                    )
                    .as_bytes(),
                )
                .await?;
            anyhow::bail!("agent action failed or was refused")
        }
    }
}

/// The body of `request`, of at most `max` bytes, read from `stream` before
/// anything refuses its call: one closed on with its body unread is cut off,
/// not told. One longer is refused with its first `max` read.
async fn body(
    request: &RequestHead<'_>,
    stream: &mut link_sandbox_binding::stream::Stream,
    max: usize,
) -> anyhow::Result<Vec<u8>> {
    let length = usize::try_from(request.length().map_err(anyhow::Error::msg)?)?;
    let mut body = vec![0; length.min(max)];
    stream.read_exact(&mut body).await?;
    ensure!(length <= max, "the request is too large");
    Ok(body)
}

/// [`action_time`] of agent `name`, read before its call is judged: so its
/// settings, if they're gone, are never made again.
fn time_of(name: &str, time_ms: u64) -> anyhow::Result<Duration> {
    action_time(&Settings::load_to_answer(name)?, time_ms)
}

/// How long an action of `agent`'s has, which may work for `time_ms`,
/// beside its owner's time to allow it.
fn action_time(agent: &Settings, time_ms: u64) -> anyhow::Result<Duration> {
    crate::namespaces::beside_question(agent, time_ms).map(Duration::from_millis)
}

/// One call on agent `grant.agent`'s work route, proved as `identity`:
/// answered over the machine's approvals as that agent, a refusal among
/// its answers; a call proved as any other agent, or
/// not a call, refused whole.
async fn serve_work(
    identity: String,
    grant: Grant,
    request: RequestHead<'_>,
    mut stream: link_sandbox_binding::stream::Stream,
) -> anyhow::Result<()> {
    let answer = async {
        let body = body(&request, &mut stream, WORK_CALL_MAX).await?;
        ensure!(
            request.method == "POST" && request.target == WORK_PREFIX,
            "the work route takes a POST of one call"
        );
        tokio::task::spawn_blocking(move || {
            let agent = worker_of(&grant, &identity, |name| {
                Ok(Settings::load_without_secrets(name)?.key())
            })?;
            let approvals = link_files::layout::Hidden::Approvals.try_path()?;
            anyhow::Ok(link_interactions::reached::serve(&approvals, agent, &body))
        })
        .await?
    }
    .await;
    match answer {
        Ok(body) => {
            stream.say(&Verdict::allowed(WORK_ROUTE)).await?;
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", body.len()).as_bytes()).await?;
            stream.write_all(&body).await?;
            Ok(())
        }
        Err(err) => {
            stream.say(&Verdict::refused(WORK_ROUTE)).await?;
            stream
                .write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await?;
            Err(err.context("the work route refused a call"))
        }
    }
}

/// The agent a work route's call asks about: the one `grant` names, by the
/// ID `key_of` finds for its name, which must be `identity`, the agent the
/// proxy proved. A grant of another route, or a call proved as another
/// agent, is refused.
fn worker_of<'a>(
    grant: &Grant,
    identity: &'a str,
    key_of: impl FnOnce(&str) -> anyhow::Result<String>,
) -> anyhow::Result<&'a str> {
    ensure!(grant.action == WORK_ROUTE, "wrong work grant");
    ensure!(key_of(&grant.agent)? == identity, "caller is another agent");
    Ok(identity)
}

/// Owner CLI, agent commands and proved routes all reach the same provider and approval check.
/// A route's call is `calling`'s: its namespace asks and pauses as that
/// sandbox, and checks what the agent may reach again after a question.
pub(crate) async fn execute(
    agent: &Settings,
    path: &str,
    input: Value,
    calling: Option<&Calling>,
) -> anyhow::Result<Value> {
    execute_with(agent, path, input, json!({}), Caller::Program, calling).await
}

/// [`execute`], with `meta` laid under the call's own `_meta`: what only
/// the owner's command line says, such as `lnk agent task list --all`
/// (`link.local/all`), which no model's call carries; and who made it,
/// `caller`. Only [`Caller::Owner`], the owner's own command line, skips
/// a provider's argument asks (a recurring schedule's): a route is
/// reached from inside the sandbox, by a harness or what runs in it, and
/// says whose it is, `calling`, which the owner's command line doesn't.
pub(crate) async fn execute_with(
    agent: &Settings,
    path: &str,
    input: Value,
    meta: Value,
    caller: Caller,
    calling: Option<&Calling>,
) -> anyhow::Result<Value> {
    let context = match path {
        "agent show" => Some("show"),
        "notepad show" => Some("notepad_show"),
        "tool list" => Some("tool_list"),
        _ => None,
    };
    if let Some(context) = context {
        return crate::context_mcp::context(agent, context, input);
    }
    let (namespace, name) = path.split_once(' ').within("action needs a namespace")?;
    let mut input = input;
    let mut meta = meta;
    number_given(namespace, path, &mut input, &mut meta)?;
    // Every provider-specific result is projected into the namespace's declared type.
    match path {
        "web fetch" => {
            let _: link_web_tool_contract::WebToolFetchArgs =
                serde_json::from_value(input.clone())?;
            // The agent's own `[tool.web]` (its part's size and hosts), as
            // its harness sends it with a model's call: never the caller's.
            meta["link.local/spec"] = serde_json::to_value(agent.spec()?.tool("web"))?;
        }
        "web search" => {
            let _: link_web_tool_contract::WebToolSearchArgs =
                serde_json::from_value(input.clone())?;
        }
        "agent send" => {
            let request: forms::Send = serde_json::from_value(input.clone())?;
            meta["link.local/thread"] = json!(request.thread);
            input
                .as_object_mut()
                .within("arguments must be object")?
                .remove("thread");
        }
        "cron create" => {
            let request: forms::Schedule = serde_json::from_value(input.clone())?;
            meta["link.local/thread"] = json!(request.thread);
            input
                .as_object_mut()
                .within("arguments must be object")?
                .remove("thread");
        }
        _ => {}
    }
    thread_given(namespace, path, &mut input, &mut meta)?;
    // The owner's comes from this command line, never from what a call
    // says of itself.
    if caller == Caller::Owner && delegates(path, &input) {
        let approvals = link_files::layout::Hidden::Approvals.try_path()?;
        let tools = owner_tools(agent, &input)?;
        owner_delegation(&approvals, &agent.key(), tools, &mut meta)?;
    }
    let answer = invoke_by(
        &crate::namespaces::file(agent, namespace),
        name,
        input,
        meta,
        caller,
        calling,
    )
    .await?;
    let structured = answer
        .get("structuredContent")
        .cloned()
        .unwrap_or(Value::Null);
    Ok(match path {
        "web fetch" => serde_json::to_value(
            serde_json::from_value::<link_web_tool_contract::Page>(structured)?,
        )?,
        "web search" => serde_json::to_value(serde_json::from_value::<
            link_web_tool_contract::Results,
        >(structured)?)?,
        "agent send" => serde_json::to_value(serde_json::from_value::<forms::Sent>(structured)?)?,
        "cron create" => {
            serde_json::to_value(serde_json::from_value::<forms::Scheduled>(structured)?)?
        }
        _ => answer,
    })
}

/// Whether an owner's command hands work to another: a task, or a message
/// to a teammate. A message to the owner hands over none, so it keeps the
/// chat it names, where the owner reads it.
fn delegates(path: &str, input: &Value) -> bool {
    match path {
        "task agent" => true,
        "agent send" => input["to"] != "owner",
        _ => false,
    }
}

/// Has the owner's own call to start work say what its harness would: the
/// newest number agent `agent` has, the owner's standing, a name of its
/// own and the only `tools` the work may use, when it says fewer.
fn owner_delegation(
    approvals: &Path,
    agent: &str,
    tools: Option<Vec<String>>,
    meta: &mut Value,
) -> anyhow::Result<()> {
    use link_connection_contract::access::{
        CALL_META, NUMBER_META, OWNER_CALL, OWNERS_META, STANDING_META, Standing, THREAD_META,
    };
    ensure!(
        meta[THREAD_META].as_str().is_some_and(|at| !at.is_empty()),
        "your own delegation needs the conversation it answers"
    );
    let number = link_interactions::stops::Stops::of(approvals, agent)?
        .make()?
        .number;
    meta[NUMBER_META] = json!(number);
    meta[STANDING_META] = json!(Standing::Owner);
    meta[OWNERS_META] = json!(true);
    meta[CALL_META] = json!(format!("{OWNER_CALL}{}", link_files::random_token()?));
    if let Some(tools) = tools {
        meta["link.local/tools"] = json!(tools);
    }
    Ok(())
}

/// An independent owner command has the agent's declared scope. An
/// explicit list narrows it; it does not claim an unavailable active
/// chat's private per-call tool list.
fn owner_tools(agent: &Settings, input: &Value) -> anyhow::Result<Option<Vec<String>>> {
    let Some(requested) = input.get("tools") else {
        return Ok(None);
    };
    let requested: Vec<String> = serde_json::from_value(requested.clone())?;
    let declared: forms::Tools =
        serde_json::from_value(crate::context_mcp::context(agent, "tool_list", json!({}))?)?;
    for tool in &requested {
        ensure!(
            !tool.is_empty()
                && tool.len() <= 128
                && tool
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)),
            "invalid owner tool name"
        );
        let available = match tool.split_once("__") {
            Some((name, action)) => declared.namespaces.iter().any(|namespace| {
                namespace.name == name
                    && (namespace.actions.is_empty()
                        || namespace
                            .actions
                            .iter()
                            .any(|candidate| candidate == action))
            }),
            None => {
                tool == link_agent::constants::MCP_CALL
                    && declared.namespaces.iter().any(|namespace| {
                        namespace
                            .actions
                            .iter()
                            .any(|action| action == link_agent::constants::MCP_CALL)
                    })
            }
        };
        ensure!(
            available,
            "owner delegation tool is outside the agent's declared scope"
        );
        if let Some((name, action)) = tool.split_once("__") {
            let file = crate::namespaces::file(agent, name);
            match std::fs::read(file) {
                Ok(bytes) => {
                    let namespace: link_sandbox_client::namespace::Namespace =
                        link_files::saved::parse_json(&bytes)?;
                    ensure!(
                        namespace
                            .actions
                            .get(action)
                            .is_some_and(|action| !action.unlisted),
                        "owner delegation cannot expose a harness-only action"
                    );
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(err).context("reading the owner delegation's declared tool scope");
                }
            }
        }
    }
    Ok(Some(requested))
}
/// Calls `action` of the namespace `file` for one of the agent's own tools,
/// passing on a call of that tool, `meta` as the sandbox's bridge held it to
/// its turn.
pub(crate) async fn invoke(
    file: &Path,
    action: &str,
    input: Value,
    meta: Value,
) -> anyhow::Result<Value> {
    invoke_by(file, action, input, meta, Caller::Agent, None).await
}

/// [`invoke`], for `caller`: the owner's own calls are said to the
/// namespace on its command line (`--by owner`), which nothing in a
/// sandbox can give it. Another's says whose it is, `calling`, in the
/// namespace's environment ([`serving`]), as the sandbox's bridge
/// does for its own sessions; with none, the namespace has this program's.
async fn invoke_by(
    file: &Path,
    action: &str,
    input: Value,
    meta: Value,
    caller: Caller,
    calling: Option<&Calling>,
) -> anyhow::Result<Value> {
    let program =
        link_core::find_module("sandbox").within("the sandbox module is not installed")?;
    let child = tokio::process::Command::from(serving::command(&program, file, caller, calling))
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut serving = Serving::of(child);
    let child = serving.child()?;
    // What it says when it fails, read beside its answer so neither
    // stream fills while the other is read.
    let mut stderr = child.stderr.take().within("namespace errors")?;
    let said = tokio::spawn(async move {
        let mut bytes = Vec::new();
        let _ = (&mut stderr)
            .take(TOOL_MESSAGE_MAX as u64)
            .read_to_end(&mut bytes)
            .await;
        // The rest is drained unread, so the namespace never blocks on it.
        link_format::Reported::reported(
            tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await,
            "drain the action's remaining errors",
        );
        bytes
    });
    let mut stdin = child.stdin.take().within("namespace input")?;
    for message in [
        json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"link-action","version":env!("CARGO_PKG_VERSION")}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":action,"arguments":input,"_meta":meta}}),
    ] {
        let mut bytes = serde_json::to_vec(&message)?;
        bytes.push(b'\n');
        stdin.write_all(&bytes).await?;
    }
    drop(stdin);
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .within("namespace output")?
        .take(TOOL_MESSAGE_MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .await?;
    ensure!(
        bytes.len() <= TOOL_MESSAGE_MAX,
        "namespace answer too large"
    );
    let ended = child.wait().await?;
    serving.ended();
    if !ended.success() {
        let said = said.await.unwrap_or_default();
        anyhow::bail!("{}", failed(&String::from_utf8_lossy(&said)));
    }
    for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
        let message: Value = serde_json::from_slice(line)?;
        if message["id"] == 1 {
            return answer(&message);
        }
    }
    anyhow::bail!("namespace returned no action answer")
}

/// Why a namespace that ended unsuccessfully failed: the first line of
/// what it printed, its own headline, else that it failed.
fn failed(said: &str) -> String {
    said.lines()
        .map(|line| line.trim().trim_start_matches('\u{2717}').trim())
        .find(|line| !line.is_empty())
        .map_or_else(
            || "namespace failed".to_string(),
            |reason| format!("namespace failed: {}", reason.trim_end_matches('.')),
        )
}

/// A namespace's refusal of one call, with the reason it gave: the
/// namespace's own words (a protocol error's message, or the text of a
/// tool answer marked an error), which a caller may pass on whole.
#[derive(Debug)]
pub(crate) struct Refused {
    /// Who refused: the namespace itself, or the provider behind it.
    pub(crate) by: &'static str,
    /// Why, as it said it; empty when it gave no reason.
    pub(crate) reason: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} refused action", self.by)?;
        if !self.reason.is_empty() {
            write!(f, ": {}", self.reason)?;
        }
        Ok(())
    }
}

impl std::error::Error for Refused {}

/// The result in the call's answer `message`, or its refusal with the
/// reason the namespace gave.
fn answer(message: &Value) -> anyhow::Result<Value> {
    if let Some(error) = message.get("error") {
        return Err(Refused {
            by: "namespace",
            reason: error["message"].as_str().unwrap_or_default().to_string(),
        }
        .into());
    }
    let result = message
        .get("result")
        .within("namespace returned no result")?;
    if result["isError"] == true {
        let reason = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        return Err(Refused {
            by: "provider",
            reason,
        }
        .into());
    }
    Ok(result.clone())
}

/// The `number` of the owner's message a chat's command is, as its harness
/// says it: taken out of the arguments and given as the call's, which their
/// stops are asked by. It lets no call name another conversation: the
/// sandbox's bridge holds each to the one being answered.
fn number_given(
    namespace: &str,
    path: &str,
    input: &mut Value,
    meta: &mut Value,
) -> anyhow::Result<()> {
    use link_connection_contract::access::{NUMBER_META, OWNERS_META};
    if (matches!(namespace, "task" | "cron") || path == "agent send")
        && let Some(number) = input
            .as_object_mut()
            .and_then(|input| input.remove("number"))
    {
        ensure!(number.is_u64(), "number must be a whole number");
        meta[NUMBER_META] = number;
        meta[OWNERS_META] = json!(true);
    }
    Ok(())
}

/// A conversation-scoped namespace's `thread`, as a terminal action
/// names it in its request: taken out of the arguments and given as the
/// call's conversation. Task, cron and the browser, whose page is each
/// conversation's own, are scoped by it.
fn thread_given(
    namespace: &str,
    path: &str,
    input: &mut Value,
    meta: &mut Value,
) -> anyhow::Result<()> {
    if matches!(namespace, "task" | "cron" | "browser")
        && !matches!(path, "cron create")
        && let Some(thread) = input
            .as_object_mut()
            .and_then(|input| input.remove("thread"))
    {
        ensure!(thread.is_string(), "thread must be a string");
        meta[link_connection_contract::access::THREAD_META] = thread;
    }
    Ok(())
}

#[cfg(test)]
mod thread_tests;

#[cfg(test)]
mod tests {
    /// `lnk agent model list` on an agent with no model yet says why in
    /// Link's words, never "action is outside the grant", and names what
    /// fixes it.
    #[test]
    fn model_commands_say_why_they_cant_reach_its_models() {
        let said = |report: link_format::Report| serde_json::to_string(&report).unwrap();
        assert!(super::unreachable("cdo", true).is_none());
        let none = said(super::unreachable("cdo", false).unwrap());
        assert!(none.contains("no model yet"), "{none}");
        assert!(none.contains(r#""model","set""#), "{none}");
        assert!(!none.contains("outside the grant"), "{none}");
    }

    /// An agent whose harness holds its key has no model route: its
    /// commands say why, and the one that gives it one, never a bare 403.
    #[test]
    fn model_commands_say_when_the_harness_holds_the_key() {
        let mut agent = link_agent::settings::Settings::new("cdo");
        agent.model = Some(link_harness_contract::harness::Model {
            provider: "anthropic".into(),
            ..Default::default()
        });
        agent.wire_keys = Some(true);
        assert!(super::models_unreachable(&agent).is_none());
        agent.wire_keys = Some(false);
        let report = super::models_unreachable(&agent).unwrap();
        let said = serde_json::to_string(&report).unwrap();
        assert!(!report.is_bug(), "{said}");
        assert!(said.contains("holds its anthropic key itself"), "{said}");
        assert!(said.contains(r#""agent","secret","wire""#), "{said}");
        // A model on this machine has no key to hold.
        agent.model.as_mut().unwrap().provider = "local".into();
        assert!(super::models_unreachable(&agent).is_none());
    }

    /// A model command of a stopped agent says it isn't running and how to
    /// start it, never a refused connection to report as Link's fault.
    #[tokio::test]
    async fn a_model_command_of_a_stopped_agent_says_to_start_it() {
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let nobody = taken.local_addr().unwrap();
        drop(taken);
        let endpoints = link_sandbox_client::namespace::Endpoints {
            urls: [("model".to_string(), format!("http://{nobody}/model"))].into(),
            actions: vec!["model usage".to_string()],
        };
        let refused = link_agent_contract::namespace::client::call(
            &endpoints,
            "model usage",
            serde_json::json!({}),
        )
        .await
        .unwrap_err();
        let report = super::unanswered(refused, "cdo");
        let said = serde_json::to_string(&report).unwrap();
        assert!(!report.is_bug(), "{said}");
        assert!(said.contains("isn't running"), "{said}");
        assert!(said.contains(r#""agent","start""#), "{said}");
        let other = super::unanswered(anyhow::anyhow!("its record is torn"), "cdo");
        assert!(other.is_bug());
    }
}
