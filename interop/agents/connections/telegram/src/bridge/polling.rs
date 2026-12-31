//! The bot's updates, polled for while its bridge runs. Telegram gives an
//! update again until it's asked for a later one, so one read right before
//! a crash comes twice: the queue takes it once ([`connection::Queue::take`]).

use super::*;

/// Polls the bot for updates, each message from the owner put in
/// `queue`, and `next` the first update not taken yet; a failure to reach
/// Telegram is tried again.
#[expect(
    clippy::disallowed_methods,
    reason = "backs off before polling Telegram again"
)]
pub(super) async fn poll(
    bot: &Bot,
    settings: &link_harness_contract::harness::Telegram,
    shared: &[String],
    me: &Me,
    groups: Groups,
    next: &AtomicI64,
    queue: connection::Queue<Message>,
) {
    let read = |message: &Value| carried(message, &settings.allowed_users, shared, me, groups);
    queue.restore(read);
    let mut wait = Duration::from_secs(1);
    loop {
        let mut query = json!({"timeout": 25, "allowed_updates": ["message"]});
        let offset = next.load(Ordering::Relaxed);
        if offset > 0 {
            query["offset"] = offset.into();
        }
        let updates = match bot.call("getUpdates", query).await {
            Ok(updates) => {
                wait = Duration::from_secs(1);
                updates
            }
            Err(err) => {
                // Pushed to a webhook instead: said so, not Telegram's
                // own words.
                match crate::webhook_set(&format!("{err:#}")) {
                    true => link_connection_contract::warn(&format!(
                        "Telegram: {}; trying again in {}s",
                        crate::HOOKED,
                        wait.as_secs()
                    )),
                    false => link_connection_contract::warn(&format!(
                        "Telegram: {err:#}; trying again in {}s",
                        wait.as_secs()
                    )),
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(60));
                continue;
            }
        };
        for update in updates.as_array().into_iter().flatten() {
            let id = update["update_id"].as_i64().unwrap_or(0);
            if let Some(message) = read(&update["message"]) {
                queue.take(&id.to_string(), &update["message"], message);
            }
            next.fetch_max(id.saturating_add(1), Ordering::Relaxed);
        }
    }
}
