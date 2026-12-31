//! The conversations no folder here says are kept with a driver: those of
//! an agent whose machine keeps them at another place, and those another
//! place or SQLite kept, outside the harness's sandbox, before the setting
//! changed.

use super::*;
use link_store_contract::storage::{Collection, DATABASE, FILE, SQLITE};

/// The place a chat was made for, in its folder: until it begins at
/// another, it can be nowhere else.
const MADE_FOR: &str = "made-for";

/// What `folder`'s [`MADE_FOR`] says.
fn made_for(folder: &Held) -> anyhow::Result<Option<String>> {
    match folder.read(MADE_FOR, 256) {
        Ok(place) => Ok(Some(String::from_utf8_lossy(&place).into_owned())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).within(format!("reading {}", folder.at(MADE_FOR).display())),
    }
}

impl Files {
    /// The drivers that may keep a conversation of `agent`'s its folder
    /// says nothing of, the place of a new one first.
    pub(super) fn stores_apart(&self, agent: &Agent) -> anyhow::Result<Vec<String>> {
        let place = self.place_off(agent, Collection::Conversations)?;
        let mut stores: Vec<String> = place.into_iter().collect();
        for before in self.kept_before(agent)? {
            if !stores.contains(&before) {
                stores.push(before);
            }
        }
        let kept_before = match stores.iter().any(|name| name == SQLITE) {
            true => false,
            false => self
                .conversations(agent, false)?
                .is_some_and(|chats| chats.kind(DATABASE) == Some(Kind::File)),
        };
        stores.extend(kept_before.then(|| SQLITE.to_string()));
        Ok(stores)
    }

    /// [`Self::stores_apart`], of `thread` alone: the place of a new one
    /// where it was made for it, its ID minted then, so no other holds it.
    pub(super) fn stores_of(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Vec<String>> {
        let place = self.place_off(agent, Collection::Conversations)?;
        let folder = self.folder(agent, thread, false)?;
        match folder.as_ref().map_or(Ok(None), made_for)? {
            Some(made) if made == place.as_deref().unwrap_or(FILE) => {
                Ok(place.into_iter().collect())
            }
            _ => self.stores_apart(agent),
        }
    }

    /// Notes that `thread`, whose ID was minted now, is made for the place
    /// new ones go to, before anything asks where it is.
    pub(super) fn make_for_place(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<()> {
        let place = self.place_off(agent, Collection::Conversations)?;
        let folder = self.made(agent, thread)?;
        folder
            .write(MADE_FOR, place.as_deref().unwrap_or(FILE).as_bytes())
            .within(format!("writing {}", folder.at(MADE_FOR).display()))
    }

    /// Lets go of where `thread` was made for as it begins, or its tools are
    /// narrowed, at `place`, another: it may be found there from now on.
    pub(super) fn begins_at(
        &self,
        agent: &Agent,
        thread: &Thread,
        place: &str,
    ) -> anyhow::Result<()> {
        let Some(folder) = self.folder(agent, thread, false)? else {
            return Ok(());
        };
        if made_for(&folder)?.is_some_and(|made| made != place) {
            folder
                .remove(MADE_FOR)
                .within(format!("removing {}", folder.at(MADE_FOR).display()))?;
        }
        Ok(())
    }

    /// The driver keeping `thread`'s conversation, whose folder says
    /// nothing of how it's kept: the one that holds its events, else its
    /// place's; none where a new one is kept in its folder.
    pub(super) fn apart(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Option<String>> {
        let place = self.place_off(agent, Collection::Conversations)?;
        let stores = self.stores_of(agent, thread)?;
        if stores.iter().all(|name| Some(name) == place.as_ref()) {
            return Ok(place);
        }
        // Asked once: only a move, made while the agent is stopped, or a
        // deletion changes it.
        let key = (agent.clone(), thread.clone(), place.clone());
        if let Some(found) = self
            .found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Ok(found.clone());
        }
        let mut found = None;
        let mut unanswered = None;
        for name in stores {
            let last = self.asked(agent, &name, |driver, whose| {
                driver.last(whose, thread.name())
            });
            match last {
                Ok(0) => {}
                Ok(_) => {
                    found = Some(name);
                    break;
                }
                // Another may hold it, and else this one might.
                Err(err) => drop(unanswered.get_or_insert(err)),
            }
        }
        let found = match (found, unanswered) {
            (None, Some(err)) => return Err(err),
            (None, None) => place,
            (found, _) => found,
        };
        self.found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, found.clone());
        Ok(found)
    }

    /// What `ask` has of driver `name`. An error of a place `agent`'s chats
    /// were kept at before says how to go on without it: it may be gone.
    pub(super) fn asked<T>(
        &self,
        agent: &Agent,
        name: &str,
        ask: impl FnOnce(
            &dyn link_store_contract::store::Store,
            &link_store_contract::store::Agent,
        ) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let answered = self
            .driver(agent, name)
            .and_then(|(driver, whose)| ask(&*driver, &whose));
        if answered.is_ok() || !self.kept_before(agent)?.iter().any(|kept| kept == name) {
            return answered;
        }
        answered.within(link_store_contract::storage::unanswered(name, agent.name()))
    }

    /// Lets go of where `thread`'s conversation was found.
    pub(super) fn forget_apart(&self, agent: &Agent, thread: &Thread) {
        self.found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(whose, held, _), _| whose != agent || held != thread);
    }

    /// `agent`'s conversations kept with a driver no folder names, each
    /// with the driver: none that's begun in its folder, or is still being
    /// copied. A place left behind that doesn't answer goes to `unanswered`,
    /// which fails them all or goes on without its own.
    pub(super) fn threads_apart(
        &self,
        agent: &Agent,
        mut unanswered: impl FnMut(&str, anyhow::Error) -> anyhow::Result<()>,
    ) -> anyhow::Result<Vec<(Thread, String)>> {
        let mut threads: Vec<(Thread, String)> = Vec::new();
        let before = self.kept_before(agent)?;
        for name in self.stores_apart(agent)? {
            let driven = match self.driven_threads(agent, &name) {
                Err(err) if before.contains(&name) => {
                    unanswered(&name, err)?;
                    continue;
                }
                driven => driven?,
            };
            for thread in driven {
                if threads.iter().any(|(listed, _)| *listed == thread) {
                    continue;
                }
                let folder = self.folder(agent, &thread, false)?;
                let here = match &folder {
                    Some(folder) => {
                        folder.kind("fork.pending").is_some() || kept_in(folder)?.is_some()
                    }
                    None => false,
                };
                if !here {
                    threads.push((thread, name.clone()));
                }
            }
        }
        Ok(threads)
    }

    /// Each conversation of `agent`'s driver `name` holds.
    pub(super) fn driven_threads(&self, agent: &Agent, name: &str) -> anyhow::Result<Vec<Thread>> {
        self.asked(agent, name, |driver, whose| driver.threads(whose))?
            .into_iter()
            .map(|kept| Thread::new(&kept.thread))
            .collect()
    }
}
