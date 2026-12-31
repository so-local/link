//! Moving an agent's conversations from one way of keeping them to another.

use super::chat::CHAT_RECORD;
use super::*;

/// What a conversation's folder is named while its move is under way: the
/// one being made, and the one it takes the place of. Hidden, so neither
/// is ever a conversation's own, whose name starts with a letter or digit.
const MAKING: &str = ".moving-";
const ASIDE: &str = ".moved-";

/// The thread a folder's conversation is, by its name: a chat's keeps it,
/// and a folder being made does until its move is done.
const THREAD: &str = link_store_contract::store::folder::THREAD;

/// What a move did: each conversation moved, with the way it was kept,
/// and each folder's that couldn't be, with why.
#[derive(Debug, Default)]
pub struct Moved {
    pub moved: Vec<(Thread, Way)>,
    /// Those a driver keeps and gave no messages of, left with it.
    pub left: Vec<(Thread, Way)>,
    pub failed: Vec<(String, anyhow::Error)>,
}

impl Moved {
    fn failed(&mut self, name: String, why: anyhow::Error) {
        crate::warn!("the conversation in {name} wasn't moved: {why:#}");
        self.failed.push((name, why));
    }
}

/// Between two steps of a move: a test stops one there, as a crash would.
fn step() -> anyhow::Result<()> {
    #[cfg(test)]
    crash::step()?;
    Ok(())
}

impl Files {
    /// Moves each of `agent`'s conversations kept another way than `to`
    /// (as its spec says a new one is kept) to `to`: its events, in a folder made
    /// beside it, then put in its place, with what else its folder held
    /// (its tools, an answer still to send). The agent is stopped: no
    /// turn writes meanwhile. One that can't be moved is left as it is,
    /// and the rest are moved.
    pub fn move_conversations(&self, agent: &Agent, to: &Way) -> anyhow::Result<Moved> {
        let mut done = Moved::default();
        // Those no folder here is of are moved into one.
        let apart = !self.stores_apart(agent)?.is_empty();
        let Some(conversations) = self.conversations(agent, apart)? else {
            return Ok(done);
        };
        let reading = || format!("reading {}", conversations.path.display());
        self.finish_moves(agent, &conversations, &mut done)?;
        for name in conversations.names().within(When(&reading))? {
            if name.starts_with('.')
                || conversations.kind(&name) != Some(Kind::Folder)
                || done.failed.iter().any(|(failed, _)| *failed == name)
            {
                continue;
            }
            match self.move_named(agent, &conversations, &name, to) {
                Ok(Some((thread, from, true))) => done.moved.push((thread, from)),
                Ok(Some((thread, from, false))) => done.left.push((thread, from)),
                Ok(None) => {}
                Err(err) => done.failed(name, err),
            }
        }
        // One place that doesn't answer leaves the others' to move.
        let apart = self.threads_apart(agent, |name, err| {
            done.failed(name.to_string(), err);
            Ok(())
        })?;
        self.finish_apart(agent, &mut done)?;
        for (thread, name) in apart {
            let from = Way::Driver(name);
            if from == *to
                || done
                    .failed
                    .iter()
                    .any(|(failed, _)| *failed == thread.folder())
            {
                continue;
            }
            match self
                .move_one(agent, &thread, &conversations, &from, to)
                .within(format!("moving {} to {}", thread.name(), to.name()))
            {
                Ok(_) => done.moved.push((thread, from)),
                Err(err) => done.failed(thread.folder(), err),
            }
        }
        Ok(done)
    }

