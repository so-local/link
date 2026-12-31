//! What the open indexes hold of the machine: one budget shared among
//! them ([`Table::share`]), and an index no session uses let go
//! ([`Table::rest`]); and whether another service took this one's place
//! ([`replaced`]).

use super::*;

/// An index the table holds: an agent's `<agents>` names, or one bound.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Open {
    Named(String),
    Bound(Key),
}

impl Table {
    /// The memory the open indexes share, shared out again: together they
    /// hold the most any one of them may, however many are open, and none
    /// more than its own specification says.
    pub(super) fn share(&self) {
        let mut open: Vec<Arc<Common>> = Vec::new();
        for slot in busy_list(&self.opened) {
            // One being opened is counted once it is.
            if let Ok(held) = slot.try_lock()
                && let Some(served) = held.as_ref()
            {
                open.push(served.common());
            }
        }
        open.extend(busy_list(&self.bound).iter().map(|slot| slot.common()));
        let budget = open.iter().map(|common| common.asked()).max().unwrap_or(0);
        for common in &open {
            common.hold(common.asked().min(budget / open.len() as u64));
        }
    }

    /// Closes each index that has had no session for `after` and has
    /// nothing left to index: its next session opens it again. A bound
    /// agent's is written back first, and stays open when it can't be.
    pub(super) fn rest(&self, after: Duration) {
        for open in self.unused() {
            let since = *self
                .quiet
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(open.clone())
                .or_insert_with(Instant::now);
            if since.elapsed() < after {
                continue;
            }
            match &open {
                Open::Named(id) => self.close_named(id),
                Open::Bound(key) => self.close_bound(key),
            }
        }
    }

    /// The indexes no session uses now. One a session uses again is
    /// counted from its end.
    fn unused(&self) -> Vec<Open> {
        let named: Vec<(String, Slot)> = self
            .opened
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(id, slot)| (id.clone(), slot.clone()))
            .collect();
        let mut unused: Vec<Open> = named
            .into_iter()
            .filter(|(_, slot)| {
                slot.try_lock()
                    .is_ok_and(|held| held.as_ref().is_some_and(|s| Arc::strong_count(s) == 1))
            })
            .map(|(id, _)| Open::Named(id))
            .collect();
        unused.extend(
            self.bound
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter(|(_, slot)| Arc::strong_count(slot) == 1)
                .map(|(key, _)| Open::Bound(key.clone())),
        );
        self.quiet
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|open, _| unused.contains(open));
        unused
    }

    /// Closes agent `id`'s index, unless a session took it meanwhile or it
    /// has work left. Its lock is held until it's closed, so a session
    /// arriving now opens it after, never beside it.
    fn close_named(&self, id: &str) {
        let Some(slot) = self
            .opened
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
        else {
            return;
        };
        let Ok(mut held) = slot.try_lock() else {
            return;
        };
        if held
            .as_ref()
            .is_some_and(|s| Arc::strong_count(s) == 1 && !s.writer().busy(|index| !index.done()))
        {
            drop(held.take());
        }
    }

    /// Closes the index bound at `key`, written back, unless a session
    /// took it meanwhile or it has work left. A session arriving while
    /// it's written back has it at once; its binding is held only while
    /// it's closed, so one arriving then opens it after.
    fn close_bound(&self, key: &Key) {
        let (owner, agent, team) = key;
        let Some(slot) = self.get(owner, agent, team.as_deref()) else {
            return;
        };
        {
            let Some(mut held) = slot.writer.try_lock() else {
                return;
            };
            if !held.index.done() {
                return;
            }
            if let Err(err) = self.write_back(agent, &mut held, false) {
                crate::warn(
                    sentence!(
                        "The index of {} isn't written back, so it stays open.",
                        Name::new("agent", agent)
                    ),
                    &err,
                );
                // Tried again once it's been as long again.
                self.quiet
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&Open::Bound(key.clone()));
                return;
            }
        }
        let binding = self.binding_of(key);
        let Ok(_binding) = binding.try_lock() else {
            return;
        };
        // Changed since, or bound again: closed another time.
        if slot
            .writer
            .busy(|held| !held.index.done() || held.unwritten())
            || !self
                .get(owner, agent, team.as_deref())
                .is_some_and(|now| Arc::ptr_eq(&now, &slot))
        {
            return;
        }
        drop(slot);
        let closed = {
            let mut bound = self.bound.lock().unwrap_or_else(|e| e.into_inner());
            match bound.get(key) {
                Some(slot) if Arc::strong_count(slot) == 1 => bound.remove(key),
                _ => None,
            }
        };
        if closed.is_some() {
            self.rested
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key.clone());
        }
        drop(closed);
    }

    /// Whether `owner`'s `agent`, or a team's memory of its, was bound here
    /// and closed for want of a session: written back then, so a flush has
    /// nothing to do.
    pub(super) fn rested(&self, owner: &str, agent: &str) -> bool {
        self.rested
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|(o, a, _)| o == owner && a == agent)
    }

    /// `open` has a session again.
    pub(super) fn woken(&self, open: &Open) {
        self.quiet
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(open);
        if let Open::Bound(key) = open {
            self.rested
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(key);
        }
        self.share();
    }
}

