//! Whether a harness still lives while a message of its waits for an
//! answer ([`Life`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agent_client_protocol::{self as sdk, ConnectionTo};

use super::Named;

/// Whether the harness of a message still lives, for as long as someone
/// waits for its answer, however long the turn says nothing: a build, a
/// subagent or a question nobody has answered may take hours. One that's
/// quiet is sent a WebSocket ping, which any harness's socket answers by
/// itself for as long as its program runs.
#[derive(Default)]
pub(super) struct Life {
    /// Whether anything came since the last look.
    heard: AtomicBool,
    /// Whether what came is still being taken.
    taking: AtomicBool,
}

/// What a harness said, until it's taken.
pub(super) struct Hearing(Arc<Life>);

impl Drop for Hearing {
    fn drop(&mut self) {
        self.0.heard.store(true, Ordering::Release);
        self.0.taking.store(false, Ordering::Release);
    }
}

impl Life {
    pub(super) fn heard(self: &Arc<Self>) -> Hearing {
        self.taking.store(true, Ordering::Release);
        Hearing(self.clone())
    }

    /// Ends once the harness is stuck, with why: [`crate::constants::PINGS_MOST`] pings in a
    /// row, [`crate::constants::PING_EVERY`] apart, had no answer. They're counted, never
    /// timed, so a machine that slept gives up on nothing as it wakes.
    #[expect(
        clippy::disallowed_methods,
        reason = "a quiet harness is looked at every so often, only while its answer is waited for"
    )]
    pub(super) async fn gone(&self, cx: &ConnectionTo<sdk::Agent>) -> sdk::Error {
        let mut unanswered = 0;
        loop {
            tokio::time::sleep(crate::constants::PING_EVERY).await;
            if self.heard.swap(false, Ordering::AcqRel) || self.taking.load(Ordering::Acquire) {
                unanswered = 0;
                continue;
            }
            if unanswered == crate::constants::PINGS_MOST {
                return sdk::Error::internal_error().data("it stopped answering");
            }
            unanswered += 1;
            if let Err(err) = cx.send_notification(Ping {}) {
                return err;
            }
        }
    }
}

/// A ping, handed to the connection's sending half as a line like any
/// other, which sends it as WebSocket's own ([`super::streaming`]): it never
/// reaches the harness's ACP.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, sdk::JsonRpcNotification)]
#[notification(method = "_link/ping")]
pub(super) struct Ping {}

impl Ping {
    pub(super) fn is(line: &str) -> bool {
        // A ping's line is short: a prompt's images aren't read for it.
        line.len() < 128
            && serde_json::from_str::<Named>(line)
                .is_ok_and(|named| named.method.as_deref() == Some("_link/ping"))
    }
}
