//! What a call reads through ([`Reader`]): a connection of its own to
//! the index's file, never the writer's, so no call waits for indexing;
//! and what an index shares with every call ([`Common`]).
//!
//! SQLite's write-ahead log lets a reader read the last committed state
//! while one writer writes: a call answers from what's indexed so far.

use super::*;
use std::sync::Mutex;

/// What memory says of document `path`, whose text it hasn't read, and
/// `why`: a search's notice, and a read's whole answer.
pub(crate) fn name_only(path: &str, why: &str) -> String {
    format!("{path} is found by its name only: {why}")
}

/// What an index shares with every call made of it, whichever
/// connection reads: its file, search by meaning, the agent's files, the
/// vectors kept between searches, and how far indexing has got.
pub struct Common {
    /// The index's file: the one given, or a temporary one.
    pub(crate) file: PathBuf,
    pub(crate) semantic: Arc<Shared>,
    /// What reads the agent's files: an indexed document's text, and a
    /// skill's file, never indexed.
    pub(crate) files: Arc<dyn tree::Files>,
    /// How far indexing has got, as the writer says it.
    pub(crate) progress: Mutex<Progress>,
    /// The most its specification lets it hold
    /// ([`crate::opinions::Opinions::memory`]).
    pub(crate) asked: std::sync::atomic::AtomicU64,
    /// What it holds now, in bytes: what it may, or its share of what a
    /// service's open indexes hold together ([`Common::hold`]).
    pub(crate) memory: std::sync::atomic::AtomicU64,
    /// How many readers of it are open: they share its readers' part.
    pub(crate) readers: std::sync::atomic::AtomicU64,
    /// The largest file indexed, in bytes ([`crate::opinions::Opinions::file`]):
    /// a call reads one this large.
    pub(crate) file_most: std::sync::atomic::AtomicU64,
    /// How long a search ranks, in milliseconds
    /// ([`crate::opinions::Opinions::deadline`]).
    pub(crate) deadline_ms: std::sync::atomic::AtomicU64,
    /// How many of the model's dimensions vectors keep
    /// ([`crate::opinions::Opinions::dimensions`]).
    pub(crate) dimensions: std::sync::atomic::AtomicU32,
    /// The bytes of small vectors searches by meaning have read, to
    /// rescore their best ([`crate::vectors`]).
    pub(crate) small_read: std::sync::atomic::AtomicU64,
    /// The passages searches by words have scored: what Tantivy read of
    /// their words' postings, past what it skipped ([`crate::index::words`]).
    pub(crate) scored: std::sync::atomic::AtomicU64,
    /// The paths that may have changed, which the writer drains.
    pub(crate) journal: Arc<crate::index::Journal>,
    /// How the walks that find what no watch does stand.
    pub(crate) walks: crate::index::Walks,
    /// Which passages hold each word: search by words.
    pub(crate) words: Arc<crate::index::words::Words>,
}

/// How far indexing has got: what a call's answer says of what isn't
/// found yet.
#[derive(Clone, Debug, Default)]
pub(crate) struct Progress {
    /// Whether the folder has been read whole once.
    pub(crate) walked: bool,
    /// Why indexing is paused, while it is: the disk short of its reserve.
    pub(crate) paused: Option<String>,
    /// What the last walk passed over.
    pub(crate) passed: Arc<crate::tree::Passed>,
}

impl Common {
    /// Something of what it indexes changed, it's not known what: its
    /// folder is walked soon. Takes nothing the writer holds.
    pub fn changed(&self) {
        self.journal.walk();
    }

    /// The folder as it is now: a walk is asked, though a watch reaches
    /// the folder (its notice of a change may come after the call), the
    /// writer woken by `wake`, and the walk waited for up to
    /// [`crate::limits::Limits::walk_wait_millis`]. Whether what it found
    /// is all indexed.
    pub(crate) fn walked_now(&self, wake: impl FnOnce()) -> bool {
        let asked = self.walks.ask(|| self.journal.walk());
        wake();
        let most = crate::limits::limits().walk_wait_millis;
        self.walks
            .wait(asked, std::time::Duration::from_millis(most))
    }

    /// `path` (from the folder served) may have changed: indexed soon.
    /// Takes nothing the writer holds.
    pub fn noted(&self, path: &str) {
        self.journal.note(path);
    }

