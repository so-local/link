//! `lnk-harness`: the adapter for Link Harness, and the harness
//! itself (`serve`). `lnk-agent` runs it; see `link_harness_contract::harness`
//! for the commands.
//!
//! It runs from where it's installed, that file alone read into the
//! sandbox, so every agent shares one copy of it; `configure` keeps its
//! settings through its store (`config.json` in its home); the
//! harness serves chat completions on its port, for Link's connections
//! (`endpoint`), and speaks no connection itself. Its tools are the MCP
//! servers in its environment (`$LNK_MEMORY`, `$LNK_TOOL_<NAME>`).

use std::{io::Read, path::PathBuf, sync::Arc};

use anyhow::{anyhow, bail};
use link_agent_spec as agent_spec;
use link_format::{Address, Done, Out, Report, WithinExt, cmd, sentence};
use link_harness::cli::{
    Command, ConversationsCreateArgs, ConversationsForkArgs, ConversationsMoveArgs, HarnessAskArgs,
    HarnessConversationArgs, HarnessServeArgs,
};
use link_harness::{
    agent::{Agent, Agents, Folder},
    config::Config,
    prompt,
    server::{self, Server},
    store::{Files, Store, Way},
    tools,
    turn::Harness,
};
use link_harness_contract::declared;
use link_harness_contract::harness::{self, HandedStorage, Launch, Settings};

mod blank;
mod shared;
use shared::{approvals, shared};
/// Its port: the first of the block Link gives its agent (`LNK_PORT`),
/// else its own ([`Port`]).
fn port() -> u16 {
    harness::base_port(PORT.default)
}

/// Its port outside Link, as `port.toml` says.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    default: u16,
}

static PORT: std::sync::LazyLock<Port> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("port.toml")).expect("Link Harness's port")
});

/// This program, as it runs in the sandbox: where it's installed.
fn program() -> anyhow::Result<PathBuf> {
    let me = link_secretive::process::program().within("finding this program")?;
    Ok(me.canonicalize().unwrap_or(me))
}

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::saved::own(&[link_harness::config::saved]);
    link_core::describe_component!();
    let code = link_settings::output::run(try_main);
    // A compact conversation's folds handed on, done before it ends.
    link_store_contract::store::compact::settle();
    code
}

/// A protocol answer for the program that runs this one, as `T`, its
/// declared output: the JSON of `value` and a newline. With `--json` it is
/// the reply.
fn answer_with<T>(out: &mut Out, value: &impl serde::Serialize) -> Result<Done, Report>
where
    T: serde::de::DeserializeOwned + serde::Serialize + link_actions::value::Validate,
{
    if out.is_json() {
        link_actions::answer::reply::<T>(out, value)?;
    } else {
        let line = link_actions::answer::json_line::<T>(value)?;
        out.data(&line);
    }
    Ok(Done::shown())
}

/// What a command that failed says to try: Link starts the harness.
fn failed(why: anyhow::Error) -> Report {
    Report::from(why).next(
        cmd!("lnk agent start"),
        "start the agent this harness runs for",
    )
}

/// A conversation that isn't there, refused, leads to the agent's list
/// of chats, where the right name is: the first-agent journey's grade read
/// "link-up has no conversation link:main" with `lnk agent start` after
/// it. Any other error is `otherwise`'s.
fn unknown_chat(err: anyhow::Error, otherwise: fn(anyhow::Error) -> Report) -> Report {
    match err.chain().any(|c| c.is::<link_format::Refused>()) {
        true => Report::from(err).next(cmd!("lnk agent chat list"), "see its chats"),
        false => otherwise(err),
    }
}

