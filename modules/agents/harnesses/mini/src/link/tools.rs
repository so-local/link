//! A turn's Model Context Protocol (MCP) tools. Each server is initialized
//! and listed at the turn's start. The model sees `<server>__<tool>` names;
//! calls use the server's original name and carry Link's thread metadata.
//! Sessions end after the turn. A server that doesn't answer in time is
//! left out, and what each offers and answers is held to the limits every
//! harness that reads its own tools keeps ([`tool_limits`]).

use crate::core::{Answer, Call};
use anyhow::{Context, bail};
use link_harness_contract::agent_spec::Spec;
use link_harness_contract::harness::tool_limits;
use serde_json::{Value, json};

/// One tool discovered on a server. Its model-facing name includes the
/// server name to distinguish tools with the same name on different servers.
struct Tool {
    name: String,
    server: String,
    server_name: String,
    description: String,
    schema: Value,
    url: String,
    session: Option<String>,
}

/// Each server at `$LNK_TOOL_<NAME>`, by its name in lower case.
pub(crate) fn from_env() -> Vec<(String, String)> {
    link_secretive::process::variables(|name| name.starts_with("LNK_TOOL_"))
        .filter_map(|(key, url)| {
            let server = key.strip_prefix("LNK_TOOL_")?;
            Some((server.to_ascii_lowercase(), url))
        })
        .collect()
}

/// A turn's tools: each of its servers, a session started and its tools
/// listed at the turn's start, ended at its end. A server that doesn't
/// answer is left out of the turn.
pub(crate) struct Tools {
    tools: Vec<Tool>,
    sessions: Vec<(String, String)>,
    /// The agent's opinions: how much of an answer is kept, and how long a
    /// call may take.
    opinions: Spec,
}

