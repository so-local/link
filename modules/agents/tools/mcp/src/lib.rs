//! Link MCP: one tool, `lnk`, which runs any Local Link command as the
//! owner. A transport over the installed `lnk`, never a second command
//! implementation.
pub mod cli;
pub mod transport;

use anyhow::{Context, ensure};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Session limits and instructions, kept beside the transport that uses
/// them.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub calls: usize,
    pub message_max: u64,
    pub answer_max: u64,
    pub time_ms: u64,
    pub protocol_version: String,
    pub instructions: String,
}

pub static SETTINGS: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("../settings.toml")).expect("checked MCP settings")
});

/// The one call a model makes, as `actions.toml` declares it.
pub const TOOLS: &str = include_str!(concat!(env!("OUT_DIR"), "/tools.json"));

/// The tools `tools/list` offers: the one call, which needs no fill.
pub fn offered() -> anyhow::Result<Value> {
    link_actions::tools::offer(TOOLS, &link_actions::tools::Fills::default())
}

/// A call's words: the command line split as a shell splits words, with
/// no shell, and a leading `lnk` dropped, since a model often writes it.
pub fn words(command: &str) -> anyhow::Result<Vec<String>> {
    let mut words = shlex::split(command).context("the command line has an unclosed quote")?;
    if words.first().is_some_and(|word| word == "lnk") {
        words.remove(0);
    }
    ensure!(!words.is_empty(), "the command line is empty");
    Ok(words)
}

/// Answers one JSON-RPC line, or nothing for a notification.
pub async fn answer(line: &str) -> Option<Value> {
    let message: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return Some(error(Value::Null, -32700, "Invalid JSON")),
    };
    if !message.is_object()
        || message["jsonrpc"] != "2.0"
        || !message["method"].is_string()
        || message
            .get("params")
            .is_some_and(|params| !params.is_object())
        || message
            .get("id")
            .is_some_and(|id| !id.is_null() && !id.is_string() && !id.is_i64())
    {
        return Some(error(Value::Null, -32600, "Invalid JSON-RPC request"));
    }
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": SETTINGS.protocol_version,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "link", "version": env!("CARGO_PKG_VERSION")},
            "instructions": SETTINGS.instructions,
        }),
        "ping" => json!({}),
        "tools/list" => match offered() {
            Ok(tools) => json!({"tools": tools}),
            Err(err) => return Some(error(id, -32603, &err.to_string())),
        },
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let input = params.get("arguments").cloned().unwrap_or(json!({}));
            if let Err(refusal) = cli::check_call(name, &input) {
                return Some(error(id, -32602, &refusal.to_string()));
            }
            let call: cli::McpRunArgs = match serde_json::from_value(input) {
                Ok(call) => call,
                Err(err) => return Some(error(id, -32602, &err.to_string())),
            };
            let (command, stdin) = (call.command.as_str(), call.stdin.as_deref());
            let words = match words(command) {
                Ok(words) => words,
                Err(err) => return Some(error(id, -32602, &err.to_string())),
            };
            match run(&words, stdin).await {
                Ok(answer) => answer,
                Err(err) => {
                    json!({"isError": true, "content": [{"type": "text", "text": err.to_string()}]})
                }
            }
        }
        _ => return Some(error(id, -32601, "Unknown method")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Runs `lnk` with `words`, its standard input `stdin` or nothing, and
/// answers what it printed and how it ended.
async fn run(words: &[String], stdin: Option<&str>) -> anyhow::Result<Value> {
    let mut command = link_core::lnk();
    command
        .args(words)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut exits = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::child())?;
    let mut child = link_secretive::process::OwnedChild::spawn(&mut command)?;
    let input = child.child().stdin.take();
    let stdout = std::os::fd::OwnedFd::from(
        child
            .child()
            .stdout
            .take()
            .context("missing command stdout")?,
    );
    let stderr = std::os::fd::OwnedFd::from(
        child
            .child()
            .stderr
            .take()
            .context("missing command stderr")?,
    );
    let mut stdout =
        tokio::fs::File::from_std(std::fs::File::from(stdout)).take(SETTINGS.answer_max + 1);
    let mut stderr =
        tokio::fs::File::from_std(std::fs::File::from(stderr)).take(SETTINGS.answer_max + 1);
    let feed = async move {
        if let (Some(input), Some(text)) = (input, stdin) {
            let mut input =
                tokio::fs::File::from_std(std::fs::File::from(std::os::fd::OwnedFd::from(input)));
            input.write_all(text.as_bytes()).await?;
        }
        Ok::<_, std::io::Error>(())
    };
    let status = async move {
        while !child.exited()? {
            exits
                .recv()
                .await
                .context("child exit observer closed")
                .map_err(std::io::Error::other)?;
        }
        child.finish()
    };
    let (_, status, out, err) =
        tokio::time::timeout(Duration::from_millis(SETTINGS.time_ms), async {
            tokio::try_join!(
                feed,
                status,
                bounded(&mut stdout, SETTINGS.answer_max),
                bounded(&mut stderr, SETTINGS.answer_max)
            )
        })
        .await
        .context("the command passed its time limit and was stopped")??;
    Ok(content(
        &String::from_utf8_lossy(&out),
        &String::from_utf8_lossy(&err),
        status.code(),
    ))
}

async fn bounded(
    mut input: impl tokio::io::AsyncRead + Unpin,
    max: u64,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes).await?;
    if bytes.len() as u64 > max {
        return Err(std::io::Error::other(
            "the command printed more than the tool keeps",
        ));
    }
    Ok(bytes)
}

/// What a call answers: what the command printed, and its exit status
/// when it failed, so a model reads a failure as one.
fn content(out: &str, err: &str, code: Option<i32>) -> Value {
    let mut text = String::from(out);
    if !err.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&link_format::clean(err));
    }
    let failed = code != Some(0);
    if failed {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&match code {
            Some(code) => format!("(exit status {code})"),
            None => "(stopped by a signal)".into(),
        });
    }
    json!({"isError": failed, "content": [{"type": "text", "text": text}]})
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
