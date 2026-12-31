//! [`Store`] as [`Files`]: the agent's folders on disk.

use super::When;
use super::*;

impl Store for Files {
    fn rest(&self) {
        self.rest_after(super::recent::IDLE);
    }

    fn erase(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<()> {
        self.erase_kept(agent, thread)
    }

    fn mark_waiting(&self, agent: &Agent, thread: &Thread, id: &str) -> anyhow::Result<()> {
        self.keep_mark(agent, thread, id)
    }

    fn unmark(&self, agent: &Agent, thread: &Thread, id: &str) -> anyhow::Result<()> {
        self.drop_mark(agent, thread, id)
    }

    fn marked(&self, agent: &Agent) -> Vec<(Thread, Vec<String>)> {
        self.marks_of(agent)
    }
    fn config(&self, agent: &Agent) -> anyhow::Result<Config> {
        Ok(self.settings(agent)?.duplicate())
    }

    fn set_config(&self, agent: &Agent, config: &Config) -> anyhow::Result<()> {
        let path = self.agents.paths(agent)?.config;
        if let Some(held) = self
            .held
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(agent)
        {
            *held = Arc::new(config.duplicate());
            return Ok(());
        }
        // Readable only by the user: it may hold a key.
        write_in(&path, &link_files::saved::print_json(config)?)
    }

    fn instruction_read(
        &self,
        agent: &Agent,
        path: &str,
    ) -> anyhow::Result<Option<InstructionRead>> {
        // A path of plain names in the agent's files, none of them a
        // link: nothing read elsewhere.
        let plain = !path.is_empty()
            && path
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        anyhow::ensure!(plain, "{path:?} isn't a file in the agent's files");
        let collection = if path == link_harness_contract::harness::layout::NOTES {
            Some(link_store_contract::storage::Collection::Memory)
        } else {
            link_agent_contract::folder::seen_collection(path)
        };
        // Kept off this machine: read through the storage bridge alone.
        if let Some(collection) = collection
            && let Some((store, whose)) = self.placed(agent, collection)?
        {
            use link_store_contract::store::Store as _;
            let Some((bytes, _)) = store.file_read(&whose, path)? else {
                return Ok(None);
            };
            return InstructionRead::from_bytes(
                path,
                link_files::reading::ReadSnapshot::Whole {
                    content: link_files::reading::ContentDigest::of(&bytes),
                },
                &bytes[..bytes.len().min(INSTRUCTIONS_MAX as usize)],
                true,
            );
        }
        // A file of its instructions, skills or conversations in its own
        // folder, any other in Home (`memory/` there is Home's documents,
        // never memory's index), as the agent sees them: each folder on
        // the way opened from the one before.
        let root = match collection {
            Some(_) => self.own(agent, false)?,
            None => Held::root(&self.agents.paths(agent)?.workspace, false)?,
        };
        let Some(mut at) = root else {
            return Ok(None);
        };
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        for part in folders.split('/').filter(|part| !part.is_empty()) {
            // A link, or a file where a folder goes, is left out and said,
            // as a skill that's one is: the agent's turns go on.
            match at.folder(part, false) {
                Ok(Some(next)) => at = next,
                Ok(None) => return Ok(None),
                Err(err) if left_out(&err) => {
                    crate::warn!("{}: {err}, left out", at.at(part).display());
                    return Ok(None);
                }
                Err(err) => {
                    return Err(err).within(format!("reading {}", at.at(part).display()));
                }
            }
        }
        let relative = path;
        let path = at.at(name);
        let file = match at.open(name, libc::O_RDONLY, 0) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            // A link, a folder or a pipe: left out, said.
            Err(err) if left_out(&err) => {
                crate::warn!("{}: {err}, left out", path.display());
                return Ok(None);
            }
            Err(err) => return Err(err).within(format!("reading {}", path.display())),
        };
        let mut bytes = Vec::new();
        file.take(INSTRUCTIONS_MAX + 1)
            .read_to_end(&mut bytes)
            .within(format!("reading {}", path.display()))?;
        InstructionRead::bounded(relative, &bytes, INSTRUCTIONS_MAX as usize, false)
    }

