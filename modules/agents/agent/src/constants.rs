//! Values the agent module reads by one name each, where TOML can't hold
//! them beside the code that reads them.

/// How many of a harness step's last lines on its stderr its failure says.
pub const SAID_LINES: usize = 5;

/// How much of a harness step's stderr is kept, from its end, to find
/// those lines.
pub const SAID_BYTES: usize = 8192;

/// The longest `lnk agent stop` waits, once it stopped the last agent
/// bound here, for the bridges and shared tools every agent shared to
/// end: each looks every few seconds whether anyone is left.
pub const HELPERS_END: std::time::Duration = std::time::Duration::from_secs(15);

/// How many hex characters of its target's digest name a harness install's
/// staging folder: short, as an installer writes its programs' paths into
/// their first lines, which have a limit of their own.
pub const STAGING_NAME: usize = 16;

/// The file in an agent's logs folder that keeps what its owner typed at
/// `lnk agent chat`'s prompt, for the arrow keys to recall.
pub const CHAT_HISTORY: &str = "chat.history";

/// Link MCP's one call, as its `actions.toml` names it: what an agent
/// with Link MCP is granted.
pub const MCP_CALL: &str = "lnk";
