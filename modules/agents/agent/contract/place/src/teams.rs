//! A team's move on a cloud that hosts agents: `agent-team`'s request
//! and reply, and the shapes a cloud keeps a team in, generated from the contract's declarations
//! (`types.toml`).

pub use crate::declared::{
    HostedTeam, Invitation, Movement, MovingMember, TeamAction as Action, TeamActionBeginIn,
    TeamActionBeginOut, TeamActionFolder, TeamActionGet, TeamActionList, TeamFile, TeamMemberIn,
    TeamReply as Reply,
};

impl MovingMember {
    /// Whether the destination supplies this member's models.
    pub fn manages_models(&self) -> bool {
        self.managed_models == Some(true)
    }
}
