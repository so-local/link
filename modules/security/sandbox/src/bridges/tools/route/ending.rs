//! The sessions of a sandbox's tools as they end.

use super::{Session, Tools};
use crate::bridges::tools::is_still;
use std::sync::Arc;

impl Tools {
    /// Ends the sessions with no call for the settings' `tool_idle`, which
    /// a bridge that outlives the proxy would keep, and a removed tool's,
    /// whose server has its keys. Whether any are left.
    pub fn sweep(&self) -> bool {
        let idle = crate::settings::get().tool_idle;
        let Ok(mut sessions) = self.sessions.lock() else {
            return true;
        };
        sessions.retain(|(_, s)| {
            !s.ended() && !s.idle_for(idle) && is_still(&self.dir, &s.tool, self.ids.get(&s.tool))
        });
        !sessions.is_empty()
    }

    pub(super) fn end(&self, id: &str) -> bool {
        let Ok(mut sessions) = self.sessions.lock() else {
            return false;
        };
        let before = sessions.len();
        sessions.retain(|(i, _)| i != id);
        sessions.len() < before
    }

    /// Forgets `session` (its server ended), so its id is answered as gone.
    pub(super) fn end_tool_session(&self, session: &Arc<Session>) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.retain(|(_, s)| !Arc::ptr_eq(s, session));
        }
    }

    /// Ends every session of tool `name` (removed, or no longer named).
    pub(super) fn end_tool(&self, name: &str) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.retain(|(_, s)| s.tool != name);
        }
    }
}
