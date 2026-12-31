//! The keys of a tool call's `_meta` that Link itself sets or reads: a
//! harness writes them, and the sandbox's tool bridge goes by them.

/// Who the call is for: the conversation it's in (its thread's name,
/// `telegram:42`), and how far the message its turn answers is let in.
pub const THREAD_META: &str = "link.local/thread";
pub const STANDING_META: &str = "link.local/standing";
/// The conversation a call says it's in, where nobody waits for that one's
/// answer any more, so it's told to no tool as its own. Only the bridge
/// writes it, for its owner's stops there to hold the call still.
pub const LEFT_META: &str = "link.local/left";
/// The number the turn's work was made under, which says whether its
/// owner stopped it since.
pub const NUMBER_META: &str = "link.local/number";
/// The call's own name, which no other call ever has.
pub const CALL_META: &str = "link.local/call";
/// Whether a message of the owner's own is among those the call's turn
/// answers.
pub const OWNERS_META: &str = "link.local/owners";
/// In the answer to a call that wasn't made since its conversation is
/// stopped, paused, archived or being deleted: what holds there now.
pub const STOPS_META: &str = "link.local/stops";
/// On a tool in a listing: Link's own word that it only reads on this
/// machine, so calling it again is calling it once.
pub const READS_META: &str = "link.local/reads";
