//! How long lnk-agent waits on an agent's harness: to stop, for one
//! run of its health check, and for another command on the agent (`harness_waits.toml`).

use std::time::Duration;

/// `harness_waits.toml`, typed.
#[derive(Clone, Copy, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HarnessWaits {
    stop_secs: u64,
    health_secs: u64,
    losing_secs: u64,
}

impl HarnessWaits {
    /// `harness_waits.toml`, read once.
    pub fn get() -> HarnessWaits {
        static READ: std::sync::OnceLock<HarnessWaits> = std::sync::OnceLock::new();
        *READ.get_or_init(|| {
            toml::from_str(include_str!("harness_waits.toml")).expect("harness_waits.toml reads")
        })
    }

    /// How long a harness asked to stop has to end.
    pub fn stop(&self) -> Duration {
        Duration::from_secs(self.stop_secs)
    }

    /// How long one run of a harness's health check has.
    pub fn health(&self) -> Duration {
        Duration::from_secs(self.health_secs)
    }

    /// How long a change to an agent, or a start's last step, waits for
    /// another command's.
    pub fn losing(&self) -> Duration {
        Duration::from_secs(self.losing_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever stops an agent waits longer than its proxy gives its
    /// harness, which the proxy then kills itself: a service's manager, a
    /// detached one's stop, and the stop of one in a terminal.
    #[test]
    fn a_proxy_ends_its_harness_before_whatever_stops_it_gives_up() {
        let proxy = link_sandbox_contract::constants::RUN_ENDS;
        let moment = Duration::from_secs(5);
        assert!(proxy + moment <= link_service::ENDS);
        assert!(proxy + moment <= HarnessWaits::get().stop());
        // A start's last step stops the service that ran before.
        assert!(HarnessWaits::get().losing() > link_service::ENDS + moment);
    }

    /// A stop waits longer than one health check, and both are bounded.
    #[test]
    fn the_waits_read() {
        let waits = HarnessWaits::get();
        assert!(waits.health() > Duration::ZERO);
        assert!(waits.stop() > waits.health());
        assert!(waits.stop() <= Duration::from_secs(120));
        // A start's last step may stop the service that ran before.
        assert!(waits.losing() > waits.stop());
        assert!(waits.losing() <= Duration::from_secs(120));
    }
}
