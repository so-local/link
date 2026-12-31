//! A listener's open connections, so the quietest ends first when every
//! slot is taken.

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use link_sandbox_route::io::{Activity, joined_until_idle};

/// The connections one listener serves that carry bytes both ways.
#[derive(Default)]
pub(crate) struct Open(Mutex<Vec<Weak<Activity>>>);

tokio::task_local! {
    /// The listener's, in each task that serves one of its connections.
    pub(crate) static OPEN: Arc<Open>;
}

/// A connection's activity, known to its listener until it's dropped.
pub(crate) fn tunnel() -> Arc<Activity> {
    let activity = Arc::new(Activity::new());
    // Served outside a listener (a test), there are no slots to run out.
    if let Ok(open) = OPEN.try_with(Arc::clone) {
        let mut all = open.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|one| one.strong_count() > 0);
        all.push(Arc::downgrade(&activity));
    }
    activity
}

/// [`joined_until_idle`], known to its listener.
pub(crate) async fn joined<A, B>(a: A, b: B, idle: Duration) -> anyhow::Result<()>
where
    A: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    B: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    joined_until_idle(a, b, idle, &tunnel()).await
}

impl Open {
    /// Ends the connection quiet longest, if one has been for `least`.
    pub(crate) fn end_quietest(&self, least: Duration) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let quietest = all
            .iter()
            .enumerate()
            .filter_map(|(at, one)| one.upgrade().map(|activity| (at, activity)))
            .max_by_key(|(_, activity)| activity.quiet_for());
        if let Some((at, activity)) = quietest
            && activity.quiet_for() >= least
        {
            activity.end();
            all.swap_remove(at);
        }
    }
}
