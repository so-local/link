//! ASP's agent state, as Link Harness keeps it: its sessions, each
//! conversation of its store, both ways. Who the agent is, its skills
//! and its memory are the agent's spec and Link's memory, which Link
//! carries to any harness itself.

use link_agent_state_protocol::acp::schema::v1::SessionId;
use link_agent_state_protocol::forms::Session;
use link_agent_state_protocol::methods::{Described, Export, Exported, Import, Imported, NotTaken};
use link_agent_state_protocol::parts::Pages;
use link_agent_state_protocol::{AgentState, Kind, State};
use link_harness_contract::harness::switching::TURN_WAIT;

use super::{Connection, thread_of};
use crate::agent::Thread;

/// What it gives and takes.
pub fn kinds() -> AgentState {
    AgentState {
        export: vec![Kind::Sessions],
        import: vec![Kind::Sessions],
    }
}

pub fn content() -> Vec<link_harness_contract::harness::switching::SessionContent> {
    use link_harness_contract::harness::switching::SessionContent;
    vec![
        SessionContent::Tools,
        SessionContent::Images,
        SessionContent::Resources,
    ]
}

pub(super) fn describe(connection: &Connection) -> anyhow::Result<Described> {
    let threads = connection.server.harness.threads(&connection.agent)?;
    Ok(Described {
        kinds: [(Kind::Sessions, threads.len())].into(),
    })
}

/// The page of its conversations asked for, each as `session/load` replays
/// it, read while no turn runs.
pub(super) async fn export(connection: &Connection, asked: &Export) -> anyhow::Result<Exported> {
    let (harness, agent) = (&connection.server.harness, &connection.agent);
    let leaving = || (connection.leaving.lock()).unwrap_or_else(|e| e.into_inner());
    // An export begun again ends the one before.
    let held = leaving().take();
    if !asked.kinds.contains(&Kind::Sessions) {
        return Ok(Exported::default());
    }
    let pages = match &asked.cursor {
        Some(cursor) => Some(Pages::go_on(held, cursor)?),
        None => None,
    };
    let page = || {
        let pages = match &pages {
            Some(pages) => pages.clone(),
            None => harness.pages(agent)?,
        };
        harness.exported_page(agent, pages)
    };
    let paged = harness.between_turns(agent, TURN_WAIT, page).await;
    // One refused while a turn runs is asked for again.
    let (exported, next) = match paged {
        Ok((exported, next)) => (Ok(exported), next),
        Err(refused) => (Err(refused), pages),
    };
    *leaving() = next;
    exported
}

/// The pages of the conversations of `store`.
pub(crate) fn pages(
    store: &dyn crate::store::Store,
    agent: &crate::agent::Agent,
) -> anyhow::Result<Pages> {
    let threads = store.threads(agent)?;
    let names = threads.iter().map(|thread| thread.name().to_string());
    Ok(Pages::new(names.collect()))
}

/// The next of `pages`, its conversations read one at a time, and those
/// after it.
pub(crate) fn exported_page(
    store: &dyn crate::store::Store,
    agent: &crate::agent::Agent,
    pages: Pages,
) -> anyhow::Result<(Exported, Option<Pages>)> {
    let read = |name: &str| {
        let session = exported_session(store, agent, &Thread::new(name)?)?;
        // One erased since its name was read holds nothing.
        Ok(Some(session).filter(|one| !one.updates.is_empty() || one.tools.is_some()))
    };
    let (sessions, next) = pages.next(&State::default(), read)?;
    let state = State {
        sessions: Some(sessions),
        ..State::default()
    };
    let next_cursor = next.as_ref().map(Pages::cursor);
    Ok((Exported { state, next_cursor }, next))
}

/// `thread` whole, under the name it goes out by.
fn exported_session(
    store: &dyn crate::store::Store,
    agent: &crate::agent::Agent,
    thread: &Thread,
) -> anyhow::Result<Session> {
    let snapshot = store.snapshot(agent, thread)?;
    let origin = snapshot.events.first().and_then(|e| e.origin.clone());
    let mut session = super::history::session(agent, thread, snapshot, |part| {
        store.part(agent, thread, &part.file)
    })?;
    // Read after its messages: a list that came meanwhile is in it.
    session.tools = store.tools(agent, thread)?;
    if let Some(origin) = origin {
        session.session_id = origin.into();
    }
    Ok(session)
}

/// The shared native export path, whether the harness runs or is stopped.
pub fn exported_state(
    store: &dyn crate::store::Store,
    agent: &crate::agent::Agent,
    kinds: &[Kind],
) -> anyhow::Result<State> {
    if !kinds.contains(&Kind::Sessions) {
        return Ok(State::default());
    }
    let threads = store.threads(agent)?;
    let sessions = (threads.iter()).map(|thread| exported_session(store, agent, thread));
    Ok(State {
        sessions: Some(sessions.collect::<anyhow::Result<_>>()?),
        ..State::default()
    })
}

