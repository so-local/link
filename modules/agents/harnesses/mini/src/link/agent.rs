//! One prompt through the harness: serialize turns within a thread, read
//! its history, discover allowed tools, ask the model, answer tool calls,
//! and save the final answer. Model and MCP wire details live in their
//! own modules so the loop below shows the harness's job.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use link_harness_contract::harness::tool_limits;
use serde_json::json;
use tokio::sync::mpsc;

use crate::core::Ended;

use super::{
    model, threads,
    tools::{self, Tools},
};

/// A turn's stop, as its client asks for it (ACP's `session/cancel`).
#[derive(Clone)]
pub(crate) struct Stop(tokio::sync::watch::Receiver<bool>);

impl Stop {
    pub(crate) fn asked(&self) -> bool {
        *self.0.borrow()
    }

    /// Until it's asked for: for ever when it never is.
    pub(crate) async fn wait(&self) {
        let mut asked = self.0.clone();
        if asked.wait_for(|asked| *asked).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Why a stopped turn ended.
#[derive(Debug)]
pub(crate) struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the turn was stopped")
    }
}

impl std::error::Error for Stopped {}

/// How long a stopped model request has to hand over what it said so far.
const STOP_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) struct Harness {
    client: reqwest::Client,
    tools_from_env: bool,
    /// One turn at a time per thread.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Each thread's MCP servers, as its session was given them.
    servers: Mutex<HashMap<String, Vec<(String, String)>>>,
    /// How long a turn waits for a server to list its tools.
    start: std::time::Duration,
    /// Each thread's turns a client may stop, running or waiting.
    stops: Mutex<HashMap<String, Vec<tokio::sync::watch::Sender<bool>>>>,
}

impl Harness {
    pub(crate) fn new(tools_from_env: bool) -> Self {
        Self {
            client: reqwest::Client::new(),
            tools_from_env,
            turns: Mutex::default(),
            servers: Mutex::default(),
            start: tool_limits::OPEN_TIMEOUT,
            stops: Mutex::default(),
        }
    }
    /// Remember the MCP servers supplied when a session opens or resumes.
    pub(crate) fn given(
        &self,
        thread: &str,
        servers: &[agent_client_protocol::schema::v1::McpServer],
    ) {
        self.servers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(thread.to_string(), super::acp::http(servers));
    }

    /// A turn of `thread` about to run, for a stop to reach.
    pub(crate) fn stoppable(&self, thread: &str) -> Stop {
        let (stop, asked) = tokio::sync::watch::channel(false);
        let mut stops = self.stops.lock().unwrap_or_else(|e| e.into_inner());
        // Those of turns over are let go as others come.
        stops.retain(|_, stops| {
            stops.retain(|stop| stop.receiver_count() > 0);
            !stops.is_empty()
        });
        stops.entry(thread.to_string()).or_default().push(stop);
        Stop(asked)
    }

    /// Stop the turns of `thread` under way: what each waits for ends, a
    /// model's answer or a tool's, and its conversation can go on.
    pub(crate) fn cancel(&self, thread: &str) {
        let stops = self.stops.lock().unwrap_or_else(|e| e.into_inner());
        for stop in stops.get(thread).into_iter().flatten() {
            stop.send_replace(true);
        }
    }

    /// Answer one message using the thread's history and allowed tools.
    /// Stream text through `pieces` and persist the completed answer.
    pub(crate) async fn turn(
        &self,
        options: &super::acp::Options,
        thread: &str,
        message: &str,
        said: link_connection_contract::acp::Said,
        pieces: mpsc::Sender<String>,
        stop: Stop,
    ) -> anyhow::Result<()> {
        let (requested_tools, hops) = (said.tools, said.hops);
        // Its sender's standing, at most its firing's.
        let standing = link_connection_contract::access::standing_from(said.from.as_deref());
        let standing = said.standing.map_or(standing, |cap| standing.at_most(cap));
        let lock = self
            .turns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(thread.to_string())
            .or_default()
            .clone();
        let _turn = lock.lock().await;
        if stop.asked() {
            return Err(Stopped.into());
        }
        if let Some(only) = requested_tools {
            threads::narrow(thread, only)?;
        }
        let only = threads::tools(thread)?;
        let messages = threads::read(thread)?;
        crate::runtime::conversation::check_complete(&messages)?;
        let instructions = match &options.instructions {
            Some(path) => crate::runtime::instructions::read_instructions(path)?,
            None => String::new(),
        };
        threads::append(thread, "user", message)?;
        let messages = threads::replayed(threads::read(thread)?, &link_spec::follow::replayed);
        let servers = match self.tools_from_env {
            true => tools::from_env(),
            false => (self.servers.lock().unwrap_or_else(|e| e.into_inner()))
                .get(thread)
                .cloned()
                .unwrap_or_default(),
        };
        let mut tools = tokio::select! {
            tools = Tools::open(&self.client, servers, self.start, options.opinions.clone()) => tools,
            () = stop.wait() => return Err(Stopped.into()),
        };
        if let Some(only) = only {
            tools.restrict(&only);
        }
        // Where each call is made: this thread, its hops, its tools, and
        // the standing of the message it answers.
        let names = tools.names();
        let meta = json!({"link.local/thread": thread, "link.local/hops": hops,
            "link.local/tools": names, "link.local/standing": standing});
        let offered = tools.offered();
        let request = model::Request {
            client: &self.client,
            model: &options.model,
            known: options.model_facts.as_ref(),
            window: options.window,
            instructions: &instructions,
            tools: &offered,
            pieces: &pieces,
            thread,
            stop: stop.0.clone(),
        };
        let request = &request;
        let stop = &stop;
        let tools_ref = &tools;
        let client = &self.client;
        let meta = &meta;
        let answer = crate::core::run_turn(
            messages,
            super::defaults().rounds,
            |messages| async move {
                if stop.asked() {
                    return Err(Stopped.into());
                }
                let asking = request.ask_model(&messages);
                // What it said so far comes with the end of its stream; one
                // that hasn't begun to answer is let go.
                let gone = async {
                    stop.wait().await;
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the time a stopped answer is given to end by itself"
                    )]
                    tokio::time::sleep(STOP_WITHIN).await;
                };
                tokio::select! {
                    answered = asking => answered,
                    () = gone => Err(Stopped.into()),
                }
            },
            |call| async move { tools_ref.call_tool(client, &call, meta, stop).await },
            |message| threads::append_message(thread, message),
        )
        .await;
        tools.close(&self.client).await;
        match answer {
            Err(_) if stop.asked() => Err(Stopped.into()),
            answer => {
                let why = match answer? {
                    Ended::Answered => return Ok(()),
                    Ended::Cut(why) => why.to_string(),
                    Ended::Rounds => {
                        let why = rounds_made(super::defaults().rounds);
                        threads::append(thread, "assistant", &why)?;
                        why
                    }
                };
                if pieces.send(format!("\n\n{why}")).await.is_err() {
                    link_format::aside_failed("send to a listener", &"nothing is listening");
                }
                Ok(())
            }
        }
    }
}

/// What ends a turn that made `rounds` rounds of calls, as many as it may.
fn rounds_made(rounds: u32) -> String {
    format!(
        "[Link: this turn ended here, after {rounds} rounds of tool calls, the most it makes. \
         What they answered is kept: send a message to go on.]"
    )
}

#[cfg(test)]
#[path = "../../tests/link/agent.rs"]
mod tests;
