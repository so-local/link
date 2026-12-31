//! An answer kept for its chat.

use super::*;

/// An answer the harness finished with nobody waiting, for the chat it's
/// owed to ([`WayIn::recover_for`]).
pub struct Kept {
    pub(crate) text: String,
    /// What it's let go by: none from a harness that keeps nothing, which
    /// gives it once.
    pub(crate) id: Option<String>,
    /// It was written before it read a message that had come
    /// ([`link_connection_contract::Recovered::unread`]).
    pub(crate) unread: bool,
    pub(in crate::bridge) owed: Owed,
}
