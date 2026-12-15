//! What `lnk agent harness set` carries between harnesses, so nothing is lost on
//! a round trip: each harness's own state as a switch away from it left
//! it, kept in the agent's own folder (`harnesses/<name>.json`, in ASP's
//! portable forms) ([`left`]); and for the harness a switch goes to, the
//! conversations that went on elsewhere since it last held them
//! ([`elsewhere`]), imported on top of its own.
//!
//! A conversation is its thread's: the version a harness left last
//! keeps the thread, so its chat follows it. One that went another way
//! on a harness that couldn't take it in (two versions, neither the
//! other's start) comes too, as a thread of its own
//! (`<thread>~<harness>`): both are kept, neither merged.

use link_format::WithinExt;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use link_agent_spec::Spec;
use link_harness_contract::asp::acp::schema::v1::SessionUpdate;
use link_harness_contract::asp::{self, forms::Session};
use link_harness_contract::harness::layout;
use serde::{Deserialize, Serialize};

/// A harness's state as a switch away from it left it, and when, by the
/// order of switches (later ones larger).
#[derive(Serialize, Deserialize)]
struct Kept {
    order: u64,
    state: asp::State,
}

link_files::specification!(Kept, include_str!("carried.schema.toml"));

/// Each agent's carried harness state, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Kept>()
}

fn folder(own: &Path) -> PathBuf {
    own.join(layout::HARNESSES)
}

/// Keeps `state`, what harness `harness` exported as a switch left it,
/// in the agent's own folder `own`, over what it kept of it before: the
/// latest of every harness's. A kind `state` doesn't give (a harness
/// read while it wasn't running gives no sessions) keeps what was kept.
pub fn keep(own: &Path, harness: &str, state: &asp::State) -> anyhow::Result<()> {
    anyhow::ensure!(
        !harness.is_empty()
            && harness
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
        "{harness:?} isn't a harness's name"
    );
    let all = read(own)?;
    let order = all
        .iter()
        .map(|(_, kept)| kept.order)
        .max()
        .map_or(0, |o| o + 1);
    let before = all
        .into_iter()
        .find(|(name, _)| name == harness)
        .map(|(_, kept)| kept.state)
        .unwrap_or_default();
    let mut state = state.clone();
    if let Some(notes) = &mut state.memory {
        // A complete native memory export also reports files removed since
        // the previous export. Keep their identities as tombstones.
        for note in notes.iter_mut() {
            note.source.get_or_insert_with(|| harness.to_string());
        }
        for old in before.memory.iter().flatten() {
            let mut old = old.clone();
            old.source.get_or_insert_with(|| harness.to_string());
            if !notes
                .iter()
                .any(|note| note.source == old.source && note.path == old.path)
            {
                old.text.clear();
                old.deleted = true;
                notes.push(old);
            }
        }
    }
    let kept = Kept {
        order,
        state: asp::State {
            omissions: if state.sessions.is_some() {
                state.omissions
            } else {
                before.omissions
            },
            sessions: state.sessions.or(before.sessions),
            instructions: state.instructions.or(before.instructions),
            skills: state.skills.or(before.skills),
            tools: state.tools.or(before.tools),
            memory: state.memory.or(before.memory),
            settings: state.settings.or(before.settings),
            schedules: state.schedules.or(before.schedules),
        },
    };
    let dir = folder(own);
    std::fs::create_dir_all(&dir).within(format!("creating {}", dir.display()))?;
    link_files::write_private(
        &dir.join(format!("{harness}.json")),
        &link_files::saved::print_json(&kept)?,
    )?;
    Ok(())
}

/// Each harness's state the agent's own folder `own` keeps, by its name,
/// those a switch left earliest first. An unreadable snapshot refuses capture.
pub fn kept(own: &Path) -> anyhow::Result<Vec<(String, asp::State)>> {
    Ok(read(own)?
        .into_iter()
        .map(|(name, kept)| (name, kept.state))
        .collect())
}

fn read(own: &Path) -> anyhow::Result<Vec<(String, Kept)>> {
    let entries = match std::fs::read_dir(folder(own)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut all = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        anyhow::ensure!(
            entry.file_type()?.is_file(),
            "a harness snapshot is not a regular file"
        );
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .within("a harness snapshot has an invalid name")?
            .to_string();
        let kept: Kept = link_files::saved::parse_json(&std::fs::read(&path)?).within(format!(
            "reading retained harness state at {}",
            path.display()
        ))?;
        all.push((name, kept));
    }
    all.sort_by_key(|(_, kept)| kept.order);
    Ok(all)
}

