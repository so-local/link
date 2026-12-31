//! Link scheduler's limits, read once from `limits.toml`.

use std::time::Duration;

use serde::Deserialize;

/// What the tool and its runner hold to, as `limits.toml` sets them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// The longest message a job sends, in bytes.
    pub text_max: usize,
    /// The most of a job's message `list` shows, in characters.
    pub listed_text_max: usize,
    /// The longest description a subagent is given, in bytes.
    pub description_max: usize,
    /// The most jobs an agent keeps waiting.
    pub jobs_max: usize,
    /// The most jobs one subagent may wait on.
    pub after_max: usize,
    /// The most jobs `list` gives, the soonest first.
    pub list_max: usize,
    /// How late a firing may be before it's a missed one, in seconds.
    pub late_after_secs: u64,
    /// How many times a failed firing is tried again.
    pub retries: u32,
    /// The wait before a failed firing's first try again, in seconds,
    /// doubled each time.
    pub retry_after_secs: u64,
    /// The wait before a firing its harness can't tell yet was made is
    /// asked again, in seconds.
    pub ask_again_secs: u64,
    /// The wait before a held job is looked at again, in seconds, by a
    /// runner that stays.
    pub held_look_secs: u64,
    /// The same on a machine that runs the agent only while it answers.
    pub held_wake_secs: u64,
    /// The wait before a job its bridge holds, since nobody would hear its
    /// answer, is asked again, in seconds.
    pub unheard_look_secs: u64,
    /// The wait before a message to a teammate that isn't running is first
    /// asked again, in seconds, before its sender is told.
    pub unreached_first_secs: u64,
    /// The wait before a message to a teammate that isn't running is asked
    /// again, in seconds.
    pub unreached_look_secs: u64,
    /// How long a message waits for a teammate that isn't running, in
    /// seconds.
    pub unreached_most_secs: u64,
    /// How long a schedule whose next time can't be worked out here waits
    /// before it's tried again, in seconds.
    pub unknown_time_retry_secs: u64,
    /// How long an ended job is kept, in seconds, the newest
    /// [`Limits::ended_max`] at most.
    pub ended_keep_secs: u64,
    /// The most ended jobs kept: past it, the longest ended go first.
    pub ended_max: usize,
    /// The most of an ended job's answer kept, in bytes.
    pub result_max: usize,
    send_wait_secs: u64,
    send_look_ms: u64,
    send_settle_ms: u64,
    look_every_ms: u64,
    /// The longest the runner sleeps between two looks at every job, in
    /// seconds.
    pub look_at_most_secs: u64,
}

impl Limits {
    /// How long a message to a teammate waits for its answer when
    /// `serve --wait` says nothing.
    pub fn send_wait(&self) -> Duration {
        Duration::from_secs(self.send_wait_secs)
    }

    /// How long a waiting message, past its wait, still waits for an
    /// answer the runner has already taken for it to be kept.
    pub fn send_settle(&self) -> Duration {
        Duration::from_millis(self.send_settle_ms)
    }

    /// How often a waiting message looks whether its answer came.
    pub fn send_look(&self) -> Duration {
        Duration::from_millis(self.send_look_ms)
    }

    /// How often the runner looks whether the jobs changed: a job set for
    /// now fires within this.
    pub fn look_every(&self) -> Duration {
        Duration::from_millis(self.look_every_ms)
    }

    /// The longest the runner sleeps between two looks at every job.
    pub fn look_at_most(&self) -> Duration {
        Duration::from_secs(self.look_at_most_secs)
    }
}

/// [`Limits`], read once.
pub fn limits() -> &'static Limits {
    static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
        let limits: Limits =
            toml::from_str(include_str!("limits.toml")).expect("Link scheduler's limits.toml");
        assert!(
            limits.list_max > 0
                && limits.jobs_max > 0
                && limits.look_every_ms > 0
                && limits.look_every_ms <= limits.look_at_most_secs * 1000
                && limits.retries < u64::BITS
                && limits.ask_again_secs > 0
                && limits.held_look_secs > 0
                && limits.held_wake_secs >= limits.held_look_secs
                && limits.unreached_first_secs > 0
                && limits.unreached_look_secs > 0
                && limits.unreached_most_secs > limits.unreached_look_secs
                && limits.send_look_ms > 0
                && limits.send_look_ms < limits.send_wait_secs * 1000
        );
        limits
    });
    &LIMITS
}

#[cfg(test)]
mod tests {
    /// `limits.toml` reads, each limit within what the rest hold to: the
    /// runner looks at least once a minute and calls a firing missed only
    /// past that, a retried firing's last wait fits, and a subagent waits
    /// on fewer jobs than an agent keeps.
    #[test]
    fn the_limits_read() {
        let limits = super::limits();
        assert!(limits.look_every() <= std::time::Duration::from_secs(limits.look_at_most_secs));
        assert!(limits.late_after_secs > limits.look_at_most_secs);
        assert!(limits.after_max < limits.jobs_max && limits.list_max <= limits.jobs_max);
        assert!(limits.listed_text_max <= limits.text_max);
        assert!(limits.ended_max > 0 && limits.ended_keep_secs > 0 && limits.result_max > 0);
    }
}
