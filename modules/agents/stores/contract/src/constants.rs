#[cfg(feature = "files-bridge")]
pub(crate) const CAPACITY_FILE: &str = "capacity.json";

/// The route a team's folder service answers a member's calls on, under
/// its URL, as a router names it ([`crate::files::team_route`]).
#[cfg(feature = "files-client")]
pub const TEAM_FILES_ROUTE: &str = "/v1/teams/{owner}/{team}/files";

/// What a member's token for a team's folder service grants, before the
/// team's ID: membership of the team (`team.member@team:<id>`), checked
/// against the roster at each call ([`crate::files::member_grants`]).
#[cfg(feature = "files-client")]
pub const TEAM_MEMBER_GRANT: &str = "team.member@team:";

/// How long a call to a team's folder service may take, all of it: a
/// file at its largest each way.
#[cfg(feature = "files-bridge")]
pub const TEAM_FILES_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// The fewest requests a block of a conversation's events spares the read
/// that takes it in their place: one round of them side by side.
#[cfg(feature = "files-client")]
pub(crate) const BLOCK_SPARES: usize = 32;

/// How many numbers a group of a conversation's events has: a block holds
/// events of one group.
#[cfg(feature = "files-client")]
pub(crate) const BLOCK_GROUP: u64 = 256;

/// The most bytes of events a block holds, each with its newline. One it
/// can't hold with others is in no block.
#[cfg(feature = "files-client")]
pub(crate) const BLOCK_BYTES: u64 = 1 << 20;

/// How many blocks that can't be used are looked at before those that are
/// bad are removed.
#[cfg(feature = "files-client")]
pub(crate) const BLOCKS_AT_ONCE: usize = 8;

/// How many of a conversation's events one removal takes away at once.
#[cfg(feature = "files-client")]
pub(crate) const REMOVED_AT_ONCE: usize = 320;

/// How long a removal goes on before it says what's left, well within
/// what a call may take ([`crate::store::CALL_TIMEOUT`]).
#[cfg(feature = "files-client")]
pub(crate) const REMOVED_WITHIN: std::time::Duration = std::time::Duration::from_secs(20);

/// How long a removal lets go of the store between two parts, so whoever
/// waits to write has a turn: one that waits isn't told when it's let go.
#[cfg(feature = "files-client")]
pub(crate) const REMOVED_PAUSE: std::time::Duration = std::time::Duration::from_millis(20);

/// How many of a conversation's events a read asks for at once.
#[cfg(feature = "files-client")]
pub(crate) const READ_AT_ONCE: usize = 1024;

/// How long a read of a conversation goes on while its blocks are being
/// made, before it says to read it again. It ends before a call is stopped
/// ([`crate::store::CALL_TIMEOUT`]), since what makes them would be too.
#[cfg(feature = "files-client")]
pub(crate) const READ_WITHIN: std::time::Duration = std::time::Duration::from_secs(25);

/// How long a driver goes on with what it does after its answers once its
/// requests end. Whoever ran it stops one that hasn't ended a call's time
/// later.
pub const ENDS_WITHIN: std::time::Duration = std::time::Duration::from_secs(300);

/// How often a wait for a driver at work looks again.
pub(crate) const SETTLED_EVERY: std::time::Duration = std::time::Duration::from_millis(50);
