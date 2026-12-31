//! A namespace's calls taken and answered: over this process's own
//! streams, or on the bridge that serves the sandbox calling it.

use super::{Call, Caller, Server};
use crate::bridges::reach::Reach;
use crate::bridges::tools::{By, MAX_MESSAGE, Tool, room, route};
use anyhow::{Context, ensure};
use link_format::WithinExt;
use link_sandbox_client::namespace::Namespace;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::task::JoinSet;

/// The namespace described by a bounded, private host file.
fn defined(file: &Path) -> anyhow::Result<Namespace> {
    use std::io::Read;
    let mut input = std::fs::File::open(file)
        .with_context(|| format!("opening {}, which the agent's start writes", file.display()))?
        .take((MAX_MESSAGE + 1) as u64);
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_MESSAGE,
        "namespace definition is too large"
    );
    let namespace: Namespace = link_files::saved::parse_json(&bytes)?;
    namespace.check()?;
    Ok(namespace)
}

/// The definition `tool` serves as a namespace of this very program's
/// (`mcp-namespace <file>`), which the bridge then serves itself
/// ([`inside`]). None for any other tool, or once this program was
/// replaced on disk: it's then run as it says.
#[expect(
    clippy::disallowed_methods,
    reason = "asks whether this is still the program installed there"
)]
pub(in crate::bridges::tools) fn of(tool: &Tool) -> Option<&Path> {
    let (program, verb, file) = match tool.argv.as_slice() {
        [program, verb, file] => (program, verb, file),
        [program, verb, file, held] if held == HELD => (program, verb, file),
        _ => return None,
    };
    let ours = std::env::current_exe().is_ok_and(|exe| exe == Path::new(program));
    (ours && verb == VERB && !tool.shared).then(|| Path::new(file))
}

/// The command that serves a namespace.
pub(super) const VERB: &str = "mcp-namespace";

/// What says its calls were each held to their turns before they came.
const HELD: &str = "--held";

/// The namespace in `file`, served on this process for the sandbox whose
/// `tools` these are: where its lines are written, and where its answers
/// are read. Its calls are given up once the first is dropped.
pub(in crate::bridges::tools) fn inside(
    tool: &Tool,
    file: &Path,
    tools: &route::Tools,
) -> anyhow::Result<(UnixStream, tokio::io::DuplexStream)> {
    let namespace = defined(file)?;
    ensure!(
        namespace.dir == tools.dir,
        "the namespace is another installation's"
    );
    let mut server = Server::within(namespace, tools, tools.providers());
    server.reach = tools
        .caller
        .as_deref()
        .map(|id| (Reach::of(id, &tools.sandbox), tool.name.clone()));
    let server = Arc::new(server);
    // One each way, so dropping the first ends its input: a socket, whose
    // room for a call's end the sender can ask for.
    let (lines, input) = UnixStream::pair()?;
    let (output, answers) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let served = serve_on(
            &server,
            input,
            output,
            Leaving::GivesUp,
            std::future::pending(),
        );
        let served = served.await;
        link_format::Reported::reported(served, "serve a namespace");
    });
    Ok((lines, answers))
}

/// What its caller closing its input means for the calls being answered.
#[derive(Clone, Copy, PartialEq)]
enum Leaving {
    /// It still reads their answers.
    Waits,
    /// It's gone, and they're given up.
    GivesUp,
}

