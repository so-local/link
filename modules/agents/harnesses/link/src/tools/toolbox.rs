//! A turn's tools: opened, offered and called ([`Toolbox`]).

use super::*;

mod calling;
mod compact;
mod reading;

/// A turn's tools: each server offered, its session once there is one,
/// and what each offers.
pub struct Toolbox<'a> {
    client: reqwest::Client,
    listed: &'a Listed,
    kept: &'a Kept,
    agent: Agent,
    /// How long a server has to list its tools after a call.
    timeout: std::time::Duration,
    /// How long a call's server has to start a session
    /// ([`super::start_limit`]): a turn waits [`Self::timeout`] for a
    /// tool to be offered, but a call it makes waits for the start it
    /// needs, which on a fresh machine queues behind its other tools'.
    limit: std::time::Duration,
    /// The agent's opinions: what's kept of each tool's answer, and how
    /// long a kept session lives.
    opinions: link_agent_spec::Spec,
    servers: Vec<(Server, tokio::sync::Mutex<Started>)>,
    /// The names of those listed that the model isn't offered.
    left: Vec<String>,
    /// What each of `servers` said of itself, in their order.
    said: Vec<String>,
    /// The model's name for each tool: the server it's in, and its own
    /// name there.
    tools: Vec<(Tool, usize, String)>,
    /// The model's names of the tools offered that say they only read.
    reads: std::collections::HashSet<String>,
    /// Those that Link itself knows only read.
    known: std::collections::HashSet<String>,
    read_sources: Vec<link_harness_wire::evidence::ReadRegistration>,
}

/// A turn's session with a server.
enum Started {
    /// None yet: none kept, and the turn hasn't called it.
    Not,
    Open(Arc<Session>),
    /// It failed to start, why: its calls are answered so this turn.
    Failed(String),
}

