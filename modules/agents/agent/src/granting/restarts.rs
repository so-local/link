//! The agents a change holds for, restarted with it: whether you're asked,
//! which of them, and what's said of those that weren't.

use link_agent::{
    losses, service,
    settings::{self, Settings},
};
use link_format::{Name, Note, Out, Question, Report, Sentence, Value, cmd, prose, sentence};

use crate::restarting::{self, Change};

/// What an agent that lost something still has until it restarts. Its
/// tools' calls are asked of its grants as they are ([`crate::reach`]);
/// its sandbox was made as it started.
const STILL_HELD: &str = "A tool you took away is refused at its next call, but what it already runs goes on, and a folder or host you took away stays open to it.";

/// Restarts every agent here running harness `name`, or asleep on it,
/// with what it may do now, after `change`.
///
/// Each one, whatever another's restart does: set up and started one
/// after another, then waited for together, each until it answers; then
/// says which still run with what the harness had before (one that
/// failed to restart, or one running in a terminal, which only its
/// terminal restarts), and fails if any didn't restart. One that failed
/// after losing something is stopped instead ([`restarting`]).
pub(crate) async fn restart_running(
    out: &mut Out,
    name: &str,
    change: Change,
) -> Result<(), Report> {
    let ours = running_on(name)?;
    restart_these(out, name, change, ours).await
}

/// The agents here on harness `name`, and any whose settings can't be
/// read, which may be.
pub(crate) fn running_on(name: &str) -> anyhow::Result<Vec<String>> {
    Ok(settings::names()?
        .into_iter()
        .filter(|agent| !Settings::load_without_keys(agent).is_ok_and(|s| s.harness() != name))
        .collect())
}

