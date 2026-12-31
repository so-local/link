//! One MCP server over a host-defined group of existing servers. Every
//! call retains the original server's confinement and approval policy.

use super::{
    Tool,
    handing::Unsent,
    load,
    metadata::Admission,
    route,
    session::{Session, Started},
    standing::hold_action,
    stopping, word,
};
use crate::bridges::reach::Reach;
use anyhow::ensure;
use link_format::WithinExt;
use link_sandbox_client::namespace::Namespace;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

mod answers;
mod calls;
mod keeping;
mod listing;
mod schema;
mod serving;
use answers::instructions;
use calls::{Call, Caller};
use schema::{check_arguments, selected};
pub use serving::serve;
pub(super) use serving::{inside, of};

#[cfg(test)]
mod calls_tests;
#[cfg(test)]
mod lifecycle_tests;

struct Peer {
    session: Arc<Session>,
    offered: BTreeMap<String, Value>,
    /// What its server tells a model of its tools (its `initialize`
    /// answer's `instructions`), kept for the namespace's own.
    instructions: Option<String>,
}

/// The providers open for the namespaces of one sandbox, each opened once
/// however many of them reach it, and ended with the last of them.
#[derive(Default)]
pub(super) struct Providers {
    /// Those open now, by name.
    open: tokio::sync::RwLock<BTreeMap<String, Arc<Peer>>>,
    /// Held while one opens, by its name, so none is started twice: why it
    /// last didn't, for those that waited on it.
    opening: std::sync::Mutex<BTreeMap<String, Arc<Opening>>>,
}

type Opening = tokio::sync::Mutex<Option<Unopened>>;

/// A provider that didn't open.
struct Unopened {
    at: std::time::Instant,
    /// What it was started as: defined anew, it's tried again at once.
    started: Started,
    why: String,
}

impl Providers {
    fn opening(&self, name: &str) -> Arc<Opening> {
        let mut opening = self.opening.lock().unwrap_or_else(|e| e.into_inner());
        opening.entry(name.into()).or_default().clone()
    }
}

struct Server {
    namespace: Namespace,
    /// Its providers' tools, as the sandbox that calls the namespace has
    /// them: its pause stops a call, and its questions are its own.
    tools: route::Tools,
    /// Its caller's reach, and the tool this namespace is granted as: none
    /// where no bridge serves it for a sandbox's session.
    reach: Option<(Reach, String)>,
    /// Whose its calls are, by the ID they're proved as, where it's told.
    agent: Option<String>,
    /// Whether each call was held to its turn already ([`serve`]).
    held: bool,
    providers: Arc<Providers>,
    /// The calls it's answering.
    answering: std::sync::Mutex<Vec<Arc<Call>>>,
    /// Whether a provider didn't open as the session began, so what the
    /// namespace said of itself lacks its words.
    lacking: std::sync::atomic::AtomicBool,
}

impl Server {
    /// The namespace `namespace`, serving calls `by` its caller: the
    /// sandbox named `caller` (the bridge's [`super::CALLER`]), or, with
    /// none, the owner's command line alone.
    fn new(namespace: Namespace, by: super::By, caller: Option<String>) -> anyhow::Result<Self> {
        let caller = match (caller, by) {
            (Some(caller), _) => {
                link_sandbox_client::check_name(&caller)?;
                caller
            }
            (None, super::By::Owner) => namespace.name.clone(),
            (None, _) => anyhow::bail!(
                "a namespace serves a sandbox only as its bridge starts it, \
                 told which sandbox calls (a shared namespace can't be told)"
            ),
        };
        let mut tools = route::Tools::new(&caller, namespace.dir.clone(), named(&namespace));
        tools.runtime = link_files::layout::Root::Runtime.try_path()?;
        tools.asking = namespace.asking.clone();
        tools.by = by;
        tools.desktop = link_sandbox_route::desktop::desktop();
        Ok(Self::over(namespace, tools, Arc::default()))
    }