impl Tools {
    /// Every server is asked at once, each for at most `start`.
    pub(crate) async fn open(
        client: &reqwest::Client,
        servers: Vec<(String, String)>,
        start: std::time::Duration,
        opinions: Spec,
    ) -> Self {
        let mut tools: Vec<Tool> = Vec::new();
        let mut sessions = Vec::new();
        let asked = servers.into_iter().map(|(server, url)| async move {
            let listed = match tokio::time::timeout(start, list(client, &url)).await {
                Ok(listed) => listed,
                Err(_) => Err(anyhow::anyhow!("it listed no tools in {start:?}")),
            };
            (server, url, listed)
        });
        let mut offered = 0;
        for (server, url, listed) in futures_util::future::join_all(asked).await {
            match listed {
                Ok((session, listed)) => {
                    if let Some(id) = &session {
                        sessions.push((url.clone(), id.clone()));
                    }
                    for tool in listed.iter().take(tool_limits::TOOLS_MAX) {
                        let mut tool = match taken(&server, tool) {
                            Ok(tool) => tool,
                            Err(why) => {
                                left_out(&format!("a tool of {server}'s"), &why);
                                continue;
                            }
                        };
                        if tools.iter().any(|t| t.name == tool.name) {
                            left_out(&tool.name, "another has its name");
                            continue;
                        }
                        let schema = tool.schema.to_string().len();
                        // A tool left out takes none of the room of the rest.
                        let size = tool.name.len() + tool.description.len() + schema;
                        if offered + size > tool_limits::OFFERED_MAX {
                            left_out(&tool.name, "the tools offered are too large together");
                            continue;
                        }
                        offered += size;
                        tool.url = url.clone();
                        tool.session = session.clone();
                        tools.push(tool);
                    }
                    if listed.len() > tool_limits::TOOLS_MAX {
                        let why = format!("it lists more than {}", tool_limits::TOOLS_MAX);
                        left_out(&format!("some of {server}'s tools"), &why);
                    }
                }
                Err(err) => left_out(&server, &format!("{err:#}")),
            }
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        Self {
            tools,
            sessions,
            opinions,
        }
    }

    pub(crate) fn restrict(&mut self, only: &[String]) {
        self.tools.retain(|tool| only.contains(&tool.name));
    }

    pub(crate) fn names(&self) -> Vec<&str> {
        self.tools.iter().map(|tool| tool.name.as_str()).collect()
    }

    /// What the model is offered.
    pub(crate) fn offered(&self) -> Vec<link_model_contract::chat::Tool> {
        self.tools
            .iter()
            .map(|t| link_model_contract::chat::Tool {
                name: t.name.clone(),
                description: t.description.clone(),
                schema: t.schema.clone(),
            })
            .collect()
    }

    /// `call`'s answer, as text: a tool it doesn't have, or an error, is
    /// an answer too, and so is one that took too long, or that a stop
    /// ended ([`crate::link::agent::Stop`]).
    pub(crate) async fn call_tool(
        &self,
        client: &reqwest::Client,
        call: &Call,
        meta: &Value,
        stop: &super::agent::Stop,
    ) -> Answer {
        let name = &call.name;
        if stop.asked() {
            return Answer {
                call: call.id.clone(),
                text: "Not called: the turn was stopped.".into(),
                failed: true,
                parts: Vec::new(),
            };
        }
        let Some(tool) = self.tools.iter().find(|t| t.name == *name) else {
            return Answer {
                call: call.id.clone(),
                text: format!("There is no tool {name}."),
                failed: true,
                parts: Vec::new(),
            };
        };
        let arguments = &call.arguments;
        let params = json!({"name": tool.server_name, "arguments": arguments, "_meta": meta});
        let most = tool_limits::call_timeout(&self.opinions, &tool.server);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let calling = numbered(
            client,
            &tool.url,
            tool.session.as_deref(),
            "tools/call",
            params,
            id,
        );
        let given_up = tokio::select! {
            called = tokio::time::timeout(most, calling) => match called {
                Ok(called) => Ok(called),
                Err(_) => Err(format!("it took more than {most:?}")),
            },
            () = stop.wait() => Err("the turn was stopped".to_string()),
        };
        let result = match given_up {
            Ok(called) => called,
            Err(why) => {
                // Its server is told, so it can stop working on it.
                let cancelled = cancel(client, tool, id, &why).await;
                link_format::Reported::reported(cancelled, "cancel a tool's call");
                Err(anyhow::anyhow!("{why}, and it may have run"))
            }
        };
        let (text, failed) = match result {
            Ok((result, _)) => (
                result["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                result["isError"].as_bool().unwrap_or(false),
            ),
            Err(err) => (format!("The tool failed: {err:#}"), true),
        };
        let kept = tool_limits::answer_max(&self.opinions, &tool.server);
        Answer {
            call: call.id.clone(),
            text: tool_limits::cut(text, kept),
            failed,
            parts: Vec::new(),
        }
    }

    /// Ends each session, waiting a moment at most for all of them.
    pub(crate) async fn close(self, client: &reqwest::Client) {
        let ending = self.sessions.into_iter().map(|(url, session)| {
            client
                .delete(url)
                .header("mcp-session-id", session)
                .timeout(CLOSE_WITHIN)
                .send()
        });
        for ended in futures_util::future::join_all(ending).await {
            link_format::Reported::reported(
                ended.map_err(reqwest::Error::without_url),
                "end a tool's session",
            );
        }
    }
}

/// The number of the next call: each has its own, for a server to know
/// which is cancelled.
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(LISTED + 1);

/// The number of a request that's never cancelled.
const LISTED: u64 = 1;

/// Tells `tool`'s server that call `id` is over, for `why`.
async fn cancel(
    client: &reqwest::Client,
    tool: &Tool,
    id: u64,
    why: &str,
) -> Result<(), reqwest::Error> {
    let params = json!({"requestId": id, "reason": why});
    let told = notice(
        client,
        &tool.url,
        tool.session.as_deref(),
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": params}),
    );
    let answered = told.timeout(CLOSE_WITHIN).send().await;
    answered
        .and_then(reqwest::Response::error_for_status)
        .map(|_| ())
        .map_err(reqwest::Error::without_url)
}

/// How long a tool server has to take a cancelled call, or end a session.
const CLOSE_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// Says in the log that `what` isn't offered this turn.
fn left_out(what: &str, why: &str) {
    link_format::daemon::warn!("{} left out of this turn: {why}", link_format::clean(what));
}

/// `tool` as server `server` listed it, by a name every provider takes,
/// or why it's left out.
fn taken(server: &str, tool: &Value) -> Result<Tool, String> {
    let Some(server_name) = tool["name"].as_str() else {
        return Err("it has no name".into());
    };
    let full = format!("{server}__{server_name}");
    if full.chars().count() > tool_limits::NAME_MAX {
        let most = tool_limits::NAME_MAX;
        return Err(format!("its name is over {most} characters"));
    }
    let schema = match &tool["inputSchema"] {
        schema @ Value::Object(_) => schema.clone(),
        _ => json!({"type": "object"}),
    };
    let size = schema.to_string().len();
    if size > tool_limits::SCHEMA_MAX {
        return Err(format!("its schema is {size} bytes"));
    }
    let description = tool["description"].as_str().unwrap_or_default();
    Ok(Tool {
        name: tool_limits::plain_name(&full),
        server: server.to_string(),
        server_name: server_name.to_string(),
        description: tool_limits::cut(description.to_string(), tool_limits::DESCRIPTION_MAX),
        schema,
        url: String::new(),
        session: None,
    })
}

/// A session with the server at `url`, and its tools.
async fn list(client: &reqwest::Client, url: &str) -> anyhow::Result<(Option<String>, Vec<Value>)> {
    let start = json!({"protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "lnk-mini-harness", "version": env!("CARGO_PKG_VERSION")}});
    let (_, session) = mcp(client, url, None, "initialize", start).await?;
    let initialized = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    notice(client, url, session.as_deref(), initialized)
        .send()
        .await?;
    let (listed, _) = mcp(client, url, session.as_deref(), "tools/list", json!({})).await?;
    let tools = listed["tools"].as_array().cloned().unwrap_or_default();
    Ok((session, tools))
}

/// `message`, to send to the MCP server at `url`, in its `session`.
fn notice(
    client: &reqwest::Client,
    url: &str,
    session: Option<&str>,
    message: Value,
) -> reqwest::RequestBuilder {
    let request = client
        .post(url)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(message.to_string());
    match session {
        Some(session) => request.header("mcp-session-id", session),
        None => request,
    }
}

/// `method` with `params`, to the MCP server at `url`: its result, and
/// the session it names.
async fn mcp(
    client: &reqwest::Client,
    url: &str,
    session: Option<&str>,
    method: &str,
    params: Value,
) -> anyhow::Result<(Value, Option<String>)> {
    numbered(client, url, session, method, params, LISTED).await
}

/// [`mcp`], its request numbered `id`.
async fn numbered(
    client: &reqwest::Client,
    url: &str,
    session: Option<&str>,
    method: &str,
    params: Value,
    id: u64,
) -> anyhow::Result<(Value, Option<String>)> {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    let response = notice(client, url, session, message)
        .send()
        .await
        .map_err(|err| anyhow::anyhow!("reaching it: {}", err.without_url()))?;
    if !response.status().is_success() {
        bail!("{method} was answered {}", response.status());
    }
    let session = response
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or(session.map(str::to_string));
    let streamed = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let body = response.bytes().await?;
    // Server-sent events: the one that answers.
    let answer = match streamed {
        true => link_connection_contract::SseLines::default()
            .push(&body)
            .iter()
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .find(|event| event.get("id").is_some())
            .context("no answer in its stream")?,
        false => serde_json::from_slice(&body)?,
    };
    if let Some(why) = answer["error"]["message"].as_str() {
        bail!("{}", link_format::clean(why));
    }
    Ok((answer["result"].clone(), session))
}
