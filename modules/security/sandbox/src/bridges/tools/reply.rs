//! A tool call's HTTP answer to the sandbox: the verdict said, then the
//! status, the MCP session it names and the JSON body.

use anyhow::bail;
use link_sandbox_route::{Outcome, Verdict, Verdicts};
use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};

use super::stopping;

/// Answers the call: its verdict `call`, then its answer.
pub(super) async fn answer<S: AsyncWrite + Verdicts + Unpin>(
    client: &mut S,
    call: &Verdict,
    status: &str,
    body: Option<&Value>,
    session: Option<&str>,
) -> anyhow::Result<()> {
    client.say(call).await?;
    let body = body
        .map(serde_json::to_vec)
        .transpose()?
        .unwrap_or_default();
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if !body.is_empty() {
        head.push_str("Content-Type: application/json\r\n");
    }
    if let Some(id) = session {
        head.push_str(&format!("Mcp-Session-Id: {id}\r\n"));
    }
    head.push_str("\r\n");
    client.write_all(head.as_bytes()).await?;
    client.write_all(&body).await?;
    client.shutdown().await?;
    Ok(())
}

/// The call `id` answered with why it's refused, as MCP says one.
pub(super) async fn refuse_call<S: AsyncWrite + Verdicts + Unpin>(
    client: &mut S,
    call: &mut Verdict,
    id: &Value,
    why: anyhow::Error,
) -> anyhow::Result<()> {
    call.outcome = Outcome::Refused;
    let refused = stopping::answer(id, &why);
    answer(client, call, "200 OK", Some(&refused), None).await?;
    bail!("refused: {why:#}");
}

/// The answer to the call `id` that it's refused, `why`.
pub(super) fn refusal(id: &Value, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {
        "code": -32001,
        "message": format!("Link's sandbox: {why}")
    }})
}

/// Refuses the call, `why`: its verdict `call`, refused, then `status`.
pub(super) async fn refuse<S: AsyncWrite + Verdicts + Unpin>(
    client: &mut S,
    call: &mut Verdict,
    status: &str,
    why: &str,
) -> anyhow::Result<()> {
    call.outcome = Outcome::Refused;
    client.say(call).await?;
    let body = format!("Link's sandbox: {why}\n");
    let told = client
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await;
    // Refused all the same: only that it left before it was told.
    if let Err(err) = told {
        link_format::daemon::warn!("a refused call left before its answer: {err}");
    }
    bail!("refused: {why}")
}
