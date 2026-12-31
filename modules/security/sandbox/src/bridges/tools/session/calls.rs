//! What a tool's server says its calls are.

use super::*;
use crate::bridges::tools::LIST_TIMEOUT;

/// `lnk sandbox tool-call list`: tool `tool`'s calls, from its server, started
/// here: each one's name, what the server says of it, and a line of its
/// description.
pub async fn calls(tool: &Tool) -> anyhow::Result<Vec<(String, Value, String)>> {
    let session = Session::start(
        tool,
        &[],
        &link_sandbox_contract::owner_network::OwnerNetwork::here(),
    )?;
    let init = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "lnk", "version": env!("CARGO_PKG_VERSION")}
    }});
    let answered = tokio::time::timeout(START_TIMEOUT, session.request(&init))
        .await
        .within(format!("tool {} didn't answer in time", tool.name))??;
    if let Some(error) = answered.get("error") {
        bail!("tool {} refused to start: {error}", tool.name);
    }
    session
        .send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await?;
    let mut calls = Vec::new();
    let mut cursor: Option<Value> = None;
    for page in 1..=100 {
        let mut params = json!({});
        if let Some(cursor) = &cursor {
            params["cursor"] = cursor.clone();
        }
        let list = json!({"jsonrpc": "2.0", "id": page, "method": "tools/list", "params": params});
        let answered = tokio::time::timeout(LIST_TIMEOUT, session.request(&list)).await??;
        if let Some(error) = answered.get("error") {
            bail!("tool {} wouldn't list its calls: {error}", tool.name);
        }
        for item in answered
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
            let about = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default();
            calls.push((
                link_format::clean(name),
                item.get("annotations").cloned().unwrap_or_default(),
                link_format::clean(about.lines().next().unwrap_or_default()),
            ));
        }
        cursor = answered
            .pointer("/result/nextCursor")
            .filter(|c| !c.is_null())
            .cloned();
        if cursor.is_none() {
            break;
        }
    }
    Ok(calls)
}
