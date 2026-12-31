//! Agent state over ASP (`_asp/state/describe`, `export` and `import`),
//! answered for the harness behind the hub: by the harness itself when
//! its `initialize` advertises agent state, else by its adapter's
//! [`Store`], which reads and writes the harness's own files, and by the
//! harness's own `session/list` and `session/load` for the sessions a
//! store doesn't give. Either way
//! a session is named by its thread, as the hub names it to a bridge: an
//! export renames each of the harness's sessions to its thread, and an
//! import keeps each session that came in as a thread of its own.

use std::sync::Arc;

use agent_client_protocol::schema::v1::{ListSessionsRequest, LoadSessionRequest, SessionId};
use link_harness_contract::asp::forms::Session;
use link_harness_contract::asp::methods::{
    Describe, Described, Export, Exported, Import, Imported, NotTaken,
};
use link_harness_contract::asp::parts::Pages;
use link_harness_contract::asp::{AgentState, Kind, State};
use link_harness_contract::harness::transcript::Once;

use crate::Hub;
use crate::activity::Capture;
use crate::continuity::{Archive, LeftOut};
use crate::harness::{Route, To, Up};
use crate::sessions::Sessions;

/// The harness's own store of what the agent is and said, as its adapter
/// reads and writes it, for a harness whose ACP speaks no agent state.
/// Its sessions are named by the harness's own ids.
pub trait Store: Send + Sync {
    /// The kinds it gives and takes.
    fn kinds(&self) -> AgentState;
    /// The `kinds` asked for, of those it gives.
    fn export(&self, kinds: &[Kind]) -> anyhow::Result<State>;
    /// [`Self::export`], giving `each` conversation as it's read and none in
    /// its answer, so one that can read them one at a time never holds all.
    fn export_each(&self, kinds: &[Kind], each: &mut dyn FnMut(Session)) -> anyhow::Result<State> {
        let mut state = self.export(kinds)?;
        state.sessions.take().into_iter().flatten().for_each(each);
        Ok(state)
    }
    /// `state` written into the harness's store: each session's new id
    /// by its id in `state`, and each kind it couldn't take, with why.
    fn import(&self, state: State) -> anyhow::Result<Imported>;
}

/// Who answers for the harness's state: the harness, or its adapter's
/// store, if any, with its sessions replayed when the harness lists and
/// loads them and the store doesn't give them.
enum Source {
    Harness,
    Kept {
        store: Option<Arc<dyn Store>>,
        replays: bool,
    },
}

impl Hub {
    fn source(&self, up: &Up) -> Source {
        let caps = &up.initialized.agent_capabilities;
        if AgentState::of(caps).is_some() {
            return Source::Harness;
        }
        Source::Kept {
            store: self.state.clone(),
            replays: caps.load_session && caps.session_capabilities.list.is_some(),
        }
    }

    /// What it advertises of agent state: the harness's own, else its
    /// store's kinds and the sessions it replays.
    pub(crate) fn advertised(&self, up: &Up) -> Option<AgentState> {
        let mut kinds = match self.source(up) {
            Source::Harness => AgentState::of(&up.initialized.agent_capabilities),
            Source::Kept { store, replays } => {
                let mut kinds = store.map(|store| store.kinds()).unwrap_or_default();
                if replays && !kinds.export.contains(&Kind::Sessions) {
                    kinds.export.insert(0, Kind::Sessions);
                }
                (!kinds.export.is_empty() || !kinds.import.is_empty()).then_some(kinds)
            }
        };
        if self.continuity.is_some() {
            let kinds = kinds.get_or_insert_with(AgentState::default);
            if !kinds.export.contains(&Kind::Sessions) {
                kinds.export.push(Kind::Sessions);
            }
            if !kinds.import.contains(&Kind::Sessions) {
                kinds.import.push(Kind::Sessions);
            }
        }
        kinds
    }

    pub(crate) async fn describe(&self) -> anyhow::Result<Described> {
        let capture = self.activity.capture().await?;
        let up = self.up().await?;
        let kinds = match (&self.continuity, self.source(&up)) {
            (Some(_), _) => Kind::ALL.to_vec(),
            (None, Source::Harness) => {
                return Ok(up.cx.send_request(Describe {}).block_task().await?);
            }
            (None, Source::Kept { .. }) => self.advertised(&up).unwrap_or_default().export,
        };
        let mut described = counted(&self.captured(&up, kinds, &capture).await?);
        if let Some(archive) = &self.continuity {
            (described.kinds).insert(Kind::Sessions, archive.threads().len());
        }
        Ok(described)
    }