    fn skills(&self, agent: &Agent) -> anyhow::Result<Vec<Skill>> {
        // Kept off this machine: read through the storage bridge alone,
        // the folder at once, each named as its folder is.
        if let Some((store, whose)) =
            self.placed(agent, link_store_contract::storage::Collection::Skills)?
        {
            use link_store_contract::store::Store as _;
            let folder = format!("{}/", link_harness_contract::harness::layout::SKILLS);
            let mut named: Vec<(String, Vec<u8>)> = store
                .files_read(&whose, &folder)?
                .into_iter()
                .filter_map(|(path, bytes, _)| {
                    let rest = path.strip_prefix(&folder)?;
                    let (name, file) = rest.split_once('/')?;
                    (file == skill::FILE && skill::check_name(name).is_ok())
                        .then(|| (name.to_string(), bytes))
                })
                .collect();
            // The first SKILLS_MAX by name, as a folder's are.
            named.sort_by(|a, b| a.0.cmp(&b.0));
            let mut skills = Vec::new();
            for (name, bytes) in named.into_iter().take(SKILLS_MAX) {
                let text = &bytes[..bytes.len().min(INSTRUCTIONS_MAX as usize)];
                if let Ok(found) = skill::parse(&String::from_utf8_lossy(text))
                    && found.name == name
                {
                    skills.push(found);
                }
            }
            return Ok(skills);
        }
        let Some(own) = self.own(agent, false)? else {
            return Ok(Vec::new());
        };
        // A link there is refused.
        let Some(folder) = own.folder(link_harness_contract::harness::layout::SKILLS, false)?
        else {
            return Ok(Vec::new());
        };
        let mut names: Vec<String> = folder
            .names()
            .within(format!("reading {}", folder.path.display()))?
            .into_iter()
            .filter(|name| skill::check_name(name).is_ok())
            .collect();
        names.sort();
        let mut skills = Vec::new();
        for name in names.into_iter().take(SKILLS_MAX) {
            // A folder, not a link to one, nor through one.
            let Ok(Some(at)) = folder.folder(&name, false) else {
                continue;
            };
            let Ok(file) = at.open(skill::FILE, libc::O_RDONLY, 0) else {
                continue;
            };
            // Named as its folder is, as the standard says.
            if let Some(found) = self.skill(at.at(skill::FILE), file)
                && found.name == name
            {
                skills.push(found);
            }
        }
        Ok(skills)
    }

    fn read_from(&self, agent: &Agent, thread: &Thread, first: u64) -> anyhow::Result<Vec<Event>> {
        let folder = self.folder(agent, thread, false)?;
        let folder = match (self.kept(agent, thread, folder.as_ref())?, folder) {
            (Some(Way::Driver(name)), _) => {
                let (driver, whose) = self.driver(agent, &name)?;
                let key = driven(agent, thread, &name);
                return self.recent.read(key, first, |from| {
                    driver
                        .read(&whose, thread.name(), from)?
                        .into_iter()
                        .map(event_of)
                        .collect()
                });
            }
            (Some(Way::Compact), Some(folder)) => {
                return self.recent.read(compact_key(agent, thread), first, |from| {
                    frames::read(&folder, from)
                });
            }
            (Some(Way::Log), Some(folder)) => folder,
            _ => return Ok(Vec::new()),
        };
        read_log(&folder, first, &self.logs).within(format!("reading {}", folder.at(LOG).display()))
    }

