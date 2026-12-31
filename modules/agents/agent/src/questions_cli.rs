//! The owner's questions in their terminal: read, and answered.
use link_agent::{
    cli::QuestionListArgs as Questions,
    settings::{Settings, Several},
};
use link_connection_contract::questions as wording;
use link_format::{Done, Out, Report, Text, Verbatim};
use link_interactions::delivery::DeliveryEnvelope;
use link_interactions::questions::{How, Open, Questions as Files, Said, Settled, Shown};
use link_interactions::*;
use serde::Serialize;

const SURFACE: &str = "cli";

/// One question, as `--json` gives it.
#[derive(Default, Serialize)]
struct Reviewed {
    #[serde(skip_serializing_if = "Option::is_none")]
    envelope: Option<DeliveryEnvelope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resolution: Option<Resolution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<approval::EffectState>,
    /// What came of one that's over.
    #[serde(skip_serializing_if = "Option::is_none")]
    settled: Option<Box<Settled>>,
}

pub(crate) fn run(out: &mut Out, named: Option<&str>, args: &Questions) -> Result<Done, Report> {
    let agent = Several::chosen(out, Settings::resolve_without_keys(named))?;
    let files = Files::machine(&agent.key())?;
    let by = Ingress {
        actor: sources::owner(),
        route: format!("cli:{}", agent.name),
        surface: SURFACE.into(),
        input_kind: InputKind::Typed,
    };
    let Some(code) = &args.code else {
        let mut waiting = Vec::new();
        for open in files.list()? {
            if now() >= open.asked.question().expires_at {
                continue;
            }
            let envelope = open
                .ending()
                .and_then(|ending| ending.is_none().then(|| shown(&open, &by)).transpose());
            match envelope {
                Ok(envelope) => waiting.extend(envelope),
                Err(err) => {
                    let what = format!("read the question {}", open.code);
                    link_format::aside_failed(&what, &format!("{err:#}"));
                }
            }
        }
        if waiting.is_empty() && !args.json {
            out.block(Text("No questions are waiting.".into()));
        }
        for envelope in waiting {
            if args.json {
                link_actions::answer::line::<link_agent_spec::declared::LifeQuestionDelivery>(
                    out, &envelope,
                )?
            } else {
                show(out, &whole(&agent.name, &envelope));
            }
        }
        return Ok(Done::shown());
    };
    let reply = args.reply.as_deref();
    if let Some(open) = files.find(code)? {
        return one(out, args.json, &open, &by, &agent.name, reply);
    }
    if let Some(settled) = files.settled(&code.to_ascii_lowercase())? {
        return over(out, args.json, settled, reply);
    }
    Err(anyhow::anyhow!("no question has that response code").into())
}

/// `open` as this terminal shows it, whole.
fn shown(open: &Open, by: &Ingress) -> anyhow::Result<DeliveryEnvelope> {
    open.shown_on(&by.route, SURFACE, &render::text_capabilities())
}

/// The question in `envelope`, `agent`'s, and the command that answers it.
/// Its own lines are set in, since an agent wrote some of them.
fn whole(agent: &str, envelope: &DeliveryEnvelope) -> String {
    let how = link_agent::chat::answered_by(agent, envelope);
    let shown = link_connection_contract::rich::unmarked(&wording::shown(envelope));
    format!("{shown}\n{how}")
}

/// Shows `open`, and answers it with `reply` if there is one.
fn one(
    out: &mut Out,
    json: bool,
    open: &Open,
    by: &Ingress,
    agent: &str,
    reply: Option<&str>,
) -> Result<Done, Report> {
    let envelope = shown(open, by)?;
    if !json {
        show(out, &whole(agent, &envelope));
    }
    let ending = match reply {
        Some(text) => Some(answer(open, by, text)?),
        None => open.ending()?,
    };
    let question = open.asked.question();
    if json {
        out.reply_line(&Reviewed {
            resolution: ending.as_ref().map(|ending| ending.resolution(question)),
            effect: Some(match (&ending, &question.effect) {
                (Some(ending), _) => ending.allows(question),
                (None, approval::Effect::ReplyOnly) => approval::EffectState::None,
                (None, _) => approval::EffectState::Awaiting,
            }),
            envelope: Some(envelope),
            settled: None,
        });
    } else if let Some(ending) = ending {
        let said = match reply {
            Some(_) => wording::counted(question, ending.how),
            None => wording::over(&ending),
        };
        out.block(Text(link_format::Sentence::adopt(&said).into()));
    }
    Ok(Done::shown())
}

/// Answers `open` with `text`, or fails with why that didn't count.
fn answer(open: &Open, by: &Ingress, text: &str) -> anyhow::Result<questions::Ending> {
    let question = open.asked.question();
    let value = reply::parse(question, text, false, false, text == "/dismiss")?;
    let denies = questions::Ending {
        question: question.id.clone(),
        how: How::Answered {
            by: by.clone(),
            value: value.clone(),
            event: TransportEventId::new(link_files::random_token()?)
                .map_err(anyhow::Error::msg)?,
        },
        at: now(),
    }
    .allows(question)
        == approval::EffectState::Denied;
    if !denies && text != "/dismiss" && link_sandbox_contract::run_by_an_agents_tool() {
        return Err(link_agent::chat::only_the_owner());
    }
    let event = TransportEventId::new(link_files::random_token()?).map_err(anyhow::Error::msg)?;
    match open.answer(by.clone(), value.clone(), event.clone(), Shown::Here)? {
        Said::Counted => Ok(questions::Ending {
            question: question.id.clone(),
            how: How::Answered {
                by: by.clone(),
                value,
                event,
            },
            at: now(),
        }),
        Said::Ended(ending) => anyhow::bail!("{}", wording::over(&ending)),
        Said::Unclear => anyhow::bail!("{}", UNCLEAR),
        Said::Unconfirmed(why) => {
            anyhow::bail!("your answer is saved, and whether it counted can't be confirmed: {why}")
        }
    }
}

/// Shows what came of a question that's over, which takes no answer.
fn over(out: &mut Out, json: bool, settled: Settled, reply: Option<&str>) -> Result<Done, Report> {
    if reply.is_some() {
        return Err(anyhow::anyhow!("{}", wording::over(&settled.ending)).into());
    }
    if json {
        out.reply_line(&Reviewed {
            settled: Some(Box::new(settled)),
            ..Reviewed::default()
        });
    } else {
        show(out, &link_agent::bridge::became(&settled, now()));
    }
    Ok(Done::shown())
}

fn show(out: &mut Out, text: &str) {
    out.block(
        text.lines()
            .fold(Verbatim::new(), |block, line| block.line(line)),
    );
}