/// [`restart_running`], of `ours`, agents on harness `name`.
pub(super) async fn restart_these(
    out: &mut Out,
    name: &str,
    change: Change,
    ours: Vec<String>,
) -> Result<(), Report> {
    let harness = Name::new("harness", name);
    let mut failed = Vec::new();
    // Those of them that lost nothing: run on as they were, or stopped by
    // a start that failed after it stopped them.
    let mut not_restarted = Vec::new();
    let mut in_terminal = Vec::new();
    let mut restarted = Vec::new();
    // Its harness first, without its keys: only an agent restarted loads
    // them (the Keychain, on a Mac); and only the agents of this harness
    // are asked whether they run, all at once.
    let running = restarting::serves_each(&ours);
    let changes: Vec<Change> = ours
        .iter()
        .map(|agent| restarting::change_of(agent, change))
        .collect();
    let took: Vec<String> = ours
        .iter()
        .zip(&changes)
        .filter(|(_, change)| **change == Change::Took)
        .map(|(agent, _)| agent.clone())
        .collect();
    // Every one that lost something, before any is set up again.
    let lost = restarting::lose(&took);
    let mut started = Vec::new();
    for ((agent, running), change) in ours.into_iter().zip(running).zip(changes) {
        let foreground = service::foreground_running(&agent);
        // One started since was stopped too, to start again.
        let running = running || lost.has(&agent);
        if !foreground && !running && !losses::behind(&agent) {
            continue;
        }
        let shown = Name::new("agent", &agent);
        let settings = match Settings::load(&agent) {
            Ok(settings) => settings,
            Err(err) => {
                let err = restarting::stopped_for(&agent, change, err.into());
                failed_to_restart(out, &agent, change, err);
                if change == Change::Gave {
                    not_restarted.push(agent.clone());
                }
                failed.push(agent);
                continue;
            }
        };
        if settings.harness() != name {
            continue;
        }
        if foreground {
            in_terminal.push(agent);
            continue;
        }
        out.block(Note(sentence!("Restarting {} with it.", &shown)));
        match restarting::start_again(out, &settings, change).await {
            Ok(Some(each)) => started.push((agent, settings, each)),
            Ok(None) => restarted.push(agent),
            Err(err) => {
                failed_to_restart(out, &agent, change, err);
                if change == Change::Gave {
                    not_restarted.push(agent.clone());
                }
                failed.push(agent);
            }
        }
    }
    // Each started, waited for at once: a harness takes seconds to
    // answer, which one after another would add up.
    let agents: Vec<String> = started.iter().map(|(agent, _, _)| agent.clone()).collect();
    let answered: Vec<Result<bool, Report>> = std::thread::scope(|scope| {
        let waits: Vec<_> = started
            .into_iter()
            .map(|(_, settings, each)| scope.spawn(move || each.answered(&settings)))
            .collect();
        waits
            .into_iter()
            .map(|wait| wait.join().unwrap_or(Ok(false)))
            .collect()
    });
    for (agent, answered) in agents.into_iter().zip(answered) {
        match answered {
            Ok(true) => restarted.push(agent),
            Err(refused) => {
                out.block(refused);
                failed.push(agent);
            }
            Ok(false) => {
                let shown = Name::new("agent", &agent);
                out.block(
                    Report::warning(sentence!("{} didn't restart.", &shown))
                        .why(prose!("{} started but isn't answering yet.", &harness))
                        .next(cmd!("lnk agent log show --agent {}", &shown), "see why"),
                );
                failed.push(agent);
            }
        }
    }
    if !restarted.is_empty() {
        out.block(Note(sentence!(
            "Running with it: {}.",
            names("agent", &restarted)
        )));
    }
    let runs = restarting::serves_each(&not_restarted);
    let (mut kept, mut stopped) = (Vec::new(), Vec::new());
    for (agent, runs) in not_restarted.into_iter().zip(runs) {
        match runs || service::foreground_running(&agent) {
            true => kept.push(agent),
            false => stopped.push(agent),
        }
    }
    if !stopped.is_empty() {
        let mut said = Report::warning(sentence!(
            "Stopped, since restarting failed: {}.",
            names("agent", &stopped)
        ));
        for agent in &stopped {
            said = said.next(
                cmd!("lnk agent start --agent {}", Name::new("agent", agent)),
                "start it once that's put right",
            );
        }
        out.block(said);
    }
    // One that lost something and didn't restart runs no more.
    let old: Vec<String> = kept.iter().chain(&in_terminal).cloned().collect();
    if !old.is_empty() {
        let mut still = Report::warning(sentence!(
            "Still running with what {} had before: {}.",
            &harness,
            names("agent", &old)
        ))
        .next(
            cmd!("lnk agent start --agent <agent>"),
            "restart one with it",
        );
        if !in_terminal.is_empty() {
            still = still.why(prose!("One in a terminal restarts from that terminal."));
        }
        out.block(still);
    }
    if !failed.is_empty() {
        return Err(Report::error(sentence!(
            "{} didn't restart with the grants of {}.",
            names("agent", &failed),
            &harness
        )));
    }
    Ok(())
}

/// Says agent `agent` didn't restart after `change`, for `err`, which
/// says it's stopped, if it lost something ([`restarting::stopped_for`]).
fn failed_to_restart(out: &mut Out, agent: &str, change: Change, err: Report) {
    out.block(match change {
        Change::Took => restarting::warned(err),
        Change::Gave => Report::warning(sentence!("{} didn't restart.", Name::new("agent", agent)))
            .why(Sentence::adopt(&err.headline.to_string())),
    });
}

/// `kind` names as a list value.
fn names(kind: &'static str, names: &[String]) -> Value {
    Value::List(names.iter().map(|n| Name::new(kind, n).into()).collect())
}

/// Restarts agent `settings` with what it may do now, if it runs and you
/// say so (or gave `--yes`): in a terminal, said, since only its terminal
/// restarts it, and otherwise, how to restart it later.
pub(crate) async fn restart_agent(
    out: &mut Out,
    settings: &mut Settings,
    change: Change,
) -> Result<(), Report> {
    restart_agreed(out, settings, change, None).await
}

