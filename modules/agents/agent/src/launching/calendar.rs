//! The calendar that wakes an agent's scheduler, put in place by its start.

use crate::scheduler;
use link_agent::settings::Settings;
use link_format::{Out, Report, Sentence, cmd, sentence};

/// Has the calendar wake the agent's scheduler when its spec says `cron`
/// ([`scheduler::calendar`]), in this terminal or in the background;
/// what fails is said, and the start goes on.
pub(super) fn wake_by_calendar(out: &mut Out, settings: &Settings) {
    if let Err(err) = scheduler::calendar(settings) {
        out.block(
            Report::warning(sentence!(
                "Your agent's scheduler isn't woken by the calendar."
            ))
            .why(Sentence::adopt(&format!("{err:#}")))
            .next(cmd!("lnk agent start"), "try again"),
        );
    }
}
