//! `lnk agent stop`: an agent's harness and everything started for it.

use link_agent::{losses, service, settings::Settings};
use link_format::{Done, Name, Out, Report, cmd, sentence};

/// Stop completely, then use the same default start path as `agent start`.
pub(crate) async fn restart(
    out: &mut Out,
    agent: &mut Settings,
    fields: &link_spec::FieldFlags,
    held: Option<crate::moving::lock::MovingLock>,
) -> Result<Done, Report> {
    if crate::restarting::stopped_since_asked(agent)? {
        return Ok(Done::shown());
    }
    end(agent)?;
    // Its start asks what holds it again, and may take the lock whole.
    drop(held);
    // A return cut short here: what waited for it, put back first.
    crate::moving::receiving::rest_of_home(out, agent)?;
    let starting = link_agent::cli::Starting {
        fields: fields.clone(),
        ..Default::default()
    };
    crate::creating::start(out, agent, &starting).await
}

/// `lnk agent stop`: its service stopped, one in a terminal told to stop
/// as Ctrl-C would, and what was given its proxy, its bridge key and its
/// background commands taken back. Each is done whatever another's error,
/// so one part that won't end keeps no other running. A start of it under
/// way ends too ([`end_starts`]).
pub(crate) fn stop(agent: &Settings) -> Result<Done, Report> {
    match (end(agent), end_starts(agent)) {
        (ended, Ok(())) => ended,
        (Ok(_), Err(left)) => Err(left),
        (Err(first), Err(left)) => {
            link_format::aside(first);
            Err(left)
        }
    }
}

/// Ends each start of agent `agent` under way: one that hasn't started it
/// yet never does ([`losses::count_stop`]), and what one that got through
/// meanwhile started is ended.
pub(crate) fn end_starts(agent: &Settings) -> Result<(), Report> {
    losses::count_stop(&agent.name);
    match service::running(&agent.name) || service::foreground_running(&agent.name) {
        true => end(agent).map(drop),
        false => Ok(()),
    }
}

/// [`stop`], for a command that starts the agent again or only ends what
/// it lost: a start another command makes meanwhile goes on.
pub(crate) fn end(agent: &Settings) -> Result<Done, Report> {
    let service = service::stop(&agent.name).map_err(Report::from);
    // One in a terminal too: told to stop as Ctrl-C would.
    let terminal = service::stop_foreground(&agent.name).map_err(Report::from);
    take_back(agent);
    tool_servers_ended(&agent.key());
    // Its environment's services, which started with it.
    let environment = crate::environment::stop(&agent.name);
    // What every agent here shared, ended with the last.
    helpers_ended();
    let failed = [service.err(), terminal.err(), environment.err()];
    let mut failed = failed.into_iter().flatten();
    if let Some(first) = failed.next() {
        // One error ends a command: the others are said before it.
        failed.for_each(link_format::aside);
        return Err(first);
    }
    // Nothing of it runs with what it lost.
    losses::stopped(&agent.name);
    link_agent::unstarted::forget(&agent.name);
    Ok(stopped(&agent.name))
}

/// Takes back what agent `agent` was given to run with, stopped
/// however it was: what its proxy was given, its key on every bridge, and its
/// background commands, wherever what ran it didn't take them.
pub(crate) fn take_back(agent: &Settings) {
    crate::confine::forget_routes(agent);
    link_sandbox_binding::Keyring::here()
        .unbind(&agent.key(), &link_secret_contract::keeper::RouteRevoker);
    // Its turns ended with it.
    link_format::Reported::reported(
        link_interactions::turns::Turns::machine().and_then(|turns| turns.forget(&agent.key())),
        "forget which turns the agent was answering",
    );
    link_agent::background::stop_background(agent, false);
}

/// Stops agent `agent`'s service for what it lost, to be started again
/// without it: nothing it started runs on with it either.
pub(crate) fn stop_for_loss(agent: &str) {
    if let Err(err) = service::stop(agent) {
        link_format::aside_failed("stop the agent yet", &format!("{err:#}"));
    }
    take_back(&Settings::load_to_stop(agent));
}

/// What a stop says: the agent stopped, and the start that names it, so
/// it starts this agent with others here (the share-agent journey's grade:
/// a bare `lnk agent start` there asks which agent instead).
fn stopped(name: &str) -> Done {
    let agent = Name::new("agent", name);
    Done::success(sentence!("{} is stopped.", &agent))
        .next(cmd!("lnk agent start --agent {}", &agent), "start it again")
}

