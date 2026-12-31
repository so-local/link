//! A harness message thread and its completion.
/// `link`, Link's own connection, with no account and no bot: `lnk agent
/// chat`'s, from the agent's owner alone. Its threads are its owner's
/// chats, each named by its ID, `chat:<id>`.
pub const LINK: &str = "link";

/// The owner's command line, as an answer names it: a machine with none
/// answers them where they have a chat.
pub const COMMAND_LINE: &str = "cli";

/// The kind of a chat's ID, `chat:<id>`: one conversation of the owner's
/// with the agent, its id minted when it's created and never changed.
pub const CHAT: &str = "chat";

/// `acp`, the conversations an app starts over ACP (`lnk agent acp`), its
/// owner's like a chat: a session the app names none for is `acp:<id>`.
pub const ACP: &str = "acp";

/// The kind of a message's ID, `message:<id>`: one thing said in a chat,
/// its id minted when it's said and never changed.
pub const MESSAGE: &str = "message";

/// A new ID of `kind`, `<kind>:<id>`, its id drawn as every ID's is
/// (`link_id::candidate`).
fn minted(kind: &str) -> anyhow::Result<String> {
    Ok(format!("{kind}:{}", link_id::candidate()?))
}

/// Whether `text` is an ID of `kind`, `<kind>:<id>`, its id one Link
/// minted.
fn is_of(kind: &str, text: &str) -> bool {
    text.split_once(':')
        .is_some_and(|(of, id)| of == kind && link_id::is_id(id))
}

/// A new chat's ID, `chat:<id>`.
pub fn new_chat() -> anyhow::Result<String> {
    minted(CHAT)
}

/// The ID of the chat that takes in something named elsewhere, from
/// `digest`, that name's digest in hex: the same chat each time.
pub fn chat_from(digest: &str) -> String {
    let id: String = digest
        .chars()
        .take(link_id::limits().candidate_length)
        .collect();
    format!("{CHAT}:{id}")
}

/// Whether `thread` is a chat, `chat:<id>`: one of the `link`
/// connection's threads.
pub fn is_chat(thread: &str) -> bool {
    is_of(CHAT, thread)
}

/// An error unless `thread` is a chat's ID, `chat:<id>`.
pub fn check_chat(thread: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        is_chat(thread),
        "{:?} isn't a chat's ID, {CHAT}:<id>",
        link_format::clean(thread)
    );
    Ok(())
}

/// The connection `thread` is on: [`LINK`] for a chat, else what comes
/// before its first `:` (`telegram` of `telegram:42`); none for a thread
/// that names no connection.
pub fn connection_of(thread: &str) -> Option<&str> {
    match is_chat(thread) {
        true => Some(LINK),
        false => thread.split_once(':').map(|(connection, _)| connection),
    }
}

/// A new message's ID, `message:<id>`.
pub fn new_message() -> anyhow::Result<String> {
    minted(MESSAGE)
}

/// Whether `id` is a message's ID, `message:<id>`.
pub fn is_message(id: &str) -> bool {
    is_of(MESSAGE, id)
}

/// Whether `thread` is one of its owner's own, a chat (`chat:<id>`) or an
/// app's (`acp:<id>`), never a contact's chat (`telegram:42`) or another
/// agent's conversation (`task-<id>`), whose answer goes back where it
/// came from.
pub fn is_owners_thread(thread: &str) -> bool {
    thread
        .split_once(':')
        .is_some_and(|(kind, _)| kind == CHAT || kind == ACP)
}

/// An answer as it's being written, each part the whole so far: the
/// tools its turn called, a line each (`› file read: notes/plan.md`),
/// and its text, Markdown. Kept apart, so each place that shows it lays
/// them out its own way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub calls: Vec<String>,
    pub text: String,
}

impl Progress {
    /// Whether nothing of the answer has come yet.
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty() && self.text.is_empty()
    }
}

/// What came of a message sent to the harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Its answer, whole.
    Answer(String),
    /// It joined a turn already running, whose answer, on the message
    /// that started it, answers it too ([`crate::acp::Said::steered`]).
    Steered,
    /// Its answer, whole: one that read another message of its chat too,
    /// which is shown it already as that one's
    /// ([`crate::acp::Said::along`]). For a sender its chat isn't.
    Along(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_and_a_message_are_named_by_minted_ids() {
        let chat = new_chat().unwrap();
        assert!(is_chat(&chat) && check_chat(&chat).is_ok(), "{chat}");
        assert_ne!(chat, new_chat().unwrap());
        let message = new_message().unwrap();
        assert!(is_message(&message) && !is_chat(&message), "{message}");
        for bad in [
            "chat:",
            "link:main",
            "chat:main",
            "chat:K7M2P9Q4R8S3",
            "chat:k7m2p9q4r8s",
            "telegram:42",
            "message:k7m2p9q4r8s3",
        ] {
            assert!(check_chat(bad).is_err(), "{bad}");
        }
    }
}