    /// Finishes each move of a conversation no folder here was of, cut off
    /// once its new folder was in place: the driver it left still holds
    /// what its folder does. One begun again when the setting changed holds
    /// something else, so it's left there and said.
    fn finish_apart(&self, agent: &Agent, done: &mut Moved) -> anyhow::Result<()> {
        for name in self.stores_apart(agent)? {
            if done.failed.iter().any(|(failed, _)| *failed == name) {
                continue;
            }
            for thread in self.driven_threads(agent, &name)? {
                let folder = self.folder(agent, &thread, false)?;
                let here = folder.as_ref().map_or(Ok(None), kept_in)?;
                if here.is_none_or(|way| way == Way::Driver(name.clone())) {
                    continue;
                }
                let (driver, whose) = self.driver(agent, &name)?;
                let left: Vec<Event> = driver
                    .read(&whose, thread.name(), 1)?
                    .into_iter()
                    .map(event_of)
                    .collect::<anyhow::Result<_>>()?;
                match self.read(agent, &thread) {
                    Ok(events) if events.starts_with(&left) => {
                        self.forget_driven(agent, &thread, &name)?;
                    }
                    Ok(_) => crate::warn!(
                        "{} was begun again since: lnk-{name} keeps other messages of it, left there",
                        thread.name()
                    ),
                    Err(err) => done.failed(thread.folder(), err),
                }
            }
        }
        Ok(())
    }

    /// Finishes `agent`'s moves a crash cut off, as it starts and before
    /// anything reads its conversations: what a conversation still has in
    /// its old folder (its photos, an answer still to send) is with it from
    /// its first turn. One that can't be finished is said, and left for
    /// the next start or move.
    pub fn finish_cut_moves(&self, agent: &Agent) {
        let mut done = Moved::default();
        let finished =
            self.conversations(agent, false)
                .and_then(|conversations| match conversations {
                    Some(conversations) => self.finish_moves(agent, &conversations, &mut done),
                    None => Ok(()),
                });
        // Each that couldn't be is said as it fails ([`Moved::failed`]).
        if let Err(err) = finished {
            crate::warn!(crate::said::Ids::agent(agent.id()) => "finishing its conversations' moves: {err:#}");
        }
    }

    /// Moves the conversation in folder `name` to `to`: its thread, the way
    /// it was kept and whether it went ([`Self::move_one`]), or none when
    /// it's kept so already.
    fn move_named(
        &self,
        agent: &Agent,
        conversations: &Held,
        name: &str,
        to: &Way,
    ) -> anyhow::Result<Option<(Thread, Way, bool)>> {
        let Some(folder) = conversations.folder(name, false)? else {
            return Ok(None);
        };
        let Some(from) = kept_in(&folder)?.filter(|from| from != to) else {
            return Ok(None);
        };
        let thread = self
            .thread_in(agent, &folder, name, &from)
            .within(format!("finding {}'s thread", folder.path.display()))?;
        drop(folder);
        let went = self
            .move_one(agent, &thread, conversations, &from, to)
            .within(format!("moving {} to {}", thread.name(), to.name()))?;
        Ok(Some((thread, from, went)))
    }

    /// The thread whose conversation is in `folder`, named `named`, kept
    /// `way`: as its driver lists it, its frames name it, or its copy's
    /// first line does; else its folder's name.
    pub(super) fn thread_in(
        &self,
        agent: &Agent,
        folder: &Held,
        named: &str,
        way: &Way,
    ) -> anyhow::Result<Thread> {
        if let Ok(bytes) = folder.read(THREAD, 256)
            && let Ok(name) = serde_json::from_slice::<String>(&bytes)
            && let Ok(thread) = Thread::new(&name)
            && thread.folder() == named
        {
            return Ok(thread);
        }
        let names: Vec<String> = match way {
            Way::Driver(name) => {
                let (driver, whose) = self.driver(agent, name)?;
                driver
                    .threads(&whose)?
                    .into_iter()
                    .map(|kept| kept.thread)
                    .collect()
            }
            Way::Compact => frames::thread(folder).into_iter().collect(),
            // Its copy's first line: `# telegram:42`.
            Way::Log => self
                .copy_folder(agent, named, false)
                .ok()
                .flatten()
                .and_then(|copies| copies.open(MARKDOWN, libc::O_RDONLY, 0).ok())
                .and_then(|copy| {
                    let mut head = Vec::new();
                    copy.take(256).read_to_end(&mut head).ok()?;
                    let first = head.split(|b| *b == b'\n').next()?.to_vec();
                    Some(
                        String::from_utf8(first)
                            .ok()?
                            .strip_prefix("# ")?
                            .to_string(),
                    )
                })
                .into_iter()
                .collect(),
        };
        names
            .iter()
            .chain([&named.to_string()])
            .filter_map(|name| Thread::new(name).ok())
            .find(|thread| thread.folder() == named)
            .within(format!("no thread's folder is {named}"))
    }