/// Each session a conversation: its thread's, where it's one that holds
/// nothing yet or that the session goes on from; else, one that parted,
/// `<thread>~<harness>` for the harness it came from; else a new one.
pub(super) fn import(connection: &Connection, asked: Import) -> anyhow::Result<Imported> {
    let harness = &connection.server.harness;
    let state = (connection.arriving.lock())
        .unwrap_or_else(|e| e.into_inner())
        .take(asked);
    let mut imported = Imported::default();
    imported.not_taken.extend(state.omissions.iter().cloned());
    let mut contract = link_harness_contract::harness::Contract::new(true);
    contract.session_content = content();
    let omitted = contract.session_omissions(&state);
    if !omitted.is_empty() {
        imported.not_taken.push(NotTaken {
            kind: Kind::Sessions,
            reason: format!(
                "{} stay in the portable archive and are not used in native context",
                omitted
                    .into_iter()
                    .map(|kind| kind.words())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        });
    }
    for kind in state.kinds() {
        let reason = match kind {
            Kind::Sessions => continue,
            // Each named: its owner adds those they want to the agent's spec.
            Kind::Tools => format!(
                "Link Harness reads its tools from the agent's spec, which doesn't hold {}",
                servers(state.tools.as_deref().unwrap_or_default())
            ),
            _ => "Link Harness reads it from the agent's spec, which Link writes".into(),
        };
        imported.not_taken.push(NotTaken { kind, reason });
    }
    let Some(sessions) = state.sessions else {
        return Ok(imported);
    };
    // Each list of tools is read before any session is kept: one that isn't
    // a list leaves nothing half taken.
    for session in &sessions {
        link_connection_contract::tools_header(session.tools.as_deref().unwrap_or_default())?;
    }
    for session in sessions {
        // Its thread's, else a copy beside it named for the harness it
        // came from, else one of its own.
        let copy = session
            .harness
            .as_ref()
            .map(|from| SessionId::new(format!("{}~{from}", session.session_id.0)));
        let mut thread = None;
        for id in [Some(&session.session_id), copy.as_ref()]
            .into_iter()
            .flatten()
        {
            let Ok(named) = thread_of(&chat_for(id)) else {
                continue;
            };
            if harness.bring(&connection.agent, &named, &session, origin(id, &named))? {
                thread = Some(named);
                break;
            }
        }
        let thread = match thread {
            Some(thread) => thread,
            None => {
                let last = copy.as_ref().unwrap_or(&session.session_id);
                let thread = match unlisted(last) {
                    true => Thread::new(&link_connection_contract::new_chat()?)?,
                    false => super::fresh(),
                };
                // Under its own name: the one it came with is already the
                // chat's it parted from, and two can't go out under it.
                harness.bring(&connection.agent, &thread, &session, None)?;
                thread
            }
        };
        imported
            .sessions
            .insert(session.session_id, SessionId::new(thread.name()));
    }
    imported.taken.push(Kind::Sessions);
    Ok(imported)
}

/// Whether a conversation named `id` is another harness's own record,
/// or a parted version of one: a name no chat list shows.
fn unlisted(id: &SessionId) -> bool {
    ["native:", "branch:"].iter().any(|of| id.0.starts_with(of))
}

/// The session whose thread takes in the one named `id`: a chat its owner
/// lists and goes on with, the same each time, where `id` is [`unlisted`].
fn chat_for(id: &SessionId) -> SessionId {
    if !unlisted(id) {
        return id.clone();
    }
    let digest = link_digest::sha256(id.0.as_bytes());
    SessionId::new(link_harness_wire::message::chat_from(&digest))
}

/// The name `thread` keeps to go out under: `id`, where it isn't the
/// thread's own.
fn origin<'a>(id: &'a SessionId, thread: &Thread) -> Option<&'a str> {
    (unlisted(id) && thread.name() != &*id.0).then_some(&*id.0)
}

/// The names of MCP servers `servers`, as a sentence lists them.
fn servers(servers: &[link_agent_state_protocol::acp::schema::v1::McpServer]) -> String {
    use link_agent_state_protocol::acp::schema::v1::McpServer;
    let names: Vec<&str> = servers
        .iter()
        .map(|server| match server {
            McpServer::Http(server) => server.name.as_str(),
            McpServer::Sse(server) => server.name.as_str(),
            McpServer::Stdio(server) => server.name.as_str(),
            _ => "an MCP server",
        })
        .collect();
    match names.split_last() {
        None => "its MCP servers".into(),
        Some((last, [])) => format!("MCP server {last}"),
        Some((last, rest)) => format!("MCP servers {} and {last}", rest.join(", ")),
    }
}
