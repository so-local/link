//! `lnk agent start --all`: every agent here started, a few waited for at
//! once.

use link_agent::{
    cli::Starting,
    moved,
    settings::{self, Settings},
};
use link_format::{Done, Name, Note, Out, Report, Tail, Value, cmd, phrase, sentence};
use tokio::task::JoinSet;

use crate::creating::{Began, Starts, begin};
use crate::moving::{
    self,
    journal::Ending,
    there::{There, there},
};
use crate::status::{AgentState, fields, small_model_warning};

/// `starting_all.toml`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    at_once: usize,
}

impl Limits {
    fn here() -> Self {
        toml::from_str(include_str!("starting_all.toml")).expect("starting_all.toml reads")
    }
}

/// `lnk agent start --all`: every agent here, each started as its own
/// start would. What asks, installs or sets up is one agent at a time;
/// harnesses then answer side by side, [`Limits::at_once`] of them. One
/// that can't start says why, and the others go on.
pub(crate) async fn start_all(
    out: &mut Out,
    starting: &Starting,
    during_move: Option<&str>,
) -> Result<Done, Report> {
    let names = settings::names()?;
    let at_once = Limits::here().at_once;
    let mut tally = Tally::default();
    let mut waits = JoinSet::new();
    for name in &names {
        if waits.len() >= at_once {
            tally.next_answer(out, &mut waits).await;
        }
        match begin_named(out, name, starting, during_move).await {
            Ok((_, Began::Ended(done))) => tally.ended(out, done),
            Ok((agent, Began::Waits(started))) => {
                wait_for(&mut waits, agent, |agent| started.answered(agent));
            }
            Err(report) => tally.failed(out, name, report),
        }
    }
    while !waits.is_empty() {
        tally.next_answer(out, &mut waits).await;
    }
    tally.say(names.len())
}

/// `agent` waited for beside the others, until `answers` says whether it
/// answered.
fn wait_for(
    waits: &mut JoinSet<(Settings, Result<bool, Report>)>,
    agent: Settings,
    answers: impl FnOnce(&Settings) -> Result<bool, Report> + Send + 'static,
) {
    waits.spawn_blocking(move || {
        let answered = answers(&agent);
        (agent, answered)
    });
}

/// How every agent's start went.
#[derive(Default)]
struct Tally {
    running: Vec<Value>,
    failed: Vec<Value>,
    /// Why each failed, a line each.
    why: Vec<String>,
}

impl Tally {
    /// The next of `waits` to answer, or to give up.
    async fn next_answer(
        &mut self,
        out: &mut Out,
        waits: &mut JoinSet<(Settings, Result<bool, Report>)>,
    ) {
        let waiting = out.activity(match waits.len() {
            1 => phrase!("Waiting for 1 agent to answer"),
            many => phrase!("Waiting for {} agents to answer", many),
        });
        let next = waits.join_next().await;
        drop(waiting);
        match next {
            None => {}
            Some(Ok((agent, Ok(true)))) => match said(out, &agent) {
                Ok(()) => self.running.push(Name::new("agent", &agent.name).into()),
                Err(report) => self.failed(out, &agent.name, report),
            },
            Some(Ok((agent, Err(refused)))) => self.failed(out, &agent.name, refused),
            Some(Ok((agent, Ok(false)))) => {
                let shown = Name::new("agent", &agent.name);
                let report =
                    Report::error(sentence!("{} started but isn't answering yet.", &shown))
                        .next(cmd!("lnk agent log show --agent {}", &shown), "see why");
                self.failed(out, &agent.name, report);
            }
            Some(Err(err)) => {
                let report = Report::from(anyhow::Error::from(err).context("waiting for an agent"));
                self.failed(out, "an agent", report);
            }
        }
    }

    /// One whose start left nothing to wait for: what it ended on.
    fn ended(&mut self, out: &mut Out, done: Done) {
        if let Some(success) = done.success {
            out.block(Note(success.done));
        }
    }

    fn failed(&mut self, out: &mut Out, name: &str, report: Report) {
        self.why.push(format!("{name}: {}", report.headline));
        self.failed.push(Name::new("agent", name).into());
        out.block(report);
    }

    /// The end of a start of `all` agents.
    fn say(self, all: usize) -> Result<Done, Report> {
        if !self.failed.is_empty() {
            return Err(Report::error(sentence!(
                "{} of {} agents didn't start: {}.",
                self.failed.len(),
                all,
                Value::List(self.failed)
            ))
            .tail(Tail::last(&self.why.join("\n"), self.why.len()))
            .next(cmd!("lnk agent list"), "see each"));
        }
        if self.running.is_empty() {
            return Ok(Done::shown());
        }
        Ok(
            Done::success(sentence!("Running: {}.", Value::List(self.running)))
                .next(cmd!("lnk agent list"), "see each"),
        )
    }
}

/// What a start says of `agent`, which answers now.
fn said(out: &mut Out, agent: &Settings) -> Result<(), Report> {
    let running = fields(out, agent, None, AgentState::Running)?;
    out.block(running);
    if let Some(small) = small_model_warning(agent) {
        out.block(small);
    }
    Ok(())
}

