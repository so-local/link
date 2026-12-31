//! Link's tools and memory, each an MCP server at its address on Link's
//! proxy, given to the harness in each session it makes, resumes or
//! loads (ACP's `mcpServers`), never written into its own settings. An
//! adapter's `configure` keeps them ([`Tools::keep`]) and its `serve`
//! hands them to the hub ([`crate::Config::tools`]).

use std::collections::BTreeMap;
use std::path::Path;

use agent_client_protocol::schema::v1::{AgentCapabilities, McpServer, McpServerHttp};
use anyhow::Context;
use link_harness_contract::harness::{Settings, home_files};

/// Each server by name, at its address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tools {
    servers: BTreeMap<String, String>,
    pub(crate) actions: link_harness_contract::sandbox::namespace::Endpoints,
    /// Whether the harness takes one set for all its conversations, from its
    /// own settings ([`Tools::shared`]).
    pub(crate) shared: bool,
    /// Whether what a turn started may call tools after it
    /// ([`Tools::leaving_work`]).
    pub(crate) leaves_work: bool,
}

/// What [`Tools::keep`] writes.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    servers: BTreeMap<String, String>,
    actions: link_harness_contract::sandbox::namespace::Endpoints,
}

link_files::specification!(Kept, include_str!("tools.schema.toml"));

/// The hub's tools, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Kept>()
}

impl Tools {
    /// What `settings` give: each of its `tools`, and `memory`.
    pub fn of(settings: &Settings) -> Self {
        Self {
            servers: settings.mcp_servers(),
            actions: settings.actions.clone(),
            shared: false,
            leaves_work: false,
        }
    }

    /// For a harness that takes no session's own: these are the agent's, at
    /// the hub's addresses ([`Tools::addresses`]) in the harness's own
    /// settings. The hub then answers one conversation at a time, and a call
    /// is of the one being answered.
    pub fn shared(self) -> Self {
        Self {
            shared: true,
            actions: Default::default(),
            ..self
        }
    }

    /// For a harness whose turns may leave work running that calls tools, as
    /// a subagent in the background: once anyone but the owner had a turn in
    /// a conversation, a call there is of the turn being answered only when
    /// that turn says it makes it.
    pub fn leaving_work(self) -> Self {
        Self {
            leaves_work: true,
            ..self
        }
    }

    /// Where each answers for the whole agent, on the hub at `port` that
    /// `key` opens.
    pub fn addresses(&self, port: u16, key: &link_secretive::Secret) -> BTreeMap<String, String> {
        let word = crate::calls::shared_word(key);
        self.servers
            .keys()
            .map(|name| (name.clone(), crate::calls::address(port, &word, name)))
            .collect()
    }

    /// Kept at `path` in home `home`, readable only by this user, as each address holds
    /// the proxy's secret.
    pub fn keep(&self, home: &Path, path: &Path) -> anyhow::Result<()> {
        let text = link_files::saved::print_json(&Kept {
            servers: self.servers.clone(),
            actions: self.actions.clone(),
        })?;
        home_files::write_in(home, path, &text)
            .with_context(|| format!("writing {}", path.display()))
    }

    /// What [`Tools::keep`] kept at `path`; none before the first.
    pub fn kept(path: &Path) -> anyhow::Result<Self> {
        match home_files::read(path) {
            Ok(Some(bytes)) => {
                let Kept { servers, actions } = link_files::saved::parse_json(&bytes)
                    .with_context(|| format!("reading {}", path.display()))?;
                Ok(Self {
                    servers,
                    actions,
                    shared: false,
                    leaves_work: false,
                })
            }
            Ok(None) => Ok(Self::default()),
            Err(err) => Err(anyhow::Error::new(err).context(format!("reading {}", path.display()))),
        }
    }

    /// A session's `mcpServers`, each over HTTP, for a harness that says it
    /// takes them so; none for one that doesn't ([`Tools::unserved`] says so).
    pub(crate) fn servers(&self, caps: &AgentCapabilities) -> Vec<McpServer> {
        if self.shared || !caps.mcp_capabilities.http {
            return Vec::new();
        }
        self.servers
            .iter()
            .map(|(name, url)| McpServer::Http(McpServerHttp::new(name, url)))
            .collect()
    }

    /// Where the tool `name` answers.
    pub(crate) fn url(&self, name: &str) -> Option<link_secretive::Secret> {
        self.servers.get(name).map(|url| url.clone().into())
    }

    /// What's left out for a harness that takes no MCP server over HTTP.
    pub(crate) fn unserved(&self, caps: &AgentCapabilities) -> Option<String> {
        (!self.shared && !caps.mcp_capabilities.http && !self.servers.is_empty()).then(|| {
            let names: Vec<&str> = self.servers.keys().map(String::as_str).collect();
            format!(
                "The harness takes no MCP server over HTTP: Link's {} aren't served to it",
                names.join(", ")
            )
        })
    }
}
