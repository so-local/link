//! The protocol's values: read here, used by their one name.

/// The most of an agent's state one message holds, in bytes of JSON: an
/// export or an import of more goes in several. One update that's longer
/// goes in a message alone.
pub const PART_MOST: usize = 8 << 20;