    /// Moves `thread`'s conversation, in its folder in `chats`,
    /// from `from` to `to`: each name reached from its folder's handle.
    /// False for one left as it is ([`Moved::left`]).
    fn move_one(
        &self,
        agent: &Agent,
        thread: &Thread,
        conversations: &Held,
        from: &Way,
        to: &Way,
    ) -> anyhow::Result<bool> {
        let events = self.read(agent, thread)?;
        // Nothing said in it yet, or a driver that doesn't answer for what it
        // keeps, which a move would delete.
        if matches!(from, Way::Driver(_)) && events.is_empty() {
            return Ok(false);
        }
        let name = thread.folder();
        let (making, aside) = (format!("{MAKING}{name}"), format!("{ASIDE}{name}"));
        let made = conversations
            .dir
            .create_new_folder(OsStr::new(&making), 0o700)
            .within(format!("creating {}", conversations.at(&making).display()))?;
        let made = Held {
            dir: made,
            path: conversations.at(&making),
        };
        super::chat::name_thread(&made, thread)?;
        step()?;
        match to {
            Way::Log => {
                let mut log = Vec::new();
                for event in &events {
                    log.extend(link_files::saved::line(event)?);
                }
                made.write(LOG, &log)?;
            }
            Way::Compact => {
                frames::start(&made, thread.name())?;
                for event in &events {
                    frames::append(&made, event.seq, &link_files::saved::line(event)?, false)?;
                }
            }
            Way::Driver(name) => {
                let (driver, whose) = self.driver(agent, name)?;
                // Named before the driver holds any of it, for whoever
                // removes a folder left midway.
                made.write(&format!("{DRIVER_MARK}{name}"), b"")?;
                // A move that stopped midway left none ([`Self::drop_making`]).
                if driver.last(&whose, thread.name())? > 0 {
                    removed(conversations, &making)?;
                    bail!("lnk-{name} keeps other messages of it already");
                }
                self.recent
                    .forget(&super::files::driven(agent, thread, name));
                for event in &events {
                    let value = serde_json::from_slice(&link_files::saved::print_json(event)?)?;
                    if driver.append(&whose, thread.name(), &value)? != Appended::Written {
                        bail!("lnk-{name} refused event {}", event.seq);
                    }
                }
            }
        }
        step()?;
        // The tools it was narrowed to are in place with its events.
        if let Some(tools) = self.tools(agent, thread)? {
            super::kept::write_tools(&made, &tools)?;
        }
        if conversations.kind(&name).is_some() {
            conversations.rename(&name, &aside).within(format!(
                "moving {} aside",
                conversations.at(&name).display()
            ))?;
        }
        step()?;
        conversations
            .rename(&making, &name)
            .within(format!("moving {} in place", made.path.display()))?;
        step()?;
        self.finish_move(agent, thread, conversations, Some(from), to)?;
        Ok(true)
    }

