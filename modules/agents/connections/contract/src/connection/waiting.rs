//! What waits on a connection, kept in its folder ([`Bridge::state`])
//! until its answer is sent, so a restart goes on with it. Each message is
//! written down before its chat service is told it was taken, and marked as
//! begun before the harness gets it: one begun is never handed on again,
//! as the harness may have done some of it. Its answer is written down
//! before it's sent.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use link_files::nofollow::Dir;
use link_interactions::stops::Number;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Bridge, sends::put_aside, warn};
use crate::constants::TAKEN_KEPT;

/// The file, readable by the user alone and never by the harness.
const WAITING: &str = "waiting.json";

/// What the file holds, naming its schema.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    /// The IDs of the messages last taken, oldest first: one its service
    /// hands over again is let go.
    taken: Vec<String>,
    /// What isn't answered yet, in the order it came.
    messages: Vec<Message>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    id: String,
    /// The number it was made under, which a stop holds it back by: none,
    /// it couldn't be read, and any stop holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    number: Option<Number>,
    /// When it was taken, in seconds since 1970.
    at: u64,
    /// How many times a bridge started again began on it.
    #[serde(default, skip_serializing_if = "is_zero")]
    tries: u32,
    /// Set once the harness may have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    begun: Option<Begun>,
    /// Its answer, once known, until it's sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answer: Option<String>,
    /// How long what's to be said of it couldn't be sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unsent: Option<Failing>,
    /// How many of its answer's parts, from the first, are sent.
    #[serde(default, skip_serializing_if = "is_zero")]
    parts_sent: u32,
    /// The message as its chat service gave it, read again as a new one
    /// is, by who may talk to the agent then.
    event: Value,
}

/// For how long words couldn't be sent: the hours in which they were tried,
/// so that what's off a while loses none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failing {
    hours: u32,
    /// The last of them, in hours since 1970.
    last: u64,
}

impl Failing {
    /// Tried in vain once more, `now` in seconds since 1970.
    pub fn again(self, now: u64) -> Self {
        let hour = now / (60 * 60);
        match hour == self.last {
            true => self,
            false => Self {
                hours: self.hours.saturating_add(1),
                last: hour,
            },
        }
    }

    /// Whether they're let go of ([`crate::constants::UNSENT_HOURS`]).
    pub fn is_over(self) -> bool {
        self.hours > crate::constants::UNSENT_HOURS
    }
}

/// Who has the answer of a message that was begun, if its bridge is gone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Begun {
    /// The harness, which said it took the message and sends the answer
    /// later ([`Bridge::recover`]).
    HarnessKeeps,
    /// Nobody: its sender is to be told.
    NobodyKeeps,
}

impl Saved {
    fn knows(&self, id: &str) -> bool {
        self.taken.iter().any(|taken| taken == id)
            || self.messages.iter().any(|message| message.id == id)
    }
}

link_files::specification!(Saved, include_str!("waiting.schema.toml"));

/// A connection's messages kept, and those taken lately.
pub(super) struct Store {
    /// The connection's folder: none, and nothing is kept.
    state: Option<PathBuf>,
    saved: Mutex<Saved>,
    /// The file as this bridge last wrote it: none before it did, when
    /// there was none.
    written: Mutex<Option<Written>>,
    /// What an earlier bridge left, until it's read back.
    left: Mutex<Vec<Message>>,
}

/// A message [`Store::left`] gives back.
pub(super) struct Left {
    pub event: Value,
    pub number: Option<Number>,
    pub begun: Option<Begun>,
    pub tries: u32,
    pub answer: Option<String>,
    pub place: Place,
}

/// One writing of the file: its inode, and when that was put in place.
type Written = (u64, i64, i64);

/// Where one message is kept.
#[derive(Clone)]
pub(super) struct Place {
    store: Arc<Store>,
    id: String,
    at: u64,
    /// Whether an earlier bridge left it.
    left: bool,
}

impl Store {
    /// What `bridge`'s folder keeps. A file that can't be read is said in
    /// the log, and the bridge goes on: a damaged one is put aside, and
    /// with one a newer release wrote nothing is kept.
    pub fn of(bridge: &Bridge) -> Arc<Self> {
        let mut state = bridge
            .state
            .is_absolute()
            .then(|| bridge.state.to_path_buf());
        // Its own already, so what's read back stays so where the disk is
        // too full to write it again.
        // Its folder locked, so an earlier bridge's last writing is read.
        let folder = state.as_deref().and_then(|state| Dir::open(state).ok());
        let _writing = folder.as_ref().map(|dir| dir.lock(libc::LOCK_EX));
        let written = (state.as_deref()).and_then(|state| written_at(&state.join(WAITING)).ok());
        let saved = match state.as_deref().map(read) {
            None => Saved::default(),
            Some(Ok(saved)) => saved,
            Some(Err(err)) => {
                warn(&format!("{err:#}"));
                state = None;
                Saved::default()
            }
        };
        let store = Self {
            state,
            left: Mutex::new(saved.messages.clone()),
            written: Mutex::new(written),
            saved: Mutex::default(),
        };
        // The file is this bridge's from here on, whichever had it.
        if let (Some(state), Some(folder)) = (&store.state, &folder)
            && let Err(err) = store.put(state, folder, &saved)
        {
            warn(&format!("keeping what waits: {err:#}"));
        }
        *store.saved() = saved;
        Arc::new(store)
    }