impl<'a> Toolbox<'a> {
    /// The tools of `servers`, `agent`'s, as each last listed them in
    /// `listed`, with its session if one is `kept`; a server not listed
    /// yet in this process is asked, all at once, and its session kept.
    /// One that doesn't answer is offered as the last process listed it
    /// ([`Lists`]), and asked again at the next turn, or else left out of
    /// this turn, and said so on stderr: the turn goes on without it.
    /// Each turn waits `timeout` for a server to start and list its
    /// tools (`OPEN_TIMEOUT`); a start still going then goes on, up to
    /// `limit` in all ([`super::start_limit`]), and the turns after wait
    /// for it, never a start of their own: on a busy machine a slow
    /// start is finished once, not begun again at every turn. A first
    /// ask waits for its sandbox's grant ([`Grant`]); `opinions` are the
    /// agent's.
    pub async fn open(
        client: &reqwest::Client,
        (listed, kept): (&'a Listed, &'a Kept),
        agent: &Agent,
        servers: &[Server],
        (timeout, limit): (std::time::Duration, std::time::Duration),
        opinions: link_agent_spec::Spec,
        (most, room): (usize, usize),
    ) -> Toolbox<'a> {
        let own = &opinions;
        let opened = futures_util::future::join_all(servers.iter().map(|server| async move {
            if let Some(offered) = listed.get(agent, server) {
                let started = match kept.get(agent, server).filter(|_| server.kept) {
                    Some(session) => Started::Open(session),
                    None => Started::Not,
                };
                return Ok((started, offered));
            }
            if listed.failed_lately(agent, server) {
                anyhow::bail!(
                    "it failed to start less than {} minutes ago",
                    RETRY_AFTER.as_secs() / 60
                );
            }
            let mut opening = listed.opening(agent, server, || {
                let life = life(own, server);
                begin(client, (listed, kept), agent, server, limit, life)
            });
            let outcome = match tokio::time::timeout(timeout, opening.wait_for(Option::is_some))
                .await
            {
                Ok(Ok(outcome)) => outcome.clone(),
                Ok(Err(_)) => None,
                // Still starting: offered as it was listed before, if it
                // was, its calls answered as unavailable, and listed once
                // its start is done.
                Err(_) => {
                    let why = anyhow::anyhow!("it's still starting, and is offered once it has");
                    return match listed.failed(agent, server, true) {
                        Some(offered) => {
                            crate::warn!(crate::said::Ids::agent(agent.id()) => "tool {} offered as last listed: {why:#}", server.name);
                            Ok((Started::Not, offered))
                        }
                        None => Err(why),
                    };
                }
            };
            match outcome {
                Some(super::listing::Outcome::Opened(offered, session)) => {
                    let taken = session.lock().unwrap_or_else(|e| e.into_inner()).take();
                    let started = match taken.or_else(|| kept.get(agent, server).filter(|_| server.kept)) {
                        Some(session) => Started::Open(session),
                        None => Started::Not,
                    };
                    anyhow::Ok((started, offered))
                }
                // Offered as the last process listed it, if it did: its
                // calls answered as unavailable, as when it fails later.
                Some(super::listing::Outcome::Failed(why, Some(offered))) => {
                    crate::warn!(crate::said::Ids::agent(agent.id()) => "tool {} offered as last listed: {why}", server.name);
                    Ok((Started::Not, offered))
                }
                Some(super::listing::Outcome::Failed(why, None)) => Err(anyhow::anyhow!(why)),
                None => Err(anyhow::anyhow!("its start ended without an answer")),
            }
        }))
        .await;
        let mut toolbox = Toolbox {
            client: client.clone(),
            listed,
            kept,
            agent: agent.clone(),
            timeout,
            limit,
            opinions,
            servers: Vec::new(),
            left: Vec::new(),
            said: Vec::new(),
            tools: Vec::new(),
            reads: Default::default(),
            known: Default::default(),
            read_sources: Vec::new(),
        };
        let mut size = 0;
        for (server, opened) in servers.iter().zip(opened) {
            match opened {
                Ok((started, offered)) => {
                    let index = toolbox.servers.len();
                    toolbox
                        .servers
                        .push((server.clone(), tokio::sync::Mutex::new(started)));
                    toolbox.said.push(offered.instructions);
                    toolbox.left.extend(offered.left);
                    for (tool, own) in offered.tools {
                        if toolbox.tools.iter().any(|(t, _, _)| t.name == tool.name) {
                            crate::warn!(crate::said::Ids::agent(agent.id()) => "tool {} left out: another has its name", tool.name);
                            continue;
                        }
                        if toolbox.tools.len() >= most {
                            crate::warn!(
                                crate::said::Ids::agent(agent.id()) =>
                                "tool {} left out: a request takes {most} tools",
                                tool.name
                            );
                            toolbox.left.push(tool.name);
                            continue;
                        }
                        // One left out takes none of the room of the rest.
                        if size + tool.size() > room {
                            crate::warn!(
                                crate::said::Ids::agent(agent.id()) =>
                                "tool {} left out: the tools offered are over {room} bytes",
                                tool.name
                            );
                            toolbox.left.push(tool.name);
                            continue;
                        }
                        size += tool.size();
                        if offered.reads.contains(&tool.name) {
                            toolbox.reads.insert(tool.name.clone());
                        }
                        if offered.known.contains(&tool.name) {
                            toolbox.known.insert(tool.name.clone());
                        }
                        toolbox.tools.push((tool, index, own));
                    }
                }
                Err(err) => crate::warn!(
                    crate::said::Ids::agent(agent.id()) =>
                    "tool {} left out of this turn: {err:#}", server.name
                ),
            }
        }
        toolbox
    }

    /// Whether a call of `name` only reads: its tool is offered and said
    /// so (MCP's `readOnlyHint`). Any other call is taken as one that
    /// changes something, so a step's calls run in order around it.
    pub fn reads_only(&self, name: &str) -> bool {
        self.reads.contains(name) && self.tools.iter().any(|(t, _, _)| t.name == name)
    }

    /// Whether Link itself knows that a call of `name` only reads, on this
    /// machine, so it may be made again after a crash. A server's own word
    /// isn't enough.
    pub fn known_to_read(&self, name: &str) -> bool {
        self.known.contains(name)
    }

    /// Only the tools named in `names`: a conversation narrowed to them.
    pub fn only(&mut self, names: &[String]) {
        self.tools.retain(|(tool, _, _)| names.contains(&tool.name));
    }

    /// What each server whose tools are offered says of itself, by the
    /// server's name, so the prompt's tools section, and the provider's
    /// cache, stay the same; one that says nothing is left out.
    pub fn instructions(&self) -> Vec<(String, String)> {
        let mut said: Vec<(String, String)> = self
            .servers
            .iter()
            .zip(&self.said)
            .enumerate()
            .filter(|(index, (_, said))| {
                !said.is_empty() && self.tools.iter().any(|(_, i, _)| i == index)
            })
            .map(|(_, ((server, _), said))| (server.name.clone(), said.clone()))
            .collect();
        said.sort();
        // Said first, so the section's size never cuts it.
        if !self.left.is_empty() {
            said.insert(0, ("not offered".into(), left_out(&self.left)));
        }
        said
    }

    /// Whether it offers a tool of server `name`'s.
    pub fn offers(&self, name: &str) -> bool {
        self.servers.iter().enumerate().any(|(index, (server, _))| {
            server.name == name && self.tools.iter().any(|(_, i, _)| *i == index)
        })
    }

    /// What the model is offered, in the same order each turn so the
    /// provider's cache holds.
    pub fn offered(&self) -> Vec<Tool> {
        self.tools.iter().map(|(t, _, _)| t.clone()).collect()
    }

    /// Lets each session go: the turn is over. A kept one stays for the
    /// next turn, and is ended once none has used it for as long as its
    /// [`Life`] says; the rest end now, and so does a kept one no longer
    /// kept that no other turn holds.
    pub async fn close(self) {
        let mut ending = Vec::new();
        for (server, started) in self.servers {
            if let Started::Open(session) = started.into_inner() {
                let still = server.kept && self.kept.touch(&self.agent, &server, &session);
                if !still && (!server.kept || Arc::strong_count(&session) == 1) {
                    ending.push(session);
                }
            }
        }
        futures_util::future::join_all(ending.iter().map(|session| session.end())).await;
    }
}

