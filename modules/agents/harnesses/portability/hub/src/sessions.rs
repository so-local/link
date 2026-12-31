//! Which of the harness's sessions is each of Link's threads, kept in a
//! file so a thread goes on where it was after a restart, and beside them
//! the deliveries the harness took, so none is run twice.

use link_harness_contract::harness::home_files;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use link_connection_contract::TransportEventId;

type Bindings = BTreeMap<String, String>;

/// The file: each thread's session, and the deliveries handed to the
/// harness, oldest first.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Kept {
    pub(crate) threads: Bindings,
    /// Those it answered, or may have acted on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) deliveries: Vec<TransportEventId>,
    /// The sessions a thread had before its own, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) gone: Vec<Gone>,
    /// The threads whose session has answered no message yet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) owed: BTreeMap<String, Owed>,
    /// Whether it ever answered anyone but the owner.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) others: bool,
}

impl Kept {
    /// Notes that `thread` had `session`, which isn't its own any more.
    fn had(&mut self, thread: String, session: String) {
        self.gone.retain(|gone| gone.session != session);
        self.gone.push(Gone { thread, session });
        let over = self.gone.len().saturating_sub(LIMITS.gone_most);
        self.gone.drain(..over);
    }
}

/// What a session that has answered no message yet is still owed: what was
/// said before it.
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Owed {
    /// Whether it replaces one that the harness lost.
    pub(crate) lost: bool,
    /// Whether the person was told so.
    pub(crate) told: bool,
}

/// A session a thread had, until its harness no longer did or another took
/// its place.
#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gone {
    pub(crate) thread: String,
    pub(crate) session: String,
}

#[derive(serde::Deserialize)]
struct Limits {
    deliveries_most: usize,
    gone_most: usize,
}

static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("sessions.toml")).expect("the hub's sessions.toml")
});

link_files::specification!(Kept, include_str!("sessions.schema.toml"));

/// The hub's sessions, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Kept>()
}

pub(crate) struct Sessions {
    file: PathBuf,
    kept: Mutex<Result<Kept, String>>,
}

impl Sessions {
    /// The map kept at `file`. Only a missing file means no saved sessions.
    /// Unreadable or invalid metadata refuses every operation until repaired.
    pub fn at(file: PathBuf) -> Self {
        let kept = (|| -> anyhow::Result<Kept> {
            let Some(bytes) = home_files::read(&file)? else {
                return Ok(Kept::default());
            };
            let kept = link_files::saved::parse_json::<Kept>(&bytes)?;
            check(&kept.threads)?;
            Ok(kept)
        })()
        .map_err(|err| {
            format!(
                "reading saved session bindings at {}: {err:#}",
                file.display()
            )
        });
        Sessions {
            file,
            kept: Mutex::new(kept),
        }
    }

    /// `thread`'s session, if it has one.
    pub fn of(&self, thread: &str) -> anyhow::Result<Option<String>> {
        self.read(|kept| kept.threads.get(thread).cloned())
    }

    /// Refuse a runtime start while saved routing cannot be read safely.
    pub fn check(&self) -> anyhow::Result<()> {
        self.read(|_| ())
    }

    /// The thread whose session is `session`, if one's is.
    pub fn thread_of(&self, session: &str) -> anyhow::Result<Option<String>> {
        self.read(|kept| {
            kept.threads
                .iter()
                .find_map(|(thread, kept)| (kept == session).then(|| thread.clone()))
        })
    }

    /// The thread that had `session` before the one it has now.
    pub fn had(&self, session: &str) -> anyhow::Result<Option<String>> {
        self.read(|kept| {
            let mut had = kept.gone.iter().filter(|gone| gone.session == session);
            had.next().map(|gone| gone.thread.clone())
        })
    }

    /// Every thread kept.
    pub fn threads(&self) -> anyhow::Result<Vec<String>> {
        self.read(|kept| kept.threads.keys().cloned().collect())
    }

    /// Commit an imported group together. Validation sees the final map,
    /// including swaps, and a failed write publishes none of the changes.
    pub fn keep_all(&self, incoming: Bindings) -> anyhow::Result<()> {
        self.change(|kept| {
            kept.owed.retain(|thread, _| !incoming.contains_key(thread));
            for (thread, session) in incoming {
                if let Some(before) = kept.threads.insert(thread.clone(), session.clone())
                    && before != session
                {
                    kept.had(thread, before);
                }
            }
            check(&kept.threads)
        })
    }

    /// Keeps `session` as `thread`'s, written before it returns, and notes
    /// the one it had, if that's `gone`. It's under the lock, so two threads
    /// kept at once don't share the file written aside.
    pub fn begin(&self, thread: &str, session: &str, gone: Option<&str>) -> anyhow::Result<()> {
        self.change(|kept| {
            let owed = owed_after(kept, thread, gone.is_some());
            kept.owed.insert(thread.into(), owed);
            kept.threads.insert(thread.into(), session.into());
            if let Some(gone) = gone {
                kept.had(thread.into(), gone.into());
            }
            check(&kept.threads)
        })
    }