    /// The page of the state that's asked for. `held` keeps what's still to
    /// give, and the harness from going on until it's given.
    pub(crate) async fn export(
        &self,
        asked: Export,
        held: &mut Option<Leaving>,
    ) -> anyhow::Result<Exported> {
        let Export { kinds, cursor } = asked;
        // An export begun again ends the one before.
        let held_before = held.take();
        let (capture, pages, mut state) = match cursor {
            Some(cursor) => {
                let (capture, pages) = held_before.unzip();
                let pages = Pages::go_on(pages, &cursor)?;
                (capture, pages, State::default())
            }
            None => {
                drop(held_before);
                let capture = self.activity.capture().await?;
                let up = self.up().await?;
                let sessions_requested = kinds.contains(&Kind::Sessions);
                let state = self.captured(&up, kinds, &capture).await?;
                let archive = self.continuity.as_ref().filter(|_| sessions_requested);
                let Some(archive) = archive else {
                    let next_cursor = None;
                    return Ok(Exported { state, next_cursor });
                };
                (Some(capture), Pages::new(archive.threads()), state)
            }
        };
        let (Some(archive), Some(capture)) = (self.continuity.clone(), capture) else {
            anyhow::bail!("this harness gives its state in one page");
        };
        let (state, next) = blocking(capture.clone(), move || {
            let next = archive.page(&mut state, pages)?;
            Ok((state, next))
        })
        .await?;
        let next_cursor = next.as_ref().map(Pages::cursor);
        *held = next.map(|pages| (capture, pages));
        Ok(Exported { state, next_cursor })
    }

    /// The harness's state of `kinds` as it is now. Each of its conversations
    /// is taken into the archive as it's read, where there's one, and none of
    /// them is given.
    async fn captured(
        &self,
        up: &Up,
        kinds: Vec<Kind>,
        capture: &Capture,
    ) -> anyhow::Result<State> {
        let mut taking = Taking {
            archive: self.continuity.clone(),
            sessions: self.sessions.clone(),
            once: Once::default(),
            omissions: Vec::new(),
            given: Vec::new(),
            failed: None,
        };
        let asked = kinds.contains(&Kind::Sessions);
        let (mut state, taking) = match self.source(up) {
            Source::Harness => (given(up, kinds, &mut taking).await?, taking),
            Source::Kept { store, replays } => {
                let gives = (store.as_ref()).map_or_else(Vec::new, |store| store.kinds().export);
                let replayed = replays && asked && !gives.contains(&Kind::Sessions);
                let kinds: Vec<Kind> = kinds.into_iter().filter(|k| gives.contains(k)).collect();
                let (state, mut taking) = match store {
                    Some(store) if !kinds.is_empty() => {
                        blocking(capture.clone(), move || {
                            let state =
                                store.export_each(&kinds, &mut |session| taking.take(session))?;
                            Ok((state, taking))
                        })
                        .await?
                    }
                    _ => (State::default(), taking),
                };
                if replayed {
                    self.replayed(up, &mut taking).await?;
                }
                (state, taking)
            }
        };
        if let Some(failed) = taking.failed {
            return Err(failed);
        }
        state.omissions.extend(taking.omissions);
        state.sessions = (asked && self.continuity.is_none()).then_some(taking.given);
        Ok(state)
    }

    /// Takes each session the harness lists, as its `session/load` replays it.
    async fn replayed(&self, up: &Up, taking: &mut Taking) -> anyhow::Result<()> {
        let mut cursor = None;
        loop {
            let mut asked = ListSessionsRequest::new();
            asked.cursor = cursor.take();
            let listed = up.cx.send_request(asked).block_task().await?;
            for info in listed.sessions {
                let id = info.session_id.0.to_string();
                let (kept, mut heard) = tokio::sync::mpsc::unbounded_channel();
                let route = Route {
                    to: To::Kept(kept),
                    session: info.session_id.clone(),
                };
                let routing = up.replay_route(&id, route);
                // Loading it sets its tools: one that's open keeps its own.
                let caps = &up.initialized.agent_capabilities;
                let (servers, word) = match (self.sessions.thread_of(&id)?, up.given(&id)) {
                    (Some(thread), Some(word)) => self.servers_at(caps, &thread, Some(word)),
                    (Some(thread), None) => self.servers(caps, &thread)?,
                    (None, _) => (Vec::new(), None),
                };
                let asked = LoadSessionRequest::new(info.session_id.clone(), self.cwd.clone())
                    .mcp_servers(servers)
                    .meta(self.session_meta.clone());
                let loaded = up.cx.send_request(asked).block_task().await;
                drop(routing);
                loaded?;
                up.open(&id, word);
                let mut updates = Vec::new();
                while let Ok(update) = heard.try_recv() {
                    updates.push(update);
                }
                taking.take(Session {
                    evidence: None,
                    harness: None,
                    tools: None,
                    session_id: info.session_id,
                    title: info.title,
                    updates,
                });
            }
            match listed.next_cursor {
                Some(next) => cursor = Some(next),
                None => return Ok(()),
            }
        }
    }

