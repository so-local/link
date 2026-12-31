//! What fails with nobody waiting on it, a webhook's post or a schedule: its
//! owner is told the first time, and again only once it has worked since. A
//! mark for each, beside those of the schedules held ([`unheard`]), keeps
//! that they were told.

use link_connection_contract::{AnswerTo, GivenUp};

use super::schedules_down::keep;
use super::*;

/// What the owner is told of once, apart from a failure, while what `from`
/// sends waits for their word.
pub(crate) fn waiting_of(from: &str) -> String {
    format!("{from} waits")
}

impl WayIn {
    /// Says `text` by `tell` of what `from` (`webhook:deploys`) sent, which
    /// failed, unless its owner was told of one since it last worked. Where
    /// it can't be said, the next one is.
    pub(crate) fn tell_failed(
        &self,
        from: &str,
        text: &str,
        tell: impl FnOnce(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let mark = self.failed_mark(from);
        if mark.exists() {
            return Ok(());
        }
        self.tell_marked(&mark, || tell(text))
    }

    /// Tells the owner of a schedule's firing its runner gave up on, where its
    /// answer would have gone: where that's nowhere they'd read it, or can't
    /// be reached, as [`Self::tell_owner`] does.
    pub(super) fn given_up(&self, given: &GivenUp) -> anyhow::Result<()> {
        if !given.from.starts_with("schedule:") {
            let why = "only a schedule is given up on so";
            return Err(super::way_in::refused(anyhow::anyhow!(why)));
        }
        let text = format!(
            "{} You're told of another failure only once it has worked.",
            given.told()
        );
        self.tell_failed(&given.from, &text, |text| {
            let sent = match &given.answer {
                AnswerTo::Nowhere | AnswerTo::Thread(_) => None,
                AnswerTo::Chat => link_connection_contract::connection_of(&given.thread)
                    .map(|_| self.send_owner(&given.thread, text)),
                to => Some(self.send_out(&given.thread, to, text, &outbox::Sends::once())),
            };
            match sent {
                Some(Ok(())) => return Ok(()),
                Some(Err(err)) => {
                    link_format::daemon::warn!("telling the owner a schedule failed: {err:#}")
                }
                None => {}
            }
            self.tell_owner(text)
        })
    }

    /// What `from` sent worked: its owner is told of the next that doesn't.
    pub(crate) fn worked(&self, from: &str) {
        self.unmark(from);
        self.unmark(&waiting_of(from));
    }

    /// The owner's word is on its way to where what `from` sends waits for
    /// it: they're told of the next wait.
    pub(crate) fn goes_on(&self, from: &str) {
        self.unmark(&waiting_of(from));
    }

    fn unmark(&self, of: &str) {
        let mark = self.failed_mark(of);
        if mark.exists()
            && let Err(err) = keep(&mark, false)
        {
            link_format::daemon::warn!("noting that what failed works again: {err:#}");
        }
    }

    /// The owner was told, in other words, that what `from` sent may have
    /// failed: its runner's giving up on it says nothing more.
    pub(super) fn told_failed(&self, from: &str) -> anyhow::Result<()> {
        link_files::create_private_dir(&self.unheard)?;
        keep(&self.failed_mark(from), true)
    }

    fn failed_mark(&self, from: &str) -> PathBuf {
        let name: String = from.bytes().map(|b| format!("{b:02x}")).collect();
        self.unheard.join(format!("{name}.failed"))
    }
}