/// Whether you say agent `settings` restarts for what it's about to lose
/// (or gave `--yes`), asked before that's saved: a question left
/// unanswered changes nothing, and what's saved then holds at once. False
/// too where it has no service to restart.
fn agree(out: &mut Out, settings: &Settings) -> Result<bool, Report> {
    if service::foreground_running(&settings.name) || !restarts(&settings.name) {
        return Ok(false);
    }
    restart_now(out, &Name::new("agent", &settings.name), said_yes())
}

/// Whether agent `agent` is one to restart for a change: it has a service,
/// or a command cut short stopped it for what it lost.
fn restarts(agent: &str) -> bool {
    restarting::serves(agent) || losses::behind(agent)
}

/// Restarts agent `settings` where it lost something since it started, as
/// a command cut short leaves it: a removal given again finishes it. One
/// that's stopped has what it left running ended.
pub(crate) async fn catch_up(out: &mut Out, settings: &mut Settings) -> Result<(), Report> {
    match losses::behind(&settings.name) {
        true => restart_agent_now(out, settings, Change::Took).await,
        false => {
            restarting::end_left(std::slice::from_ref(&settings.name));
            Ok(())
        }
    }
}

/// [`restart_agent`] for a command whose help says it restarts a running
/// agent (`permission add` and `remove`, `model set`): restarted, never
/// asked, so the change holds at once.
pub(crate) async fn restart_agent_now(
    out: &mut Out,
    settings: &mut Settings,
    change: Change,
) -> Result<(), Report> {
    restart_agreed(out, settings, change, Some(true)).await
}

/// [`restart_agent_now`] once the agent's model was set. One in a terminal,
/// which only its terminal restarts, is told what it runs with until then.
/// `refused`: its key was replaced where its proxy adds it, whose route was
/// made for the key it started with, so each model call is refused.
pub(crate) async fn restart_agent_modelled(
    out: &mut Out,
    settings: &mut Settings,
    change: Change,
    refused: bool,
) -> Result<(), Report> {
    if service::foreground_running(&settings.name) {
        let change = restarting::change_of(&settings.name, change);
        let agent = Name::new("agent", &settings.name);
        let said = Report::warning(match refused {
            true => sentence!(
                "{} runs in a terminal, and its model's key changed, so its model calls are refused \
                 until you start it again there.",
                &agent
            ),
            false => in_terminal(&agent),
        });
        out.block(or_stop(said, change, &agent));
        return Ok(());
    }
    restart_agent_now(out, settings, change).await
}

/// That an agent in a terminal runs as it started.
fn in_terminal(agent: &Name) -> Sentence {
    sentence!(
        "{} runs in a terminal, so it runs with what it had until you start it again there.",
        agent
    )
}

/// `said` of an agent in a terminal, with how to stop it now if the
/// change took something away.
fn or_stop(said: Report, change: Change, agent: &Name) -> Report {
    match change {
        Change::Took => said.next(
            cmd!("lnk agent stop --agent {}", agent),
            "stop it, so it no longer has what you took away",
        ),
        Change::Gave => said,
    }
}