    /// The namespace `namespace` for the sandbox whose `tools` these are,
    /// sharing `providers` with its others.
    fn within(namespace: Namespace, tools: &route::Tools, providers: Arc<Providers>) -> Self {
        let mut inner = route::Tools::new(&tools.sandbox, tools.dir.clone(), named(&namespace));
        inner.asks_as = tools.asks_as.clone();
        inner.runtime = tools.runtime.clone();
        inner.programs = tools.programs.clone();
        inner.asking = namespace.asking.clone();
        inner.by = tools.by;
        inner.desktop = tools.desktop.clone();
        inner.network = tools.network.clone();
        inner.room = tools.room.clone();
        inner.left = tools.left.clone();
        Self {
            // The bridge's tool route starts it, which held each call.
            held: true,
            ..Self::over(namespace, inner, providers)
        }
    }

    fn over(namespace: Namespace, tools: route::Tools, providers: Arc<Providers>) -> Self {
        Self {
            namespace,
            tools,
            reach: None,
            agent: None,
            held: false,
            providers,
            answering: Default::default(),
            lacking: Default::default(),
        }
    }

    fn answering(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Call>>> {
        self.answering.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn peer(&self, tool: &Tool) -> anyhow::Result<Peer> {
        let initialize = json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"link-namespace","version":env!("CARGO_PKG_VERSION")}}});
        let (session, answer) = route::start(&self.tools, tool, &initialize)
            .await
            .map_err(|(_, why)| anyhow::anyhow!(why))?;
        ensure!(
            answer.get("error").is_none(),
            "provider refused initialization"
        );
        let instructions = answer
            .pointer("/result/instructions")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        session
            .send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await?;
        let mut offered = BTreeMap::new();
        let mut cursor = None;
        let mut seen = std::collections::BTreeSet::new();
        for page in 0..16 {
            let mut message = json!({"jsonrpc":"2.0","id":page+1,"method":"tools/list"});
            if let Some(cursor) = &cursor {
                message["params"] = json!({"cursor":cursor});
            }
            let listed = session.request(&message).await?;
            ensure!(listed.get("error").is_none(), "provider refused discovery");
            session.keep_hints(&listed, page == 0);
            for tool in listed
                .pointer("/result/tools")
                .and_then(Value::as_array)
                .within("provider returned no tool list")?
            {
                let name = tool
                    .get("name")
                    .and_then(Value::as_str)
                    .within("a tool without a name")?;
                ensure!(
                    offered.insert(name.to_string(), tool.clone()).is_none(),
                    "duplicate provider tool"
                );
                ensure!(offered.len() <= 128, "provider listed too many tools");
            }
            cursor = listed
                .pointer("/result/nextCursor")
                .and_then(Value::as_str)
                .map(str::to_string);
            match &cursor {
                None => {
                    return Ok(Peer {
                        session,
                        offered,
                        instructions,
                    });
                }
                Some(cursor) => ensure!(
                    seen.insert(cursor.clone()),
                    "provider repeated discovery cursor"
                ),
            }
        }
        anyhow::bail!("provider discovery exceeded its page budget")
    }
    /// The providers open now, each provider in `wanted` not open yet
    /// opened first, 20 seconds each at most: one that didn't answer is
    /// tried again at the next listing or call that wants it, once
    /// [`crate::constants::TOOL_UNSTARTED`] is over. Each still
    /// unavailable is returned with why, and said on stderr.
    async fn peers(
        &self,
        wanted: std::collections::BTreeSet<String>,
    ) -> (BTreeMap<String, Arc<Peer>>, BTreeMap<String, String>) {
        self.sweep().await;
        // Nothing to open: no wait behind another listing's retry.
        {
            let open = self.providers.open.read().await;
            if wanted.iter().all(|name| open.contains_key(name)) {
                Self::touch(&open, &wanted);
                return (open.clone(), BTreeMap::new());
            }
        }
        let deadline =
            Duration::from_millis(self.namespace.timeout_ms).min(Duration::from_secs(20));
        let opened = futures_util::future::join_all(wanted.iter().map(|name| async move {
            // One opening of each, so two namespaces, or two listings,
            // never start a provider twice.
            let opening = self.providers.opening(name);
            let mut last = opening.lock().await;
            if self.providers.open.read().await.contains_key(name) {
                return None;
            }
            let tool = match load(&self.namespace.dir, name) {
                Ok(tool) => tool,
                Err(err) => return Some((name.clone(), format!("{err:#}"))),
            };
            let started = Started::of(&tool);
            if let Some(last) = &*last
                && last.at.elapsed() < crate::constants::TOOL_UNSTARTED
                && last.started == started
            {
                return Some((name.clone(), last.why.clone()));
            }
            let why = match tokio::time::timeout(deadline, self.peer(&tool)).await {
                Ok(Ok(peer)) => {
                    let mut open = self.providers.open.write().await;
                    open.insert(name.clone(), Arc::new(peer));
                    *last = None;
                    return None;
                }
                Ok(Err(err)) => format!("{err:#}"),
                Err(_) => format!("it didn't answer in {} seconds", deadline.as_secs()),
            };
            *last = Some(Unopened {
                at: std::time::Instant::now(),
                started,
                why: why.clone(),
            });
            Some((name.clone(), why))
        }))
        .await;
        let mut unavailable = BTreeMap::new();
        for (name, why) in opened.into_iter().flatten() {
            link_format::aside(
                link_format::Report::warning(link_format::sentence!(
                    "The namespace provider {} is unavailable.",
                    link_format::Name::new("provider", &name)
                ))
                .why(link_format::prose!(
                    "{}. It's tried again at the next listing or call after a few seconds.",
                    link_format::Foreign::new(&why)
                )),
            );
            unavailable.insert(name, why);
        }
        let open = self.providers.open.read().await;
        Self::touch(&open, &wanted);
        (open.clone(), unavailable)
    }

    /// Every provider the namespace's actions reach.
    fn reached(&self) -> std::collections::BTreeSet<String> {
        self.namespace
            .actions
            .values()
            .flat_map(|action| action.targets.values().map(|target| target.server.clone()))
            .collect()
    }

    /// Passes `message`, the call `call`, on to each target it names.
    async fn dispatch(&self, mut message: Value, call: &Call) -> anyhow::Result<Value> {
        let name = message
            .pointer("/params/name")
            .and_then(Value::as_str)
            .within("a call needs its action name")?;
        // Its own text, kept while the call is changed.
        let (name, action) = self
            .namespace
            .actions
            .get_key_value(name)
            .within("unknown namespace action")?;
        // Changed in place, never copied: it can be large.
        let arguments = message["params"]
            .as_object_mut()
            .within("a call's parameters are an object")?
            .entry("arguments")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .within("arguments must be an object")?;
        let kind = if action.select || action.targets.len() > 1 {
            arguments
                .remove("kind")
                .map(|kind| {
                    kind.as_str()
                        .map(str::to_string)
                        .within("kind must be a string")
                })
                .transpose()?
        } else {
            None
        };
        let targets = selected(action, kind.as_deref())?;
        let (peers, unavailable) = self
            .peers(targets.iter().map(|(_, t)| t.server.clone()).collect())
            .await;
        let mut results = Vec::new();
        // What the targets before answered is held as this one's is.
        let last = targets.len().saturating_sub(1);
        // As its caller said it, for each target that holds it to its turn.
        let said = message["params"].get("_meta").cloned();
        for (nth, (kind, target)) in targets.into_iter().enumerate() {
            ensure!(
                call.caller() == Caller::Waits,
                "the call was cancelled before all of it was made"
            );
            let Some(peer) = peers.get(&target.server) else {
                anyhow::bail!(
                    "the namespace provider {} is unavailable: {}",
                    target.server,
                    unavailable
                        .get(&target.server)
                        .map_or("it isn't open", String::as_str)
                );
            };
            let _using = peer.session.in_flight();
            let tool = load(&self.namespace.dir, &target.server)?;
            ensure!(
                peer.session.started == Started::of(&tool),
                "{} changed: reconnect the namespace",
                tool.name
            );
            ensure!(
                peer.offered.contains_key(&target.tool),
                "the server does not offer this action"
            );
            check_arguments(
                &message["params"]["arguments"],
                &peer.offered[&target.tool]["inputSchema"],
            )?;
            message["params"]["name"] = json!(target.tool);
            let whose = match self.held {
                true => Default::default(),
                false => {
                    let agent = self.agent.as_deref();
                    hold_action(&self.tools, agent, &tool, &mut message, &said)?
                }
            };
            let reviewed = route::gate(
                &self.tools,
                &tool,
                &peer.session,
                &target.tool,
                &mut message,
                call.is_unwanted(),
                &whose,
            )
            .await;
            let reviewed = match reviewed {
                Ok(reviewed) => reviewed,
                Err(why) => return answers::held_after(results, kind.clone(), why),
            };
            let admission = Admission {
                tools: &self.tools,
                tool: &tool,
                started: &peer.session.started,
                asked: Some(&target.tool),
                others: whose.asks,
                message: &message,
                reviewed,
                granted: Box::new(|| Box::pin(self.granted(name))),
                since: call.since,
            };
            // Cancelled first, so nothing is made for one nobody waits on.
            let handed = tokio::select! {
                biased;
                () = call.is_unwanted() => {
                    anyhow::bail!("the call was cancelled before {} had it", tool.name)
                }
                handed = peer.session.hand(&message, Some(admission)) => handed,
            };
            let answer = match handed {
                Ok(handed) => {
                    call.sent(&peer.session, handed.application.is_some());
                    if nth == last {
                        message = Value::Null;
                        call.delivered();
                    }
                    let answer = peer.session.answered(handed).await;
                    call.answered();
                    answer
                }
                Err(Unsent::Refused(err)) => {
                    return answers::held_after(results, kind.clone(), err);
                }
                Err(Unsent::Failed(err)) => Err(err),
            };
            let answer = match answer {
                Ok(answer) => answer,
                Err(err) => {
                    // A dispatched call is never replayed: even an ended
                    // server may have applied it before its answer was lost.
                    // Only the next call gets another provider session.
                    let mut open = self.providers.open.write().await;
                    if open
                        .get(&target.server)
                        .is_some_and(|held| Arc::ptr_eq(held, peer))
                    {
                        open.remove(&target.server);
                    }
                    return Err(err);
                }
            };
            ensure!(
                answer.get("error").is_none(),
                "{} answered the action with an error: {}",
                tool.name,
                answer["error"]
            );
            let (mut answer, held) = answer.into_parts();
            call.holds(held);
            results.push((kind.clone(), answer["result"].take()));
        }
        if results.len() == 1 {
            return Ok(results.remove(0).1);
        }
        Ok(answers::joined(results))
    }

    /// Whether its caller may still make the call `name`, by the tool this
    /// namespace is granted as.
    async fn granted(&self, name: &str) -> Result<(), String> {
        let Some((reach, granted)) = &self.reach else {
            return Ok(());
        };
        let named = std::slice::from_ref(granted);
        reach
            .still(&format!("tool {}", self.namespace.name), |now| {
                now.tool(granted, named) && now.call(granted, name)
            })
            .await
    }

    /// Answers `message`, the call `call`.
    async fn respond(&self, message: Value, call: &Call) -> anyhow::Result<Value> {
        let result = match message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "initialize" => {
                self.renew().await;
                let (peers, unavailable) = self.peers(self.reached()).await;
                self.lacking
                    .store(!unavailable.is_empty(), Ordering::Relaxed);
                let mut result = json!({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}},
                    "serverInfo": {"name": self.namespace.name, "version": env!("CARGO_PKG_VERSION")}});
                if let Some(instructions) = instructions(&self.namespace, &peers) {
                    result["instructions"] = json!(instructions);
                }
                result
            }
            "tools/list" => self.listed().await?,
            "tools/call" => self.dispatch(message, call).await?,
            "ping" => json!({}),
            _ => anyhow::bail!("unsupported namespace method"),
        };
        Ok(json!({"jsonrpc": "2.0", "id": call.id, "result": result}))
    }
}

#[cfg(test)]
mod server_tests;

/// The servers `namespace`'s actions reach.
fn named(namespace: &Namespace) -> Vec<String> {
    namespace
        .actions
        .values()
        .flat_map(|a| a.targets.values().map(|t| t.server.clone()))
        .collect()
}

#[cfg(test)]
mod tests;
