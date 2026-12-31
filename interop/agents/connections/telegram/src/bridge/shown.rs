//! An answer as its chat is shown it: sent, edited in place as it's written,
//! and tried again where Telegram fails.

use std::time::Duration;

use link_connection_contract as connection;
use serde_json::json;

use super::{Bot, EVERY, Message, Refused};
use crate::format;

/// `message`'s answer in its chat, as it's written.
pub(super) struct Writing<'a> {
    pub(super) bot: &'a Bot,
    pub(super) message: &'a Message,
    pub(super) shown: Shown,
}

impl connection::Shows for Writing<'_> {
    async fn show(&mut self, so_far: String) -> Option<Duration> {
        // Told to wait: no edit until then, and the next one shows what's
        // new by then.
        if !self.bot.held() {
            // On the way: what wasn't sent goes with the whole.
            link_format::Reported::reported(
                self.shown
                    .show(self.bot, self.message, &so_far, false)
                    .await,
                "show the answer so far in Telegram",
            );
        }
        None
    }
}

/// An answer's messages as they're shown: each one's id and HTML.
#[derive(Default)]
pub(super) struct Shown {
    messages: Vec<(i64, String)>,
}

impl Shown {
    /// Shows the whole of `answer` to `message`, tried again a few times
    /// where Telegram failed: never once it refused it, or said to wait
    /// longer than an answer does. Nothing else tries a pushed message's.
    #[expect(
        clippy::disallowed_methods,
        reason = "waits before the rest of the answer is tried again"
    )]
    pub(super) async fn whole(
        &mut self,
        bot: &Bot,
        message: &Message,
        answer: &str,
    ) -> anyhow::Result<()> {
        let mut tries = 1;
        loop {
            match self.show(bot, message, answer, true).await {
                Err(err)
                    if tries < 3
                        && !bot.held()
                        && !connection::reply_refused(&err)
                        && !connection::token_refused(&err) =>
                {
                    connection::warn(&format!("Telegram: {err:#}; trying again"));
                    tries += 1;
                    tokio::time::sleep(EVERY).await;
                }
                shown => return shown,
            }
        }
    }

    /// Shows `answer` to `message`: each piece sent (the first as a reply
    /// to it, in a group), or edited where it changed. An edit told to
    /// wait waits and is tried again only for the `whole` answer: one on
    /// the way is out of date by then. It ends at the first piece that
    /// couldn't be sent, or edited to the `whole` answer. One whose message
    /// can't be edited to it any more is sent anew.
    async fn show(
        &mut self,
        bot: &Bot,
        message: &Message,
        answer: &str,
        whole: bool,
    ) -> anyhow::Result<()> {
        let chat = message.chat;
        let pieces = format::pieces(answer);
        let of = pieces.len();
        for (i, piece) in pieces.into_iter().enumerate() {
            match self.messages.get_mut(i) {
                Some((_, text)) if *text == piece.out => {}
                Some((id, text)) => {
                    let edited = bot
                        .formatted(
                            "editMessageText",
                            json!({"chat_id": chat, "message_id": *id}),
                            &piece,
                            whole,
                        )
                        .await;
                    match edited {
                        Ok(_) => *text = piece.out,
                        // The next edit has it.
                        Err(_) if !whole => {}
                        Err(err) if err.is::<Refused>() => {
                            let sent = bot.send(chat, message.topic, &piece).await?;
                            *id = sent.unwrap_or(*id);
                            *text = piece.out;
                        }
                        Err(err) => return Err(err),
                    }
                }
                None => {
                    if let Some(id) = message.piece(bot, i, &piece).await? {
                        self.messages.push((id, piece.out));
                    }
                }
            }
            if whole {
                connection::part_sent(i + 1, of);
            }
        }
        Ok(())
    }
}