/// Serve the namespace described by `file` over this process's own
/// streams. It never accepts member names or server addresses in an MCP
/// argument. `by` says who makes its calls: the owner's command line, run outside
/// every sandbox, says it's theirs; what a sandboxed program reaches never does.
/// `held` says the bridge's tool route held each to its turn: with any other
/// way in, the namespace holds them itself, and `vouches` says only a harness
/// that vouches for its calls reaches the route they came on.
pub async fn serve(file: &Path, by: By, held: bool, vouches: bool) -> anyhow::Result<()> {
    let namespace = defined(file)?;
    crate::settings::read_from(&namespace.dir)?;
    let caller = std::env::var(crate::bridges::tools::CALLER).ok();
    let mut server = Server::new(namespace, by, caller)?;
    server.held = held;
    if let Some(asking) = &mut server.tools.asking {
        asking.vouches = vouches;
    }
    server.tools.start = std::env::var(crate::bridges::tools::CALLER_START).ok();
    if let Ok(id) = std::env::var(crate::bridges::tools::CALLER_ID) {
        let granted = std::env::var(crate::bridges::tools::TOOL)
            .within("a namespace serving a caller is told the tool it's started as")?;
        let asks_as = link_sandbox_route::asks_as(&id, &server.tools.sandbox).to_string();
        server.reach = Some((Reach::of(&id, &server.tools.sandbox), granted));
        server.tools.asks_as = asks_as;
        server.agent = Some(id);
    }
    let server = Arc::new(server);
    let output = tokio::fs::File::from_std(link_format::streams::Protocol::file()?);
    // Asked to end, by whoever started it for a caller that left: its calls
    // are let go, and the questions they wait on go with them.
    let mut ended = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let ended = async move {
        ended.recv().await;
    };
    let input = tokio::io::stdin();
    serve_on(&server, input, output, Leaving::Waits, ended).await
}

/// Answers the calls on `input`, each on `output` as it's done, until
/// `input` ends, or they're all let go once it's `ended`.
async fn serve_on(
    server: &Arc<Server>,
    input: impl AsyncRead + Unpin,
    output: impl AsyncWrite + Send + Unpin + 'static,
    leaving: Leaving,
    ended: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    let output: Output = Arc::new(tokio::sync::Mutex::new(Box::new(output)));
    let mut calls = JoinSet::new();
    tokio::pin!(ended);
    let read = tokio::select! {
        read = read(server, input, &output, &mut calls) => read,
        () = &mut ended => {
            calls.shutdown().await;
            return Ok(());
        }
    };
    if leaving == Leaving::GivesUp || read.is_err() {
        for call in server.answering().iter() {
            call.unwanted(Caller::Left);
        }
    }
    loop {
        tokio::select! {
            () = &mut ended => {
                calls.shutdown().await;
                return Ok(());
            }
            done = calls.join_next() => match done {
                Some(done) => done??,
                None => return read,
            },
        }
    }
}

type Output = Arc<tokio::sync::Mutex<Box<dyn AsyncWrite + Send + Unpin>>>;

/// Reads the calls on `input` until it ends, each answered in `calls`.
async fn read(
    server: &Arc<Server>,
    input: impl AsyncRead + Unpin,
    output: &Output,
    calls: &mut JoinSet<anyhow::Result<()>>,
) -> anyhow::Result<()> {
    let mut lines = tokio::io::BufReader::new(input).lines();
    let most = Arc::new(tokio::sync::Semaphore::new(128));
    let mut swept = tokio::time::interval(crate::constants::TOOL_SWEEP);
    loop {
        let line = tokio::select! {
            line = lines.next_line() => line?,
            _ = swept.tick() => {
                server.sweep().await;
                continue;
            }
        };
        let Some(line) = line else {
            return Ok(());
        };
        ensure!(line.len() <= MAX_MESSAGE, "namespace message is too large");
        if let Some(id) = cancelled(&line) {
            let answering = server.answering();
            if let Some(call) = answering.iter().find(|call| call.id == id) {
                call.unwanted(Caller::Cancelled);
            }
            continue;
        }
        // As it's parsed, and as it's sent on.
        let held = server
            .tools
            .room
            .take(room::parsed(line.as_bytes()) + line.len());
        let held = match held {
            Ok(held) => held,
            Err(full) => {
                if let Some(id) = id_of(&line) {
                    let refused = failed(&id, &format!("the call wasn't made: {full}"));
                    calls.spawn(written(refused, output.clone()));
                }
                continue;
            }
        };
        let mut message: Value = serde_json::from_str(&line)?;
        drop(line);
        if message.get("id").is_none() {
            continue;
        }
        let permit = most.clone().acquire_owned().await?;
        let call = Arc::new(Call::of(&mut message, Some(held)));
        server.answering().push(call.clone());
        let (server, output) = (server.clone(), output.clone());
        calls.spawn(async move {
            let _permit = permit;
            let answer = answered(&server, message, &call).await;
            server.answering().retain(|held| !Arc::ptr_eq(held, &call));
            // Nothing reads the answer of one that left.
            let said = match call.caller() {
                Caller::Left => Ok(()),
                _ => written(answer, output).await,
            };
            call.cancel().await;
            said
        });
        while let Some(done) = calls.try_join_next() {
            done??;
        }
    }
}