fn try_main(out: &mut Out) -> Result<Done, Report> {
    match link_harness::cli::parse() {
        // Nothing to install: it runs from where it is.
        Command::HarnessInstall(_) => Ok(Done::shown()),
        Command::HarnessConfigure(_) => {
            let mut input = String::new();
            std::io::stdin()
                .read_to_string(&mut input)
                .within("reading its settings on stdin")?;
            let settings: Settings =
                serde_json::from_str(&input).within("reading settings on stdin")?;
            // Its settings are in its home: the files folder, unset, is
            // the one the settings name.
            let (agent, agents) = agents(Some(settings.files.clone())).map_err(failed)?;
            Files::new(agents)
                .set_config(&agent, &Config::from_settings(&settings))
                .map_err(failed)?;
            Ok(Done::shown())
        }
        // It reaches its model at the proxy's address, holding no key; its
        // endpoint proves it's the harness before it's sent its key, and
        // answers only the agents it runs; it takes one port.
        Command::HarnessContract(_) => {
            let contract = harness::Contract {
                session_content: link_harness::acp::session_content(),
                proof: true,
                // It's an ACP agent: every client reaches it so.
                agent: true,
                // This program is all of it.
                installed: true,
                // Its one port: its endpoint.
                ports: Some(1),
                // Its default instructions are the spec's.
                instructions: true,
                // It reads who a message is from, and passes its hops on.
                from: true,
                recover: true,
                // It keeps a conversation's tools, narrowed by a list.
                tools: true,
                // The commands and code its model runs are in sandboxes of
                // their own, never beside it.
                vouches: true,
                // It sends each call with its work's binding.
                work: true,
                // It takes a message's images and documents.
                parts: true,
                // It writes only chats/ of the agent's files.
                folders: true,
                // It prints the prompt it sends its model.
                prompt: true,
                // One process may serve several agents of one owner.
                shared: true,
                // It prints a conversation, and moves its conversations to
                // the way its spec keeps them.
                conversations: true,
                conversation_history: true,
                conversation_fork: true,
                // It can start blank, and be bound to one agent later.
                blank: true,
                // An hour: asleep, its first words take a second, while
                // awake and idle it holds little, its tools' servers ended.
                idle_after: Some("1h".into()),
                // Its conversations, given and taken over ASP; its notes
                // the agent's own, where a switch writes what it remembered
                // elsewhere.
                state: link_harness::acp::state_kinds(),
                offline_state: true,
                notes: true,
                // Every feature, read from the agent's spec at each turn.
                features: Some(
                    harness::features::Feature::ALL
                        .into_iter()
                        .map(|f| (f, harness::features::Honor::Spec))
                        .collect(),
                ),
                logins: true,
                ..harness::Contract::new(true)
            };
            answer_with::<declared::Contract>(out, &contract)
        }
        Command::HarnessCommand(_) => {
            answer_with::<declared::Launch>(out, &launch(program().map_err(failed)?))
        }
        Command::HarnessAsk(given) => ask(out, given),
        Command::HarnessHealth(_) => match harness::http_ok(port(), "/health") {
            true => Ok(Done::shown()),
            false => Err(Report::error(sentence!(
                "The harness doesn't answer on port {}.",
                Address::local(port())
            ))
            .next(
                cmd!("lnk agent start"),
                "start the agent this harness runs for",
            )),
        },
        // Where its ACP is reached: a WebSocket at this address.
        Command::HarnessEndpoint(_) => {
            let url = format!(
                "http://127.0.0.1:{}{}",
                port(),
                link_connection_contract::acp::ACP_PATH
            );
            answer_with::<declared::Endpoint>(out, &url)
        }
        // Nothing beyond Link's defaults, whatever the settings.
        Command::HarnessNeeds(_) => answer_with::<declared::Needs>(out, &harness::Needs::default()),
        // It speaks no connection itself: Link carries them.
        Command::HarnessConnections(_) => {
            answer_with::<declared::Connections>(out, &Vec::<()>::new())
        }
        // It has no way to sign in to a provider: its model's key is the
        // only one it takes, and Link hands it.
        Command::HarnessLogins(_) => {
            answer_with::<declared::Logins>(out, &harness::logins::Logins::default())
        }
        Command::HarnessTraces(_) => answer_with::<declared::Traces>(out, &Vec::<()>::new()),
        // Its conversations and instructions are in the agent's files,
        // which move anyway; its home holds what `configure` writes, and
        // the tools' lists, derived.
        Command::StateShow(_) => answer_with::<declared::State>(out, &harness::State::default()),
        Command::StateExport(_) => {
            let (agent, agents) = agents(None).map_err(failed)?;
            let store = Files::new(agents).through(HandedStorage::taken().map_err(failed)?);
            let state = link_harness::acp::exported_state(
                &store,
                &agent,
                &[link_agent_state_protocol::Kind::Sessions],
            )
            .map_err(failed)?;
            answer_with::<declared::Exported>(out, &state)
        }
        Command::HarnessServe(given) => {
            link_format::daemon::keeps_running();
            serve(given).map(|()| Done::shown()).map_err(failed)
        }
        // The prompt its model is sent now, from the store as a turn reads
        // it: exactly, or as JSON with its sections.
        Command::HarnessInstructions(_) => instructions(out),
        // A conversation as a person reads it, wherever it's kept.
        Command::HarnessConversation(given) => conversation(out, given),
        Command::ConversationsList(_) => conversations(out, Conversations::List),
        Command::ConversationsCreate(given) => conversations(out, Conversations::Create(given)),
        Command::ConversationsFork(given) => conversations(out, Conversations::Fork(given)),
        // Each conversation kept another way than the spec says, moved to
        // its way, the agent stopped.
        Command::ConversationsMove(given) => conversations(out, Conversations::Move(given)),
    }
}

