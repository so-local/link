//! The requests waiting on a server's answers, and whether anyone waits for
//! those.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use super::{Answered, Session};

/// The requests waiting on a server's answers.
pub(in crate::bridges::tools) struct Pending {
    calls: HashMap<String, Waiting>,
    /// When its server last stopped having one that's waited for.
    free: Instant,
}

/// A request waiting on its answer.
struct Waiting {
    answer: oneshot::Sender<Answered>,
    /// Whether its caller left: it's followed to its answer all the same.
    left: bool,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            calls: HashMap::new(),
            free: Instant::now(),
        }
    }
}

impl Pending {
    pub(in crate::bridges::tools) fn clear(&mut self) {
        self.calls.clear();
    }

    pub(in crate::bridges::tools) fn len(&self) -> usize {
        self.calls.len()
    }

    pub(in crate::bridges::tools) fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    pub(in crate::bridges::tools) fn remove(
        &mut self,
        id: &str,
    ) -> Option<oneshot::Sender<Answered>> {
        let waiting = self.calls.remove(id)?;
        self.free = Instant::now();
        Some(waiting.answer)
    }
}

/// The caller of request `id`, for as long as it waits: its place among
/// those its session waits on is given back once this is dropped, unless its
/// call is `followed` to its answer without it.
pub(in crate::bridges::tools) struct Caller {
    session: Arc<Session>,
    id: String,
    pub(in crate::bridges::tools) followed: bool,
}

impl Drop for Caller {
    fn drop(&mut self) {
        let mut pending = self.session.pending();
        if !self.followed {
            pending.remove(&self.id);
        } else if let Some(waiting) = pending.calls.get_mut(&self.id) {
            waiting.left = true;
            pending.free = Instant::now();
        }
    }
}

impl Session {
    /// Has request `id` wait for its answer: none once its server's output
    /// ended, as whoever ends that clears what waits after saying so.
    pub(in crate::bridges::tools) fn awaits(
        self: &Arc<Self>,
        id: &str,
    ) -> Option<(oneshot::Receiver<Answered>, Caller)> {
        let mut pending = self.pending();
        if self.has_ended() {
            return None;
        }
        let (answer, received) = oneshot::channel();
        let left = false;
        pending.calls.insert(id.into(), Waiting { answer, left });
        let caller = Caller {
            session: self.clone(),
            id: id.into(),
            followed: false,
        };
        Some((received, caller))
    }

    /// How long its server has had no reason to leave what it's sent since
    /// `since` unread: a call it already has, other than `own`, whose caller
    /// waits, is one.
    pub(in crate::bridges::tools) fn unread(&self, since: Instant, own: Option<&str>) -> Duration {
        let pending = self.pending();
        let mut others = pending
            .calls
            .iter()
            .filter(|(id, _)| Some(id.as_str()) != own);
        match others.any(|(_, waiting)| !waiting.left) {
            true => Duration::ZERO,
            false => since.max(pending.free).elapsed(),
        }
    }
}