    fn saved(&self) -> MutexGuard<'_, Saved> {
        self.saved.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether message `id` was taken before.
    pub fn knows(&self, id: &str) -> bool {
        self.saved().knows(id)
    }

    /// Takes message `id`, `event` as its service gave it, made under
    /// `number`: none when it was taken before. Its place is none where it
    /// couldn't be kept.
    pub fn take(
        self: &Arc<Self>,
        id: &str,
        event: &Value,
        number: Option<Number>,
    ) -> Option<Option<Place>> {
        let mut saved = self.saved();
        if saved.knows(id) {
            return None;
        }
        let at = now();
        saved.taken.push(id.to_string());
        let extra = saved.taken.len().saturating_sub(TAKEN_KEPT);
        saved.taken.drain(..extra);
        if self.state.is_none() {
            return Some(None);
        }
        saved.messages.push(Message {
            id: id.to_string(),
            number,
            at,
            tries: 0,
            begun: None,
            answer: None,
            unsent: None,
            parts_sent: 0,
            event: event.clone(),
        });
        if let Err(err) = self.write(&saved) {
            warn(&format!("keeping a message until it's answered: {err:#}"));
            saved.messages.pop();
            return Some(None);
        }
        Some(Some(self.place(id, at, false)))
    }

    /// What an earlier bridge left, once, in the order it came.
    pub fn left(self: &Arc<Self>) -> Vec<Left> {
        let mut left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *left)
            .into_iter()
            .map(|message| Left {
                place: self.place(&message.id, message.at, true),
                event: message.event,
                number: message.number,
                begun: message.begun,
                tries: message.tries,
                answer: message.answer,
            })
            .collect()
    }

    fn place(self: &Arc<Self>, id: &str, at: u64, left: bool) -> Place {
        Place {
            store: self.clone(),
            id: id.to_string(),
            at,
            left,
        }
    }

    /// Whether the file is as this bridge last wrote it: not once its
    /// connection was disconnected or made anew, or another bridge went
    /// on with it.
    fn owns(&self) -> bool {
        let Some(state) = &self.state else {
            return false;
        };
        let written = *self.written.lock().unwrap_or_else(|e| e.into_inner());
        written.is_some() && written_at(&state.join(WAITING)).ok() == written
    }

    /// Writes `saved` where the file is still this bridge's, or where
    /// there's none and it never wrote one, as on a disk that was full. The
    /// folder is never made: one that's gone was the connection's before
    /// it was disconnected.
    fn write(&self, saved: &Saved) -> anyhow::Result<()> {
        let Some(state) = &self.state else {
            return Ok(());
        };
        let folder = Dir::open(state).with_context(|| format!("opening {}", state.display()))?;
        // Looked at and written as one, or two bridges could each find the
        // file theirs.
        let _writing = folder
            .lock(libc::LOCK_EX)
            .with_context(|| format!("locking {}", state.display()))?;
        let first = (self.written.lock().unwrap_or_else(|e| e.into_inner())).is_none()
            && !state.join(WAITING).try_exists()?;
        anyhow::ensure!(
            first || self.owns(),
            "{WAITING} isn't this bridge's now: its connection was made anew or disconnected, \
             or another bridge goes on with it"
        );
        self.put(state, &folder, saved)
    }

    /// Writes `saved` in `folder`, at `state` and locked.
    fn put(&self, state: &Path, folder: &Dir, saved: &Saved) -> anyhow::Result<()> {
        let path = state.join(WAITING);
        let bytes = link_files::saved::print_json(saved)?;
        let written = folder
            .write_whole(WAITING.as_ref(), &bytes, 0o600)
            .and_then(|()| written_at(&path))
            .with_context(|| format!("writing {}", path.display()))?;
        *self.written.lock().unwrap_or_else(|e| e.into_inner()) = Some(written);
        Ok(())
    }
}

impl Place {
    /// Changes what's kept of it by `change`, unless that changes nothing
    /// or it's let go. An error, and it's kept as it was.
    fn change(&self, change: impl FnOnce(&mut Message)) -> anyhow::Result<()> {
        let mut saved = self.store.saved();
        let Some(at) = saved.messages.iter().position(|m| m.id == self.id) else {
            return Ok(());
        };
        let before = saved.messages[at].clone();
        change(&mut saved.messages[at]);
        if saved.messages[at] == before {
            return Ok(());
        }
        self.store
            .write(&saved)
            .inspect_err(|_| saved.messages[at] = before)
    }

    /// Marks it as handed on, which the harness hasn't said it took: an
    /// error, and the harness must not get it.
    pub fn begin(&self) -> anyhow::Result<()> {
        self.change(|message| message.begun = Some(Begun::NobodyKeeps))
    }

