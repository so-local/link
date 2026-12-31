//! The agent's scheduler, asked for its jobs as its owner asks it.

use std::process::Stdio;

use anyhow::Context;
use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use crate::constants::LISTING;

/// Asks the scheduler its `task` action `action` of `input`.
pub(super) trait Jobs: Send + Sync {
    fn ask<'a>(&'a self, action: &'a str, input: Value) -> BoxFuture<'a, anyhow::Result<Value>>;
}

/// A job, as the scheduler lists it.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Job {
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) thread: String,
    #[serde(default)]
    pub(super) text: String,
    #[serde(default)]
    pub(super) next: Value,
    /// How it ended: none, it hasn't.
    #[serde(default)]
    pub(super) ended: Value,
}

/// What the scheduler lists at once.
#[derive(Clone, Debug, Default, Deserialize)]
pub(super) struct Listed {
    pub(super) jobs: Vec<Job>,
    /// How many more there are.
    #[serde(default)]
    pub(super) cut: u64,
}

impl Job {
    pub(super) fn is_subagent(&self) -> bool {
        self.kind == "task"
    }

    pub(super) fn is_over(&self) -> bool {
        !self.ended.is_null()
    }
}

/// Every job of the agent's, or with `of` those of that conversation: what
/// it's sent, and each subagent below it.
pub(super) async fn listed(jobs: &dyn Jobs, of: Option<&str>) -> anyhow::Result<Listed> {
    let asked = match of {
        Some(thread) => json!({"thread": thread}),
        None => json!({}),
    };
    let answer = jobs.ask("list", asked).await?;
    let said = &answer["structuredContent"];
    let said = match said.get("results") {
        Some(results) => &results["schedule"],
        None => said,
    };
    Listed::deserialize(said).context("the scheduler's list isn't one of jobs")
}

/// Ends the job `id`, asked as `thread`, a conversation it's one of.
pub(super) async fn stop(jobs: &dyn Jobs, id: &str, thread: &str) -> anyhow::Result<()> {
    let asked = json!({"kind": "schedule", "id": id, "thread": thread});
    jobs.ask("stop", asked).await.map(drop)
}

/// The scheduler, asked through `lnk agent task`.
pub(super) struct Lnk {
    agent: String,
}

impl Lnk {
    pub(super) fn of(agent: &str) -> Self {
        Self {
            agent: agent.into(),
        }
    }

    async fn asked(&self, action: &str, input: Value) -> anyhow::Result<Value> {
        let mut child = tokio::process::Command::from(link_core::lnk())
            .args(["agent", "task", action, "--agent", &self.agent, "--json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("running lnk agent task {action}"))?;
        let mut stdin = child.stdin.take().context("its input")?;
        stdin.write_all(input.to_string().as_bytes()).await?;
        drop(stdin);
        let out = child.wait_with_output().await?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr);
            anyhow::bail!(
                "{}",
                link_format::clean(why.trim().lines().last().unwrap_or("it was refused"))
            );
        }
        serde_json::from_slice(&out.stdout)
            .with_context(|| format!("reading what the scheduler answered to {action}"))
    }
}

impl Jobs for Lnk {
    fn ask<'a>(&'a self, action: &'a str, input: Value) -> BoxFuture<'a, anyhow::Result<Value>> {
        Box::pin(async move {
            tokio::time::timeout(LISTING, self.asked(action, input))
                .await
                .map_err(|_| anyhow::anyhow!("the scheduler didn't answer in time"))?
        })
    }
}
