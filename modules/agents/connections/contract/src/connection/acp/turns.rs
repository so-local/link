//! The turns of a connection carried as it is, for an app that speaks ACP
//! itself: each message begins one, recorded before the harness has it
//! ([`link_interactions::turns`]), and its answer ends it.

use std::collections::HashMap;
use std::sync::Mutex;

use link_interactions::turns::Running;

use super::Said;

/// The method a message is sent by.
pub(super) const PROMPT: &str = "session/prompt";

/// The answer to request `id`.
pub(super) struct Answer {
    id: String,
    /// Whether it joined a turn already running, which goes on.
    steered: bool,
}

/// What a harness's `frame` answers, with a result or an error: none when
/// it asks or tells something.
pub(super) fn answer(frame: &str) -> Option<Answer> {
    #[derive(serde::Deserialize)]
    struct Read {
        id: serde_json::Value,
        method: Option<serde::de::IgnoredAny>,
        result: Option<Meant>,
    }
    #[derive(serde::Deserialize)]
    struct Meant {
        #[serde(rename = "_meta")]
        meta: Option<super::Meta>,
    }
    // No message of JSON-RPC's with an ID answers nothing.
    let read = serde_json::from_str::<Read>(frame).ok()?;
    if read.method.is_some() {
        return None;
    }
    let meta = read.result.and_then(|result| result.meta);
    Some(Answer {
        id: read.id.to_string(),
        steered: Said::of(meta.as_ref()).is_ok_and(|said| said.steered),
    })
}

/// Records that `running` is over: the log says when it can't be.
pub(super) fn over(running: Option<Running>) {
    if let Some(Err(err)) = running.map(Running::ended) {
        crate::connection::warn(&format!("recording that a turn ended: {err:#}"));
    }
}

/// An app's messages that have no answer yet, each begun as `begins` says.
pub(super) struct Carried<B> {
    begins: B,
    /// By the ID of each one's request.
    running: Mutex<HashMap<String, Running>>,
}

impl<B: Fn(&str, &Said) -> anyhow::Result<Option<Running>>> Carried<B> {
    pub(super) fn new(begins: B) -> Self {
        Self {
            begins,
            running: Mutex::default(),
        }
    }

    /// The app's `line` is about to go to the harness: when it's a message,
    /// its turn begins. One that can't be recorded isn't sent.
    pub(super) fn asks(&self, line: &str) -> anyhow::Result<()> {
        // Not JSON-RPC, or naming no conversation: for the harness to
        // refuse.
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else {
            return Ok(());
        };
        let Some(thread) = message["params"]["sessionId"]
            .as_str()
            .filter(|_| message["method"] == PROMPT)
        else {
            return Ok(());
        };
        // The app is the owner's, and may say less of itself. What says
        // nothing Link reads is nobody's.
        let said = match Said::of(message["params"]["_meta"].as_object()) {
            Ok(said) => said,
            Err(err) => {
                link_format::daemon::warn!("an app's message says nothing of whose it is: {err:#}");
                Said {
                    standing: Some(link_agent_identity::access::Standing::Stranger),
                    ..Said::default()
                }
            }
        };
        if let Some(running) = (self.begins)(thread, &said)? {
            self.running().insert(message["id"].to_string(), running);
        }
        Ok(())
    }

    /// The harness's `frame` is about to go to the app: the answer to a
    /// message ends its turn.
    pub(super) fn answered(&self, frame: &str) {
        if self.running().is_empty() {
            return;
        }
        let Some(answer) = answer(frame) else { return };
        let running = self.running().remove(&answer.id);
        if !answer.steered {
            over(running);
        }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, HashMap<String, Running>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_interactions::turns::{Start, Turn, Turns};

    const AGENT: &str = "aaaaaaaaaaaa";

    fn prompt(id: u32, thread: &str) -> String {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "method": PROMPT,
            "params": {"sessionId": thread, "prompt": []}})
        .to_string()
    }

    /// An app's message is a turn by the time the harness has it and until
    /// it's answered, with an error too. What joined one ends with that one.
    #[test]
    fn an_apps_message_is_a_turn_until_its_answer() {
        let dir = link_test_kit::TempDir::new("carried-turns");
        let turns = Turns::at(&dir);
        let key = link_secretive::Secret::from("one".to_string());
        let start = Start {
            agent: AGENT,
            key: &key,
        };
        let app = Carried::new(|thread: &str, said: &Said| {
            let turn = Turn {
                thread: thread.into(),
                standing: said
                    .standing
                    .unwrap_or(link_agent_identity::access::Standing::Owner),
                from: None,
                shared: false,
                hops: said.hops,
            };
            turns.begin(start, &turn).map(Some)
        });
        let running = |thread: &str| {
            let open = turns.running(start, thread).unwrap();
            open.iter().filter(|open| open.waited).count()
        };
        app.asks(r#"{"jsonrpc":"2.0","id":1,"method":"session/new"}"#)
            .unwrap();
        app.asks("{").unwrap();
        app.asks(&prompt(2, "editor")).unwrap();
        app.asks(&prompt(3, "cli")).unwrap();
        assert_eq!((running("editor"), running("cli")), (1, 1));
        // Neither an update, a request nor another's answer ends it.
        app.answered(r#"{"jsonrpc":"2.0","method":"session/update","params":{}}"#);
        app.answered(r#"{"jsonrpc":"2.0","id":2,"method":"fs/read_text_file","params":{}}"#);
        app.answered(r#"{"jsonrpc":"2.0","id":7,"result":{}}"#);
        assert_eq!((running("editor"), running("cli")), (1, 1));
        app.answered(r#"{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!((running("editor"), running("cli")), (0, 1));
        app.answered(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32603,"message":"no"}}"#);
        assert_eq!(running("cli"), 0);
        assert!(turns.running(start, "cli").unwrap().is_empty());

        app.asks(&prompt(4, "cli")).unwrap();
        app.asks(&prompt(5, "cli")).unwrap();
        app.answered(r#"{"jsonrpc":"2.0","id":5,"result":{"_meta":{"link":{"steered":true}}}}"#);
        assert_eq!(turns.running(start, "cli").unwrap().len(), 2);
        app.answered(r#"{"jsonrpc":"2.0","id":4,"result":{}}"#);
        assert!(turns.running(start, "cli").unwrap().is_empty());
        assert!(!turns.others(start).unwrap(), "each was the owner's");
    }
}