    fn snapshot(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Snapshot> {
        self.snapshot_read(agent, thread)
    }

    fn first_of(
        &self,
        agent: &Agent,
        thread: &Thread,
        repeat: &Repeat,
    ) -> anyhow::Result<Option<Event>> {
        let folder = self.folder(agent, thread, false)?;
        match (self.kept(agent, thread, folder.as_ref())?, folder) {
            (Some(Way::Log), Some(folder)) => self
                .firsts
                .first(&folder, repeat)
                .within(format!("reading {}", folder.at(LOG).display())),
            (Some(Way::Compact), Some(_)) => {
                let key = compact_key(agent, thread);
                self.firsts
                    .first_named(key, repeat, |from| self.read_from(agent, thread, from))
            }
            (Some(Way::Driver(name)), _) => {
                let key = driven(agent, thread, &name);
                self.firsts
                    .first_named(key, repeat, |from| self.read_from(agent, thread, from))
            }
            _ => Ok(None),
        }
    }

    fn append(
        &self,
        agent: &Agent,
        thread: &Thread,
        event: &Event,
        before: &[Event],
    ) -> anyhow::Result<()> {
        self.append_kept(agent, thread, event, before)?;
        // Committed: a chat's record follows it, and a record that can't
        // is made right at its next message.
        if let Err(err) = self.noted(agent, thread, event) {
            crate::warn!(
                "event {} committed; its chat's record could not be updated: {err:#}",
                event.seq
            );
        }
        Ok(())
    }

    fn last_events(&self, agent: &Agent, thread: &Thread, n: u64) -> anyhow::Result<Vec<Event>> {
        let folder = self.folder(agent, thread, false)?;
        let last = match (self.kept(agent, thread, folder.as_ref())?, &folder) {
            (Some(Way::Driver(name)), _) => {
                let key = driven(agent, thread, &name);
                match (self.recent.last(&key), self.recent.held_from(&key)) {
                    (Some(last), _) => last,
                    // What's held, read again with what's newer: one call
                    // to its store, which says the last number too.
                    (None, Some(from)) => {
                        let events = self.read_from(agent, thread, from)?;
                        let last = events.last().map_or(0, |e| e.seq);
                        let first = last.saturating_sub(n.saturating_sub(1)).max(1);
                        if n == 0 || last == 0 {
                            return Ok(Vec::new());
                        }
                        if events.first().is_some_and(|e| e.seq <= first) {
                            let at = events.partition_point(|e| e.seq < first);
                            return Ok(events[at..].to_vec());
                        }
                        last
                    }
                    (None, None) => {
                        let (driver, whose) = self.driver(agent, &name)?;
                        let last = driver.last(&whose, thread.name())?;
                        if last == 0 {
                            // All of it, read: held as any read is.
                            self.recent.read(key, 1, |_| Ok(Vec::new()))?;
                        }
                        last
                    }
                }
            }
            (Some(Way::Compact), Some(folder)) => frames::last(folder)?,
            (Some(Way::Log), Some(folder)) => log_last(folder)?,
            _ => return Ok(Vec::new()),
        };
        if last == 0 || n == 0 {
            return Ok(Vec::new());
        }
        self.read_from(agent, thread, last.saturating_sub(n - 1).max(1))
    }

    fn threads(&self, agent: &Agent) -> anyhow::Result<Vec<Thread>> {
        let mut threads = Vec::new();
        for folder in self.each_folder(agent) {
            let (named, folder) = folder?;
            threads.extend(self.thread_of(agent, &named, &folder)?);
        }
        let apart = self.threads_apart(agent, |_, err| Err(err))?;
        threads.extend(apart.into_iter().map(|(thread, _)| thread));
        Ok(in_order(threads))
    }

    fn listed(&self, agent: &Agent) -> anyhow::Result<Vec<Thread>> {
        // Their folder unread, or the store they're kept in, fails them
        // all; one's own folder, only that one.
        if let Some(conversations) = self.conversations(agent, false)? {
            conversations
                .names()
                .within(format!("reading {}", conversations.path.display()))?;
        }
        let mut threads = Vec::new();
        for (named, folder) in self.folders_opened(agent) {
            match self.thread_of(agent, &named, &folder) {
                Ok(thread) => threads.extend(thread),
                Err(err) if matches!(kept_in(&folder), Ok(Some(Way::Driver(_)))) => {
                    return Err(err);
                }
                Err(err) => {
                    crate::warn!(
                        "a conversation left out, {}: {err:#}",
                        folder.path.display()
                    )
                }
            }
        }
        let apart = self.threads_apart(agent, |name, err| {
            crate::warn!("the chats kept at {name} left out: {err:#}");
            Ok(())
        })?;
        threads.extend(apart.into_iter().map(|(thread, _)| thread));
        Ok(in_order(threads))
    }

    fn tools(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Option<Vec<String>>> {
        let folder = self.folder(agent, thread, false)?;
        let mut tools = match &folder {
            Some(folder) => tools_in(folder)?,
            None => None,
        };
        // Its place may hold a list too, and so may a driver that kept it
        // before, where its folder doesn't say how it's kept: it has only
        // the tools in every one. An error there fails the turn rather
        // than give it every tool.
        let stores = match folder.as_ref().map_or(Ok(None), kept_in)? {
            Some(_) => self
                .place_off(
                    agent,
                    link_store_contract::storage::Collection::Conversations,
                )?
                .into_iter()
                .collect(),
            None => self.stores_of(agent, thread)?,
        };
        for name in stores {
            let read = |driver: &dyn link_store_contract::store::Store, whose: &_| {
                driver.tools_read(whose, thread.name())
            };
            if let Some(list) = self.asked(agent, &name, read)? {
                tools = Some(match tools {
                    Some(had) => had.into_iter().filter(|t| list.contains(t)).collect(),
                    None => list,
                });
            }
        }
        Ok(tools)
    }

    fn narrow_tools(&self, agent: &Agent, thread: &Thread, tools: &[String]) -> anyhow::Result<()> {
        let narrowed: Vec<String> = match self.tools(agent, thread)? {
            Some(had) => tools.iter().filter(|t| had.contains(t)).cloned().collect(),
            None => tools.to_vec(),
        };
        let folder = self.folder(agent, thread, false)?;
        if folder.as_ref().map_or(Ok(None), kept_in)?.is_none()
            && let Some(name) = self.apart(agent, thread)?
        {
            // One its folder holds already, from when new ones were kept in
            // it, is what it has if it begins there after all.
            if let Some(folder) = &folder
                && tools_in(folder)?.is_some()
            {
                super::kept::write_tools(folder, &narrowed)?;
            }
            self.begins_at(agent, thread, &name)?;
            // Narrowed by the driver in one step, never on this disk.
            let (driver, whose) = self.driver(agent, &name)?;
            return driver
                .tools_narrow(&whose, thread.name(), &narrowed)
                .map(|_| ());
        }
        let folder = self.made(agent, thread)?;
        super::kept::write_tools(&folder, &narrowed)?;
        // Narrowed before its first event: its copy names its thread, which
        // its folder's name can't (`:` is `-` there), so a move reads it
        // back as itself.
        if kept_in(&folder)?.is_none() {
            let copy = self
                .copy_folder(agent, &thread.folder(), true)?
                .within(format!("making {}'s copy's folder", thread.name()))?;
            if copy.kind(MARKDOWN).is_none() {
                copy.write(
                    MARKDOWN,
                    link_store_contract::store::copy::header(thread.name()).as_bytes(),
                )
                .within(format!("writing {}", copy.at(MARKDOWN).display()))?;
            }
        }
        Ok(())
    }

    fn take_turn(&self, agent: &Agent, thread: &Thread, holder: &str) -> anyhow::Result<Took> {
        let folder = match self.way(agent, thread)? {
            (Way::Driver(name), folder) => {
                let (driver, whose) = self.driver(agent, &name)?;
                let took = driver.take(&whose, thread.name(), holder, self.lapse(agent))?;
                if took != link_store_contract::store::Took::Held {
                    self.recent.leased(driven(agent, thread, &name));
                    self.clear_interrupt(agent, thread, folder.as_ref());
                }
                return Ok(match took {
                    link_store_contract::store::Took::Took => Took::Took,
                    link_store_contract::store::Took::Lapsed => Took::Lapsed,
                    link_store_contract::store::Took::Held => Took::Held,
                });
            }
            (_, Some(folder)) => folder,
            (_, None) => bail!("{} has no folder to keep it in", thread.name()),
        };
        let lease = Lease {
            holder: holder.to_string(),
            thread: thread.name().to_string(),
            started: secs(),
            renewed: secs(),
        };
        let took = self.take_lease(&folder, &lease, self.lapse(agent));
        if !matches!(took, Ok(Took::Took | Took::Lapsed)) {
            self.over(&folder, holder);
        }
        took
    }

    fn renew_turn(&self, agent: &Agent, thread: &Thread, holder: &str) -> anyhow::Result<()> {
        let folder = self.folder(agent, thread, false)?;
        if let Some(name) = self.driver_of(agent, thread, folder.as_ref()) {
            let (driver, whose) = self.driver(agent, &name)?;
            if !driver.renew(&whose, thread.name(), holder)? {
                self.recent.released(&driven(agent, thread, &name));
                bail!("the turn's lease isn't this turn's any more");
            }
            return Ok(());
        }
        let lease = folder.as_ref().and_then(|folder| self.lease(folder));
        let (Some(folder), Some(mut lease)) = (folder, lease.filter(|l| l.holder == holder)) else {
            bail!("the turn's lease isn't this turn's any more");
        };
        lease.renewed = secs();
        // Written aside under a name of its own, then moved in place.
        folder
            .write(TURN, &serde_json::to_vec(&lease)?)
            .within(format!("writing {}", folder.at(TURN).display()))
    }

    fn end_turn(&self, agent: &Agent, thread: &Thread, holder: &str) -> anyhow::Result<()> {
        let folder = self.folder(agent, thread, false)?;
        if let Some(name) = self.driver_of(agent, thread, folder.as_ref()) {
            self.recent.released(&driven(agent, thread, &name));
            let (driver, whose) = self.driver(agent, &name)?;
            let held = driver
                .leases(&whose, self.lapse(agent))?
                .iter()
                .any(|l| l.thread == thread.name() && l.holder == holder);
            if held {
                self.clear_interrupt(agent, thread, folder.as_ref());
            }
            return driver.end(&whose, thread.name(), holder);
        }
        let Some(folder) = folder else {
            return Ok(());
        };
        if self.lease(&folder).is_some_and(|l| l.holder == holder) {
            link_format::aside_unless_missing(&folder.at(INTERRUPT), folder.remove(INTERRUPT));
            folder
                .remove(TURN)
                .within(format!("ending the turn in {}", folder.path.display()))?;
            self.over(&folder, holder);
        }
        Ok(())
    }

    fn turn_running(&self, agent: &Agent, thread: &Thread) -> bool {
        let Ok(folder) = self.folder(agent, thread, false) else {
            return false;
        };
        if let Some(name) = self.driver_of(agent, thread, folder.as_ref()) {
            let Ok((driver, whose)) = self.driver(agent, &name) else {
                return false;
            };
            return driver
                .leases(&whose, self.lapse(agent))
                .is_ok_and(|leases| {
                    leases
                        .iter()
                        .any(|l| l.thread == thread.name() && !l.lapsed)
                });
        }
        folder.is_some_and(|folder| {
            folder.kind(TURN).is_some() && !self.lapsed(&folder, self.lapse(agent))
        })
    }

    fn interrupt_turn(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<()> {
        if self.marked_apart(agent, thread) {
            self.marks()
                .interrupted
                .insert((agent.clone(), thread.name().to_string()));
            return Ok(());
        }
        let folder = self.made(agent, thread)?;
        folder
            .write(INTERRUPT, b"")
            .within(format!("writing {}", folder.at(INTERRUPT).display()))
    }

    fn interrupted(&self, agent: &Agent, thread: &Thread) -> bool {
        if self.marked_apart(agent, thread) {
            return self
                .marks()
                .interrupted
                .contains(&(agent.clone(), thread.name().to_string()));
        }
        self.folder(agent, thread, false)
            .ok()
            .flatten()
            .is_some_and(|folder| folder.kind(INTERRUPT).is_some())
    }

    fn set_recovered(&self, agent: &Agent, thread: &Thread, kept: Owing) -> anyhow::Result<()> {
        self.keep_recovered(agent, thread, true, |all| all.push(kept))
    }

    fn take_recovered(&self, agent: &Agent) -> Vec<(Thread, Owing)> {
        let each = |(thread, kept): (Thread, Vec<Owing>)| {
            kept.into_iter().map(move |kept| (thread.clone(), kept))
        };
        static TAKES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        // Held as one is added or let go, so none is taken twice.
        let mut marks = self.marks();
        let (mine, others) = std::mem::take(&mut marks.recovered)
            .into_iter()
            .partition(|((whose, _), _)| whose == agent);
        marks.recovered = others;
        let mine: std::collections::BTreeMap<_, _> = mine;
        let mut taken: Vec<(Thread, Owing)> = mine
            .into_iter()
            .flat_map(|((_, thread), kept)| each((thread, kept)))
            .collect();
        for (name, folder) in self.folders_opened(agent) {
            // Moved aside first, under a name of its own: one taker only.
            let n = TAKES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let aside = format!("{RECOVERED}.{}-{n}", std::process::id());
            if folder.rename(RECOVERED, &aside).is_err() {
                continue;
            }
            match recovered_in(&folder, &aside, &name) {
                Ok(kept) => {
                    link_format::aside_unless_missing(&folder.at(&aside), folder.remove(&aside));
                    taken.extend(kept.into_iter().flat_map(each));
                }
                Err(err) => {
                    // One that isn't a list stays aside.
                    if matches!(err, Unread::Now(_))
                        && let Err(err) = folder.rename(&aside, RECOVERED)
                    {
                        crate::warn!("putting {} back: {err}", folder.at(&aside).display());
                    }
                    crate::warn!("answers kept for the chat left out: {:#}", err.why());
                }
            }
        }
        taken.sort();
        taken
    }

    fn recovered(&self, agent: &Agent) -> Vec<(Thread, Owing)> {
        let each = |(thread, kept): (Thread, Vec<Owing>)| {
            kept.into_iter().map(move |kept| (thread.clone(), kept))
        };
        let held: Vec<(Thread, Vec<Owing>)> = self
            .marks()
            .recovered
            .iter()
            .filter(|((whose, _), _)| whose == agent)
            .map(|((_, thread), kept)| (thread.clone(), kept.clone()))
            .collect();
        let mut kept: Vec<(Thread, Owing)> = self
            .folders_opened(agent)
            .filter_map(|(name, folder)| {
                recovered_in(&folder, RECOVERED, &name)
                    .map_err(Unread::why)
                    .inspect_err(|err| crate::warn!("answers kept for the chat left out: {err:#}"))
                    .ok()
                    .flatten()
            })
            .chain(held)
            .flat_map(each)
            .collect();
        kept.sort();
        kept
    }

    fn drop_recovered(&self, agent: &Agent, thread: &Thread, kept: Owing) -> anyhow::Result<()> {
        self.keep_recovered(agent, thread, false, |all| all.retain(|one| *one != kept))
    }

    fn tool_lists(&self, agent: &Agent) -> Option<Lists> {
        let path = self.agents.paths(agent).ok()?.tool_lists;
        let (home, name) = parted(&path).ok()?;
        let bytes = Held::root(home, false).ok()??.read(name, TOOL_LISTS_MAX);
        serde_json::from_slice(&bytes.ok()?).ok()
    }

    fn set_tool_lists(&self, agent: &Agent, lists: &Lists) -> anyhow::Result<()> {
        let path = self.agents.paths(agent)?.tool_lists;
        let bytes = serde_json::to_vec(lists)?;
        if bytes.len() as u64 > TOOL_LISTS_MAX {
            bail!("the tools' lists are larger than {TOOL_LISTS_MAX} bytes");
        }
        write_in(&path, &bytes)
    }

    fn keep_part(
        &self,
        agent: &Agent,
        thread: &Thread,
        file: &str,
        bytes: &[u8],
    ) -> anyhow::Result<()> {
        let name = part_name(file)?;
        // Beside its events, whichever way they're kept here.
        let Some(folder) = self.way(agent, thread)?.1 else {
            bail!(
                "{} is kept off this machine, and images and documents are kept only \
                 beside a conversation kept on it",
                thread.name()
            );
        };
        let parts = folder
            .folder(PARTS, true)?
            .within(format!("making {}", folder.at(PARTS).display()))?;
        parts
            .write(name, bytes)
            .within(format!("writing {}", parts.at(name).display()))
    }

    fn part(&self, agent: &Agent, thread: &Thread, file: &str) -> anyhow::Result<Vec<u8>> {
        let name = part_name(file)?;
        let parts = match self.folder(agent, thread, false)? {
            Some(folder) => folder.folder(PARTS, false)?,
            None => None,
        };
        let Some(parts) = parts else {
            bail!("{file} isn't there");
        };
        parts
            .read(name, crate::event::PART_MAX)
            .within(format!("reading {}", parts.at(name).display()))
    }

    fn export(&self, agent: &Agent, name: &str, bytes: &[u8]) -> anyhow::Result<String> {
        let file = format!("{PARTS}/{name}");
        let name = part_name(&file)?;
        let exports = self
            .own(agent, true)?
            .within("the agent's folder")?
            .folder(EXPORTS, true)?
            .within("its exports")?;
        exports
            .write(name, bytes)
            .within(format!("writing {}", exports.at(name).display()))?;
        Ok(format!("{EXPORTS}/{name}"))
    }

    fn lapsed_turns(&self, agent: &Agent) -> Vec<Thread> {
        let lapse = self.lapse(agent);
        let mut threads = Vec::new();
        let mut drivers = std::collections::BTreeMap::<String, Vec<String>>::new();
        let mut here = std::collections::BTreeSet::new();
        for (named, folder) in self.folders_opened(agent) {
            match kept_in(&folder) {
                Ok(Some(Way::Driver(name))) => {
                    drivers.entry(name).or_default().push(named);
                    continue;
                }
                Ok(Some(_)) => drop(here.insert(named.clone())),
                Ok(None) => {}
                Err(err) => crate::warn!("a turn left out: {err:#}"),
            }
            if folder.kind(TURN).is_none() || !self.lapsed(&folder, lapse) {
                continue;
            }
            let thread = self
                .lease(&folder)
                .and_then(|l| Thread::new(&l.thread).ok());
            // Only a thread whose folder this is: a lease naming another
            // is no one's.
            if let Some(thread) = thread
                && thread.folder() == named
            {
                threads.push(thread);
            }
        }
        // A driver's leases: of a conversation whose folder says so, or of
        // one no folder says anything of.
        let apart = match self.stores_apart(agent) {
            Ok(apart) => apart,
            Err(err) => {
                crate::warn!("the turns of chats kept elsewhere left out: {err:#}");
                Vec::new()
            }
        };
        let marked: Vec<String> = drivers.values().flatten().cloned().collect();
        for name in &apart {
            drivers.entry(name.clone()).or_default();
        }
        for (name, folders) in drivers {
            let Ok((driver, whose)) = self.driver(agent, &name) else {
                continue;
            };
            let Ok(leases) = driver.leases(&whose, lapse) else {
                continue;
            };
            for lease in leases.into_iter().filter(|l| l.lapsed) {
                let Ok(thread) = Thread::new(&lease.thread) else {
                    continue;
                };
                let folder = thread.folder();
                let unsaid = !marked.contains(&folder) && !here.contains(&folder);
                if folders.contains(&folder) || (unsaid && apart.contains(&name)) {
                    threads.push(thread);
                }
            }
        }
        threads.sort();
        threads
    }
}

impl Files {
    /// Writes `lease` in `folder` where no other holds it, or the one that
    /// does lapsed. At most a few tries: another process taking the lapsed
    /// lease at once makes this one see it held.
    fn take_lease(
        &self,
        folder: &Held,
        lease: &Lease,
        lapse: std::time::Duration,
    ) -> anyhow::Result<Took> {
        for _ in 0..4 {
            // Read first: a lease renewed lately is held, and nothing is
            // written.
            let judged = match folder.read(TURN, MARK_MAX) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    self.live(folder, &lease.holder);
                    match folder.write_new(TURN, &serde_json::to_vec(lease)?) {
                        Ok(()) => {
                            link_format::aside_unless_missing(
                                &folder.at(INTERRUPT),
                                folder.remove(INTERRUPT),
                            );
                            return Ok(Took::Took);
                        }
                        Err(_) if folder.kind(TURN).is_some() => continue,
                        Err(err) => return Err(err),
                    }
                }
                read => read.ok(),
            };
            if !self.lapsed_as(folder, judged.as_deref(), lapse) {
                return Ok(Took::Held);
            }
            // Taken over by one taker at a time, and only while it's the
            // lease judged lapsed: replaced in one move, never removed,
            // so no other finds it gone and takes it as new.
            if let Err(err) = folder.dir.create_new(OsStr::new(TAKE), 0o600) {
                // Left by a taker that crashed: let go, as a lease is.
                let left = folder
                    .modified(TAKE)
                    .is_some_and(|at| at.elapsed().unwrap_or_default() >= lapse);
                if err.kind() == std::io::ErrorKind::AlreadyExists && left {
                    link_format::Reported::reported(folder.remove(TAKE), "remove the turn's claim");
                    continue;
                }
                return Ok(Took::Held);
            }
            self.live(folder, &lease.holder);
            let took = match folder.read(TURN, MARK_MAX).ok() == judged {
                true => folder
                    .write(TURN, &serde_json::to_vec(lease)?)
                    .within(format!("writing {}", folder.at(TURN).display()))
                    .map(|()| true),
                false => Ok(false),
            };
            link_format::Reported::reported(folder.remove(TAKE), "remove the turn's claim");
            if took? {
                if let Some(crashed) = judged
                    .as_deref()
                    .and_then(|bytes| serde_json::from_slice::<Lease>(bytes).ok())
                {
                    self.over(folder, &crashed.holder);
                }
                link_format::aside_unless_missing(&folder.at(INTERRUPT), folder.remove(INTERRUPT));
                return Ok(Took::Lapsed);
            }
        }
        Ok(Took::Held)
    }

    /// Adds `event` where `thread`'s events are kept ([`Store::append`]).
    fn append_kept(
        &self,
        agent: &Agent,
        thread: &Thread,
        event: &Event,
        before: &[Event],
    ) -> anyhow::Result<()> {
        if event.seq == 0 || event.seq > SEQ_MAX {
            bail!("a conversation holds at most {SEQ_MAX} messages");
        }
        let line = link_files::saved::line(event)?;
        // Never kept so deep that it couldn't be read back.
        let line = depth::clipped(&line);
        if line.len() as u64 > EVENT_MAX + 1 {
            bail!("the message is larger than {EVENT_MAX} bytes");
        }
        let folder = match self.way(agent, thread)? {
            (Way::Log, Some(folder)) => folder,
            (Way::Compact, Some(folder)) => {
                frames::append(&folder, event.seq, &line, event.lasts)?;
                return match event.lasts {
                    true => self.last(agent, &folder),
                    false => Ok(()),
                };
            }
            (Way::Driver(name), _) => {
                let (driver, whose) = self.driver(agent, &name)?;
                let value: serde_json::Value = serde_json::from_slice(&line)?;
                let key = driven(agent, thread, &name);
                let appended = driver.append(&whose, thread.name(), &value);
                if !matches!(appended, Ok(Appended::Written)) {
                    self.recent.forget(&key);
                }
                return match appended? {
                    Appended::Written => {
                        // As a read of it would give it.
                        match event_of(value) {
                            Ok(event) => self.recent.appended(&key, event),
                            Err(_) => self.recent.forget(&key),
                        }
                        Ok(())
                    }
                    Appended::Taken(last) if event.seq <= last => bail!(
                        "lnk-{name} holds number {} of {} already: another turn came first",
                        event.seq,
                        thread.name()
                    ),
                    Appended::Taken(last) => bail!(
                        "{} is the next number in {} (lnk-{name}), not {}",
                        last + 1,
                        thread.name(),
                        event.seq
                    ),
                };
            }
            (_, None) => bail!("{} has no folder to keep it in", thread.name()),
        };
        let path = folder.at(LOG);
        let writing = || format!("writing {}", path.display());
        let mut file = folder
            .open(LOG, libc::O_RDWR | libc::O_CREAT, 0o600)
            .within(When(&writing))?;
        // One writer at a time, of any process: the last number is read
        // and the next written while it's held.
        nofollow::lock_fd(file.as_raw_fd(), libc::LOCK_EX).within(When(&writing))?;
        let last = last_seq(&mut file, true)
            .within(When(&writing))?
            .unwrap_or_default();
        if event.seq <= last {
            bail!(
                "{} holds number {} already: another turn came first",
                path.display(),
                event.seq
            );
        }
        if event.seq != last + 1 {
            bail!(
                "{} is the next number in {}, not {}",
                last + 1,
                path.display(),
                event.seq
            );
        }
        file.seek(std::io::SeekFrom::End(0))
            .within(When(&writing))?;
        file.write_all(&line).within(When(&writing))?;
        if event.lasts {
            file.sync_data().within(When(&writing))?;
            self.last(agent, &folder).within(When(&writing))?;
        }
        drop(file);
        if let Err(err) = self.copy(agent, thread, event, before) {
            crate::warn!(
                "event {} committed; its conversation copy could not be updated: {err:#}",
                event.seq
            );
        }
        Ok(())
    }
}

/// How a conversation kept by driver `name` is held in what this process
/// last read ([`super::recent::Key`]).
pub(super) fn driven(agent: &Agent, thread: &Thread, name: &str) -> super::recent::Key {
    (
        format!("store.{name}"),
        agent.owner().into(),
        agent.id().into(),
        thread.name().into(),
    )
}

/// The same of a conversation kept compact.
pub(super) fn compact_key(agent: &Agent, thread: &Thread) -> super::recent::Key {
    driven(agent, thread, "compact")
}

/// `threads` by name, each once.
fn in_order(mut threads: Vec<Thread>) -> Vec<Thread> {
    threads.sort_by(|a, b| a.name().cmp(b.name()));
    threads.dedup();
    threads
}

/// The tools the conversation in `folder` was narrowed to, as its file
/// says. Unreadable, an error: never every tool.
fn tools_in(folder: &Held) -> anyhow::Result<Option<Vec<String>>> {
    let path = folder.at(TOOLS);
    let bytes = match folder.read(TOOLS, TOOLS_FILE_MAX) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).within(format!("reading {}", path.display())),
    };
    link_store_contract::store::folder::read_tools(&bytes)
        .within(format!("reading {}", path.display()))
        .map(Some)
}