    /// Finishes each move that was cut off: a conversation still aside is
    /// put back, for this move to make again, and one whose new folder is
    /// in place is given what it left in the old one. One that can't be
    /// stops no other.
    fn finish_moves(
        &self,
        agent: &Agent,
        conversations: &Held,
        done: &mut Moved,
    ) -> anyhow::Result<()> {
        let names = conversations
            .names()
            .within(format!("reading {}", conversations.path.display()))?;
        for name in names.iter().filter_map(|name| name.strip_prefix(ASIDE)) {
            if let Err(err) = self.finish_named(agent, conversations, name) {
                let what = format!("finishing {}'s move", conversations.at(name).display());
                done.failed(name.to_string(), err.context(what));
            }
        }
        for name in names.iter().filter_map(|name| name.strip_prefix(MAKING)) {
            if let Err(err) = self.drop_making(agent, conversations, name) {
                done.failed(name.to_string(), err);
            }
        }
        Ok(())
    }

    /// Finishes the move of the conversation in folder `name`, its old
    /// folder aside. What it says of the conversation is read from the new
    /// one, which is whole: the old one may have been part removed.
    fn finish_named(&self, agent: &Agent, conversations: &Held, name: &str) -> anyhow::Result<()> {
        if put_back(conversations, name)? {
            return Ok(());
        }
        let Some(old) = conversations.folder(&format!("{ASIDE}{name}"), false)? else {
            return Ok(());
        };
        let made = conversations
            .folder(name, false)?
            .within("its new folder is gone")?;
        let to = kept_in(&made)?.within("its new folder holds no conversation")?;
        let thread = self.thread_in(agent, &made, name, &to)?;
        self.finish_move(agent, &thread, conversations, kept_in(&old)?.as_ref(), &to)
    }

    /// Removes the folder a move cut off was making for the conversation
    /// in folder `name`, and what a driver was given of it.
    fn drop_making(&self, agent: &Agent, conversations: &Held, name: &str) -> anyhow::Result<()> {
        let making = format!("{MAKING}{name}");
        let Some(made) = conversations.folder(&making, false)? else {
            return Ok(());
        };
        let current = conversations.folder(name, false)?;
        let current = current.as_ref().map_or(Ok(None), kept_in)?;
        if let Some(Way::Driver(driver)) = kept_in(&made)?
            && current != Some(Way::Driver(driver.clone()))
        {
            let way = Way::Driver(driver.clone());
            let thread = self.thread_in(agent, &made, name, &way)?;
            self.forget_driven(agent, &thread, &driver)?;
        }
        removed(conversations, &making)
    }

    /// Removes what a move cut off left of `thread`'s conversation beside
    /// its folder, for a deletion: none of it can be put back after.
    pub(super) fn drop_moves(
        &self,
        agent: &Agent,
        thread: &Thread,
        conversations: &Held,
    ) -> anyhow::Result<()> {
        let name = thread.folder();
        self.drop_making(agent, conversations, &name)?;
        let aside = format!("{ASIDE}{name}");
        if let Some(old) = conversations.folder(&aside, false)?
            && let Some(Way::Driver(driver)) = kept_in(&old)?
        {
            self.forget_driven(agent, thread, &driver)?;
        }
        removed(conversations, &aside)
    }

    /// Removes `thread`'s events from the store driver `name`.
    fn forget_driven(&self, agent: &Agent, thread: &Thread, name: &str) -> anyhow::Result<()> {
        let (driver, whose) = self.driver(agent, name)?;
        driver.remove(&whose, thread.name())?;
        self.recent
            .forget(&super::files::driven(agent, thread, name));
        self.forget_apart(agent, thread);
        Ok(())
    }

