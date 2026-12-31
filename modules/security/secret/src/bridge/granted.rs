//! What the store grants a call's caller, read at the call and asked
//! again while the call stays open; and a call made with its caller's own
//! token, open while another can be made.

use std::future::Future;
use std::time::Duration;

use link_sandbox_binding::Identity;
use link_sandbox_route::pool::WayOut;

/// Where the bridge reads what the store grants a call's caller: your
/// secrets, wherever they're kept (your files, or the keeper's for you),
/// or, for the keeper's own bridge, the store it keeps for the user whose
/// ID on this machine is `uid`.
pub(crate) enum Granted {
    Yours,
    Kept {
        uid: u32,
        store: link_secret_contract::Store,
    },
}

impl Granted {
    /// Whose a call of `who`'s through `upstream` keeps its connection as.
    pub(super) fn way_out(&self, who: &Identity, upstream: &str) -> WayOut {
        let way = WayOut::new(who, upstream);
        match self {
            Granted::Yours => way,
            Granted::Kept { uid, .. } => way.of_user(*uid),
        }
    }

    /// What it grants the service whose ID is `service`, of `which`
    /// kind, each with its value.
    pub(super) fn to(
        &self,
        service: &str,
        which: link_secret_contract::Which,
    ) -> anyhow::Result<Vec<link_secret_contract::ForService>> {
        match self {
            Granted::Yours => link_secret_contract::for_service(service, which),
            Granted::Kept { store, .. } => {
                let request = link_secret_contract::keeper::Request::ForService {
                    id: service.to_string(),
                    which,
                };
                store.answer(request, "")?.for_service()
            }
        }
    }
}

impl Granted {
    /// What the store lists, no value read.
    fn listed(&self) -> anyhow::Result<Vec<link_secret_contract::Listed>> {
        match self {
            Granted::Yours => link_secret_contract::list(),
            Granted::Kept { store, .. } => {
                let list = link_secret_contract::keeper::Request::List;
                store.answer(list, "")?.listed()
            }
        }
    }

    /// The store's file as it is now, for one whose every read may ask the
    /// machine's TPM to open it: the same until it's written again. None
    /// when it can't say, and for your own, which is read each time.
    fn stamp(&self) -> Option<(u64, u64, i64, i64)> {
        use std::os::unix::fs::MetadataExt;
        let Granted::Kept { store, .. } = self else {
            return None;
        };
        // A file that isn't there, or can't be looked at: the read says so.
        let meta = std::fs::symlink_metadata(store.file()).ok()?;
        Some((meta.dev(), meta.ino(), meta.mtime(), meta.mtime_nsec()))
    }
}

/// `call`, the open call of the service whose ID is `service` using the
/// secret `which` names, for as long as `granted` grants it, asked `every`
/// so often off the runtime's threads. A long poll or a socket holds its
/// secret's connection for hours, so a secret taken away ends it here.
pub(super) async fn while_granted<F>(
    granted: std::sync::Arc<Granted>,
    service: String,
    which: link_secret_contract::Which,
    every: Duration,
    call: F,
) -> anyhow::Result<()>
where
    F: Future<Output = anyhow::Result<()>>,
{
    tokio::select! {
        ended = call => ended,
        why = ungranted(granted, service, which, every) => Err(why),
    }
}

/// Returns, saying why, once `granted` no longer grants the service whose
/// ID is `service` the secret `which` names, or can't be read.
#[expect(
    clippy::disallowed_methods,
    reason = "the bridge's own period of looking"
)]
async fn ungranted(
    granted: std::sync::Arc<Granted>,
    service: String,
    which: link_secret_contract::Which,
    every: Duration,
) -> anyhow::Error {
    let mut read = None;
    loop {
        tokio::time::sleep(every).await;
        // Taken before the list is, so a change between them is read next.
        let stamp = granted.stamp();
        if stamp.is_some() && stamp == read {
            continue;
        }
        let (granted, service, which) = (granted.clone(), service.clone(), which.clone());
        let asked =
            tokio::task::spawn_blocking(move || which.granted(&granted.listed()?, &service)).await;
        match asked.map_err(anyhow::Error::from).and_then(|asked| asked) {
            Ok(true) => read = stamp,
            Ok(false) => {
                return anyhow::anyhow!("its secret isn't granted to this proxy's caller any more");
            }
            Err(err) => return err.context("reading whether its secret is still granted"),
        }
    }
}

/// `call`, an open call made with a token of its caller's own that ends at
/// `ends`, for as long as another can be made once it has: `again` makes
/// it, off the runtime's threads, and gives its end. A grant taken back at
/// the issuer makes none, so it ends the call here, as it refuses the next.
/// One that doesn't say when it ends (None) leaves the call open.
pub(super) async fn while_made<F>(
    ends: Option<u64>,
    every: Duration,
    again: impl Fn() -> anyhow::Result<Option<u64>> + Clone + Send + 'static,
    call: F,
) -> anyhow::Result<()>
where
    F: Future<Output = anyhow::Result<()>>,
{
    let Some(ends) = ends else {
        return call.await;
    };
    tokio::select! {
        ended = call => ended,
        why = unmade(ends, every, again) => Err(why),
    }
}

/// Returns, saying why, once a token that ends at `ends` has, and `again`
/// makes no other. Looks at the clock `every` so often, rather than sleep
/// to the end, since a sleep doesn't count the time a machine is suspended.
#[expect(
    clippy::disallowed_methods,
    reason = "the bridge's own period of looking"
)]
async fn unmade(
    mut ends: u64,
    every: Duration,
    again: impl Fn() -> anyhow::Result<Option<u64>> + Clone + Send + 'static,
) -> anyhow::Error {
    loop {
        tokio::time::sleep(every).await;
        if crate::tokens::now() < ends {
            continue;
        }
        let made = tokio::task::spawn_blocking(again.clone()).await;
        match made.map_err(anyhow::Error::from).and_then(|made| made) {
            Ok(Some(next)) => ends = next,
            // It never ends, as far as it says.
            Ok(None) => return std::future::pending().await,
            Err(err) => return err.context("its caller's token ended, and no other was made"),
        }
    }
}