/// Waits until the bridge has ended the tool servers it runs for the
/// agent keyed `key`, whichever process asked for them, now that the agent
/// is bound no more: the stop says it's stopped once nothing of it runs.
/// Not where one of those servers asked for the stop, as the agent's own
/// restart does: it would wait for itself.
fn tool_servers_ended(key: &str) {
    if std::env::var("LNK_SANDBOX_CALLER_ID").is_ok_and(|caller| caller == key) {
        return;
    }
    let Ok(runtime) = link_files::layout::Root::Runtime.try_path() else {
        return;
    };
    let locks = link_files::layout::Runtime::ToolServers.at(&runtime);
    let lock = locks.join(key);
    match ended_within(&lock, link_agent::constants::HELPERS_END) {
        Ok(true) => {}
        Ok(false) => link_format::aside_failed(
            "end all of its tools' servers yet",
            &"some are still running".to_string(),
        ),
        Err(why) => {
            link_format::aside_failed("tell whether its tools' servers ended", &format!("{why:#}"))
        }
    }
}

/// Whether no server holds `lock` by the time `wait` has passed.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock another program's servers share"
)]
fn ended_within(lock: &std::path::Path, wait: std::time::Duration) -> anyhow::Result<bool> {
    // Never made: the bridge started nothing for it.
    if !link_files::lock_path(lock)?.exists() {
        return Ok(true);
    }
    let deadline = std::time::Instant::now() + wait;
    loop {
        if link_files::try_lock_of(lock)?.is_some() {
            return Ok(true);
        }
        if std::time::Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Once no agent is bound here, waits until what every agent shared has
/// ended (the bridges, which end on their own once their keyring binds
/// no one, and the shared tools' hubs before them), or [`link_agent::constants::HELPERS_END`]
/// has passed: the stop says the agent is stopped once nothing started
/// for it runs.
#[expect(
    clippy::disallowed_methods,
    reason = "polls sockets other programs remove as they end"
)]
pub(crate) fn helpers_ended() {
    if !link_sandbox_binding::Keyring::here().binds_no_one() {
        return;
    }
    let Ok(runtime) = link_files::layout::Root::Runtime.try_path() else {
        return;
    };
    // The bridges, which look every few seconds: a shared tool's hub
    // ends sooner, once its sessions do, and a hub is never asked here,
    // where a connection would open a session of its own.
    let bridges = link_files::layout::Runtime::Bridges.at(&runtime);
    let serving = || {
        std::fs::read_dir(&bridges).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                let path = entry.path();
                path.extension().is_some_and(|e| e == "sock")
                    && std::os::unix::net::UnixStream::connect(&path).is_ok()
            })
        })
    };
    let deadline = std::time::Instant::now() + link_agent::constants::HELPERS_END;
    while serving() {
        if std::time::Instant::now() >= deadline {
            // An agent started meanwhile keeps them, as it should.
            if link_sandbox_binding::Keyring::here().binds_no_one() {
                link_format::aside_failed(
                    "end the bridges its agents shared yet",
                    &"one is still running".to_string(),
                );
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    /// A stop waits for every server that holds the agent's lock, and no
    /// longer: one with none says so at once.
    #[test]
    fn a_stop_waits_for_the_tool_servers_of_the_agent() {
        let runtime = link_test_kit::TempDir::new("tool-servers");
        let lock = runtime.join("aaaaaaaaaaa1");
        let soon = std::time::Duration::from_millis(100);
        assert!(super::ended_within(&lock, soon).unwrap(), "none started");
        let server = link_files::share_lock_of(&lock).unwrap();
        let other = link_files::share_lock_of(&lock).unwrap();
        assert!(!super::ended_within(&lock, soon).unwrap());
        drop(server);
        assert!(!super::ended_within(&lock, soon).unwrap(), "one still runs");
        drop(other);
        assert!(super::ended_within(&lock, soon).unwrap());
    }

    /// Its Next starts this agent by name, never a bare `lnk agent start`.
    #[test]
    fn a_stop_names_the_agent_its_start_starts() {
        let next = format!("{:?}", super::stopped("link-up").next);
        assert!(next.contains(r#"Fixed("--agent")"#), "{next}");
        assert!(next.contains("link-up"), "{next}");
    }
}
