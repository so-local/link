//! What a start undoes unless it gets as far as starting: its agent's
//! service left stopped, and its bridge secret retired.

use link_agent::service;

/// An agent's service stopped ([`service::stop_before_start`]) that no
/// `up` starts again while it's armed: dropped, the stop is finished as
/// [`service::stop`] does, with systemd reloaded and the calendar's
/// wake taken away. [`up_after`](super::up_after) disarms it as it
/// starts the service, not before: one failing earlier leaves the agent
/// stopped.
pub(crate) struct StoppedUnlessStarted {
    pub(crate) agent: String,
    pub(crate) armed: bool,
}

/// Retire this start's bridge secret unless a running background service
/// took ownership. Foreground and failed starts keep no usable binding.
pub(crate) struct BindingUntilStarted {
    pub(super) agent: String,
    pub(super) armed: bool,
}

/// Stops an agent before it's started again. A stop that fails may have
/// ended it, its last start's key no use from here on, or have asked
/// nothing of it: one that runs on is left as it was.
pub(super) fn stop_first(
    own: &mut StoppedUnlessStarted,
    binding: &mut BindingUntilStarted,
) -> anyhow::Result<()> {
    let stopped = stop(own);
    if stopped.is_err() && runs(&own.agent) {
        binding.armed = false;
    }
    stopped
}

/// Stops the agent `own` is of, never said stopped if it runs on.
pub(super) fn stop(own: &mut StoppedUnlessStarted) -> anyhow::Result<()> {
    let stopped = service::stop_before_start(&own.agent);
    if stopped.is_err() && runs(&own.agent) {
        own.armed = false;
    }
    stopped
}

fn runs(agent: &str) -> bool {
    service::running(agent) || service::foreground_running(agent)
}

impl Drop for BindingUntilStarted {
    fn drop(&mut self) {
        if self.armed {
            link_sandbox_binding::Keyring::here()
                .unbind(&self.agent, &link_secret_contract::keeper::RouteRevoker);
        }
    }
}

impl Drop for StoppedUnlessStarted {
    fn drop(&mut self) {
        if self.armed {
            link_service::reload();
            service::remove_calendar(&self.agent);
        }
    }
}