    /// Marks it as not begun, as its harness said: whichever bridge is next
    /// hands it on.
    pub fn back(&self) {
        let back = self.change(|message| {
            message.begun = None;
            message.tries = 0;
        });
        if let Err(err) = back {
            warn(&format!("keeping a message that waits: {err:#}"));
        }
    }

    /// Marks its answer as the harness's to keep: it said it took it.
    pub fn harness_keeps(&self) -> anyhow::Result<()> {
        self.change(|message| message.begun = Some(Begun::HarnessKeeps))
    }

    /// Keeps `answer`, known now, until it's sent.
    pub fn answered(&self, answer: &str) -> anyhow::Result<()> {
        self.change(|message| {
            message.answer = Some(answer.to_string());
            message.unsent = None;
            message.parts_sent = 0;
        })
    }

    /// How many of its answer's parts, from the first, are sent.
    pub fn parts_sent(&self) -> usize {
        let saved = self.store.saved();
        let message = saved.messages.iter().find(|m| m.id == self.id);
        message.map_or(0, |message| message.parts_sent as usize)
    }

    /// Its answer's first `parts` are sent: this bridge goes on from there
    /// even where that can't be written.
    pub fn sent(&self, parts: usize) -> anyhow::Result<()> {
        let mut saved = self.store.saved();
        let Some(message) = saved.messages.iter_mut().find(|m| m.id == self.id) else {
            return Ok(());
        };
        message.parts_sent = u32::try_from(parts)?;
        self.store.write(&saved)
    }

    /// Counts that what's to be said of it couldn't be sent: whether it's
    /// tried again.
    pub fn unsent(&self) -> bool {
        let mut over = false;
        let counted = self.change(|message| {
            let failing = message.unsent.unwrap_or_default().again(now());
            message.unsent = Some(failing);
            over = failing.is_over();
        });
        if let Err(err) = counted {
            warn(&format!(
                "counting how long an answer can't be sent: {err:#}"
            ));
        }
        !over
    }

    /// Counts a turn on one an earlier bridge left.
    pub fn trying(&self) -> anyhow::Result<()> {
        match self.left {
            true => self.change(|message| message.tries += 1),
            false => Ok(()),
        }
    }

    /// Takes back what [`Place::trying`] counted: this bridge stops as it
    /// should.
    pub fn rest(&self) -> anyhow::Result<()> {
        self.change(|message| message.tries = 0)
    }

    /// How long ago it was taken, in seconds.
    pub fn age(&self) -> u64 {
        now().saturating_sub(self.at)
    }

    /// When it was taken.
    pub fn taken_at(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.at)
    }

    /// Lets it go: it's answered, or won't be.
    pub fn over(&self) {
        let mut saved = self.store.saved();
        let kept = saved.messages.len();
        saved.messages.retain(|message| message.id != self.id);
        if saved.messages.len() < kept
            && self.store.owns()
            && let Err(err) = self.store.write(&saved)
        {
            warn(&format!("letting go of a message that's over: {err:#}"));
        }
    }

    /// Whether it's still kept for the next bridge.
    pub fn keeps(&self) -> bool {
        self.store.owns()
    }
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

fn now() -> u64 {
    // A clock before 1970 reads as 1970.
    (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |since| since.as_secs())
}

fn written_at(path: &Path) -> std::io::Result<Written> {
    use std::os::unix::fs::MetadataExt;
    let file = std::fs::symlink_metadata(path)?;
    Ok((file.ino(), file.ctime(), file.ctime_nsec()))
}

fn read(state: &Path) -> anyhow::Result<Saved> {
    let path = state.join(WAITING);
    let reading = || format!("reading the messages waiting in {}", path.display());
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::default()),
        Err(err) => return Err(err).with_context(reading),
    };
    match link_files::saved::parse_json::<Saved>(&bytes) {
        Ok(saved) => Ok(saved),
        Err(err) if link_files::schema::is_newer(&err) => {
            Err(err.context("no message is kept for a restart")).with_context(reading)
        }
        Err(err) => {
            let aside = put_aside(&path)?;
            warn(&format!(
                "{:#}: kept it as {}, and what waited there isn't answered",
                err.context(reading()),
                aside.display()
            ));
            Ok(Saved::default())
        }
    }
}

/// How many answers are kept in the folder `state` that its connection
/// couldn't send yet.
pub fn unsent(state: &Path) -> anyhow::Result<usize> {
    let kept = read(state)?.messages;
    Ok(kept.iter().filter(|kept| kept.answer.is_some()).count())
}

/// Forgets what waits in the folder `state`, and what was put aside of it:
/// its bot is another now.
pub fn forget_waiting(state: &Path) -> std::io::Result<()> {
    let names = match std::fs::read_dir(state) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in names {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if name == WAITING || (name.starts_with("waiting.damaged-") && name.ends_with(".json")) {
            std::fs::remove_file(state.join(&*name))?;
        }
    }
    Ok(())
}
