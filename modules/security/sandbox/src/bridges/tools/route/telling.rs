//! What a client tells its session's server without asking for an answer.

use anyhow::bail;
use link_sandbox_route::{Hangup, io::left};
use serde_json::Value;

use crate::bridges::tools::session::Session;
use crate::constants::TOOL_LEFT;

/// Sends the notification `message`. A cancel goes for each call it names,
/// by the ID that has at the server, where it may be already or be on its
/// way: none is sent for a call that isn't being answered. Once its `client`
/// has left, the server still has a moment to read it, and no more.
pub(super) async fn told(
    session: &Session,
    mut message: Value,
    client: &mut (impl tokio::io::AsyncRead + Hangup + Unpin),
) -> anyhow::Result<()> {
    let calls = match message["method"].as_str() {
        Some("notifications/cancelled") => {
            let its = session.calls.cancelled(&message["params"]["requestId"]);
            its.into_iter().map(Some).collect()
        }
        _ => vec![None],
    };
    for own in calls {
        if let Some(own) = own {
            message["params"]["requestId"] = own;
        }
        let mut sent = std::pin::pin!(session.send(&message));
        tokio::select! {
            sent = &mut sent => sent?,
            () = left(client) => match tokio::time::timeout(TOOL_LEFT, sent).await {
                Ok(sent) => sent?,
                Err(_) => bail!(
                    "the client left, and tool {} didn't read what it said",
                    session.tool
                ),
            },
        }
    }
    Ok(())
}
