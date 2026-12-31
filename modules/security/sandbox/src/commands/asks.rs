//! `lnk sandbox question list` and `answer`: what a sandbox asks you.

use std::time::Duration;

use link_format::{Done, Elapsed, Foreign, Name, Out, Report, Text, cmd, prose, sentence};
use link_interactions::questions::Said;
use link_sandbox::bridges::asks;
use link_sandbox::cli::{self};
use link_sandbox_proxy::wire;

pub(crate) fn asks(
    out: &mut Out,
    cli::QuestionListArgs { json }: cli::QuestionListArgs,
) -> Result<Done, Report> {
    let waiting = asks::waiting(&wire::dir()?)?;
    if json {
        // A line each, as its readers parse it.
        for ask in &waiting {
            link_actions::answer::line::<link_sandbox_contract::spec::Question>(out, ask)?;
        }
        return Ok(Done::shown());
    }
    if waiting.is_empty() {
        out.block(Text(prose!("No questions are waiting.")));
    }
    for ask in &waiting {
        let left = ask.question.expires_at;
        let left = Duration::from_secs(left.saturating_sub(link_interactions::now()));
        out.block(Text(prose!(
            "Question {}, with {} left:",
            Name::new("question", &ask.response_code),
            Elapsed(left)
        )));
        out.block(asks::shown(ask));
    }
    let mut done = Done::shown();
    if waiting.is_empty() {
        return Ok(done.next(cmd!("lnk sandbox log show"), "see the calls on the wire"));
    }
    out.block(Text(prose!(
        "Each one is no if not answered in the time it has left."
    )));
    for ask in &waiting {
        done = done.next(
            cmd!(
                "lnk sandbox answer {} yes",
                Name::new("question", &ask.response_code)
            ),
            "allow it once; no refuses it",
        );
    }
    Ok(done)
}

pub(crate) fn answer(
    cli::SandboxAnswerArgs { id, answer }: cli::SandboxAnswerArgs,
) -> Result<Done, Report> {
    let yes = answer == cli::SandboxAnswerArgsAnswer::Yes;
    if yes && link_sandbox_contract::run_by_an_agents_tool() {
        return Err(Report::error(sentence!(
            "Only you say yes: answer in your connected chat or your own terminal."
        ))
        .exit(link_format::Exit::Usage)
        .next(cmd!("lnk sandbox question list"), "see what is waiting"));
    }
    let said = asks::answer(&wire::dir()?, &id, yes).map_err(|err| {
        Report::from(err).next(cmd!("lnk sandbox question list"), "see what is waiting")
    })?;
    let done = match said {
        Some(Said::Counted) if yes => sentence!("Allowed; awaiting source checks and application."),
        Some(Said::Counted) => return Ok(Done::success(sentence!("Refused."))),
        Some(Said::Unconfirmed(why)) => sentence!(
            "Your answer is saved, but Link couldn't read whether it came in time: {}.",
            Foreign::new(&why)
        ),
        over => {
            let why = match &over {
                Some(_) => asks::why_not(over.as_ref()),
                None => "no sandbox has one, or Link no longer keeps it",
            };
            return Err(Report::error(sentence!(
                "No question {} is waiting: {}.",
                Foreign::new(&id),
                Foreign::new(why)
            ))
            .next(cmd!("lnk sandbox question list"), "see what is waiting"));
        }
    };
    Ok(Done::success(done).next(cmd!("lnk sandbox log show"), "see what it did"))
}