/// `instructions [--json]`: the prompt its model is sent now.
fn instructions(out: &mut Out) -> Result<Done, Report> {
    let (agent, agents) = agents(None).map_err(failed)?;
    let folder = agents.paths(&agent).map_err(failed)?.folder();
    let store = Files::new(agents);
    let config = store.config(&agent).map_err(failed)?;
    // Its tools as a turn last listed them: this process starts none.
    let servers = store
        .tool_lists(&agent)
        .map(|lists| lists.servers)
        .unwrap_or_default();
    let notepad = servers
        .iter()
        .any(|list| list.name == prompt::NOTEPAD && !list.tools.is_empty());
    let mut tools: Vec<(String, String)> = servers
        .into_iter()
        .filter(|list| !list.instructions.is_empty() && !list.tools.is_empty())
        .map(|list| (list.name, list.instructions))
        .collect();
    tools.sort();
    // As the owner's conversations are sent it.
    let given = prompt::Given {
        model: Some(&config.model),
        tools: &tools,
        others: false,
        notepad,
    };
    let prompt = prompt::compose(&store, &agent, &config, &folder, given).map_err(failed)?;
    match out.is_json() {
        true => link_actions::answer::reply::<declared::Instructions>(out, &prompt)?,
        false => out.data(prompt.system.as_bytes()),
    }
    Ok(Done::shown())
}

/// `conversation <thread> [--json]`.
fn conversation(out: &mut Out, given: HarnessConversationArgs) -> Result<Done, Report> {
    let thread = given.thread;
    let thread = link_harness::agent::Thread::new(&thread).map_err(failed)?;
    let (agent, agents) = agents(None).map_err(failed)?;
    let store = Files::new(agents).through(HandedStorage::taken().map_err(failed)?);
    if out.is_json() {
        let history = store.history(&agent, &thread).map_err(failed)?;
        link_actions::answer::reply::<declared::History>(out, &history)?;
    } else {
        let text = store
            .conversation(&agent, &thread)
            .map_err(|err| unknown_chat(err, failed))?;
        out.data(text.as_bytes());
    }
    Ok(Done::shown())
}

/// Which of `conversations list | create | fork | move` it was given.
enum Conversations {
    List,
    Create(ConversationsCreateArgs),
    Fork(ConversationsForkArgs),
    Move(ConversationsMoveArgs),
}

/// `conversations list | create | fork | move`.
fn conversations(out: &mut Out, given: Conversations) -> Result<Done, Report> {
    let (agent, agents) = agents(None).map_err(failed)?;
    let store = Files::new(agents).through(HandedStorage::taken().map_err(failed)?);
    match given {
        Conversations::List => answer_with::<declared::Conversations>(
            out,
            &store.list_conversations(&agent).map_err(failed)?,
        ),
        Conversations::Create(given) => answer_with::<declared::History>(
            out,
            &store
                .create_chat(&agent, given.title.as_deref())
                .map_err(failed)?,
        ),
        Conversations::Fork(given) => {
            let thread = link_harness::agent::Thread::new(&given.thread).map_err(failed)?;
            let forked = store
                .fork_conversation(&agent, &thread, &given.before)
                .map_err(failed)?;
            answer_with::<declared::History>(out, &forked)
        }
        Conversations::Move(given) => {
            let to = match given.way {
                Some(name) => {
                    if ![agent_spec::LOG, agent_spec::COMPACT].contains(&name.as_str()) {
                        link_store_contract::store::check_name(&name).map_err(failed)?;
                    }
                    Way::named(&name)
                }
                None => store.configured(&agent),
            };
            let moves = store.move_conversations(&agent, &to).map_err(failed)?;
            let mut text = String::new();
            for (thread, from) in &moves.moved {
                text += &format!("{}: {} to {}\n", thread.name(), from.name(), to.name());
            }
            for (thread, from) in &moves.left {
                text += &format!(
                    "{}: left in {}, which has no messages of it\n",
                    thread.name(),
                    from.name()
                );
            }
            if text.is_empty() && moves.failed.is_empty() {
                text = format!("Every conversation is kept {} already.\n", to.name());
            }
            out.data(text.as_bytes());
            if !moves.failed.is_empty() {
                let each: Vec<String> = moves
                    .failed
                    .iter()
                    .map(|(name, why)| format!("{name}: {why:#}"))
                    .collect();
                return Err(failed(anyhow::anyhow!(
                    "these weren't moved, and are kept as they were: {}",
                    each.join("; ")
                )));
            }
            Ok(Done::shown())
        }
    }
}

