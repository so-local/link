//! How far whoever a turn answers is let in.

/// The hops of a call from no conversation the agent is answering: nothing
/// says how many messages led to it, so it's past every limit on them.
pub const NO_TURN_HOPS: u32 = u32::MAX;

/// What a tool that needs the conversation adds as it refuses a call that
/// names none: some harnesses never say that a subagent of theirs calls.
pub const NO_TURN_NEXT: &str = "a subagent of the harness's own may not be able to make this \
     call, and the agent answering the chat can: have it call the tool itself";

/// How far a message's sender is let in. On the wire, `owner`, `member` or
/// `stranger`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// The owner, or the agent on their behalf: its own schedule, subagent
    /// or background command, at most as whoever set it off stood. All the
    /// agent can.
    Owner,
    /// Let in by its owner: someone in a chat it's shared with, or a
    /// teammate, whom the teams' files let in. All the agent can, never as
    /// its owner: the agent is the cordon.
    Member,
    /// Anyone else (a webhook, or a sender Link doesn't know): only the
    /// tools its specification gives strangers (`[tools] strangers`, none by
    /// default), its conversation narrowed to them.
    Stranger,
}

impl Standing {
    /// The lesser of this standing and `cap`: a schedule or subagent
    /// fires as no more than the conversation that made it stood.
    #[must_use]
    pub fn at_most(self, cap: Self) -> Self {
        let rank = |standing: Self| match standing {
            Self::Stranger => 0,
            Self::Member => 1,
            Self::Owner => 2,
        };
        match rank(cap) < rank(self) {
            true => cap,
            false => self,
        }
    }
}
