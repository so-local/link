//! A harness started blank: nothing of any agent's until it's bound to
//! one, over the Unix socket it waits on.

use super::*;

/// Started blank, for a machine that runs an agent only while it
/// answers: its runtime up, nothing of any agent's loaded and no port
/// answering, it listens on the Unix socket `control` (mode 0600) for one
/// [`harness::Bind`] line, answered with [`harness::Bound`]. A line it
/// can't bind with is refused, and it stays blank; once bound, it answers
/// that agent alone, as `serve` does, and refuses any other `Bind`. There
/// is no unbinding: the process ends when the agent sleeps.
pub(super) fn start(control: &std::path::Path) -> anyhow::Result<()> {
    let runtime = runtime()?;
    runtime.block_on(async {
        let listener = link_sandbox_bridge::socket::listen_async(
            control,
            link_sandbox_bridge::socket::Given::default(),
        )?;
        link_harness::note!("Link Harness started blank, bound at {}", control.display());
        let (harness, agent, port, mut stream) = loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                continue;
            };
            let bound = match read_bind(&mut stream).await {
                Ok(bind) => bound(bind),
                Err(err) => Err(err),
            };
            match bound {
                Ok((harness, agent, port)) => break (harness, agent, port, stream),
                Err(err) => {
                    let refused = harness::Bound {
                        error: Some(format!("{err:#}")),
                    };
                    link_format::Reported::reported(
                        write_bound(&mut stream, &refused).await,
                        "tell a refused client why",
                    );
                }
            }
        };
        let listening = match listen(port).await {
            Ok(listening) => listening,
            Err(err) => {
                let refused = harness::Bound {
                    error: Some(format!("{err:#}")),
                };
                link_format::Reported::reported(
                    write_bound(&mut stream, &refused).await,
                    "tell a refused client why",
                );
                return Err(err);
            }
        };
        // Answered once its port is: the agent can be sent its first
        // message at once.
        write_bound(&mut stream, &harness::Bound::default()).await?;
        // And its tools begun and its model reached now, while that
        // message is on its way.
        harness.start_tools(&agent);
        let (reaching, reached) = (harness.clone(), agent.clone());
        tokio::spawn(async move { reaching.reach_model(&reached).await });
        link_format::log::set_agent(agent.id());
        link_harness::note!("Link Harness bound to agent {}", agent.name());
        let name = agent.name().to_string();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                link_format::Reported::reported(
                    read_bind(&mut stream).await,
                    "read what a client asked to bind",
                );
                let refused = harness::Bound {
                    error: Some(format!(
                        "this harness is bound to agent {name}, once: start another for another"
                    )),
                };
                link_format::Reported::reported(
                    write_bound(&mut stream, &refused).await,
                    "tell a refused client why",
                );
            }
        });
        answer(harness, vec![(agent, listening)], None).await
    })
}

/// The [`harness::Bind`] line on `stream`, at most
/// [`harness::BIND_MAX`] of it.
async fn read_bind(stream: &mut tokio::net::UnixStream) -> anyhow::Result<harness::Bind> {
    use tokio::io::AsyncBufReadExt;
    let mut line = String::new();
    tokio::io::BufReader::new(tokio::io::AsyncReadExt::take(stream, harness::BIND_MAX))
        .read_line(&mut line)
        .await
        .within("reading its binding")?;
    anyhow::ensure!(line.ends_with('\n'), "its binding isn't a line of JSON");
    serde_json::from_str(&line).within("reading its binding")
}

async fn write_bound(
    stream: &mut tokio::net::UnixStream,
    bound: &harness::Bound,
) -> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    stream
        .write_all(format!("{}\n", serde_json::to_string(bound)?).as_bytes())
        .await?;
    Ok(())
}