/// A switch away from harness `harness`, which exported `state`: kept in
/// the agent's own folder `own`, who the agent became there brought into
/// it as `spec` names its files wherever it has none
/// ([`crate::identity::bring_out`]), and what it remembered there
/// written into its notes ([`crate::identity::remember_elsewhere`]).
/// What came into the folder, as said (`its persona`, `skill summarize`).
pub fn left(
    spec: &Spec,
    own: &Path,
    harness: &str,
    state: &asp::State,
) -> anyhow::Result<Vec<String>> {
    keep(own, harness, state)?;
    let taken = crate::identity::bring_out(spec, own, state)?;
    crate::identity::remember_elsewhere(own)?;
    Ok(taken)
}

/// A switch away from harness `harness` of agent `agent`, whose
/// contract names a workspace in its home
/// ([`link_harness_contract::harness::traces::Workspace`]): the
/// owner's files there, what isn't the harness's own, copied into the
/// agent's files folder wherever it has none, where the next harness
/// works. What came, by name.
pub fn workspace_files(
    agent: &crate::settings::Settings,
    harness: &str,
) -> anyhow::Result<Vec<String>> {
    let adapter = crate::adapter::Adapter::find(harness)?;
    let Some(workspace) = adapter.contract()?.workspace else {
        return Ok(Vec::new());
    };
    brought(
        &agent.box_of(harness).join(&workspace.folder),
        &workspace.own,
        &agent.files(),
    )
}

/// Each entry of folder `from` but those named `own`, copied into `to`
/// wherever it has none: by name.
fn brought(from: &Path, own: &[String], to: &Path) -> anyhow::Result<Vec<String>> {
    let Ok(entries) = std::fs::read_dir(from) else {
        return Ok(Vec::new());
    };
    let mut came = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let target = to.join(&name);
        if own.contains(&name) || target.symlink_metadata().is_ok() {
            continue;
        }
        copy(&entry.path(), &target).within(format!("bringing {name} into the agent's files"))?;
        came.push(name);
    }
    came.sort();
    Ok(came)
}

