//! An agent restarted for a change made to it. One that lost access never
//! runs on with what it had: where its restart fails, it's stopped.

pub(crate) use link_agent::losses::{serves, serves_each};
use link_agent::settings::Settings;
use link_agent::{losses, service};
use link_format::{Name, Out, Report, Sentence, cmd, sentence};

use crate::launching::{Started, launch};

mod later;
pub(crate) use later::{after_its_turn, stopped_since_asked, waited_for_turn};

/// What a change did to an agent it restarts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// It lost something: it never runs on as it was.
    Took,
    /// It lost nothing: where its restart fails, it runs on as it was.
    Gave,
}

/// What a restart of agent `agent` for `change` is to it: one that lost
/// something before and wasn't restarted since loses that now.
pub(crate) fn change_of(agent: &str, change: Change) -> Change {
    match losses::behind(agent) {
        true => Change::Took,
        false => change,
    }
}

/// The agents that lost something and had it: to start again, or to say.
#[derive(Debug, Default)]
pub(crate) struct Lost {
    /// Those stopped for it.
    pub(crate) stopped: Vec<String>,
    /// Those running in a terminal, which only it stops.
    pub(crate) in_terminal: Vec<String>,
}

impl Lost {
    /// Whether agent `agent` is one of them.
    pub(crate) fn has(&self, agent: &String) -> bool {
        self.stopped.contains(agent) || self.in_terminal.contains(agent)
    }

    /// These and `more`.
    pub(crate) fn join(&mut self, more: Lost) {
        self.stopped.extend(more.stopped);
        self.in_terminal.extend(more.in_terminal);
    }
}

/// Stops each of `agents` that has a service, as soon as what it lost is
/// saved ([`losses::losing`]): what its restart sets up can take minutes,
/// or never end, and it spends none of that running with what it had, nor
/// does a background command of its. One a command cut short stopped is
/// among them, to start again; one that didn't run stays so. One
/// that can't be stopped yet is tried again as it restarts, whose error
/// says so. Each is looked at as its turn comes, no start of it handing
/// anything over meanwhile: one started since is stopped as any that runs.
pub(crate) fn lose(agents: &[String]) -> Lost {
    let mut lost = Lost::default();
    for agent in agents {
        let _still = losses::still(agent);
        if service::foreground_running(agent) {
            lost.in_terminal.push(agent.clone());
        } else if serves(agent) || losses::behind(agent) {
            crate::stopping::stop_for_loss(agent);
            lost.stopped.push(agent.clone());
        } else {
            // Stopped already, however that was.
            crate::stopping::take_back(&Settings::load_to_stop(agent));
        }
    }
    lost
}

/// Ends what each of `agents` that's stopped left running: a command cut
/// short may have taken something from it, and this is its next. One that
/// runs, or is behind, is its restart's.
pub(crate) fn end_left(agents: &[String]) {
    for agent in agents {
        let _still = losses::still(agent);
        if !(service::foreground_running(agent) || serves(agent) || losses::behind(agent)) {
            crate::stopping::take_back(&Settings::load_to_stop(agent));
        }
    }
}

/// Starts agent `settings` again after `change`, up to its service's
/// start ([`launch`]). Everything a start checks and sets up comes before
/// it stops an old service, some of it in a home the agent writes: one
/// that lost something is stopped before this ([`lose`]), and an error
/// here is [`stopped_for`]'s.
pub(crate) async fn start_again(
    out: &mut Out,
    settings: &Settings,
    change: Change,
) -> Result<Option<Started>, Report> {
    let harness = settings.harness().to_string();
    launch(out, settings, &harness, false)
        .await
        .map_err(|err| stopped_for(&settings.name, change, err))
}

/// Restarts agent `agent` after `change`, waiting until it answers.
pub(crate) async fn restart(out: &mut Out, agent: &str, change: Change) -> Result<(), Report> {
    let settings =
        Settings::load(agent).map_err(|err| stopped_for(agent, change, Report::from(err)))?;
    restart_as(out, &settings, change).await
}

/// [`restart`], of the agent `settings` are.
pub(crate) async fn restart_as(
    out: &mut Out,
    settings: &Settings,
    change: Change,
) -> Result<(), Report> {
    let harness = settings.harness().to_string();
    if let Some(started) = start_again(out, settings, change).await? {
        started.answer(out, settings, &harness, None)?;
    }
    Ok(())
}

/// What `err`, which kept agent `agent` from starting again after
/// `change`, says: one that lost access is stopped first, however far its
/// start got, and `err` is why.
pub(crate) fn stopped_for(agent: &str, change: Change, mut err: Report) -> Report {
    if change == Change::Gave {
        return err;
    }
    let shown = Name::new("agent", agent);
    let mut why = match &err.why {
        Some(more) => format!("{} {more}", err.headline),
        None => err.headline.to_string(),
    };
    err.headline = match crate::stopping::end(&Settings::load_to_stop(agent)) {
        Ok(_) => sentence!(
            "{} is stopped, since it couldn't restart without what it lost.",
            &shown
        ),
        Err(left) => {
            why = format!("{why} {}", left.headline);
            err.next
                .push(cmd!("lnk agent stop --agent {}", &shown), "stop it");
            sentence!(
                "{} couldn't restart or be stopped, so it may still run with what it lost.",
                &shown
            )
        }
    };
    err.why = Some(Sentence::adopt(&why).into());
    err.next(
        cmd!("lnk agent start --agent {}", &shown),
        "start it once that's put right",
    )
}

/// `err`, of one agent of several restarted together, as a warning: the
/// command goes on to the others, and fails once it has tried each.
pub(crate) fn warned(mut err: Report) -> Report {
    err.kind = link_format::Kind::Warning;
    err
}
