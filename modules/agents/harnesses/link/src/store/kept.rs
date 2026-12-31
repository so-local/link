//! How a conversation is kept, its marks, and its turn's lease.

use super::*;

impl Files {
    /// How `thread`'s conversation is kept, and its folder, held open: as
    /// its files say, else by the driver that holds it or its place's, else
    /// as `agent`'s spec says a new one is (`[storage] conversations`),
    /// started that way: its folder made, with the files that say so. No
    /// folder where it's kept off this machine.
    pub(super) fn way(
        &self,
        agent: &Agent,
        thread: &Thread,
    ) -> anyhow::Result<(Way, Option<Held>)> {
        // One begun here stays here, wherever a new one would go.
        if let Some(folder) = self.folder(agent, thread, false)?
            && let Some(way) = kept_in(&folder)?
        {
            folder.private()?;
            return Ok((way, Some(folder)));
        }
        if let Some(name) = self.apart(agent, thread)? {
            self.begins_at(agent, thread, &name)?;
            // Kept off this machine: nothing is written here to say so.
            let folder = match self.marks_held(agent) {
                true => None,
                false => Some(self.made(agent, thread)?),
            };
            return Ok((Way::Driver(name), folder));
        }
        let folder = self.made(agent, thread)?;
        // A list another store narrowed it to before its first event.
        if folder.kind(TOOLS).is_none()
            && let Some(tools) = self.tools(agent, thread)?
        {
            write_tools(&folder, &tools)?;
        }
        let way = self.configured(agent);
        match &way {
            Way::Compact => frames::start(&folder, thread.name())?,
            Way::Driver(name) => {
                link_store_contract::store::check_name(name)?;
                let marker = format!("{DRIVER_MARK}{name}");
                folder
                    .open(&marker, libc::O_WRONLY | libc::O_CREAT, 0o600)
                    .within(format!("writing {}", folder.at(&marker).display()))?;
            }
            Way::Log => {}
        }
        Ok((way, Some(folder)))
    }