    /// The most its specification lets it hold, in bytes.
    pub(crate) fn asked(&self) -> u64 {
        self.asked.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// What it holds now, in bytes.
    pub(crate) fn held(&self) -> u64 {
        self.memory.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// It holds `memory` bytes from now on: its writer from its next turn,
    /// each reader from its next call.
    pub(crate) fn hold(&self, memory: u64) {
        self.memory
            .store(memory, std::sync::atomic::Ordering::Relaxed);
    }

    /// Each reader's page cache: a [`READER_SHARE`] of what the index
    /// holds, or less once more read it than their part is enough for.
    fn reader_cache(&self) -> u64 {
        let readers = self.readers.load(std::sync::atomic::Ordering::Relaxed);
        (self.held() / READER_SHARE).min(self.held() / READERS_SHARE / readers.max(1))
    }

    /// The paths that may have changed.
    pub fn journal(&self) -> &Arc<crate::index::Journal> {
        &self.journal
    }

    pub(crate) fn progress(&self) -> Progress {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn set_progress(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// How many of the index `db`'s passages are embedded: counted as each is
/// written, never here. Other models' vectors are forgotten when one
/// starts, so they're all its model's.
fn embedded(db: &Connection) -> Result<Embedded> {
    let (done, total): (i64, i64) = db.query_row(
        "SELECT coalesce((SELECT value FROM meta WHERE key = 'embedded'), 0),
                coalesce((SELECT value FROM meta WHERE key = 'passages'), 0)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Embedded {
        done: done.clamp(0, total.max(0)) as usize,
        total: total.max(0) as usize,
    })
}

/// How much of the index `file` can be searched by meaning, as it's kept,
/// whether or not it's served now: nothing before it's made.
pub fn progress(file: &Path) -> Result<link_memory_tool_contract::declared::Progress> {
    let mut progress = link_memory_tool_contract::declared::Progress {
        passages: 0,
        embedded: 0,
        seconds_left: None,
    };
    if !file.exists() {
        return Ok(progress);
    }
    let db = open_file(file)?;
    db.busy_timeout(std::time::Duration::from_secs(10))?;
    db.execute_batch("PRAGMA query_only = 1;")?;
    let made: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    // Another layout's is made again at its next session.
    if made != SCHEMA {
        return Ok(progress);
    }
    let Embedded { done, total } = embedded(&db)?;
    progress.passages = total as u64;
    progress.embedded = done as u64;
    if done < total {
        progress.seconds_left = crate::queue::left(&db, total - done)?.map(|left| left.as_secs());
    }
    Ok(progress)
}

/// A call's way into an index: its own connection, read-only, and what
/// the index shares ([`Common`]).
pub struct Reader {
    pub(crate) db: Connection,
    pub(crate) common: Arc<Common>,
    /// The page cache its connection was last given, in bytes.
    cached: std::sync::atomic::AtomicU64,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.common
            .readers
            .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Reader {
    /// A reader of the index `common` describes: opening reads nothing of
    /// it, so it never waits on the writer.
    pub fn open(common: Arc<Common>) -> Result<Reader> {
        let db = open_file(&common.file)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        // A call only reads: refused any write, whatever it runs.
        db.execute_batch("PRAGMA query_only = 1;")?;
        common
            .readers
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let reader = Reader {
            db,
            common,
            cached: std::sync::atomic::AtomicU64::new(u64::MAX),
        };
        reader.fit()?;
        Ok(reader)
    }

    /// Its page cache held to its part of what the index holds now.
    pub(crate) fn fit(&self) -> Result<()> {
        let cache = self.common.reader_cache();
        if self
            .cached
            .swap(cache, std::sync::atomic::Ordering::Relaxed)
            != cache
        {
            crate::opening::cache(&self.db, cache)?;
        }
        Ok(())
    }

    /// What no watch sees, found before a call answers: where the last walk
    /// was over [`crate::limits::Limits::walk_unwatched_secs`] ago, or the
    /// folder is reached through a bridge, the writer walks now, and the
    /// call waits for it up to
    /// [`crate::limits::Limits::walk_wait_millis`]. A walk that takes
    /// longer is said in the reply.
    pub(crate) fn current(&self) {
        let limits = crate::limits::limits();
        let walks = &self.common.walks;
        if let Some(asked) = walks.ask_stale(|| self.common.journal.walk()) {
            walks.wait(
                asked,
                std::time::Duration::from_millis(limits.walk_wait_millis),
            );
        }
    }

    /// The folder as it is now, for a call asking what changed
    /// ([`Common::walked_now`]).
    pub(crate) fn walked_now(&self) -> bool {
        self.common.walked_now(|| {})
    }

    /// When the folder was first read whole, in seconds since 1970, once
    /// it was: what was removed before then isn't known.
    pub(crate) fn first_read(&self) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row(
                "SELECT value FROM meta WHERE key = 'first_read'",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Whether it reads the index `common` describes: one replaced (a
    /// bound agent's, fetched again) needs a reader of its own.
    pub fn reads(&self, common: &Arc<Common>) -> bool {
        Arc::ptr_eq(&self.common, common)
    }

    /// Whether search is by meaning too, and how far embedding and
    /// indexing have got; what memory has to say of its documents.
    pub fn status(&self) -> Result<Status> {
        let mut status = self.embedding()?;
        status.indexing = self.indexing();
        status
            .notices
            .extend(self.common.progress().passed.notices());
        if let Some(why) = self.common.journal.unwatched() {
            status.notices.push(format!(
                "what changes in memory's folder is found by a walk: {why}"
            ));
        }
        let mut unread = self
            .db
            .prepare_cached("SELECT path, why FROM unread ORDER BY path LIMIT ?1")?;
        let named = crate::tree::NAMED;
        let mut said = 0;
        for row in unread.query_map([named as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (path, why) = row?;
            status
                .notices
                .push(name_only(&crate::tree::short(&path), &why));
            said += 1;
        }
        if said == named {
            let all: i64 = self
                .db
                .query_row("SELECT count(*) FROM unread", [], |row| row.get(0))?;
            status.notices.extend(
                crate::tree::more(all.max(0) as usize, named)
                    .map(|more| format!("{more} is found by its name only, its text not read")),
            );
        }
        Ok(status)
    }

    /// What isn't indexed yet, as the writer last said: none once
    /// everything it was told of is.
    pub(crate) fn indexing(&self) -> Option<semantic::Indexing> {
        let progress = self.common.progress();
        let waiting = self.common.journal.waiting();
        let walking = !progress.walked || self.common.walks.asked();
        (walking || waiting > 0 || progress.paused.is_some()).then_some(semantic::Indexing {
            walking,
            waiting,
            paused: progress.paused.clone(),
        })
    }

    /// How many of its passages are embedded.
    fn embedded(&self) -> Result<Embedded> {
        embedded(&self.db)
    }

    fn embedding(&self) -> Result<Status> {
        let state = self.common.semantic.state();
        if let State::Off(why) = state {
            return Ok(Status {
                semantic: Some(format!("Search is by words only: {why}.")),
                ..Status::default()
            });
        }
        let embedded = self.embedded()?;
        let partial = embedded.done < embedded.total;
        let model = match state {
            State::On(embedder) => embedder.model().to_string(),
            _ => {
                return Ok(Status {
                    semantic: Some(semantic::starting(&embedded)),
                    embedded: partial.then_some(embedded),
                    ..Status::default()
                });
            }
        };
        let mut notices = Vec::new();
        if let Some(kept) = crate::vectors::Kept::held(&self.db, &self.common.file, &model)?
            && kept.cut == crate::vectors::Cut::Rotated
        {
            notices.push(format!(
                "{model} isn't known to be trained to be cut to fewer dimensions: its vectors \
                 are turned by a fixed random rotation before {} of them are kept",
                kept.dimensions
            ));
        }
        let semantic = match (self.common.semantic.failing(), partial) {
            (Some(why), _) => Some(format!("Embedding is failing: {why}.")),
            (None, true) => Some(semantic::so_far(
                &embedded,
                crate::queue::left(&self.db, embedded.total - embedded.done)?,
            )),
            (None, false) => None,
        };
        Ok(Status {
            notices,
            embedded: partial.then_some(embedded),
            semantic,
            ..Status::default()
        })
    }
}