/// Runs `program`, which its sandbox reads, and nothing beside it: every
/// agent shares the one file, and its pages in memory. The stores that keep
/// its conversations are the host's to add, which sees them.
fn launch(program: PathBuf) -> Launch {
    Launch {
        argv: vec![program.display().to_string(), "serve".into()],
        read: vec![program],
        ports: vec![port()],
        serve: Some(vec![port()]),
        ..Launch::default()
    }
}

/// The agent this process runs for (`LNK_AGENT`, with its ID, owner and
/// service in `LNK_AGENT_ID`, `LNK_OWNER` and `LNK_AGENT_SERVICE` when
/// Link gives them), with its
/// home and its folder: its Home (`LNK_FILES`) and its own
/// (`LNK_AGENT_FOLDER`; unset, its Home holds everything), and its data
/// (`LNK_AGENT_DATA`; unset, its own folder holds it).
fn agents(files: Option<PathBuf>) -> anyhow::Result<(Agent, Agents)> {
    let name = std::env::var("LNK_AGENT").unwrap_or_else(|_| "main".into());
    let id = std::env::var(link_agent_contract::identity::AGENT_ID_ENV);
    let owner = std::env::var(link_agent_contract::identity::OWNER_ENV);
    let agent = match (id, owner) {
        (Ok(id), Ok(owner)) => Agent::with_identity(&name, &id, &owner)?,
        _ => Agent::new(&name)?,
    };
    let agent = match std::env::var(link_agent_contract::identity::SERVICE_ENV) {
        Ok(service) => agent.acting_as(&service)?,
        Err(_) => agent,
    };
    let files = std::env::var_os("LNK_FILES")
        .map(PathBuf::from)
        .or(files)
        .ok_or_else(|| {
            link_format::refused(anyhow!(
                "LNK_FILES isn't set: lnk agent start --agent <name> runs it"
            ))
        })?;
    let own = std::env::var_os(link_harness_contract::harness::AGENT_FOLDER_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| files.clone());
    let data = std::env::var_os(link_harness_contract::harness::AGENT_DATA_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| own.clone());
    let mut agents = Agents::default();
    agents.add(
        agent.clone(),
        link_files::home_dir(),
        Folder {
            home: files,
            agent: own,
            data,
        },
    );
    Ok((agent, agents))
}

/// Async workers: a turn waits on its model and its tools, not on these,
/// and its file reads and writes leave them (`block_in_place`), so two
/// serve every thread of an agent; one per core would cost an idle agent
/// a thread and its stack each.
const WORKERS: usize = 2;

/// The harness's runtime: [`WORKERS`] workers, whatever the cores.
/// `ask <thread> [--from <sender>]`: one message, on stdin after the
/// endpoint key's line, asked of the harness on this machine's port
/// over ACP, as a bridge asks it; its answer printed.
fn ask(out: &mut Out, given: HarnessAskArgs) -> Result<Done, Report> {
    let (thread, from) = (given.thread, given.from);
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .within("reading the message on stdin")?;
    let (key, message) = input
        .split_once('\n')
        .within("the endpoint key's line, then the message, on stdin")?;
    let bridge = link_connection_contract::Bridge {
        agent: std::env::var("LNK_AGENT").unwrap_or_default(),
        endpoint: format!(
            "http://127.0.0.1:{}{}",
            port(),
            link_connection_contract::acp::ACP_PATH
        ),
        key: key.trim().to_string().into(),
        proof: true,
        ..Default::default()
    };
    let speaker = from
        .as_deref()
        .map(|from| link_connection_contract::Speaker {
            from,
            name: None,
            hops: 0,
        });
    let (progress, _) = tokio::sync::watch::channel(link_connection_contract::Progress::default());
    let asked =
        runtime()
            .within("starting its runtime")?
            .block_on(link_connection_contract::ask_from(
                &bridge,
                &thread,
                message.trim_end_matches('\n'),
                speaker,
                &progress,
            ))?;
    match asked {
        link_connection_contract::Asked::Answer(answer)
        | link_connection_contract::Asked::Along(answer) => {
            out.data(format!("{answer}\n").as_bytes())
        }
        link_connection_contract::Asked::Steered => out.data(b"\n"),
    }
    Ok(Done::shown())
}

fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(WORKERS)
        .enable_all()
        .build()
}

/// The harness: answers on its port until stopped. With `--agents
/// <file>`, every agent the file names ([`harness::SharedAgents`]), each
/// on its own port, from this one process; with `--control <control>`, no
/// agent until one is bound ([`blank`]).
fn serve(given: HarnessServeArgs) -> anyhow::Result<()> {
    let mut until_gone = None;
    let (agents, served, its_approvals) = match (
        given.agents.map(PathBuf::from),
        given.control.map(PathBuf::from),
    ) {
        (None, None) => {
            let (agent, mut agents) = agents(None)?;
            link_harness::said::to_log(Some(agent.id()));
            // The tools Link's bridge runs for it, outside its sandbox.
            let servers = tools::from_env(link_secretive::process::variables(tools::names_a_tool));
            // By name: its address holds the path that is its secret.
            if let Some(line) = tools::line(servers.iter().map(|s| s.name.as_str())) {
                link_harness::note!("{line}");
            }
            agents.allow_tools(&agent, servers);
            (agents, vec![(agent, port())], Vec::new())
        }
        (Some(file), None) => {
            // Its agents' lines each name their own.
            link_harness::said::to_log(None);
            until_gone = Some(file.clone());
            shared(&file)?
        }
        (None, Some(control)) => {
            link_harness::said::to_log(None);
            return blank::start(&control);
        }
        _ => bail!("serve [--agents <file> | --control <control>]"),
    };
    let store = Arc::new(Files::new(agents.clone()));
    for (agent, _) in &served {
        store.finish_cut_moves(agent);
    }
    let harness = Harness::new(agents, store)?.with_approvals(its_approvals);
    let harness = Arc::new(harness);
    let runtime = runtime()?;
    runtime.block_on(async {
        // Each port taken at once, so one held already fails the start
        // now; listened on only once its tools are listed, so nothing is
        // let in that it wouldn't answer: until then a connection is
        // refused, and its health check, and `lnk agent show`, learn at
        // once that it isn't answering yet.
        let mut claimed = Vec::new();
        for (agent, port) in served {
            claimed.push((agent, claim(port)?, port));
        }
        // Its tools listed before it answers, its health check too: the
        // prompt `instructions` prints is the one its first turn sends.
        futures_util::future::join_all(
            claimed
                .iter()
                .map(|(agent, _, _)| harness.list_tools(agent)),
        )
        .await;
        let mut listening = Vec::new();
        for (agent, socket, port) in claimed {
            listening.push((agent, open(socket, port)?));
        }
        answer(harness, listening, until_gone).await
    })
}

/// A listener on `port` of this machine's loopback (inside its sandbox's
/// own network, when it has one).
async fn listen(port: u16) -> anyhow::Result<tokio::net::TcpListener> {
    open(claim(port)?, port)
}