/// What `message`, the call `call`, is answered: at once when its caller no
/// longer waits, unless its outcome is recorded, or its time is up.
async fn answered(server: &Server, message: Value, call: &Call) -> Value {
    let deadline = Duration::from_millis(server.namespace.timeout_ms);
    let answer = {
        let answer = tokio::time::timeout(deadline, server.respond(message, call));
        let mut answer = std::pin::pin!(answer);
        let wanted = tokio::select! {
            biased;
            answer = &mut answer => Some(answer),
            () = call.is_unwanted() => None,
        };
        match wanted {
            // Once its caller is gone too, it's followed by whoever keeps
            // count of those.
            None if call.observed() => {
                call.cancel().await;
                tokio::select! {
                    biased;
                    answer = &mut answer => Some(answer),
                    () = call.is_left() => None,
                }
            }
            wanted => wanted,
        }
    };
    let why = match answer {
        Some(Ok(Ok(answer))) => return answer,
        Some(Ok(Err(err))) => format!("{err:#}"),
        Some(Err(_)) => "namespace call timed out; its outcome may be uncertain".into(),
        None if call.unanswered() => "the call was cancelled; its outcome may be uncertain".into(),
        None => "the call was cancelled before it reached a tool".into(),
    };
    failed(&call.id, &why)
}

/// The answer to the call `id` that it failed, and `why`.
fn failed(id: &Value, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": why}})
}

/// Writes `answer` on `output`, whole: never given up partway, which would
/// leave the next one half a line to follow.
async fn written(answer: Value, output: Output) -> anyhow::Result<()> {
    let mut line = serde_json::to_vec(&answer)?;
    if line.len() > MAX_MESSAGE {
        let why = format!(
            "the action's tools answered, so what they did stands, but their answer wasn't \
             passed on: it's over {} MB. Ask for less when you read what they did",
            MAX_MESSAGE >> 20
        );
        line = serde_json::to_vec(&failed(&answer["id"], &why))?;
    }
    drop(answer);
    line.push(b'\n');
    let mut output = output.lock().await;
    output.write_all(&line).await?;
    output.flush().await?;
    Ok(())
}

/// The call the notice `line` says is cancelled, read without the memory
/// the rest of a message takes. None for any other message.
fn cancelled(line: &str) -> Option<Value> {
    #[derive(serde::Deserialize)]
    struct Notice {
        method: String,
        params: Cancelled,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Cancelled {
        request_id: Value,
    }
    match serde_json::from_str::<Notice>(line) {
        Ok(notice) if notice.method == "notifications/cancelled" => Some(notice.params.request_id),
        // Any other message, read again as what it is.
        Ok(_) | Err(_) => None,
    }
}

/// The ID of the message `line`, alone.
fn id_of(line: &str) -> Option<Value> {
    #[derive(serde::Deserialize)]
    struct Named {
        id: Value,
    }
    match serde_json::from_str::<Named>(line) {
        Ok(named) => Some(named.id),
        // It has none, so nothing waits on its answer.
        Err(_) => None,
    }
}