/// Whether another service came to listen beside `socket` after this one
/// did, as one does once the agents served change: the same passages are
/// its to embed now, not both's. One that can't be told is said, and
/// isn't there.
pub(super) fn replaced(socket: &Path) -> bool {
    let newer = || -> std::io::Result<bool> {
        let since = std::fs::metadata(socket)?.modified()?;
        let folder = match socket.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.extension() == socket.extension()
                && path.file_name() != socket.file_name()
                && std::fs::metadata(&path)?.modified()? > since
            {
                return Ok(true);
            }
        }
        Ok(false)
    };
    newer().unwrap_or_else(|err| {
        crate::warn(
            sentence!("Services beside this one aren't found."),
            &err.into(),
        );
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Reader;
    use link_memory_tool_contract::declared::Agent;
    use link_store_contract::files::{DirStore, Store};

    /// A table of `count` agents, each with one note.
    fn table(root: &Path, count: usize) -> Table {
        let agents = (0..count).map(|i| {
            let folder = root.join(format!("agent{i}"));
            std::fs::create_dir_all(folder.join("memory")).unwrap();
            std::fs::write(
                folder.join("memory/note.md"),
                format!("# Note\n\nheron {i}\n"),
            )
            .unwrap();
            let index = root.join(format!("agent{i}.sqlite"));
            let argv = [
                "lnk-memory-tool",
                "serve",
                folder.to_str().unwrap(),
                "--index",
                index.to_str().unwrap(),
            ];
            let served = Agent {
                argv: argv.map(String::from).to_vec(),
                env: Default::default(),
            };
            (format!("agent{i}"), served)
        });
        Table::new(Agents(agents.collect()), Config::default())
    }

    fn held(open: &[&Opened]) -> u64 {
        open.iter().map(|served| served.common().held()).sum()
    }

    fn indexed(served: &Opened) {
        link_test_kit::wait::eventually("the note indexed", Duration::from_secs(20), || {
            (!served.writer().busy(|index| !index.done())).then_some(())
        });
    }

    /// Ten open indexes hold together what one of them may, and each
    /// session's reader less the more of them read one index.
    #[test]
    fn open_indexes_share_one_budget() {
        let root = link_test_kit::TempDir::new("budget");
        let table = table(&root, 10);
        let first = table.open("agent0").unwrap();
        let one = first.common().asked();
        assert_eq!(held(&[&first]), one);
        let mut open = vec![first];
        for i in 1..10 {
            open.push(table.open(&format!("agent{i}")).unwrap());
            let all: Vec<&Opened> = open.iter().collect();
            assert!(held(&all) <= one, "{} open: {} of {one}", i + 1, held(&all));
        }
        let common = open[0].common();
        let readers: Vec<Reader> = (0..20)
            .map(|_| Reader::open(common.clone()).unwrap())
            .collect();
        for reader in &readers {
            reader.fit().unwrap();
        }
        let cached: i64 = readers
            .iter()
            .map(|reader| {
                let kib: i64 = reader
                    .db
                    .query_row("PRAGMA cache_size", [], |row| row.get(0))
                    .unwrap();
                -kib << 10
            })
            .sum();
        assert!(
            cached as u64 <= common.held() / crate::READERS_SHARE,
            "{cached}"
        );
    }

    /// An index no session uses is closed, the one in use stays, and a
    /// session opens the closed one again as it was.
    #[test]
    fn an_index_no_session_uses_is_closed() {
        let root = link_test_kit::TempDir::new("rest");
        let table = table(&root, 10);
        let kept = table.open("agent0").unwrap();
        for i in 1..10 {
            indexed(&table.open(&format!("agent{i}")).unwrap());
        }
        let open = || {
            busy_list(&table.opened)
                .iter()
                .filter(|slot| slot.lock().unwrap().is_some())
                .count()
        };
        // Not before its time.
        table.rest(Duration::from_secs(3600));
        assert_eq!(open(), 10);
        table.rest(Duration::ZERO);
        table.share();
        assert_eq!(open(), 1, "only the one a session uses");
        assert_eq!(kept.common().held(), kept.common().asked());
        let again = table.open("agent3").unwrap();
        let reader = Reader::open(again.common()).unwrap();
        let hits = reader.search("heron", crate::Filter::default(), 5).unwrap();
        assert_eq!(hits.len(), 1, "found before it's walked again");
    }

    const KEY: (&str, &str) = ("me@here", "m4i9n2x7k1ab");

    /// A place that says how many bytes it's been sent.
    fn place(root: &Path) -> (Arc<dyn Store>, &'static std::sync::atomic::AtomicU64) {
        let sent: &'static _ = Box::leak(Box::default());
        let store: &'static dyn Store =
            Box::leak(Box::new(DirStore::new(&root.join("copies")).unwrap()));
        (Arc::new(crate::cache::Counted::new(store, sent)), sent)
    }

    /// `table` with an agent bound: its index of `megabytes` of its own,
    /// kept in `copies`.
    fn bind(table: &Table, root: &Path, copies: Arc<dyn Store>, megabytes: i64) -> BoundSlot {
        std::fs::create_dir_all(root.join("home/memory")).unwrap();
        let file = root.join("bound.sqlite");
        let folder = link_agent_contract::folder::Folder::flat(&root.join("home"));
        let mut index = Index::open_with(&folder, Some(&file)).unwrap();
        index.refresh().unwrap();
        index
            .db
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                 INSERT INTO derived (document, start, body)
                 SELECT i + 1000000, 0, randomblob(1048576) FROM n",
                [megabytes],
            )
            .unwrap();
        let bound = Bound {
            index: Default::default(),
            owner: KEY.0.into(),
            service: "service".into(),
            key: link_secretive::Secret::from("made up".to_string()),
            files: None,
            storage: None,
        };
        let held = Held {
            readers: Arc::new(RwLock::new(index.common())),
            written: (Instant::now(), index.stamp().unwrap()),
            too_large: false,
            wait: Duration::ZERO,
            index,
            bound,
            team: None,
            copies: Some(copies),
            copy: None,
            file,
        };
        let slot = Arc::new(BoundAgent::start(
            held,
            mcp::Options { tokens: 1000 },
            table.pool.clone(),
        ));
        table
            .bound
            .lock()
            .unwrap()
            .insert(key(KEY.0, KEY.1, None), slot.clone());
        slot
    }

    /// A note a minute for ten minutes sends an index kept off the machine
    /// in proportion to its size: a larger one less often, never whole each
    /// minute.
    #[test]
    fn an_index_kept_off_the_machine_is_sent_at_a_pace() {
        const MIB: u64 = 1 << 20;
        let config = Config {
            write_every: WRITE_EVERY,
            ..Config::default()
        };
        for megabytes in [2, 6, 18] {
            let root = link_test_kit::TempDir::new("pace");
            let table = Table::new(Agents(Default::default()), config.clone());
            let (copies, sent) = place(&root);
            let slot = bind(&table, &root, copies, megabytes);
            for minute in 0..10 {
                let mut held = slot.writer.lock();
                std::fs::write(
                    root.join(format!("home/memory/{minute}.md")),
                    format!("note {minute}\n"),
                )
                .unwrap();
                held.index.refresh().unwrap();
                held.written.0 = held.written.0.checked_sub(WRITE_EVERY).unwrap();
                drop(held);
                // Its writer may hold it for a turn: ticked again then.
                for _ in 0..5 {
                    drop(slot.writer.lock());
                    table.tick();
                }
            }
            let sent = sent.load(Ordering::Relaxed);
            let most = megabytes as u64 * MIB * 3 / 2 + 10 * 4 * MIB;
            assert!(sent >= megabytes as u64 * MIB, "never sent");
            assert!(
                sent <= most,
                "{megabytes} MiB: {} MiB sent in ten minutes",
                sent / MIB
            );
        }
    }

    /// A bound agent's index is written back before it's closed, a flush
    /// finds it done, and one never bound is still refused.
    #[test]
    fn a_bound_index_is_written_back_before_its_closed() {
        let root = link_test_kit::TempDir::new("rest-bound");
        let table = Table::new(Agents(Default::default()), Config::default());
        let (copies, sent) = place(&root);
        let slot = bind(&table, &root, copies.clone(), 1);
        table.rest(Duration::ZERO);
        assert_eq!(sent.load(Ordering::Relaxed), 0, "a session holds it");
        drop(slot);
        link_test_kit::wait::eventually("closed", Duration::from_secs(20), || {
            table.rest(Duration::ZERO);
            table.bound.lock().unwrap().is_empty().then_some(())
        });
        assert!(crate::cache::manifest(copies.as_ref()).unwrap().is_some());
        let flush = |agent: &str| {
            table.control(Control::Flush {
                owner: KEY.0.into(),
                agent: agent.into(),
            })
        };
        flush(KEY.1).unwrap();
        assert!(flush("07t3h5e1r2cd").is_err());
    }

    /// An index past the most kept off the machine isn't gone through
    /// again until it changes.
    #[test]
    fn an_index_too_large_to_send_is_measured_once() {
        let root = link_test_kit::TempDir::new("too-large");
        let table = Table::new(Agents(Default::default()), Config::default());
        let (copies, sent) = place(&root);
        let slot = bind(&table, &root, copies, 2);
        let mut held = slot.writer.lock();
        held.index
            .spend(crate::opinions::Opinions {
                kept_off: 1 << 20,
                ..Default::default()
            })
            .unwrap();
        table.write_back(KEY.1, &mut held, false).unwrap();
        // A snapshot can't be made where a file is.
        std::fs::write(held.file.with_extension("snapshot"), "").unwrap();
        table.write_back(KEY.1, &mut held, false).unwrap();
        std::fs::write(root.join("home/memory/new.md"), "heron\n").unwrap();
        held.index.refresh().unwrap();
        assert!(table.write_back(KEY.1, &mut held, false).is_err());
        assert_eq!(sent.load(Ordering::Relaxed), 0);
    }

    /// A place whose first write waits until it's let go.
    struct Slow {
        store: Arc<dyn Store>,
        began: std::sync::mpsc::SyncSender<()>,
        let_go: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl Store for Slow {
        fn get(&self, name: &str) -> Result<Option<(Vec<u8>, files::Version)>> {
            self.store.get(name)
        }
        fn put(&self, name: &str, data: &[u8], expect: &files::Expect) -> Result<files::Version> {
            if self.began.try_send(()).is_ok() {
                // Let go by the sender's end.
                assert!(self.let_go.lock().unwrap().recv().is_err());
            }
            self.store.put(name, data, expect)
        }
        fn delete(&self, name: &str, expect: &files::Expect) -> Result<()> {
            self.store.delete(name, expect)
        }
        fn list(&self, prefix: &str) -> Result<Vec<files::Object>> {
            self.store.list(prefix)
        }
    }

    /// A session arriving while an idle index is written back is bound at
    /// once, and the index stays open for it.
    #[test]
    fn a_session_never_waits_for_an_idle_index_to_be_sent() {
        let root = link_test_kit::TempDir::new("rest-slow");
        let table = Table::new(Agents(Default::default()), Config::default());
        let (began, begins) = std::sync::mpsc::sync_channel(1);
        let (go, let_go) = std::sync::mpsc::channel::<()>();
        let slow = Slow {
            store: place(&root).0,
            began,
            let_go: Mutex::new(let_go),
        };
        drop(bind(&table, &root, Arc::new(slow), 1));
        let key = key(KEY.0, KEY.1, None);
        std::thread::scope(|scope| {
            let go = go;
            let resting = scope.spawn(|| {
                // Its writer may hold it for a turn.
                link_test_kit::eventually("written back", Duration::from_secs(20), || {
                    table.rest(Duration::ZERO);
                    table
                        .bound
                        .lock()
                        .unwrap()
                        .get(&key)
                        .is_none_or(|slot| slot.writer.lock().copy.is_some())
                });
            });
            begins.recv_timeout(Duration::from_secs(20)).unwrap();
            // What binding a session takes first.
            let binding = table.binding_of(&key);
            assert!(binding.try_lock().is_ok(), "a session waits for the write");
            let session = table.get(KEY.0, KEY.1, None).unwrap();
            // Every write goes on.
            drop(go);
            resting.join().unwrap();
            assert!(table.get(KEY.0, KEY.1, None).is_some(), "closed under it");
            drop(session);
        });
        link_test_kit::eventually("closed", Duration::from_secs(20), || {
            table.rest(Duration::ZERO);
            table.bound.lock().unwrap().is_empty()
        });
    }

    /// An index whose model never starts is closed as any other: what's
    /// left to embed waits for the model, not for the index.
    #[test]
    fn an_index_whose_model_never_starts_is_closed() {
        let root = link_test_kit::TempDir::new("rest-starting");
        let table = table(&root, 1);
        let served = table.open("agent0").unwrap();
        indexed(&served);
        let semantic = served.common().semantic.clone();
        semantic.set(crate::semantic::State::Starting("made/up".into()));
        assert!(
            served
                .writer()
                .busy(|index| crate::queue::waits(&index.db).unwrap()),
            "a passage waits for it"
        );
        drop(served);
        link_test_kit::eventually("closed", Duration::from_secs(5), || {
            table.rest(Duration::ZERO);
            busy_list(&table.opened)
                .iter()
                .all(|slot| slot.lock().unwrap().is_none())
        });
    }
}
