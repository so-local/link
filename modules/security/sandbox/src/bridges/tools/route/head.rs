//! The head of a request on the tools route.

use super::MAX_MESSAGE;
use link_sandbox_route::http::RequestHead;

/// A request's head, as the verb needs it.
pub(super) struct Head {
    pub(super) method: String,
    pub(super) tool: String,
    pub(super) length: usize,
    pub(super) session: Option<String>,
}

pub(super) fn parse(head: &[u8]) -> Result<Head, String> {
    let request = RequestHead::parse(head)?;
    let tool = request
        .path()
        .strip_prefix(link_sandbox_client::routes::TOOLS)
        .map(|t| t.trim_end_matches('/'))
        .filter(|t| link_sandbox_client::routes::check_tool_name(t).is_ok())
        .ok_or_else(|| format!("{} isn't a tool's address", request.target))?;
    if request.header("upgrade").is_some() {
        return Err("no switching protocols".into());
    }
    let head = Head {
        method: request.method.to_ascii_uppercase(),
        tool: tool.into(),
        length: request.length()? as usize,
        session: request.header("mcp-session-id").map(str::to_string),
    };
    if head.length > MAX_MESSAGE {
        return Err(format!("a body over {} MB", MAX_MESSAGE / 1024 / 1024));
    }
    Ok(head)
}
