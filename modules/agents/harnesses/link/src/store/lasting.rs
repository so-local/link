//! What a power cut may not take back: a line of a log that lasts, and
//! the marks of messages that wait for a turn.

use super::*;

impl Files {
    pub(super) fn lasting(&self) -> std::sync::MutexGuard<'_, std::collections::HashSet<PathBuf>> {
        self.lasting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts the names that lead to the log in `folder` on the disk, once
    /// for each log: its own, its folder's and the conversations'.
    pub(super) fn last(&self, agent: &Agent, folder: &Held) -> anyhow::Result<()> {
        if self.lasting().contains(&folder.path) {
            return Ok(());
        }
        folder.sync()?;
        if let Some(conversations) = self.conversations(agent, false)? {
            conversations.sync()?;
        }
        // Through the handle that passes through the agent's data: its
        // sandbox may not list what's there, which a Mac's refuses.
        if let Some(data) = self.data(agent, false)? {
            data.dir
                .sync_all()
                .within(When(&|| format!("syncing {}", data.path.display())))?;
        }
        self.lasting().insert(folder.path.clone());
        Ok(())
    }

    pub(super) fn keep_mark(&self, agent: &Agent, thread: &Thread, id: &str) -> anyhow::Result<()> {
        if self.marks_held(agent) {
            self.marks()
                .waiting
                .insert((agent.clone(), thread.clone(), id.into()));
            return Ok(());
        }
        let folder = self.made(agent, thread)?;
        let waits = folder
            .folder(WAITS, true)?
            .within(format!("making {}", folder.at(WAITS).display()))?;
        let named = name(id)?;
        waits
            .write_lasting(&named, thread.name().as_bytes())
            .within(format!("writing {}", waits.at(&named).display()))?;
        folder.sync()?;
        self.last(agent, &folder)
    }

    pub(super) fn drop_mark(&self, agent: &Agent, thread: &Thread, id: &str) -> anyhow::Result<()> {
        if self.marks_held(agent) {
            self.marks()
                .waiting
                .remove(&(agent.clone(), thread.clone(), id.into()));
            return Ok(());
        }
        let folder = self.folder(agent, thread, false)?;
        let Some(folder) = folder else { return Ok(()) };
        let Some(waits) = folder.folder(WAITS, false)? else {
            return Ok(());
        };
        let named = name(id)?;
        match waits.remove(&named) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                Err(err).within(format!("removing {}", waits.at(&named).display()))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn marks_of(&self, agent: &Agent) -> Vec<(Thread, Vec<String>)> {
        let mut marked = BTreeMap::<Thread, Vec<String>>::new();
        if self.marks_held(agent) {
            for (whose, thread, id) in &self.marks().waiting {
                if whose == agent {
                    marked.entry(thread.clone()).or_default().push(id.clone());
                }
            }
            return marked.into_iter().collect();
        }
        for (named, folder) in self.folders_opened(agent) {
            match waits_in(&folder, &named) {
                Ok(None) => {}
                Ok(Some((thread, ids))) => {
                    marked.insert(thread, ids);
                }
                Err(err) => {
                    let at = folder.at(WAITS);
                    crate::warn!("reading what waits in {}: {err:#}", at.display());
                }
            }
        }
        marked.into_iter().collect()
    }
}

/// The conversation of the marks in `folder`, whose name is `named`, and
/// the ID of each message marked there. A mark of another's is no one's.
fn waits_in(folder: &Held, named: &str) -> anyhow::Result<Option<(Thread, Vec<String>)>> {
    if folder.kind(WAITS).is_none() {
        return Ok(None);
    }
    let Some(waits) = folder.folder(WAITS, false)? else {
        return Ok(None);
    };
    let mut found = None::<(Thread, Vec<String>)>;
    for name in waits.names()? {
        let Some(id) = id(&name) else { continue };
        let thread = match waits.read(&name, MARK_MAX) {
            // Let go since it was listed.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            read => String::from_utf8(read?)?,
        };
        let thread = Thread::new(&thread)?;
        if thread.folder() == named {
            found.get_or_insert((thread, Vec::new())).1.push(id);
        }
    }
    Ok(found)
}

/// The kind each message's ID starts with.
const MESSAGE: &str = "message:";

/// The name of the mark of message `id`: what follows its kind.
fn name(id: &str) -> anyhow::Result<String> {
    let name = id.strip_prefix(MESSAGE).unwrap_or(id);
    anyhow::ensure!(
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric()),
        "{id} isn't a message's ID"
    );
    Ok(name.into())
}

/// The message a mark's `name` names: none for a file written aside.
fn id(name: &str) -> Option<String> {
    let whole = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric());
    whole.then(|| format!("{MESSAGE}{name}"))
}
