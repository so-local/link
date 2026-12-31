//! What a hub waits for, holding no processor while it does: a session's
//! connection, its server's end, or no one left to serve.

use super::Hub;
use std::io::{PipeReader, PipeWriter, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};

/// Tells the hub to stop, from any thread.
pub(super) struct Stop(PipeWriter);

impl Stop {
    /// One for each thread that may end the hub, and what it's heard on.
    pub(super) fn pair() -> std::io::Result<(Self, Self, PipeReader)> {
        let (stopped, stop) = std::io::pipe()?;
        Ok((Self(stop.try_clone()?), Self(stop), stopped))
    }

    pub(super) fn stop(mut self) {
        link_format::Reported::reported(self.0.write_all(&[0]), "tell a shared tool's hub to stop");
    }
}

/// The next session's connection on `listener`, which never blocks
/// itself, or none once the hub is `stopped`.
#[expect(clippy::disallowed_methods, reason = "rests after a failed accept")]
pub(super) fn session(listener: &UnixListener, stopped: &PipeReader) -> Option<UnixStream> {
    let on = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        let mut both = [on(stopped.as_raw_fd()), on(listener.as_raw_fd())];
        // SAFETY: two descriptors open for the call, and their count.
        let ready = unsafe { libc::poll(both.as_mut_ptr(), 2, -1) };
        if ready > 0 {
            if both[0].revents != 0 {
                return None;
            }
            match listener.accept() {
                Ok((stream, _)) if stream.set_nonblocking(false).is_ok() => return Some(stream),
                Ok(_) => continue,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(err) => link_format::aside_failed("accept a shared tool's session", &err),
            }
        } else {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            link_format::aside_failed("wait for a shared tool's session", &err);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whose a hub's sessions have been.
#[derive(Clone, Default)]
pub(super) struct Callers {
    /// The agents, by the IDs a keyring binds them by.
    agents: std::collections::BTreeSet<String>,
    /// Whether one said no agent.
    unnamed: bool,
}

impl Callers {
    /// Whether `keys` binds any of them, or anyone where one named none: a
    /// tool served for one agent ends as it stops, whoever else runs.
    pub(super) fn bound(&self, keys: &link_sandbox_binding::Keyring) -> bool {
        match self.unnamed || self.agents.is_empty() {
            true => !keys.binds_no_one(),
            false => self.agents.iter().any(|agent| keys.bound(agent).is_some()),
        }
    }
}

impl Hub {
    /// Notes whose a session is: `caller`, or no agent it names.
    pub(super) fn serves(&self, caller: Option<&str>) {
        let mut callers = self.callers.lock().unwrap_or_else(|e| e.into_inner());
        match caller {
            Some(agent) => {
                callers.agents.insert(agent.to_string());
            }
            None => callers.unnamed = true,
        }
    }

    /// Says whether a session is open: when the last one ended, or none.
    pub(super) fn idle_from(&self, since: Option<Instant>) {
        *self.idle_since.lock().unwrap_or_else(|e| e.into_inner()) = since;
        self.idle_changed.notify_all();
    }

    /// Waits until no session has been open for `idle`, or none is while
    /// `bound` says none it served is bound, having said one was or an
    /// agent having been named, or `removed` says the tool is. It asks as a session opens and as the last one
    /// ends, and every `every` only while none is open: with one open it
    /// waits for that to end.
    pub(super) fn unused(
        &self,
        idle: Duration,
        every: Duration,
        bound: impl Fn(&Callers) -> Option<bool>,
        removed: impl Fn() -> bool,
    ) {
        let mut served_an_agent = false;
        let mut since = self.idle_since.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            // Asked with the lock let go: a session ending waits on it.
            let seen = *since;
            drop(since);
            let callers = self
                .callers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let now = bound(&callers);
            served_an_agent |= now == Some(true) || !callers.agents.is_empty();
            let over = seen.is_some() && (removed() || served_an_agent && now == Some(false));
            since = self.idle_since.lock().unwrap_or_else(|e| e.into_inner());
            if *since != seen {
                continue;
            }
            since = match seen {
                None => self
                    .idle_changed
                    .wait_while(since, |since| since.is_none())
                    .unwrap_or_else(|e| e.into_inner()),
                Some(at) => {
                    let left = idle.saturating_sub(at.elapsed());
                    if left.is_zero() || over {
                        return;
                    }
                    self.idle_changed
                        .wait_timeout_while(since, left.min(every), |since| *since == seen)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Callers;

    /// A hub is bound while an agent it served is, whoever else runs; one
    /// that served a session naming none, while anyone is.
    #[test]
    fn a_hub_is_bound_by_those_it_served() {
        let dir = link_test_kit::TempDir::new("hub-callers");
        let keys = link_sandbox_binding::Keyring::at(dir.path());
        let bind = |agent: &str| {
            let identity = link_sandbox_binding::Identity {
                agent: agent.into(),
                owner: "me@server.example".into(),
                ..Default::default()
            };
            let secret = link_secretive::Secret::new("k".repeat(32));
            keys.bind(&identity, &secret).unwrap();
        };
        bind("b1c2d3e4f5a6");
        let mut callers = Callers::default();
        assert!(callers.bound(&keys), "none named yet, and one runs");
        callers.agents.insert("a1b2c3d4e5f6".into());
        assert!(!callers.bound(&keys), "it stopped, and another runs");
        bind("a1b2c3d4e5f6");
        assert!(callers.bound(&keys), "it runs");
        let mut other = Callers::default();
        other.agents.insert("c1d2e3f4a5b6".into());
        other.unnamed = true;
        assert!(other.bound(&keys), "one named none");
    }
}
