//! What the owner said of a call, until it's made or never is.
use super::*;

/// A call that doesn't go out, since its conversation is held.
#[derive(Debug)]
pub struct Stopped {
    pub holds: Holds,
    pub news: News,
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.holds {
            Holds::Stopped => "its conversation was stopped since its work was made",
            Holds::Paused => "its conversation is paused",
            Holds::Archived => "its conversation is archived",
            Holds::Deleting => "its conversation is being deleted",
            Holds::Lost => {
                "what was stopped or paused was lost, so only your owner's new messages \
                 go on until they send /work resume"
            }
            Holds::NotGiven => "no command gave the number its work says it was made under",
        };
        write!(f, "{what}, so nothing ran")
    }
}

impl std::error::Error for Stopped {}

/// A positive response still needs the source's fresh checks and one-shot
/// claim. Dropped unclaimed, its chats are told that nothing was done.
pub struct Reviewed {
    pub answer: Answer,
    pub(super) ending: Ending,
    pub(super) question: QuestionSet,
    pub(super) allowed: Option<Allowed>,
}
/// A call its owner allowed, not made yet.
pub(super) struct Allowed {
    pub(super) waiting: Waiting,
    pub(super) stops: Stops,
    /// The conversation it's made in and the work it's for, where known.
    pub(super) made: Option<(String, Work)>,
}
impl Reviewed {
    /// Preserve the owner's complete typed response, including a qualifying yes or comment.
    pub fn refusal(&self) -> String {
        if self.answer == Answer::Unanswered {
            return "The reviewed operation went unanswered: no owner answered before it expired."
                .into();
        }
        match serde_json::to_string(&self.ending.resolution(&self.question)) {
            Ok(resolution) => {
                format!("The reviewed operation was not authorized. Owner resolution: {resolution}")
            }
            Err(err) => format!(
                "The reviewed operation was not authorized; its resolution could not be read: {err:#}"
            ),
        }
    }
    /// The call, to be made now, once and at once: exactly `payload`, where
    /// its source still has the authority to and nothing here is stopped.
    pub fn claim(mut self, payload: &[u8], authority_current: bool) -> anyhow::Result<Application> {
        let allowed = self
            .allowed
            .take()
            .ok_or_else(|| anyhow::anyhow!("the reviewed operation was not allowed"))?;
        let refused = |waiting: Waiting, outcome: Outcome, why: String| {
            settle(waiting, outcome);
            Err(anyhow::anyhow!("the reviewed operation wasn't made: {why}"))
        };
        let never = |why: &str| Outcome::NeverMade { why: why.into() };
        if !authority_current {
            let why = "its sandbox was stopped or lost its access";
            return refused(allowed.waiting, never(why), why.into());
        }
        let out = match &allowed.made {
            None => allowed.stops.go_out_unnamed(),
            Some((conversation, work)) => match allowed.stops.go_out(conversation, *work) {
                Ok(Going::Out(out)) => Ok(out),
                Ok(Going::Held(holds, news)) => {
                    let stopped = Stopped { holds, news };
                    settle(allowed.waiting, never(&stopped.to_string()));
                    return Err(stopped.into());
                }
                Err(err) => Err(err),
            },
        };
        let out = match out {
            Ok(out) => out,
            Err(err) => {
                let outcome = never("Link couldn't read whether it was stopped");
                return refused(allowed.waiting, outcome, format!("{err:#}"));
            }
        };
        match allowed.waiting.start(payload, &out) {
            Ok(()) => Ok(Application {
                waiting: Some(Box::new(allowed.waiting)),
                out: Some(out),
            }),
            Err(why) => refused(allowed.waiting, why.outcome(), why.to_string()),
        }
    }
    /// Nothing was made of it, for this reason of Link's own.
    pub fn never_made(mut self, why: &str) {
        if let Some(allowed) = self.allowed.take() {
            settle(allowed.waiting, Outcome::NeverMade { why: why.into() });
        }
    }
}
impl Drop for Reviewed {
    fn drop(&mut self) {
        if let Some(allowed) = self.allowed.take() {
            let why = CALLER_LEFT.into();
            settle(allowed.waiting, Outcome::NeverMade { why });
        }
    }
}

/// Settles a question that's over. Its owner is told by whoever told them
/// of it; if this fails, the next sweep settles it.
pub(super) fn settle(waiting: Waiting, outcome: Outcome) {
    if let Err(err) = waiting.settle(outcome) {
        link_format::aside_failed("settle a question", &format!("{err:#}"));
    }
}

/// An approved call that's handed over, until what came of it is known.
/// Dropped unreported, nobody can say.
pub struct Application {
    waiting: Option<Box<Waiting>>,
    out: Option<Out>,
}
impl Drop for Application {
    fn drop(&mut self) {
        if let Some(waiting) = self.waiting.take() {
            settle(*waiting, Outcome::NotKnown);
        }
    }
}
impl Application {
    /// What keeps a stop waiting until the call is out, for whoever sends
    /// it to hold until it's sent.
    pub fn going_out(&mut self) -> Option<Out> {
        self.out.take()
    }
    pub fn report(mut self, outcome: EffectOutcome) -> anyhow::Result<()> {
        let outcome = match outcome {
            EffectOutcome::Applied { .. } => Outcome::Ran,
            EffectOutcome::Failed { reason } => Outcome::Failed { why: reason },
            EffectOutcome::Unknown { .. } => Outcome::NotKnown,
        };
        match self.waiting.take() {
            Some(waiting) => waiting.settle(outcome).map(drop),
            None => Ok(()),
        }
    }
}
