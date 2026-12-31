//! Owner-authorized outbound delivery and its platform message identities.
use super::*;

pub async fn send(
    bridge: Bridge,
    chat: String,
    text: String,
) -> anyhow::Result<connection::SentMessages> {
    let settings: link_harness_contract::harness::Slack = bridge
        .settings
        .expose()
        .read()
        .context("reading the Slack settings on stdin")?;
    let (channel, in_thread) = place(&chat).unwrap_or_default();
    // The owner's direct message, by its channel or, on an app that pairs
    // on a cloud, by the member ID the pairing allowed: Slack posts to a
    // member's ID in the app's direct message with them.
    let direct = in_thread.is_none()
        && (settings.dm_channel.as_deref() == Some(channel)
            || settings.allowed_users.iter().any(|user| user == channel));

    let ours = !channel.is_empty()
        && (direct
            || (bridge.answers_groups()
                && (bridge.shared.iter().any(|c| c == channel)
                    || connection::knows_group(&bridge.state, channel)?)));
    anyhow::ensure!(
        ours,
        "Slack conversation {chat} isn't the owner's direct one with the bot, nor a channel they talk to the agent in: not sending there"
    );
    if text.is_empty() {
        // Asked only whether it would.
        return Ok(connection::SentMessages::default());
    }
    let bot = Bot::new(settings.bot_token.duplicate());
    let mut messages = Vec::new();
    let pieces = format::pieces(&text);
    for (i, piece) in pieces.iter().enumerate().skip(connection::parts_sent()) {
        messages.push(
            answer_refused(bot.post(channel, in_thread, piece).await)
                .context("Slack didn't take the message")?
                .context("Slack didn't take the message")?,
        );
        connection::part_sent(i + 1, pieces.len());
    }
    Ok(connection::SentMessages { messages })
}

/// Sends the file at `path` to `chat`, which [`send`] said it would.
pub async fn send_file(
    bridge: Bridge,
    chat: String,
    path: std::path::PathBuf,
) -> anyhow::Result<connection::SentMessages> {
    let settings: link_harness_contract::harness::Slack = bridge
        .settings
        .expose()
        .read()
        .context("reading the Slack settings on stdin")?;
    let (channel, in_thread) = place(&chat).unwrap_or_default();
    let file = crate::upload(&settings.bot_token, channel, in_thread, &path).await?;
    Ok(connection::SentMessages {
        messages: vec![file],
    })
}
