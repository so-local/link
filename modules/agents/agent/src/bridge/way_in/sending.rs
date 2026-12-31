//! What the way in sends to a chat: through its connection's module, on from
//! the parts that are there already.

use super::*;

impl WayIn {
    /// Resolve a platform through its module's owner-recipient contract.
    pub(crate) fn send_connection(&self, connection: &str, text: &str) -> anyhow::Result<()> {
        self.send_connection_on(connection, text, &Sends::once())
    }

    /// [`Self::send_connection`], on from how far `sends` got. A chat that
    /// refuses it, or fails, keeps it from no other.
    fn send_connection_on(
        &self,
        connection: &str,
        text: &str,
        sends: &Sends<'_>,
    ) -> anyhow::Result<()> {
        if [crate::chat::TERMINAL, crate::chat::CONNECTION].contains(&connection) {
            return self.held.keep(crate::chat::CONNECTION, text);
        }
        let (program, request) = self
            .connections
            .get(connection)
            .within("that connection is not connected")?;
        let chats = super::super::asking::owner_chats(program, request)?;
        anyhow::ensure!(
            !chats.is_empty(),
            "that connection has no owner's direct chat"
        );
        let several = chats.len() > 1;
        let (mut went, mut refused, mut failed) = (false, None, None);
        for chat in chats {
            let thread = format!("{connection}:{chat}");
            if sends.is_over(&thread) {
                continue;
            }
            match self.send_owner_on(&thread, text, sends) {
                Ok(()) => went = true,
                Err(err) if link_connection_contract::reply_refused(&err) => refused = Some(err),
                Err(err) => {
                    failed.get_or_insert(err);
                    continue;
                }
            }
            if several {
                sends.over(&thread);
            }
        }
        if let Some(err) = failed {
            return Err(err);
        }
        match refused {
            Some(err) if !went => Err(err),
            Some(err) => {
                link_format::aside_failed("send an answer to one of the owner's chats", &err);
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Sends the file at `file` to each of the owner's chats on
    /// `connection`.
    pub(crate) fn send_file_connection(
        &self,
        connection: &str,
        file: &std::path::Path,
    ) -> anyhow::Result<()> {
        let (program, request) = self
            .connections
            .get(connection)
            .within("that connection is not connected")?;
        let chats = super::super::asking::owner_chats(program, request)?;
        anyhow::ensure!(
            !chats.is_empty(),
            "that connection has no owner's direct chat"
        );
        for chat in chats {
            self.send_file(&format!("{connection}:{chat}"), file)?;
        }
        Ok(())
    }

    /// Sends the file at `file` to the chat `thread` is.
    pub(crate) fn send_file(&self, thread: &str, file: &std::path::Path) -> anyhow::Result<()> {
        let (connection, chat) = thread
            .split_once(':')
            .within("a connection thread is required")?;
        let (program, request) = self
            .connections
            .get(connection)
            .within("the connection is not connected")?;
        let sending = link_connection_contract::SendingOn {
            bridge: request.duplicate(),
            chat: chat.to_string(),
            file: Some(file.to_path_buf()),
            ..Default::default()
        };
        carry(program, connection, &sending, thread, &Sends::once()).map(drop)
    }

    /// Explicit owner messages must name a supported destination; unlike
    /// turn completion, an unknown thread must never look delivered.
    pub(crate) fn send_owner(&self, thread: &str, text: &str) -> anyhow::Result<()> {
        self.send_owner_on(thread, text, &Sends::once())
    }

    /// [`Self::send_owner`], on from how far `sends` got.
    fn send_owner_on(&self, thread: &str, text: &str, sends: &Sends<'_>) -> anyhow::Result<()> {
        let connection = link_connection_contract::connection_of(thread)
            .within("a connection thread is required")?;
        anyhow::ensure!(
            thread.len() > connection.len() + 1,
            "a connection chat is required"
        );
        anyhow::ensure!(
            connection == crate::chat::CONNECTION || self.connections.contains_key(connection),
            "the connection is not connected"
        );
        self.deliver_on(thread, text, sends).map(drop)
    }

    /// Sends `text`, of conversation `thread`, where a person reads it, as
    /// `to` says; nowhere, for a conversation of the agent's own.
    pub(in crate::bridge) fn send_out(
        &self,
        thread: &str,
        to: &link_connection_contract::AnswerTo,
        text: &str,
        sends: &Sends<'_>,
    ) -> anyhow::Result<()> {
        use link_connection_contract::AnswerTo;
        match to {
            AnswerTo::Nowhere | AnswerTo::Thread(_) => Ok(()),
            AnswerTo::Chat => self.deliver_on(thread, text, sends).map(drop),
            AnswerTo::OwnerThread(destination) => self.send_owner_on(destination, text, sends),
            AnswerTo::Connection(connection) => self.send_connection_on(connection, text, sends),
        }
    }

    /// Sends `text` to the chat `thread` is (`telegram:42`), through its
    /// connection's module (`lnk-<connection> send`); held for the next chat on
    /// it, for a `link` thread or a webhook's; nothing for a conversation that isn't a
    /// carried connection's (a subagent's).
    pub(in crate::bridge) fn deliver(&self, thread: &str, text: &str) -> anyhow::Result<()> {
        self.deliver_on(thread, text, &Sends::once()).map(drop)
    }

    /// [`Self::deliver`], on from how far `sends` got: the IDs of the
    /// messages sent now. One the connection refuses for good is
    /// [`link_connection_contract::ReplyRefused`].
    pub(in crate::bridge) fn deliver_on(
        &self,
        thread: &str,
        text: &str,
        sends: &Sends<'_>,
    ) -> anyhow::Result<Vec<String>> {
        if crate::chat::is_chat(thread)
            || crate::chat::is_webhooks(thread)
            || thread == crate::chat::CONNECTION
        {
            self.held.keep(thread, text)?;
            return Ok(Vec::new());
        }
        let Some((connection, chat)) = thread.split_once(':') else {
            return Ok(Vec::new());
        };
        let Some((program, request)) = self.connections.get(connection) else {
            return Ok(Vec::new());
        };
        let sending = link_connection_contract::SendingOn {
            bridge: request.duplicate(),
            chat: chat.to_string(),
            text: text.to_string(),
            sent: sends.parts(thread),
            file: None,
        };
        carry(program, connection, &sending, thread, sends)
    }
}

/// Runs `lnk-<connection> send` of `sending`, noting in `sends` how far it
/// got in `thread`: the IDs of the messages sent.
fn carry(
    program: &std::path::Path,
    connection: &str,
    sending: &link_connection_contract::SendingOn,
    thread: &str,
    sends: &Sends<'_>,
) -> anyhow::Result<Vec<String>> {
    let mut child = link_secretive::process::ours(program)
        .arg("send")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .within(format!("running {} send", program.display()))?;
    let mut stdin = child.stdin.take().within("no stdin")?;
    stdin.write_all(link_connection_contract::stated(sending)?.as_bytes())?;
    drop(stdin);
    // Each part noted as it's said, so a bridge that ends meanwhile
    // leaves it behind.
    let mut receipt = None;
    for line in std::io::BufRead::lines(std::io::BufReader::new(
        child.stdout.take().within("no stdout")?,
    )) {
        let line = line?;
        match serde_json::from_str::<link_connection_contract::SentParts>(&line) {
            Ok(sent) => sends.sent(thread, sent.parts),
            // Read below, once it's known to have gone.
            Err(_) => receipt = Some(line),
        }
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        let why = link_format::clean(String::from_utf8_lossy(&output.stderr).trim());
        let why = format!("lnk-{connection} send: {why}");
        let refused = i32::from(link_connection_contract::REPLY_REFUSED);
        return Err(match output.status.code() == Some(refused) {
            true => anyhow::Error::from(link_connection_contract::ReplyRefused).context(why),
            false => anyhow::anyhow!(why),
        });
    }
    let receipt: link_connection_contract::SentMessages =
        serde_json::from_str(&receipt.unwrap_or_default())
            .within("connection did not return its delivery receipt")?;
    Ok(receipt.messages)
}