/// [`restart_agent`], where you answered whether it restarts (`agreed`,
/// [`agree`]'s) or are asked now (none).
pub(crate) async fn restart_agreed(
    out: &mut Out,
    settings: &mut Settings,
    change: Change,
    agreed: Option<bool>,
) -> Result<(), Report> {
    let change = restarting::change_of(&settings.name, change);
    let agent = Name::new("agent", &settings.name);
    if service::foreground_running(&settings.name) {
        out.block(match change {
            Change::Took => or_stop(
                Report::warning(sentence!(
                    "{} runs in a terminal, so it keeps some of what you took away until you start it again there.",
                    &agent
                ))
                .why(Sentence::adopt(STILL_HELD)),
                change,
                &agent,
            ),
            Change::Gave => Report::warning(in_terminal(&agent)),
        });
        return Ok(());
    }
    if !restarts(&settings.name) {
        // Nothing to start again, and what it left running loses it too.
        if change == Change::Took {
            restarting::end_left(std::slice::from_ref(&settings.name));
        }
        return Ok(());
    }
    settings
        .save()
        .map_err(|err| restarting::stopped_for(&settings.name, change, err.into()))?;
    // Asked first: a change shouldn't restart what you're talking to
    // unawares. `--yes` restarts it; with no terminal to ask, it waits.
    let agreed = match agreed {
        Some(agreed) => agreed,
        None => restart_now(out, &agent, said_yes())?,
    };
    if !agreed && change == Change::Took && !out.can_ask() {
        return Err(Report::error(sentence!(
            "{} keeps some of what you took away until it restarts.",
            &agent
        ))
        .why(prose!(
            "What you chose is saved. {} With no terminal to ask in, a restart needs {}.",
            STILL_HELD,
            Value::Command(cmd!("--yes"))
        ))
        .next(
            cmd!("lnk agent restart --agent {}", &agent),
            "restart it without that",
        ));
    }
    if !agreed {
        let restart = Value::Command(cmd!("lnk agent restart --agent {}", &agent));
        out.block(Note(match change {
            Change::Took => sentence!(
                "{} keeps some of what you took away until it restarts: {} restarts it.",
                &agent,
                restart
            ),
            Change::Gave => sentence!(
                "{} runs as it was until it restarts: {} restarts it.",
                &agent,
                restart
            ),
        }));
        return Ok(());
    }
    if change == Change::Gave && restarting::after_its_turn(out, settings)? {
        return Ok(());
    }
    out.block(Note(sentence!("Restarting {} with them.", &agent)));
    if change == Change::Took {
        restarting::lose(std::slice::from_ref(&settings.name));
    }
    restarting::restart_as(out, settings, change).await
}

/// Restarts agent `settings` for a tool given or taken, where that
/// `changed` it or it was asked about as `taking` it ([`taking`]); a
/// removal that found nothing to take ends as [`catch_up`] says.
pub(crate) async fn finish(
    out: &mut Out,
    settings: &mut Settings,
    change: Change,
    changed: bool,
    taking: Option<bool>,
) -> Result<(), Report> {
    match change {
        _ if changed || taking.is_some() => restart_agreed(out, settings, change, taking).await,
        Change::Took => catch_up(out, settings).await,
        Change::Gave => Ok(()),
    }
}

/// Whether `--yes` was given.
fn said_yes() -> bool {
    crate::permissions::YES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether to restart a running agent now: given `--yes`, or answered
/// yes in a terminal. With no terminal to ask in, it waits; so it does
/// asked by an agent's own tool, which the restart would end first.
fn restart_now(out: &mut Out, agent: &Name, yes: bool) -> Result<bool, Report> {
    if yes {
        return Ok(true);
    }
    Ok(out.can_ask()
        && !link_service::apart::inside()?
        && out.ask(Question::confirm(
            sentence!("Restart {} now, so it has the change?", agent),
            true,
        ))?)
}

/// Whether you say agent `agent` restarts without its `tool`, asked before
/// that goes ([`agree`]); none where it has no such
/// tool, nor lost anything since it started.
pub(crate) fn taking(out: &mut Out, agent: &Settings, tool: &str) -> Result<Option<bool>, Report> {
    if !crate::tools::has(agent, tool) && !losses::behind(&agent.name) {
        return Ok(None);
    }
    agree(out, agent).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change restarts a running agent only when you say so: `--yes`,
    /// or yes in a terminal. With no terminal, it isn't restarted.
    #[test]
    fn a_change_restarts_a_running_agent_only_when_asked() {
        let agent = Name::new("agent", "main");
        let (mut out, _) = Out::capture(false, &["lnk-agent", "tool", "add", "web"]);
        assert!(!restart_now(&mut out, &agent, false).unwrap());
        assert!(restart_now(&mut out, &agent, true).unwrap());
    }
}
