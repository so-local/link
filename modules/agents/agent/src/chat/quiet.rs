//! What a person at a chat sees while an answer says nothing new: that the
//! agent still works, and the step it began last, such as installing a
//! tool.

use std::time::{Duration, Instant};

/// How long nothing new shows before the chat says that it still works, and
/// how often it does from then on.
const FIRST: Duration = Duration::from_secs(20);
const THEN: Duration = Duration::from_secs(60);

/// How long an answer has said nothing new.
pub(super) struct Quiet {
    since: Instant,
    due: Duration,
}

impl Quiet {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            since: now,
            due: FIRST,
        }
    }

    /// Something new shows.
    pub(super) fn heard(&mut self, now: Instant) {
        *self = Self::new(now);
    }

    /// What the chat says now, where it's due: `last` is the step the agent
    /// began last.
    pub(super) fn said(&mut self, now: Instant, last: Option<&str>) -> Option<String> {
        let quiet = now.saturating_duration_since(self.since);
        if quiet < self.due {
            return None;
        }
        let minutes = quiet.as_secs() / 60;
        self.due = THEN * u32::try_from(minutes + 1).unwrap_or(u32::MAX);
        let ago = match minutes {
            0 => format!("{} seconds", quiet.as_secs()),
            1 => "1 minute".to_string(),
            many => format!("{many} minutes"),
        };
        Some(match last {
            Some(last) => format!("Still working. Its last step, {ago} ago: {last}"),
            None => format!("Still working, {ago} so far."),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step that takes long, as installing a tool does, is said to go on
    /// after a while and each minute from then, and not once something new
    /// shows.
    #[test]
    fn a_long_step_is_said_to_go_on() {
        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        let mut quiet = Quiet::new(start);
        let step = Some("mcp lnk: 'agent tool add web'");
        assert_eq!(quiet.said(after(19), step), None);
        assert_eq!(
            quiet.said(after(20), step).unwrap(),
            "Still working. Its last step, 20 seconds ago: mcp lnk: 'agent tool add web'"
        );
        assert_eq!(quiet.said(after(59), step), None);
        assert!(
            quiet
                .said(after(60), step)
                .unwrap()
                .contains("1 minute ago")
        );
        assert_eq!(quiet.said(after(119), step), None);
        assert!(quiet.said(after(125), None).unwrap().contains("2 minutes"));
        quiet.heard(after(126));
        assert_eq!(quiet.said(after(140), step), None);
        assert!(quiet.said(after(146), step).is_some());
    }
}
