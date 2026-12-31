//! Erasing a conversation.

use super::*;

impl Files {
    /// Its events and the rest in its data, and its copy for people in
    /// the agent's own folder.
    pub(super) fn erase_kept(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<()> {
        let folder = self.folder(agent, thread, false)?;
        // From every driver that may hold it: one begun again when its
        // setting changed is in two.
        let mut stores = self.stores_apart(agent)?;
        if let Some(Way::Driver(name)) = folder.as_ref().map_or(Ok(None), kept_in)?
            && !stores.contains(&name)
        {
            stores.push(name);
        }
        for name in stores {
            self.asked(agent, &name, |driver, whose| {
                driver.remove(whose, thread.name())
            })?;
            // Its events are gone, whatever becomes of its folders.
            self.forget_apart(agent, thread);
            let key = super::files::driven(agent, thread, &name);
            self.firsts.forget(None, std::slice::from_ref(&key));
            self.recent.forget(&key);
        }
        if let Some(folder) = &folder {
            self.lasting().remove(&folder.path);
        }
        // What a move cut off left first: once its folder is gone, it
        // would be put back.
        if let Some(conversations) = self.conversations(agent, false)? {
            self.drop_moves(agent, thread, &conversations)?;
        }
        for parent in [
            self.conversations(agent, false)?,
            self.copies(agent, false)?,
        ]
        .into_iter()
        .flatten()
        {
            match parent.dir.remove_all(OsStr::new(&thread.folder())) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        let mut marks = self.marks();
        marks.recovered.remove(&(agent.clone(), thread.clone()));
        marks
            .waiting
            .retain(|(whose, theirs, _)| (whose, theirs) != (agent, thread));
        drop(marks);
        // What this process held of it, wherever it was kept.
        let log = folder.as_ref().map(|folder| folder.at(LOG));
        let key = super::files::compact_key(agent, thread);
        self.firsts
            .forget(log.as_deref(), std::slice::from_ref(&key));
        if let Some(log) = &log {
            self.logs.forget(log);
        }
        self.recent.forget(&key);
        Ok(())
    }
}
