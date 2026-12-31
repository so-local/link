//! A server's answers, each held in its caller's room until it's passed on.

use super::Session;
use crate::bridges::tools::room::{Full, Part, Taken};
use link_interactions::approval::EffectOutcome;
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// A server's answer, and the room it's held in until it's passed on.
#[derive(Debug)]
pub struct Answered {
    message: Value,
    held: Option<Taken>,
    /// Whether its server said the call failed.
    failed: bool,
}

impl std::ops::Deref for Answered {
    type Target = Value;

    fn deref(&self) -> &Value {
        &self.message
    }
}

impl Answered {
    pub(in crate::bridges::tools) fn new(message: Value, held: Option<Taken>) -> Self {
        let failed = message.get("error").is_some() || message["result"]["isError"] == true;
        Self {
            message,
            held,
            failed,
        }
    }

    /// It, by the ID `id` its client gave the call.
    pub(in crate::bridges::tools) fn of(mut self, id: Value) -> Self {
        self.message["id"] = id;
        self
    }

    /// Its message, and the room that's held in.
    pub(in crate::bridges::tools) fn into_parts(self) -> (Value, Option<Taken>) {
        (self.message, self.held)
    }

    /// Hands it to whoever waits on `asker`: one who left meanwhile has
    /// no use for it, and its room is given back.
    pub(super) fn to(self, asker: oneshot::Sender<Answered>) {
        if let Err(unwanted) = asker.send(self) {
            drop(unwanted);
        }
    }
}

/// What came of a call whose answer is `result`, as it's kept.
pub(super) fn outcome(result: &anyhow::Result<Answered>) -> EffectOutcome {
    match result {
        Ok(answer) if !answer.failed => EffectOutcome::Applied {
            detail: "Source confirmed completion of the exact admitted call".into(),
        },
        // The answer is its caller's: it can hold what the tool read, and
        // a kept outcome is sent to chats.
        Ok(_) => EffectOutcome::Failed {
            reason: "The tool answered with an error, which its caller has".into(),
        },
        Err(err) => EffectOutcome::Unknown {
            reason: format!("Source outcome unavailable: {err:#}"),
        },
    }
}

impl Session {
    /// Holds its answers in `part`, from its first.
    pub(in crate::bridges::tools) fn answers_in(&self, part: &Part) {
        self.part.get_or_init(|| part.clone());
    }

    /// Answers whoever waits on `line`, an answer there's no room to hold,
    /// with why (`full`): its id is read of it, and whether its call failed.
    pub(super) fn unheld(&self, line: &[u8], full: Full) {
        #[derive(serde::Deserialize)]
        struct Named {
            id: Value,
        }
        #[derive(serde::Deserialize)]
        struct Failing {
            error: Option<serde::de::IgnoredAny>,
            result: Option<Done>,
        }
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Done {
            is_error: Option<bool>,
        }
        let Ok(Named { id }) = serde_json::from_slice(line) else {
            return;
        };
        let failed = match serde_json::from_slice(line) {
            Ok(Failing { error, result }) => {
                error.is_some() || result.is_some_and(|done| done.is_error == Some(true))
            }
            // Its result is of another shape, which says of no failure.
            Err(_) => false,
        };
        let waiting = self.pending().remove(&id.to_string());
        if let Some(tx) = waiting {
            let message = json!({"jsonrpc": "2.0", "id": id, "error": {
                "code": -32603,
                "message": format!(
                    "Link's sandbox: tool {} answered, so what it did stands, but its \
                     answer wasn't passed on: {}. Don't repeat a call that changes \
                     something, and ask for less when you read what it did",
                    self.tool, full.why()
                )
            }});
            let held = None;
            Answered {
                message,
                held,
                failed,
            }
            .to(tx);
        }
    }
}