    /// What `thread`'s session is owed, if it has answered nothing yet; of
    /// the one that takes its place, when it's `gone` or there's none.
    pub fn owed(&self, thread: &str, gone: bool) -> anyhow::Result<Option<Owed>> {
        self.read(|kept| match gone || !kept.threads.contains_key(thread) {
            true => Some(owed_after(kept, thread, gone)),
            false => kept.owed.get(thread).copied(),
        })
    }

    /// The person was told that `thread`'s session replaces a lost one.
    pub fn told(&self, thread: &str) -> anyhow::Result<()> {
        self.change(|kept| {
            if let Some(owed) = kept.owed.get_mut(thread) {
                owed.told = true;
            }
            Ok(())
        })
    }

    /// `thread`'s session answered a message, so it has what was said before.
    pub fn supplied(&self, thread: &str) -> anyhow::Result<()> {
        self.change(|kept| {
            kept.owed.remove(thread);
            Ok(())
        })
    }

    /// Whether it ever answered anyone but the owner, whose work may still
    /// run.
    pub fn others(&self) -> anyhow::Result<bool> {
        self.read(|kept| kept.others)
    }

    /// It's about to answer someone who isn't the owner.
    pub fn answers_others(&self) -> anyhow::Result<()> {
        if self.others()? {
            return Ok(());
        }
        self.change(|kept| {
            kept.others = true;
            Ok(())
        })
    }

    /// Whether the harness took `delivery` before, and answered it or may
    /// have acted on it.
    pub fn took(&self, delivery: &TransportEventId) -> anyhow::Result<bool> {
        self.read(|kept| kept.deliveries.contains(delivery))
    }

    /// Notes `delivery`, before the harness is handed it: one cut off
    /// from here on may have been acted on.
    pub fn handing(&self, delivery: &TransportEventId) -> anyhow::Result<()> {
        self.change(|kept| {
            kept.deliveries.push(delivery.clone());
            let over = kept.deliveries.len().saturating_sub(LIMITS.deliveries_most);
            kept.deliveries.drain(..over);
            Ok(())
        })
    }

    /// The harness failed `delivery` before it did anything: it may be
    /// handed it again.
    pub fn untaken(&self, delivery: &TransportEventId) -> anyhow::Result<()> {
        self.change(|kept| {
            kept.deliveries.retain(|taken| taken != delivery);
            Ok(())
        })
    }

    /// Changes what's kept, on disk before it returns: a change refused,
    /// or not written, changes nothing.
    fn change(&self, change: impl FnOnce(&mut Kept) -> anyhow::Result<()>) -> anyhow::Result<()> {
        let mut state = self.lock();
        let kept = state.as_mut().map_err(|err| anyhow::anyhow!("{err}"))?;
        let mut next = kept.clone();
        change(&mut next)?;
        let bytes = link_files::saved::print_json(&next)?;
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let aside = self.file.with_extension("new");
        link_files::write_private(&aside, &bytes)?;
        std::fs::rename(&aside, &self.file)?;
        *kept = next;
        Ok(())
    }

    /// Forgets `thread`'s session, written before it returns: its next
    /// message starts a new one.
    pub fn forget(&self, thread: &str) -> anyhow::Result<()> {
        self.change(|kept| {
            kept.threads.remove(thread);
            kept.owed.remove(thread);
            kept.gone.retain(|gone| gone.thread != thread);
            Ok(())
        })
    }

    fn read<T>(&self, read: impl FnOnce(&Kept) -> T) -> anyhow::Result<T> {
        let state = self.lock();
        state
            .as_ref()
            .map(read)
            .map_err(|err| anyhow::anyhow!("{err}"))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Result<Kept, String>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What a new session of `thread` is owed: one that takes the place of a
/// session never used replaces what that one did.
fn owed_after(kept: &Kept, thread: &str, gone: bool) -> Owed {
    let lost = Owed {
        lost: gone,
        told: false,
    };
    kept.owed.get(thread).copied().unwrap_or(lost)
}

fn check(kept: &Bindings) -> anyhow::Result<()> {
    let mut native = std::collections::BTreeSet::new();
    for (thread, session) in kept {
        crate::serving::thread_of(&agent_client_protocol::schema::v1::SessionId::new(
            thread.clone(),
        ))?;
        anyhow::ensure!(!session.is_empty(), "empty saved native session");
        anyhow::ensure!(
            native.insert(session),
            "native session is bound to several threads"
        );
    }
    Ok(())
}