    pub(crate) async fn import(&self, mut state: State) -> anyhow::Result<Imported> {
        if state == State::default() {
            // A part whose one conversation goes on in the next.
            return Ok(Imported::default());
        }
        let capture = self.activity.capture().await?;
        let up = self.up().await?;
        let native_incoming = state.sessions.clone();
        let limits = NotTaken::tool_limits(state.sessions.as_deref().unwrap_or_default());
        let omissions = std::mem::take(&mut state.omissions);
        let takes_sessions = match self.source(&up) {
            Source::Harness => AgentState::of(&up.initialized.agent_capabilities)
                .is_some_and(|s| s.import.contains(&Kind::Sessions)),
            Source::Kept { store, .. } => {
                store.is_some_and(|s| s.kinds().import.contains(&Kind::Sessions))
            }
        };
        let portable = if self.continuity.is_some() && !takes_sessions {
            state.sessions.take()
        } else {
            None
        };
        // Retain the portable input before touching native state: one that
        // parted from what's kept here goes beside it.
        let portable = match (&self.continuity, portable) {
            (Some(archive), Some(sessions)) => Some(retained(archive, sessions)?),
            _ => None,
        };
        let mut imported = match self.source(&up) {
            Source::Harness => {
                up.cx
                    .send_request(Import { state, more: false })
                    .block_task()
                    .await?
            }
            Source::Kept {
                store: Some(store), ..
            } => blocking(capture.clone(), move || store.import(state)).await?,
            Source::Kept { store: None, .. } => Imported {
                not_taken: state
                    .kinds()
                    .into_iter()
                    .map(|kind| NotTaken {
                        kind,
                        reason: "this harness takes in no state from elsewhere".into(),
                    })
                    .collect(),
                ..Imported::default()
            },
        };
        // Each session a thread: its old name where it's a thread's, the
        // thread's conversation as it stands now, so its chat follows it
        // there, over a session the harness had for it before; a fresh
        // one where it isn't.
        let mut bindings = std::collections::BTreeMap::new();
        for (old, new) in imported.sessions.iter_mut() {
            let named = match crate::serving::thread_of(old) {
                Ok(thread) => thread,
                Err(_) => crate::serving::fresh()?,
            };
            bindings.insert(named.clone(), new.0.to_string());
            *new = SessionId::new(named);
        }
        if !bindings.is_empty() {
            self.sessions.keep_all(bindings.clone())?;
            up.forget_sessions();
        }
        if portable.is_none()
            && let (Some(archive), Some(sessions)) = (&self.continuity, native_incoming)
        {
            let mut refused = Vec::new();
            for mut session in sessions {
                match imported.sessions.get(&session.session_id) {
                    Some(thread) => {
                        session.session_id = thread.clone();
                        let kept = archive.backfill(session, &bindings[&*thread.0]);
                        (imported.not_taken).extend(LeftOut::said(&thread.0, kept)?);
                    }
                    None if takes_sessions => refused.push(session),
                    None => {}
                }
            }
            // One the harness didn't take goes on as in a harness that takes
            // none: from what's kept here, or beside it where it parted.
            let (sessions, not_taken) = retained(archive, refused)?;
            for id in sessions.values() {
                imported.not_taken.push(NotTaken {
                    kind: Kind::Sessions,
                    reason: format!(
                        "{} isn't in the harness's own history; Link keeps it whole, and its next \
                         message brings what fits of it",
                        id.0
                    ),
                });
            }
            imported.not_taken.extend(not_taken);
            imported.sessions.extend(sessions);
        }
        if let Some((sessions, not_taken)) = portable {
            imported.sessions.extend(sessions);
            imported.not_taken.extend(not_taken);
            imported.taken.push(Kind::Sessions);
            imported.not_taken.push(NotTaken {kind:Kind::Sessions, reason:
                "native session state cannot be imported; complete portable history is retained and bounded context will accompany the next turn; historical tools will not execute".into()});
        }
        imported.not_taken.extend(limits);
        imported.not_taken.extend(omissions);
        Ok(imported)
    }
}

