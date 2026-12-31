//! A conversation being deleted: its harness erases it, and what waited
//! for that goes on.

use link_interactions::stops::{News, Number};

use super::{Place, conversation};
use crate::acp::{self, Heard, Stopping};
use crate::constants::{DELETING_LOOK, DELETING_WAIT};
use crate::{Bridge, Refused, warn};

/// Tells the harness what holds in `conversation`.
pub(super) fn telling(conversation: &str, news: News) -> Stopping {
    Stopping {
        thread: conversation.into(),
        news,
    }
}

/// Finishes the deletion of `conversation` that `heard` answers, once the
/// harness erased its log, and tells it that messages go on. Whether none
/// is under way any more.
pub(super) async fn erased(
    bridge: &Bridge,
    place: &Place,
    conversation: &str,
    asked: Number,
    heard: &Heard,
) -> anyhow::Result<bool> {
    if heard.erased != Some(asked) {
        return Ok(false);
    }
    let news = place.stops()?.deleted(conversation, asked)?;
    let over = news.deleting.is_none();
    // The next message brings the same.
    if let Err(err) = acp::stopping(bridge, telling(conversation, news)).await {
        warn(&format!(
            "telling the harness that a chat is deleted: {err:#}"
        ));
    }
    Ok(over)
}

/// Asks the harness once more to erase `conversation`, whose deletion
/// `news` says is under way.
async fn again(
    bridge: &Bridge,
    place: &Place,
    conversation: &str,
    news: News,
) -> anyhow::Result<bool> {
    let Some(asked) = news.deleting else {
        return Ok(true);
    };
    let heard = acp::stopping(bridge, telling(conversation, news)).await?;
    erased(bridge, place, conversation, asked, &heard).await
}

/// Waits until `thread` isn't being deleted, and finishes a deletion whose
/// command died: a message handed over before that would be erased with
/// what was there.
#[expect(
    clippy::disallowed_methods,
    reason = "asks a harness again, which tells nobody once it can erase"
)]
pub async fn ready(bridge: &Bridge, thread: &str) -> anyhow::Result<()> {
    let Some(place) = Place::of(bridge)? else {
        return Ok(());
    };
    let conversation = conversation(thread);
    let started = tokio::time::Instant::now();
    loop {
        let news = match place.news(conversation) {
            Ok(news) => news,
            // Nobody knows, and the harness looks too.
            Err(err) => {
                warn(&format!("reading what holds in a chat: {err:#}"));
                return Ok(());
            }
        };
        if news.deleting.is_none() {
            return Ok(());
        }
        let why = match again(bridge, &place, conversation, news).await {
            Ok(true) => continue,
            Ok(false) => anyhow::anyhow!("its harness hasn't erased it"),
            Err(err) => err,
        };
        if started.elapsed() >= DELETING_WAIT {
            return Err(anyhow::Error::new(Refused {
                message: format!("{conversation} is still being deleted: {why:#}"),
                told: Some(
                    "This chat is still being deleted, so I haven't taken your message. Send it \
                     again in a minute"
                        .into(),
                ),
                ..Refused::default()
            }));
        }
        tokio::time::sleep(DELETING_LOOK).await;
    }
}

/// Finishes each deletion of `bridge`'s agent whose command died. Whether
/// none is left.
pub async fn finish_deletions(bridge: &Bridge) -> anyhow::Result<bool> {
    let Some(place) = Place::of(bridge)? else {
        return Ok(true);
    };
    let stops = place.stops()?;
    let mut over = true;
    for stop in stops.all()?.stops {
        if stop.deletion.is_none_or(|deletion| deletion.done) {
            continue;
        }
        let news = place.news(&stop.conversation)?;
        match again(bridge, &place, &stop.conversation, news).await {
            Ok(done) => over &= done,
            Err(err) => {
                over = false;
                warn(&format!(
                    "erasing {}, which its owner deleted: {err:#}",
                    link_format::clean(&stop.conversation)
                ));
            }
        }
    }
    Ok(over)
}
