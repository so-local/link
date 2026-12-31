//! Link MCP: one tool, `lnk`, which runs any Local Link command as the
//! owner. A transport over the installed `lnk`, never a second command
//! implementation.
pub mod cli;
pub mod transport;

use anyhow::{Context, ensure};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Session limits, kept beside the transport that uses
/// them.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub calls: usize,
    pub message_max: u64,
    pub answer_max: u64,
    pub time_ms: u64,
    pub stop_ms: u64,
    pub leave_ms: u64,
    pub own_words: Vec<String>,
    pub registry_ms: u64,
    pub protocol_version: String,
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
    answer_until(line, std::future::pending()).await
}

/// [`answer`], its command told to stop once `cancelled` is done.
async fn answer_until(line: &str, cancelled: impl Future<Output = ()>) -> Option<Value> {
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
        }),
        "ping" => json!({}),
        "tools/list" => match offered() {
            Ok(tools) => json!({"tools": tools}),
            Err(err) => return Some(error(id, -32603, &format!("{err:#}"))),
        },
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let input = params.get("arguments").cloned().unwrap_or(json!({}));
            if let Err(refusal) = cli::check_call(name, &input) {
                return Some(error(id, -32602, &refusal.to_string()));
            }
            let call: cli::McpRunArgs = match serde_json::from_value(input) {
                Ok(call) => call,
                Err(err) => return Some(error(id, -32602, &format!("{err:#}"))),
            };
            let (command, stdin) = (call.command.as_str(), call.stdin.as_deref());
            let words = match words(command) {
                Ok(words) => words,
                Err(err) => return Some(error(id, -32602, &format!("{err:#}"))),
            };
            match run(&words, stdin, cancelled).await {
                Ok(answer) => answer,
                Err(err) => {
                    json!({"isError": true, "content": [{"type": "text", "text": format!("{err:#}")}]})
                }
            }
        }
        _ => return Some(error(id, -32601, "Unknown method")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// Runs `lnk` with `words`, its standard input `stdin` or nothing, and
/// answers what it printed and how it ended. Once `cancelled` is done, or
/// past its time limit, it's told to stop as Ctrl-C tells it, so it can stop
/// what it began elsewhere, such as another agent's turn. It's ended with all
/// it runs once it has, or `stop_ms` later.
async fn run(
    words: &[String],
    stdin: Option<&str>,
    cancelled: impl Future<Output = ()>,
) -> anyhow::Result<Value> {
    // The one command the agent typed says so.
    let mut command = link_core::lnk_for_caller();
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
    let stdout = tokio::fs::File::from_std(std::fs::File::from(stdout));
    let stderr = tokio::fs::File::from_std(std::fs::File::from(stderr));
    let feed = async move {
        if let (Some(input), Some(text)) = (input, stdin) {
            let mut input =
                tokio::fs::File::from_std(std::fs::File::from(std::os::fd::OwnedFd::from(input)));
            let fed = async {
                input.write_all(text.as_bytes()).await?;
                input.flush().await
            };
            match fed.await {
                // It ended, or closed its input, with some unread, which is
                // its own choice: its answer says how it went.
                Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {}
                fed => fed?,
            }
        }
        Ok::<_, std::io::Error>(())
    };
    let stop = tokio::sync::Notify::new();
    let stopping = &stop;
    let status = async move {
        while !child.exited()? {
            tokio::select! {
                exit = exits.recv() => exit
                    .context("child exit observer closed")
                    .map_err(std::io::Error::other)?,
                () = stopping.notified() => child.interrupt()?,
            }
        }
        child.finish()
    };
    let ran = async {
        tokio::try_join!(
            feed,
            status,
            bounded(stdout, SETTINGS.answer_max),
            bounded(stderr, SETTINGS.answer_max)
        )
    };
    let mut ran = std::pin::pin!(ran);
    let limit = Duration::from_millis(SETTINGS.time_ms);
    let why = tokio::select! {
        ran = tokio::time::timeout(limit, &mut ran) => match ran {
            Ok(ran) => {
                let (_, status, out, err) = ran?;
                return content(out, err, status.code(), links_own(words).await);
            }
            Err(_) => "the command passed its time limit and was stopped",
        },
        () = cancelled => "the call was cancelled, so the command was stopped",
    };
    stop.notify_one();
    let grace = Duration::from_millis(SETTINGS.stop_ms);
    match tokio::time::timeout(grace, ran).await {
        Ok(ended) => drop(ended?),
        Err(_) => link_format::aside_failed(
            "stop a command that was told to",
            &"it was still running, so it was ended",
        ),
    }
    anyhow::bail!(why)
}

/// Whether `words`, a command line, prints only Local Link's own words:
/// its manual, or the help of a command it declares.
async fn links_own(words: &[String]) -> bool {
    if is_manual(words) {
        return true;
    }
    let Some(command) = helped(words) else {
        return false;
    };
    if command.is_empty() {
        return true;
    }
    // Asked each time: an upgrade changes the commands under this server.
    let limit = Duration::from_millis(SETTINGS.registry_ms);
    let declared = declared(link_core::lnk(), limit).await;
    match declared {
        Ok(commands) => commands.contains(&command),
        Err(err) => {
            // Marked, as whatever isn't known to be Link's is.
            link_format::aside_failed("read Local Link's commands", &format!("{err:#}"));
            false
        }
    }
}

fn is_manual(words: &[String]) -> bool {
    words
        .first()
        .is_some_and(|word| SETTINGS.own_words.contains(word))
}

/// The words `--help` ends, when it ends the line: a command's name, if
/// it's the command's own help. With any other word between, `--help` may
/// be one the command passes to another program.
fn helped(words: &[String]) -> Option<String> {
    let (last, command) = words.split_last()?;
    (last == "--help").then(|| command.join(" "))
}

/// Every command and group of commands Local Link declares, as `lnk`
/// tells them within `limit`.
async fn declared(
    mut lnk: std::process::Command,
    limit: Duration,
) -> anyhow::Result<std::collections::BTreeSet<String>> {
    link_component::asking(&mut lnk).arg("--link-registry");
    let output = tokio::process::Command::from(lnk)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(limit, output)
        .await
        .context("it didn't answer in time")??;
    ensure!(
        output.status.success(),
        "it said: {}",
        link_format::clean(String::from_utf8_lossy(&output.stderr).trim())
    );
    Ok(link_component::parse_registry(&output.stdout)?
        .into_values()
        .flat_map(|component| component.commands.into_keys())
        .collect())
}

/// What a command printed on one stream: its first `answer_max` bytes, and
/// how many there were.
struct Printed {
    text: String,
    total: u64,
}

/// `input`'s first `max` bytes, and how many it held, read to its end: a
/// command whose output nobody reads would be stopped part way.
async fn bounded(
    mut input: impl tokio::io::AsyncRead + Unpin,
    max: u64,
) -> std::io::Result<Printed> {
    let mut bytes = Vec::new();
    (&mut input).take(max).read_to_end(&mut bytes).await?;
    let dropped = tokio::io::copy(&mut input, &mut tokio::io::sink()).await?;
    Ok(Printed {
        total: bytes.len() as u64 + dropped,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// What a call answers: what the command printed, and its exit status
/// when it failed, so a model reads a failure as one. What it printed may
/// be a stranger's words (a message, a file's name, a line of a log), so
/// each stream is fenced as a program's output unless it's Link's `own`.
fn content(out: Printed, err: Printed, code: Option<i32>, own: bool) -> anyhow::Result<Value> {
    let mut text = String::new();
    let line = |text: &mut String| {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
    };
    for (printed, name) in [(out, "lnk"), (err, "lnk's errors")] {
        if printed.total == 0 {
            continue;
        }
        line(&mut text);
        text.push_str(&match own {
            true => link_format::clean(&printed.text),
            false => link_untrusted::fence(
                link_untrusted::Source {
                    kind: link_untrusted::Kind::Output,
                    name,
                },
                printed.text.trim_end_matches('\n'),
            )?,
        });
        if printed.total > SETTINGS.answer_max {
            line(&mut text);
            text.push_str(&format!(
                "(the first {} of {} bytes it printed there)",
                SETTINGS.answer_max, printed.total
            ));
        }
    }
    let failed = code != Some(0);
    if failed {
        line(&mut text);
        text.push_str(&match code {
            Some(code) => format!("(exit status {code})"),
            None => "(stopped by a signal)".into(),
        });
    }
    Ok(json!({"isError": failed, "content": [{"type": "text", "text": text}]}))
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[cfg(test)]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