/// An export under way: what keeps the harness from going on, and the pages
/// still to give.
pub(crate) type Leaving = (Capture, Pages);

/// Takes in a harness's conversations as they're read, so no more than one
/// is held where there's an archive.
struct Taking {
    archive: Option<Arc<Archive>>,
    sessions: Arc<Sessions>,
    once: Once,
    omissions: Vec<NotTaken>,
    /// Those there's no archive for, by their threads.
    given: Vec<Session>,
    failed: Option<anyhow::Error>,
}

impl Taking {
    fn take(&mut self, session: Session) {
        if self.failed.is_none()
            && let Err(failed) = self.taken(session)
        {
            self.failed = Some(failed);
        }
    }

    fn taken(&mut self, mut session: Session) -> anyhow::Result<()> {
        if !self.once.is_first(&session, &mut self.omissions) {
            return Ok(());
        }
        if let Some(archive) = &self.archive {
            (self.omissions).extend(archive.take_in(session, &self.sessions)?);
            return Ok(());
        }
        if let Some(thread) = self.sessions.thread_of(&session.session_id.0)? {
            session.session_id = SessionId::new(thread);
        }
        self.given.push(session);
        Ok(())
    }
}

/// What the harness itself gives of `kinds`, every page of it, its
/// conversations taken as each is whole.
async fn given(up: &Up, kinds: Vec<Kind>, taking: &mut Taking) -> anyhow::Result<State> {
    let mut cursor = None;
    let mut whole: Option<State> = None;
    loop {
        let asked = Export {
            kinds: kinds.clone(),
            cursor,
        };
        let page = up.cx.send_request(asked).block_task().await?;
        let mut state = match whole.take() {
            Some(mut whole) => {
                whole.go_on(page.state);
                whole
            }
            None => page.state,
        };
        cursor = page.next_cursor;
        let mut sessions = state.sessions.take().unwrap_or_default();
        // The last may go on in the next page.
        let last = cursor.as_ref().and_then(|_| sessions.pop());
        sessions
            .into_iter()
            .for_each(|session| taking.take(session));
        if cursor.is_none() {
            return Ok(state);
        }
        state.sessions = last.map(|last| vec![last]);
        whole = Some(state);
    }
}

/// Each conversation that came in, by the name it's kept under.
type Threads = std::collections::HashMap<SessionId, SessionId>;

/// Keeps `sessions` in `archive` for the harness to go on from, one that
/// parted from what's kept of it beside that. Each has a thread, and what of
/// it isn't there, or won't be given whole, is said.
fn retained(
    archive: &Archive,
    mut sessions: Vec<Session>,
) -> anyhow::Result<(Threads, Vec<NotTaken>)> {
    let asked: Vec<_> = sessions.iter().map(|s| s.session_id.clone()).collect();
    archive.part(&mut sessions)?;
    let mut not_taken = archive.import_all(&sessions)?;
    not_taken.extend(archive.limitations(&sessions));
    let named = sessions.into_iter().map(|session| session.session_id);
    Ok((asked.into_iter().zip(named).collect(), not_taken))
}

/// How many of each kind `state` holds: one for instructions it has.
pub(crate) fn counted(state: &State) -> Described {
    let given = [
        (Kind::Sessions, state.sessions.as_ref().map(Vec::len)),
        (Kind::Instructions, state.instructions.as_ref().map(|_| 1)),
        (Kind::Skills, state.skills.as_ref().map(Vec::len)),
        (Kind::Tools, state.tools.as_ref().map(Vec::len)),
        (Kind::Memory, state.memory.as_ref().map(Vec::len)),
        (Kind::Settings, state.settings.as_ref().map(|s| s.len())),
        (
            Kind::Schedules,
            state.schedules.as_ref().map(|s| s.carried.len()),
        ),
    ];
    Described {
        kinds: given
            .into_iter()
            .filter_map(|(kind, n)| Some((kind, n?)))
            .collect(),
    }
}

async fn blocking<T: Send + 'static>(
    capture: Capture,
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    tokio::task::spawn_blocking(move || {
        let _capture = capture;
        work()
    })
    .await?
}