/// Agent `name`'s start, of every agent's, up to its harness answering.
async fn begin_named(
    out: &mut Out,
    name: &str,
    starting: &Starting,
    during_move: Option<&str>,
) -> Result<(Settings, Began), Report> {
    let mut agent = Settings::resolve(Some(name))?;
    if let Some(there) = before(out, &agent, during_move, Ending::Start)? {
        return Ok((agent, Began::Ended(there)));
    }
    let began = begin(out, &mut agent, starting, Starts::Alone).await?;
    Ok((agent, began))
}

/// What comes before agent `agent`'s start, its own or every agent's.
/// Never while another move of it here has it paused midway. A move of it
/// cut off earlier is finished or taken back: finished, it answers where it
/// went, which is this start's success, never a refusal. And the key of a
/// box it left is revoked where that's still owed.
pub(crate) fn before(
    out: &mut Out,
    agent: &Settings,
    during_move: Option<&str>,
    ending: Ending,
) -> Result<Option<Done>, Report> {
    let Some(id) = agent.agent_id() else {
        return Ok(None);
    };
    moving::journal::check_start(id, &agent.name, during_move)?;
    if during_move.is_some() {
        moving::receiving::rest_of_home(out, agent)?;
        return Ok(None);
    }
    // Before its note is read, which says where it was lost.
    moving::journal::check_whole(id, &agent.name)?;
    moving::journal::recover_before_start(out, id, ending)?;
    if let Some(note) = moved::of_id(id)? {
        return moved_on(&agent.name, id, &note).map(Some);
    }
    // A return cut short here: what waited for it, put back first.
    moving::receiving::rest_of_home(out, agent)?;
    moving::buckets::revoke_before_start(out, id, &agent.name)?;
    Ok(None)
}

/// A start of agent `name` (`id`) that finished its move: it's where its
/// `note` says, on a box started there if it's stopped.
pub(crate) fn moved_on(name: &str, id: &str, note: &moved::Note) -> Result<Done, Report> {
    let on = Some(note.to.name.clone());
    if !note.to.cloud && matches!(there(&on, name, id), There::Stopped(_)) {
        // Another start of it there, as one typed there.
        let here = moving::journal::End::Here.place();
        moving::receiving::start_there(name, &here, &on, None).map_err(|err| {
            Report::from(err).next(
                cmd!("lnk agent start --agent {}", Name::new("agent", name)),
                "try again there",
            )
        })?;
    }
    let name = Name::new("agent", name);
    Ok(Done::success(sentence!(
        "{} runs on {}, where its move finished.",
        &name,
        note.place()
    ))
    .next(
        cmd!("lnk agent move here --agent {}", &name),
        "bring it back",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At least two at once, or one slow harness holds back the rest.
    #[test]
    fn a_few_start_at_once() {
        assert!(Limits::here().at_once > 1);
    }

    /// One whose provider refuses its key is never said to be running.
    #[tokio::test]
    async fn a_refused_key_is_a_start_that_failed() {
        let mut waits = JoinSet::new();
        wait_for(&mut waits, Settings::new("main"), |_| {
            Err(Report::error(sentence!("Refused.")))
        });
        let (mut out, _said) = Out::capture(false, &["lnk", "agent", "start"]);
        let mut tally = Tally::default();
        tally.next_answer(&mut out, &mut waits).await;
        assert!(tally.running.is_empty());
        assert_eq!(tally.failed.len(), 1);
    }

    /// Two agents that each answer only once the other is waited for too.
    #[tokio::test]
    async fn agents_are_waited_for_side_by_side() {
        let both = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut waits = JoinSet::new();
        for name in ["main", "cfo"] {
            let both = both.clone();
            wait_for(&mut waits, Settings::new(name), move |_| {
                both.wait();
                Ok(true)
            });
        }
        let mut answered = Vec::new();
        while let Some(next) = waits.join_next().await {
            let (agent, yes) = next.unwrap();
            assert!(yes.unwrap());
            answered.push(agent.name);
        }
        answered.sort();
        assert_eq!(answered, ["cfo", "main"]);
    }

    /// The end names each that failed with why, whatever was said between.
    #[test]
    fn the_end_says_which_failed_and_why() {
        let (mut out, _said) = Out::capture(false, &["agent", "start"]);
        let mut tally = Tally::default();
        tally.failed(
            &mut out,
            "main",
            Report::error(sentence!("It has no model.")),
        );
        tally.failed(
            &mut out,
            "cfo",
            Report::error(sentence!("It runs in a terminal.")),
        );
        let report = tally.say(3).unwrap_err();
        assert_eq!(
            report.headline.to_string(),
            "2 of 3 agents didn't start: main and cfo."
        );
        let lines: Vec<String> = report
            .tail
            .iter()
            .flat_map(|tail| tail.lines.iter().map(|line| line.as_str().to_owned()))
            .collect();
        assert_eq!(
            lines,
            ["main: It has no model.", "cfo: It runs in a terminal."]
        );
    }
}