/// File or folder `from` copied to `to`, links left out.
fn copy(from: &Path, to: &Path) -> anyhow::Result<()> {
    let meta = from.symlink_metadata()?;
    if meta.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)?.flatten() {
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if meta.is_file() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// The conversations harness `to` doesn't hold as they stand: each
/// thread's latest version that isn't the start of one `to` kept when
/// it last left, or of a later version elsewhere; the latest keeping its
/// thread, any that went another way named `<thread>~<harness>`.
pub fn elsewhere(own: &Path, to: &str) -> anyhow::Result<asp::State> {
    let all = read(own)?;
    let mut theirs: BTreeMap<String, Vec<Vec<SessionUpdate>>> = BTreeMap::new();
    for (_, kept) in all.iter().filter(|(name, _)| name == to) {
        for session in kept.state.sessions.iter().flatten() {
            theirs
                .entry(session.session_id.0.to_string())
                .or_default()
                .push(session.updates.clone());
        }
    }
    let mut threads: BTreeMap<String, Vec<Version>> = BTreeMap::new();
    for (name, kept) in all.iter().filter(|(name, _)| name != to) {
        for session in kept.state.sessions.iter().flatten() {
            threads
                .entry(session.session_id.0.to_string())
                .or_default()
                .push((name, session, session.updates.clone()));
        }
    }
    let mut sessions = Vec::new();
    for (thread, versions) in threads {
        // A version later ones went on from, or `to` holds, is theirs.
        let standing: Vec<_> = versions
            .iter()
            .enumerate()
            .filter(|(i, (_, _, messages))| {
                let went_on = versions.iter().enumerate().any(|(j, (_, _, later))| {
                    j != *i && starts(messages, later) && (messages != later || j > *i)
                });
                !went_on
                    && !theirs
                        .get(&thread)
                        .is_some_and(|held| held.iter().any(|updates| starts(messages, updates)))
            })
            .map(|(_, version)| version)
            .collect();
        let last = standing.len().saturating_sub(1);
        for (i, (name, session, _)) in standing.into_iter().enumerate() {
            let id = match i == last {
                true => thread.clone(),
                false => format!("{thread}~{name}"),
            };
            sessions.push(Session {
                evidence: None,
                session_id: id.into(),
                harness: Some(name.to_string()),
                ..(*session).clone()
            });
        }
    }
    let omissions = all
        .iter()
        .filter(|(name, _)| name != to)
        .flat_map(|(_, kept)| kept.state.omissions.clone())
        .collect();
    Ok(asp::State {
        sessions: Some(sessions),
        omissions,
        ..asp::State::default()
    })
}

/// Each session of `coming` a harness held without a chat, named as one of
/// the owner's Link chats, so the harness it comes to keeps it where a
/// message reaches it and the owner goes on with it. The latest such, the
/// last the harness gives, is `link:main`, where a message goes when it
/// names no chat, unless a session holds `link:main` already. Each other
/// is the Link chat of its name: Hermes's or DeepSeek's `qa-session` is
/// `link:qa-session`, and a session the hub exports as
/// `native:hermes:<digest>` is `link:hermes-<digest>`, cut to a Link chat's
/// length and the same every switch. A session naming a connection's chat
/// (`link:main`, `telegram:42`) keeps it. Two that come to one chat are
/// one ([`one_each`]).
pub fn chats(coming: &mut asp::State) {
    let (Ok(main), Some(sessions)) = (
        crate::chat::thread(crate::chat::MAIN),
        coming.sessions.as_mut(),
    ) else {
        return;
    };
    let unheld = |id: &str| id.starts_with("native:") || !id.contains(':');
    let latest = match sessions.iter().any(|s| *s.session_id.0 == *main) {
        true => None,
        false => sessions.iter().rposition(|s| unheld(&s.session_id.0)),
    };
    for (at, session) in sessions.iter_mut().enumerate() {
        let id = session.session_id.0.to_string();
        if !unheld(&id) {
            continue;
        }
        if Some(at) == latest {
            session.session_id = main.clone().into();
            continue;
        }
        let plain = match id.strip_prefix("native:") {
            Some(native) => native.replace(':', "-"),
            None => id,
        };
        let name: String = plain.chars().take(64).collect();
        let chat = format!("link:{name}");
        if chat.parse::<link_api::types::RemoteThread>().is_ok() {
            session.session_id = chat.into();
        }
    }
    one_each(sessions);
}

/// `sessions` with one session for each chat. A native session named as
/// its Link chat meets that chat as another harness took it in and kept
/// it ([`chats`]): one conversation, of which the version the other
/// didn't go on from comes. Two that parted are both kept, the later
/// beside as `<chat>~<harness>`.
fn one_each(sessions: &mut Vec<Session>) {
    let mut kept: Vec<Session> = Vec::with_capacity(sessions.len());
    for mut session in sessions.drain(..) {
        let Some(at) = kept.iter().position(|k| k.session_id == session.session_id) else {
            kept.push(session);
            continue;
        };
        if starts(&session.updates, &kept[at].updates) {
            continue;
        }
        if starts(&kept[at].updates, &session.updates) {
            kept[at] = session;
            continue;
        }
        let chat = session.session_id.0.to_string();
        let from = session
            .harness
            .clone()
            .unwrap_or_else(|| "elsewhere".into());
        let mut copy = format!("{chat}~{from}");
        if copy.len() > 128 || kept.iter().any(|k| *k.session_id.0 == *copy) {
            copy = branch(&chat, &from, &session.updates);
        }
        session.session_id = copy.into();
        kept.push(session);
    }
    *sessions = kept;
}

/// Each session of `coming` for a thread `held` has a version of, that
/// doesn't go on from its complete portable prefix, named `<thread>~<harness>` for the harness it
/// came from, so the destination's own keeps the thread: both kept,
/// neither merged. Each so named, as (thread, its new name, harness).
pub fn beside(held: &asp::State, coming: &mut asp::State) -> Vec<(String, String, String)> {
    let held: BTreeMap<String, Vec<SessionUpdate>> = held
        .sessions
        .iter()
        .flatten()
        .map(|session| (session.session_id.0.to_string(), session.updates.clone()))
        .collect();
    let mut named = Vec::new();
    for session in coming.sessions.iter_mut().flatten() {
        let thread = session.session_id.0.to_string();
        let (Some(own), Some(from)) = (held.get(&thread), session.harness.clone()) else {
            continue;
        };
        let goes_on = session.updates.starts_with(own);
        if !goes_on {
            let mut copy = format!("{thread}~{from}");
            if copy.len() > 128
                || held.get(&copy).is_some_and(|old| {
                    !session.updates.starts_with(old) && !old.starts_with(&session.updates)
                })
            {
                copy = branch(&thread, &from, &session.updates);
            }
            session.session_id = copy.clone().into();
            named.push((thread, copy, from));
        }
    }
    named
}

/// The name of `thread`'s version from harness `from`, holding
/// `updates`, where `<thread>~<harness>` won't do: the same for the same
/// version, another for another.
fn branch(thread: &str, from: &str, updates: &[SessionUpdate]) -> String {
    let bytes = serde_json::to_vec(&(thread, from, updates)).expect("portable session updates");
    format!("branch:{}", link_digest::sha256(&bytes))
}

/// One harness's version of a thread's conversation: whose, the
/// session, and its messages.
type Version<'a> = (&'a str, &'a Session, Vec<SessionUpdate>);

/// Whether `messages` is where `other` starts, or all of it.
fn starts(messages: &[SessionUpdate], other: &[SessionUpdate]) -> bool {
    messages.len() <= other.len() && other[..messages.len()] == *messages
}

#[cfg(test)]
mod tests;
