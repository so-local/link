//! Agent state's three methods, extension methods of ACP until ACP
//! takes them: each a request a client sends an agent that advertises
//! [`crate::AgentState`], typed for the SDK's connections.

use std::collections::BTreeMap;

use crate::acp::schema::v1::SessionId;
use crate::acp::{JsonRpcRequest, JsonRpcResponse};
use crate::forms::{Kind, State};
use serde::{Deserialize, Serialize};

/// `_asp/state/describe`: what state the agent holds now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_asp/state/describe", response = Described)]
pub struct Describe {}

/// How many of each kind it holds: sessions, skills, notes, servers,
/// settings; one for instructions it has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcResponse)]
#[serde(rename_all = "camelCase")]
pub struct Described {
    pub kinds: BTreeMap<Kind, usize>,
}

/// `_asp/state/export`: the kinds asked for, in portable form, asked
/// with no turn running: all of them, or the page that `cursor` starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_asp/state/export", response = Exported)]
pub struct Export {
    pub kinds: Vec<Kind>,
    /// Where the next page starts, as the answer before said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcResponse)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    pub state: State,
    /// There's more: a page to ask for next, whose first conversation goes on
    /// from this one's last where they have the same ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// `_asp/state/import`: state taken in, answered kind by kind. More than one
/// message holds comes in several, one after another on one connection.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_asp/state/import", response = Imported)]
pub struct Import {
    pub state: State,
    /// Its last conversation goes on in the next: it's taken in, and
    /// answered, once it's whole.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

/// What an import took and what it couldn't, and each session's new
/// id by its old, so a client that keeps a session per chat follows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcResponse)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub taken: Vec<Kind>,
    #[serde(default)]
    pub not_taken: Vec<NotTaken>,
    #[serde(default)]
    pub sessions: std::collections::HashMap<SessionId, SessionId>,
}

/// A kind an import couldn't take, and why, in words for the owner.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotTaken {
    pub kind: Kind,
    pub reason: String,
}

impl NotTaken {
    /// That those of `sessions` limited to some of the agent's tools
    /// ([`crate::forms::Session::tools`]) can use them all in a harness that
    /// keeps no such limit. None when none is limited.
    pub fn tool_limits(sessions: &[crate::forms::Session]) -> Option<Self> {
        let limited = sessions.iter().filter(|session| session.tools.is_some());
        let threads: Vec<&str> = limited.map(|session| &*session.session_id.0).collect();
        let (first, more) = threads.split_first()?;
        let named = match more.len() {
            0 => format!("Conversation {first} was"),
            1 => format!("Conversations {first} and {} were", more[0]),
            more => format!("Conversation {first} and {more} others were"),
        };
        Some(Self {
            kind: Kind::Sessions,
            reason: format!(
                "{named} limited to some of the agent's tools, and this harness keeps no such \
                 limit: each can use them all here"
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::JsonRpcMessage;

    /// The RFD's own export and import, on the wire.
    #[test]
    fn the_methods_read_as_the_rfd_writes_them() {
        let export = Export {
            kinds: vec![Kind::Sessions, Kind::Memory],
            cursor: None,
        };
        assert_eq!(export.method(), "_asp/state/export");
        assert_eq!(Describe {}.method(), "_asp/state/describe");
        assert_eq!(Import::default().method(), "_asp/state/import");
        let params = serde_json::to_value(&export).unwrap();
        assert_eq!(params, serde_json::json!({"kinds": ["sessions", "memory"]}));

        let rfd = serde_json::json!({
            "taken": ["sessions", "instructions"],
            "notTaken": [{"kind": "memory", "reason": "this agent keeps no memory"}],
            "sessions": {"sess_789xyz": "sess_a1b2c3"}
        });
        let imported: Imported = serde_json::from_value(rfd.clone()).unwrap();
        assert_eq!(imported.taken, [Kind::Sessions, Kind::Instructions]);
        assert_eq!(imported.not_taken[0].kind, Kind::Memory);
        assert_eq!(
            imported.sessions[&SessionId::new("sess_789xyz")],
            SessionId::new("sess_a1b2c3")
        );
        assert_eq!(serde_json::to_value(&imported).unwrap(), rfd);
    }
}