    /// `thread`'s folder, made if it isn't there ([`Files::folder`]).
    pub(super) fn made(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Held> {
        self.folder(agent, thread, true)?
            .within(format!("making {}'s folder", thread.name()))
    }

    /// Each folder in `agent`'s `chats/`, by its name, opened as it's come
    /// to: one held at a time, so none is past the machine's limit of open
    /// files. One that's a link, or isn't a folder or text, is left out;
    /// one that can't be opened is an error.
    pub(super) fn each_folder(
        &self,
        agent: &Agent,
    ) -> impl Iterator<Item = anyhow::Result<(String, Held)>> {
        let looked = self.conversations(agent, false).and_then(|folder| {
            let Some(conversations) = folder else {
                return Ok(None);
            };
            let names = conversations
                .names()
                .within(format!("reading {}", conversations.path.display()))?;
            Ok(Some((conversations, names)))
        });
        let (conversations, names, failed) = match looked {
            Ok(Some((conversations, names))) => (Some(conversations), names, None),
            Ok(None) => (None, Vec::new(), None),
            Err(err) => (None, Vec::new(), Some(Err(err))),
        };
        let folders = names.into_iter().filter_map(move |name| {
            let conversations = conversations.as_ref()?;
            match conversations.folder(&name, false) {
                Ok(folder) => folder.map(|folder| Ok((name, folder))),
                Err(err) if left_out(&err) => None,
                Err(err) => {
                    Some(Err(err).within(format!("opening {}", conversations.at(&name).display())))
                }
            }
        });
        failed.into_iter().chain(folders)
    }

    /// The conversation kept in `folder`, named `named`: none when it
    /// holds none, or one still being copied.
    pub(super) fn thread_of(
        &self,
        agent: &Agent,
        named: &str,
        folder: &Held,
    ) -> anyhow::Result<Option<Thread>> {
        if folder.kind("fork.pending").is_some() {
            return Ok(None);
        }
        let way = kept_in(folder)?.or_else(|| {
            folder
                .kind(link_store_contract::store::folder::THREAD)
                .map(|_| Way::Log)
        });
        way.map(|way| self.thread_in(agent, folder, named, &way))
            .transpose()
    }

    /// Those of [`Self::each_folder`] that open, for a look at all of them
    /// that one bad folder doesn't end: said on stderr, each that doesn't.
    pub(super) fn folders_opened(&self, agent: &Agent) -> impl Iterator<Item = (String, Held)> {
        self.each_folder(agent).filter_map(|folder| {
            folder
                .inspect_err(|err| crate::warn!("a conversation left out: {err:#}"))
                .ok()
        })
    }

    /// How `agent`'s spec says a new conversation is kept (`[storage]
    /// conversations`): the log when it can't be read.
    pub fn configured(&self, agent: &Agent) -> Way {
        match self.settings(agent) {
            Ok(config) => Way::named(
                config
                    .opinions()
                    .storage
                    .unwrap_or_default()
                    .conversations(),
            ),
            Err(_) => Way::Log,
        }
    }

    /// `agent`'s conversation `thread` as a person reads it
    /// ([`markdown`]), from its events, wherever they're kept.
    pub fn conversation(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<String> {
        let folder = self.folder(agent, thread, false)?;
        // A driver's, off this machine, has no folder here: it holds one
        // when it holds any of it.
        let (kept, events) = match self.kept(agent, thread, folder.as_ref())? {
            Some(Way::Driver(_)) => {
                let events = self.read(agent, thread)?;
                (!events.is_empty(), events)
            }
            Some(_) => (true, self.read(agent, thread)?),
            None => (false, Vec::new()),
        };
        // A conversation the person named that isn't there is theirs to
        // name again, never a fault of Link's.
        if !kept {
            return Err(link_format::refused(anyhow::anyhow!(
                "{} has no conversation {}",
                agent.name(),
                thread.name()
            )));
        }
        Ok(markdown(thread, &events))
    }

    /// Whether `agent`'s conversations are kept off this machine: then
    /// nothing of one is on its disk, its marks held in memory
    /// ([`Marks`]). Its settings unread, yes: nothing is written.
    pub(super) fn marks_held(&self, agent: &Agent) -> bool {
        self.place_off(
            agent,
            link_store_contract::storage::Collection::Conversations,
        )
        .map_or(true, |place| place.is_some())
    }

    /// Whether `thread`'s marks are held in memory: its machine keeps its
    /// conversations off it ([`Files::marks_held`]), and this one didn't
    /// begin in its folder.
    pub(super) fn marked_apart(&self, agent: &Agent, thread: &Thread) -> bool {
        self.marks_held(agent)
            && !matches!(
                self.folder(agent, thread, false)
                    .and_then(|folder| folder.as_ref().map_or(Ok(None), kept_in)),
                Ok(Some(_))
            )
    }

    /// `thread`'s answers kept for its bridge, as `change` leaves them: one
    /// change at a time, each once and in order, the oldest past
    /// [`RECOVERED_MOST`] let go. `make`, its folder is made if it isn't
    /// there.
    pub(super) fn keep_recovered(
        &self,
        agent: &Agent,
        thread: &Thread,
        make: bool,
        change: impl FnOnce(&mut Vec<Owing>),
    ) -> anyhow::Result<()> {
        let changed = |kept: &mut Vec<Owing>| {
            change(kept);
            kept.sort_unstable();
            kept.dedup();
            kept.drain(..kept.len().saturating_sub(RECOVERED_MOST));
        };
        if self.marked_apart(agent, thread) {
            let key = (agent.clone(), thread.clone());
            let mut marks = self.marks();
            let mut kept = marks.recovered.remove(&key).unwrap_or_default();
            changed(&mut kept);
            if !kept.is_empty() {
                marks.recovered.insert(key, kept);
            }
            return Ok(());
        }
        let Some(folder) = self.folder(agent, thread, make)? else {
            return Ok(());
        };
        let _marks = self.marks();
        let before = match recovered_in(&folder, RECOVERED, &thread.folder()) {
            Ok(before) => before.map_or_else(Vec::new, |(_, kept)| kept),
            Err(Unread::Now(err)) => return Err(err),
            // Put aside for a person to read, never written over.
            Err(Unread::Ever(err)) => {
                let aside = format!("{RECOVERED}.unreadable-{}", link_files::random_token()?);
                crate::warn!("{err:#}: put aside as {aside}");
                folder
                    .rename(RECOVERED, &aside)
                    .within(format!("moving {}", folder.at(RECOVERED).display()))?;
                Vec::new()
            }
        };
        let mut kept = before.clone();
        changed(&mut kept);
        if kept == before {
            return Ok(());
        }
        let at = || format!("writing {}", folder.at(RECOVERED).display());
        if kept.is_empty() {
            return folder.remove(RECOVERED).within(at());
        }
        let thread = thread.name().to_string();
        let kept = serde_json::to_vec(&super::log::Recovered { thread, kept })?;
        folder.write(RECOVERED, &kept).within(at())
    }

    pub(super) fn marks(&self) -> std::sync::MutexGuard<'_, Marks> {
        self.marks.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lets go of any interruption asked of `thread`'s turn.
    pub(super) fn clear_interrupt(&self, agent: &Agent, thread: &Thread, folder: Option<&Held>) {
        self.marks()
            .interrupted
            .remove(&(agent.clone(), thread.name().to_string()));
        if let Some(folder) = folder {
            link_format::aside_unless_missing(&folder.at(INTERRUPT), folder.remove(INTERRUPT));
        }
    }

    /// How `thread`'s conversation, in `folder`, is kept: as its files
    /// say, where it has them, whatever its spec says now, as one kept
    /// before is read where it is until it's moved; else by the driver
    /// that holds it, or its place's ([`Files::apart`]).
    pub(super) fn kept(
        &self,
        agent: &Agent,
        thread: &Thread,
        folder: Option<&Held>,
    ) -> anyhow::Result<Option<Way>> {
        if let Some(way) = folder.map_or(Ok(None), kept_in)? {
            return Ok(Some(way));
        }
        Ok(self.apart(agent, thread)?.map(Way::Driver))
    }

    /// The store driver that keeps `thread`'s conversation, in `folder`,
    /// if one does ([`Files::kept`]).
    pub(super) fn driver_of(
        &self,
        agent: &Agent,
        thread: &Thread,
        folder: Option<&Held>,
    ) -> Option<String> {
        match self.kept(agent, thread, folder).ok()?? {
            Way::Driver(name) => Some(name),
            _ => None,
        }
    }

    /// `thread`'s lease, as its file says; none for no turn, or a file
    /// that isn't one (taken as lapsed).
    pub(super) fn lease(&self, folder: &Held) -> Option<Lease> {
        serde_json::from_slice(&folder.read(TURN, MARK_MAX).ok()?).ok()
    }

    /// How long `agent`'s leases last without being renewed: its spec's
    /// (`[turns] lapse`), so a turn renews it far more often and one this
    /// old belongs to a process that died.
    pub(super) fn lapse(&self, agent: &Agent) -> std::time::Duration {
        match self.settings(agent) {
            Ok(config) => config.lease().1,
            Err(_) => Config::default().lease().1,
        }
    }

    /// Whether the lease file in `folder` lapsed: its process ended
    /// ([`Self::died`]), or `lapse` went by after its last renewal: unread, its last renewal is its file's time.
    pub(super) fn lapsed(&self, folder: &Held, lapse: std::time::Duration) -> bool {
        self.lapsed_as(folder, folder.read(TURN, MARK_MAX).ok().as_deref(), lapse)
    }

    /// [`Self::lapsed`], the lease file read as `read`.
    pub(super) fn lapsed_as(
        &self,
        folder: &Held,
        read: Option<&[u8]>,
        lapse: std::time::Duration,
    ) -> bool {
        let lease = read.and_then(|bytes| serde_json::from_slice::<Lease>(bytes).ok());
        if lease.as_ref().is_some_and(|lease| self.died(folder, lease)) {
            return true;
        }
        let renewed = match lease {
            Some(lease) => lease.renewed,
            None => folder
                .modified(TURN)
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs()),
        };
        secs().saturating_sub(renewed) >= lapse.as_secs()
    }
}

/// Writes `tools`, the list a conversation is narrowed to, in its
/// `folder`: whole or not at all.
pub(super) fn write_tools(folder: &Held, tools: &[String]) -> anyhow::Result<()> {
    folder
        .write(
            TOOLS,
            &link_store_contract::store::folder::tools_file(tools)?,
        )
        .within(format!("writing {}", folder.at(TOOLS).display()))
}
