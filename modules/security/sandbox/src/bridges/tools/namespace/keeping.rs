//! How long a namespace keeps the providers it opened.

use super::{Peer, Server};
use crate::bridges::tools::{load, session::Started};
use std::{collections::BTreeMap, sync::Arc};

impl Server {
    /// A namespace can be kept alive by pings while no provider is used.
    /// Release each idle or closed provider independently of that session.
    pub(super) async fn sweep(&self) {
        let idle = crate::settings::get().tool_idle;
        self.providers.open.write().await.retain(|name, peer| {
            !peer.session.ended()
                && !peer.session.idle_for(idle)
                && super::super::is_still(&self.namespace.dir, name, None)
        });
    }

    /// Lets go of the providers it wants whose tool was defined anew since
    /// they opened: a session starting now gets them as they are.
    pub(super) async fn renew(&self) {
        for name in self.reached() {
            let Some(held) = self.providers.open.read().await.get(&name).cloned() else {
                continue;
            };
            let same = load(&self.namespace.dir, &name)
                .is_ok_and(|tool| held.session.started == Started::of(&tool));
            let mut open = self.providers.open.write().await;
            if !same && open.get(&name).is_some_and(|now| Arc::ptr_eq(now, &held)) {
                open.remove(&name);
            }
        }
    }

    pub(super) fn touch(
        peers: &BTreeMap<String, Arc<Peer>>,
        wanted: &std::collections::BTreeSet<String>,
    ) {
        for name in wanted {
            if let Some(peer) = peers.get(name) {
                peer.session.touch();
            }
        }
    }
}
