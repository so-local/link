//! The sandbox's own routes, which `lnk-sandbox`'s bridge serves: tools
//! that run outside (`/_link/mcp/<name>`, MCP's HTTP transport) and a
//! page opened in your browser (`/_link/web/open`), each after asking you as
//! it must, both behind the proxy's URL secret.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

use crate::route::{Bridge, Route, url_of};

/// Where the tools are on a proxy, each by its name.
pub const TOOLS: &str = "/_link/mcp/";

/// The largest message a tool's MCP server and the sandbox's tools bridge
/// pass each other, each way, in bytes: a tool's answer past it ends its
/// session, so a tool keeps its answers under it.
pub const TOOL_MESSAGE_MAX: usize = 8 * 1024 * 1024;

/// Where a program asks to open a page.
pub const OPEN: &str = "/_link/web/open";

/// The variable holding where a program asks to open a page.
pub const OPEN_VARIABLE: &str = "LNK_SANDBOX_OPEN";

/// The bridge that serves the sandbox's own routes here: `lnk sandbox
/// bridge`.
pub fn bridge() -> anyhow::Result<Bridge> {
    Bridge::of("sandbox", None)
}

/// Whom a sandbox's questions are asked for, beside you on this
/// machine: the agent it runs, whose owner's chats are asked too, and how
/// long each question waits for an answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asking {
    /// The agent's name, which its owner's surfaces are present under.
    pub agent: String,
    /// Its ID, which its questions are kept under.
    pub id: String,
    pub wait_secs: u64,
    /// Whether the agent's harness sends no work binding with its calls,
    /// as its contract says (`Contract::work`), so none is asked for. The
    /// host says it, never the sandbox. Left out, one is asked for once
    /// the agent has work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unbound: bool,
    /// Whether the agent's harness says truly whose turn each call is from,
    /// as its contract says (`Contract::vouches`): nothing else in its
    /// sandbox makes one. The host says it, never the sandbox. Left out, a
    /// call is held to what Link's side recorded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vouches: bool,
}

/// What the tools route's bridge is given: the tools it may call, and
/// your desktop session's variables, where it asks you on the screen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    pub tools: Vec<String>,
    /// Each tool's ID, by its name, as the sandbox's proxy found it when it
    /// started: one added under the name later is another tool. Written by
    /// the proxy ([`identify`]), whatever it's given.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ids: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desktop: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<Asking>,
    /// How the owner's machine reaches the internet as the sandbox's
    /// start decided it (`OwnerNetwork`): what its tools' servers leave
    /// through, never what the bridge was started with. A login in it is
    /// only ever one made for this sandbox alone.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub network: std::collections::BTreeMap<String, String>,
}

/// What the open route's bridge is given: the only hosts a page may be
/// on (`["*"]`, any), and your desktop session's variables, where it
/// asks you and opens your browser.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub hosts: Vec<String>,
    /// This machine's ports the sandbox is granted: a page on one opens.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub ports: std::collections::BTreeSet<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desktop: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<Asking>,
}

/// The tools route of `tools`, served by `bridge`: each reached at
/// `$LNK_TOOL_<NAME>` ([`tool_variable`]).
pub fn tools(bridge: Bridge, given: Tools) -> anyhow::Result<Route> {
    for tool in &given.tools {
        check_tool_name(tool)?;
    }
    let env = given
        .tools
        .iter()
        .map(|tool| {
            (
                tool_variable(tool),
                format!("{}{tool}", url_of(TOOLS, true)),
            )
        })
        .collect();
    Ok(Route {
        name: "mcp".into(),
        prefix: TOOLS.into(),
        needs_url_secret: true,
        bridge,
        given: serde_json::to_string(&given)?.into(),
        env,
        ..Route::default()
    })
}

/// Where the sandboxes folder `dir` keeps its tools' definitions.
pub fn tools_dir(dir: &Path) -> PathBuf {
    dir.join("tools")
}

/// The file of tool `name` in the sandboxes folder `dir`.
pub fn tool_file(dir: &Path, name: &str) -> PathBuf {
    tools_dir(dir).join(format!("{name}.json"))
}

/// Writes in the tools route of `routes` the ID each of its tools has now,
/// as their proxy starts. One that isn't defined has none, and is refused
/// as it's called.
pub fn identify(routes: &mut [Route]) -> anyhow::Result<()> {
    #[derive(Deserialize)]
    struct Identity {
        id: String,
    }
    for route in routes.iter_mut().filter(|route| route.prefix == TOOLS) {
        let mut tools: Tools = crate::route::given(&route.given)?;
        tools.ids.clear();
        // Nothing starts its bridge, so nothing answers its calls.
        let Some(settings) = route.bridge.settings() else {
            continue;
        };
        let dir = link_files::layout::Hidden::Sandboxes.at(settings);
        for name in &tools.tools {
            check_tool_name(name)?;
            let text = match std::fs::read(tool_file(&dir, name)) {
                Ok(text) => text,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err).context(format!("reading tool {name}")),
            };
            let tool: Identity =
                serde_json::from_slice(&text).context(format!("reading tool {name}"))?;
            tools.ids.insert(name.clone(), tool.id);
        }
        route.given = serde_json::to_string(&tools)?.into();
    }
    Ok(())
}

/// The open route, served by `bridge`: `$BROWSER` is the sandbox's own
/// program, which asks it, and `$LNK_SANDBOX_OPEN` where.
pub fn open(bridge: Bridge, given: Open) -> anyhow::Result<Route> {
    for host in given.hosts.iter().filter(|h| *h != "*") {
        crate::net::check_host(host)?;
    }
    let env = [
        ("BROWSER".to_string(), "{exe}".to_string()),
        (OPEN_VARIABLE.to_string(), url_of(OPEN, true)),
    ]
    .into();
    Ok(Route {
        name: "open".into(),
        prefix: OPEN.into(),
        needs_url_secret: true,
        bridge,
        given: serde_json::to_string(&given)?.into(),
        env,
        ..Route::default()
    })
}

/// Where a program behind a proxy reaches tool `name`, its proxy on
/// `port` whose URL secret is `secret`: an MCP server over HTTP.
pub fn tool_url(port: u16, name: &str, secret: &str) -> String {
    format!(
        "http://127.0.0.1:{port}{}{secret}/mcp/{name}",
        crate::route::SECRET_PREFIX
    )
}

/// The variable a program finds tool `name`'s URL in: `LNK_TOOL_GH`.
pub fn tool_variable(name: &str) -> String {
    format!("LNK_TOOL_{}", name.to_ascii_uppercase().replace('-', "_"))
}

/// A tool's name, or why it isn't one: lowercase letters, digits and
/// dashes, starting with a letter, at most 40 (`gh`, `notes`, `aws-prod`).
pub fn check_tool_name(name: &str) -> anyhow::Result<()> {
    let plain = (1..=40).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    anyhow::ensure!(
        plain,
        "{name:?} isn't a tool's name: lowercase letters, digits and dashes, such as gh or notes"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tool_is_reached_behind_the_url_secret() {
        let secret = crate::route::url_secret().unwrap();
        assert_eq!(
            super::tool_url(40781, "gh", &secret),
            format!("http://127.0.0.1:40781/_link/url/{secret}/mcp/gh")
        );
    }
}