/// Begins the start of each of `servers`, `agent`'s, not listed yet,
/// and waits for none: the turn about to come joins the starts under way
/// ([`Listed::opening`]), and takes their sessions.
pub fn start_ahead(
    client: &reqwest::Client,
    (listed, kept): (&Listed, &Kept),
    agent: &Agent,
    servers: &[Server],
    limit: std::time::Duration,
    opinions: &link_agent_spec::Spec,
) {
    for server in servers {
        if listed.get(agent, server).is_none() {
            listed.opening(agent, server, || {
                let life = life(opinions, server);
                begin(client, (listed, kept), agent, server, limit, life)
            });
        }
    }
}

/// Begins `agent`'s `server`'s start, apart from the turn that asks, so a
/// turn that stops waiting for it never ends it: within `limit`, its
/// tools listed and its session kept as a turn's start does, and how it
/// ended told to each turn waiting. A session of a server not kept that
/// no turn waits for any more is ended.
fn begin(
    client: &reqwest::Client,
    (listed, kept): (&Listed, &Kept),
    agent: &Agent,
    server: &Server,
    limit: std::time::Duration,
    life: Life,
) -> super::listing::Opening {
    use super::listing::Outcome;
    let (told, opening) = tokio::sync::watch::channel(None);
    let grant = listed.grant(agent, server);
    let (client, listed, kept) = (client.clone(), listed.clone(), kept.clone());
    let (agent, server) = (agent.clone(), server.clone());
    tokio::spawn(async move {
        let outcome = match Session::open(&client, &server, limit, grant).await {
            Ok((session, offered)) => {
                listed.put(&agent, &server, offered.clone());
                let session = Arc::new(session);
                if server.kept {
                    kept.put(&agent, &server, session.clone(), life);
                }
                Outcome::Opened(offered, Arc::new(std::sync::Mutex::new(Some(session))))
            }
            Err(err) => {
                let passing = super::sessions::is_passing(&err);
                Outcome::Failed(format!("{err:#}"), listed.failed(&agent, &server, passing))
            }
        };
        listed.opened(&agent, &server);
        if let Outcome::Opened(_, session) = &outcome
            && !server.kept
            && told.receiver_count() == 0
        {
            let unclaimed = session.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(session) = unclaimed {
                session.end().await;
            }
        }
        if told.send(Some(outcome)).is_err() {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
    });
    opening
}

/// How long a kept server's sessions live, as the agent's spec says of
/// memory (`[tool.memory] keep`, `max_age`), run's and file's alike.
/// Code's isn't ended for being idle here: its servers index a project,
/// so its sandbox's `tool_idle` ends it.
pub(super) fn life(opinions: &link_agent_spec::Spec, server: &Server) -> Life {
    let memory = opinions.tool("memory");
    let link = link_agent_spec::link().tool("memory");
    let of = |mine: Option<link_actions::value::Duration>,
              links: Option<link_actions::value::Duration>| {
        mine.or(links).map(|d| d.get()).unwrap_or_default()
    };
    let age = of(memory.max_age, link.max_age);
    match server.name.as_str() {
        "code" => (age, age),
        _ => (of(memory.keep, link.keep), age),
    }
}

/// What the model is told of the tools `names` it isn't offered, a few by
/// name.
fn left_out(names: &[String]) -> String {
    const NAMED: usize = 20;
    let mut text = format!(
        "{} tools are past what a request takes, so you can't call them: {}",
        names.len(),
        names[..names.len().min(NAMED)].join(", ")
    );
    if names.len() > NAMED {
        text += &format!(", and {} more", names.len() - NAMED);
    }
    text + "."
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The processes behind memory, `run`, `file` and the namespaces end
    /// soon after a turn's last call, unless the agent's spec keeps them.
    /// Code's servers hold a project's index, so they wait longer.
    #[test]
    fn a_session_with_nothing_of_its_own_ends_soon() {
        let server = |name: &str| Server {
            name: name.into(),
            url: "http://127.0.0.1:1".into(),
            kept: true,
        };
        let minute = std::time::Duration::from_secs(60);
        let links = link_agent_spec::Spec::default();
        for name in ["memory", "run", "file", "task"] {
            assert_eq!(life(&links, &server(name)).0, minute, "{name}");
        }
        assert_eq!(life(&links, &server("code")).0, 60 * minute);
        let theirs: link_agent_spec::Spec =
            toml::from_str("[tool.memory]\nkeep = \"30m\"\n").unwrap();
        assert_eq!(life(&theirs, &server("file")).0, 30 * minute);
    }
}