/// `port` of this machine's loopback taken, nothing let in yet: a
/// connection to it is refused until it's [`open`]ed.
fn claim(port: u16) -> anyhow::Result<tokio::net::TcpSocket> {
    let socket = tokio::net::TcpSocket::new_v4().within("making a socket")?;
    // As `TcpListener::bind` does: a port its last run left in TIME_WAIT
    // is taken again.
    socket.set_reuseaddr(true).within("making a socket")?;
    socket
        .bind(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
        .within(format!("listening on 127.0.0.1:{port}"))?;
    Ok(socket)
}

/// The port [`claim`]ed, listened on: answering from now.
fn open(socket: tokio::net::TcpSocket, port: u16) -> anyhow::Result<tokio::net::TcpListener> {
    let listener = socket
        .listen(1024)
        .within(format!("listening on 127.0.0.1:{port}"))?;
    link_harness::note!("Link Harness answering on 127.0.0.1:{port}");
    Ok(listener)
}

/// Answers each agent of `listening` on its listener, from `harness`,
/// until stopped: a turn a crash left running is finished first. It
/// stops on SIGINT, SIGTERM or SIGHUP, which `lnk` passes on to it, and,
/// given `until_gone`, the agents file a shared harness serves, when that
/// file is removed, as its owner's harness does for a change of its
/// agents. Stopping, it takes no new connection, and those it has are
/// answered until their clients close them, and their turns finish, for
/// at most [`DRAIN`]; then it exits successfully.
#[expect(clippy::disallowed_methods, reason = "the idle sweep's own period")]
async fn answer(
    harness: Arc<Harness>,
    listening: Vec<(Agent, tokio::net::TcpListener)>,
    until_gone: Option<std::path::PathBuf>,
) -> anyhow::Result<()> {
    // A turn a crash left running is finished: its calls answered as
    // not made again, and the model asked to go on.
    for (agent, _) in &listening {
        let (recovering, agent) = (harness.clone(), agent.clone());
        tokio::spawn(async move { recovering.recovering(&agent).await });
    }
    // Tools' sessions no turn has used for a while, or started long
    // ago, end, and their processes with them; so does what's remembered
    // of conversations no one reads.
    let idle = harness.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            idle.end_idle_tools().await;
            idle.rest();
        }
    });
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let mut serving = tokio::task::JoinSet::new();
    for (agent, listener) in listening {
        let server = Arc::new(Server::sharing(harness.clone(), agent));
        // Each piece of an answer goes out at once, not after the
        // connection's delayed ACK: every message opens a new connection.
        let listener = axum::serve::ListenerExt::tap_io(listener, |tcp| {
            link_format::Reported::reported(tcp.set_nodelay(true), "set a connection's delay");
        });
        let mut stopping = stopping.clone();
        serving.spawn(async move {
            axum::serve(listener, server::router(server))
                .with_graceful_shutdown(async move {
                    link_format::Reported::reported(
                        stopping.wait_for(|stop| *stop).await,
                        "wait for the answer to stop",
                    );
                })
                .await
        });
    }
    use tokio::signal::unix::{SignalKind, signal};
    let (mut interrupt, mut term, mut hangup) = (
        signal(SignalKind::interrupt()).within("catching SIGINT")?,
        signal(SignalKind::terminate()).within("catching SIGTERM")?,
        signal(SignalKind::hangup()).within("catching SIGHUP")?,
    );
    tokio::select! {
        ended = serving.join_next() => {
            if let Some(ended) = ended {
                ended??;
            }
            return Ok(());
        }
        () = gone(until_gone) => {}
        _ = interrupt.recv() => {}
        _ = term.recv() => {}
        _ = hangup.recv() => {}
    }
    link_harness::note!("Stopping: finishing the turns being answered.");
    if stop.send(true).is_err() {
        link_format::aside_failed("send to a listener", &"nothing is listening");
    }
    let drained = tokio::time::timeout(DRAIN, async {
        while let Some(ended) = serving.join_next().await {
            ended??;
        }
        // An ACP connection is a WebSocket, which no longer counts as the
        // server's once upgraded: each closed by its client, and each
        // prompt answered, too. A bridge asks on a connection it opened
        // just before, so one opened before the stop is asked and
        // answered here, never cut between its opening and its prompt.
        while harness.answers() > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        anyhow::Ok(())
    })
    .await;
    // A turn still running, such as a summary after its answer, is cut
    // off: its lease let go, so the next process takes the conversation
    // at once and finishes it, never waiting out the lease's lapse.
    let cut = harness.let_go();
    if cut > 0 {
        link_harness::note!(
            "Stopping: {cut} turn(s) still running end here, their conversations let go."
        );
    }
    match drained {
        Ok(ended) => ended,
        Err(_) => {
            link_harness::note!(
                "Stopping: a turn still running after {}s ends here.",
                DRAIN.as_secs()
            );
            Ok(())
        }
    }
}

/// Returns once `file` is removed; never without one.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a file's removal, which nothing announces"
)]
async fn gone(file: Option<std::path::PathBuf>) {
    let Some(file) = file else {
        return std::future::pending().await;
    };
    while file.exists() {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// How long a stopping harness lets the turns it's answering finish.
const DRAIN: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;

#[cfg(test)]
link_test_kit::program!(unit);
