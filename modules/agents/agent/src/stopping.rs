//! `lnk agent stop`: an agent's harness and everything started for it.

use link_agent::{service, settings::Settings};
use link_format::{Done, Name, Out, Report, cmd, sentence};

/// Stop completely, then use the same default start path as `agent start`.
pub(crate) async fn restart(
    out: &mut Out,
    agent: &mut Settings,
    fields: &link_spec::FieldFlags,
) -> Result<Done, Report> {
    stop(agent)?;
    let starting = link_agent::cli::Starting {
        fields: fields.clone(),
        ..Default::default()
    };
    crate::creating::start(out, agent, &starting).await
}

/// `lnk agent stop`: its service stopped, one in a terminal told to stop
/// as Ctrl-C would, and what was given its proxy, its bridge key and its
/// background commands taken back.
pub(crate) fn stop(agent: &Settings) -> Result<Done, Report> {
    service::stop(&agent.name)?;
    // One in a terminal too: told to stop as Ctrl-C would.
    service::stop_foreground(&agent.name)?;
    // What its proxy was given goes with it.
    crate::confine::forget_routes(agent);
    // Its key proves nothing from now on, on any bridge.
    link_sandbox_binding::Keyring::here()
        .unbind(&agent.key(), &link_secret_contract::keeper::RouteRevoker);
    // Its background commands end with it, wherever its service
    // didn't take them.
    link_agent::background::stop_background(agent, false);
    // Its environment's services, which started with it.
    crate::environment::stop(&agent.name)?;
    // What every agent here shared, ended with the last.
    helpers_ended();
    Ok(stopped(&agent.name))
}

/// What a stop says: the agent stopped, and the start that names it, so
/// it starts this agent with others here (the share-agent journey's grade:
/// a bare `lnk agent start` there asks which agent instead).
fn stopped(name: &str) -> Done {
    let agent = Name::new("agent", name);
    Done::success(sentence!("{} is stopped.", &agent))
        .next(cmd!("lnk agent start --agent {}", &agent), "start it again")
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
    while serving() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    /// Its Next starts this agent by name, never a bare `lnk agent start`.
    #[test]
    fn a_stop_names_the_agent_its_start_starts() {
        let next = format!("{:?}", super::stopped("start-me").next);
        assert!(next.contains(r#"Fixed("--agent")"#), "{next}");
        assert!(next.contains("start-me"), "{next}");
    }
}