/// The harness for the agent `bind` names, and its port: its identity
/// from the binding, its endpoint's key the binding's, its settings those
/// it was bound with, held in memory (no settings file is read or
/// written), its conversations' driver called through the store bridge
/// at `bind.store`, and its tools those its settings name.
fn bound(bind: harness::Bind) -> anyhow::Result<(Arc<Harness>, Agent, u16)> {
    let agent = Agent::with_identity(&bind.agent.name, &bind.agent.id, &bind.agent.owner)?;
    anyhow::ensure!(
        !bind.key.is_empty() && !bind.key.expose().chars().any(char::is_control),
        "its binding has no key"
    );
    let settings = &bind.settings;
    anyhow::ensure!(
        settings.files.is_absolute(),
        "its binding's files folder isn't an absolute path"
    );
    let mut config = Config::from_settings(settings);
    config.endpoint_key = Some(bind.key.duplicate());
    // Its conversations' driver: their place, where its machine keeps
    // them off the machine; else as its settings or its spec name it.
    // Called through the bridge it was bound with; none bound, none.
    let placed = settings.storage.as_ref().and_then(|storage| {
        let places = &storage.places;
        places
            .elsewhere(link_store_contract::storage::Collection::Conversations)
            .then(|| {
                places
                    .of(link_store_contract::storage::Collection::Conversations)
                    .to_string()
            })
    });
    let driver = placed
        .or_else(|| settings.store.as_ref().map(|at| at.driver.clone()))
        .or_else(|| {
            let way = config
                .opinions()
                .storage
                .unwrap_or_default()
                .conversations()
                .to_string();
            (![agent_spec::LOG, agent_spec::COMPACT].contains(&way.as_str())).then_some(way)
        });
    // The storage bridge: the socket its settings name, else the one
    // it was bound with.
    if let Some(storage) = config.storage.as_mut()
        && storage.socket.is_none()
    {
        storage.socket = bind.store.clone();
    }
    let socket = config
        .storage
        .as_ref()
        .and_then(|s| s.socket.clone())
        .or_else(|| bind.store.clone());
    config.store = match (socket, driver) {
        (Some(socket), Some(driver)) => {
            link_store_contract::store::check_name(&driver)?;
            Some(link_store_contract::store::BridgeAt { driver, socket })
        }
        _ => None,
    };
    let mut agents = Agents::default();
    agents.add(agent.clone(), link_files::home_dir(), {
        let agent = settings
            .agent
            .clone()
            .unwrap_or_else(|| settings.files.clone());
        Folder {
            home: settings.files.clone(),
            data: settings.data.clone().unwrap_or_else(|| agent.clone()),
            agent,
        }
    });
    let servers = tools::from_env(tool_env(settings));
    if let Some(line) = tools::line(servers.iter().map(|s| s.name.as_str())) {
        link_harness::note!("{line}");
    }
    agents.allow_tools(&agent, servers);
    let store = Arc::new(Files::new(agents.clone()).holding(&agent, config));
    store.finish_cut_moves(&agent);
    let approvals = approvals(&agent, |name| std::env::var(name).ok())?;
    Ok((
        Arc::new(Harness::new(agents, store)?.with_approvals(approvals)),
        agent,
        port(),
    ))
}

/// The tools `settings` name, as the environment a start would have
/// given them in: memory at `$LNK_MEMORY`, `run`, `file` and `code` at
/// theirs, each other at `$LNK_TOOL_<NAME>`.
fn tool_env(settings: &Settings) -> Vec<(String, String)> {
    settings
        .mcp_servers()
        .into_iter()
        .map(|(name, url)| {
            let key = match name.as_str() {
                "memory" => link_memory_tool_contract::MEMORY_ENV.to_string(),
                "run" => link_harness_contract::harness::RUN_ENV.to_string(),
                "file" => link_harness_contract::harness::FILE_ENV.to_string(),
                "code" => link_harness_contract::harness::CODE_ENV.to_string(),
                _ => format!("LNK_TOOL_{}", name.to_ascii_uppercase().replace('-', "_")),
            };
            (key, url)
        })
        .collect()
}