    /// The end of `thread`'s move, its new folder in place and its old one
    /// aside: what isn't its events goes along, and the old one is
    /// removed, last of all. `from` is the way the old one was kept, none
    /// when its events are gone already.
    fn finish_move(
        &self,
        agent: &Agent,
        thread: &Thread,
        conversations: &Held,
        from: Option<&Way>,
        to: &Way,
    ) -> anyhow::Result<()> {
        let name = thread.folder();
        let aside = format!("{ASIDE}{name}");
        let made = conversations
            .folder(&name, false)?
            .within(format!("reading {}", conversations.at(&name).display()))?;
        let old = conversations
            .folder(&aside, false)
            .within(format!("reading {}", conversations.at(&aside).display()))?;
        // None of one no folder here was of.
        if let Some(old) = old {
            along(&old, &made)?;
        }
        step()?;
        if let Some(Way::Driver(name)) = from {
            self.forget_driven(agent, thread, name)?;
        }
        step()?;
        // Its copy for people: made anew from its events where it's kept
        // as a log, and gone where it's kept any other way, which has none.
        let copy = self.copy_folder(agent, &name, matches!(to, Way::Log))?;
        match (to, copy) {
            (Way::Log, Some(copy)) => copy
                .write(
                    MARKDOWN,
                    markdown(thread, &self.read(agent, thread)?).as_bytes(),
                )
                .within(format!("writing {}", copy.at(MARKDOWN).display()))?,
            (_, Some(copy)) => match copy.remove(MARKDOWN) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    return Err(err).within(format!("removing {}", copy.at(MARKDOWN).display()));
                }
                _ => {}
            },
            (_, None) => {}
        }
        step()?;
        removed(conversations, &aside)?;
        step()?;
        // A chat's own stays, beside its record.
        if made.kind(CHAT_RECORD).is_some() {
            return Ok(());
        }
        match made.remove(THREAD) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                Err(err).within(format!("removing {}", made.at(THREAD).display()))
            }
            _ => Ok(()),
        }
    }
}

/// Moves what `old` holds but its events into `made`, folders by what's in
/// them. What `made` has already stays: it was written since, or was
/// narrowed further.
fn along(old: &Held, made: &Held) -> anyhow::Result<()> {
    for file in old.names()? {
        let events = [LOG, link_store_contract::store::compact::FRAMES];
        if events.contains(&file.as_str()) || file.starts_with(DRIVER_MARK) {
            continue;
        }
        match (old.kind(&file), made.kind(&file)) {
            (Some(Kind::Folder), Some(Kind::Folder)) => {
                let (old, made) = (old.folder(&file, false)?, made.folder(&file, false)?);
                if let (Some(old), Some(made)) = (old, made) {
                    along(&old, &made)?;
                }
            }
            (_, Some(_)) => {}
            (_, None) => old
                .dir
                .rename_to(OsStr::new(&file), &made.dir, OsStr::new(&file))
                .within(format!("moving {file} along"))?,
        }
        step()?;
    }
    Ok(())
}

/// Removes the folder `name` in `conversations`, if it's there.
fn removed(conversations: &Held, name: &str) -> anyhow::Result<()> {
    match conversations.dir.remove_all(OsStr::new(name)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).within(format!("removing {}", conversations.at(name).display()))
        }
        _ => Ok(()),
    }
}

/// Puts conversation folder `name` back in `conversations` if a move cut
/// off left it aside with nothing in its place: whether it did.
pub(super) fn put_back(conversations: &Held, name: &str) -> anyhow::Result<bool> {
    let aside = format!("{ASIDE}{name}");
    if conversations.kind(name).is_some() || conversations.kind(&aside) != Some(Kind::Folder) {
        return Ok(false);
    }
    conversations
        .rename(&aside, name)
        .within(format!("putting {} back", conversations.at(name).display()))?;
    Ok(true)
}

/// A move stopped between two of its steps, as a crash stops one.
#[cfg(test)]
pub(super) mod crash {
    use std::cell::Cell;

    thread_local! {
        static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    /// The next moves on this thread stop at their step `at`, from 0; none
    /// goes on for ever.
    pub(crate) fn at(at: Option<usize>) {
        LEFT.set(at);
    }

    pub(super) fn step() -> anyhow::Result<()> {
        match LEFT.get() {
            Some(0) => anyhow::bail!("stopped here"),
            left => LEFT.set(left.map(|left| left - 1)),
        }
        Ok(())
    }
}
