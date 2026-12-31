//! Bound source operations reviewed through the shared interaction engine.
use link_interactions::{
    approval::*,
    delivery::DeliveryEnvelope,
    presence::Presences,
    questions::{Asked, Call, Ending, How, Looked, Open, Outcome, Questions, Said, Shown, Waiting},
    sources,
    stops::{Going, Holds, News, Number, Out, Stops, Work},
    *,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

mod answering;
mod reviewed;
mod turn;

pub use answering::{answer, answer_on_terminal, counts, shown, waiting, why_not};
use reviewed::{Allowed, settle};
pub use reviewed::{Application, Reviewed, Stopped};
use turn::Turn;

pub const MOST: Duration = Duration::from_secs(24 * 60 * 60);
/// The folder of the questions of sandboxes that run no agent. No agent's
/// ID is as short.
const NO_AGENT: &str = "sandbox";
/// What asks, as every surface reads it of a question.
const SOURCE: &str = "sandbox";
/// How often another program's lock is tried again, and a terminal looks
/// for new questions.
const POLL: Duration = Duration::from_millis(200);
const CALLER_LEFT: &str = "whoever asked for it left";
const CAPABILITY_LIMIT: &str = "Link doesn't check what the tool really does.";
/// Resource-owned proposal. Exact payload bytes, not the wording, bind dispatch.
#[derive(Clone, Debug)]
pub struct Proposal {
    /// The call's ID, as the harness that made it names it.
    pub call: Option<String>,
    /// The conversation it's made in, where its harness says.
    pub conversation: Option<String>,
    /// The number its work was made under: none for one that isn't a
    /// tool's call, which goes by the number when it's asked.
    pub number: Option<Number>,
    /// Whether it's made for its owner's own message.
    pub owners: bool,
    pub sandbox: String,
    pub agent: Option<link_sandbox_client::routes::Asking>,
    pub capability: String,
    pub details: Vec<String>,
    /// What else decides an answer, shown after who asks.
    pub notes: Vec<String>,
    pub payload: Vec<u8>,
    /// Who waits for its answer.
    left: Caller,
}

impl Proposal {
    pub fn sandbox(name: &str, capability: impl Into<String>, details: Vec<String>) -> Self {
        let capability = capability.into();
        Self {
            call: None,
            conversation: None,
            number: None,
            owners: true,
            sandbox: name.into(),
            agent: None,
            payload: capability.as_bytes().to_vec(),
            capability,
            details,
            notes: Vec::new(),
            left: Caller::default(),
        }
    }
    pub fn for_agent(mut self, agent: Option<&link_sandbox_client::routes::Asking>) -> Self {
        self.agent = agent.cloned();
        self
    }
    /// Whose questions this is one of: its agent's, by its ID, or those of
    /// every sandbox that runs none.
    fn asker(&self) -> &str {
        self.agent.as_ref().map_or(NO_AGENT, |agent| &agent.id)
    }
    /// The call as it can be given up. One its harness never named is
    /// named here, and is no other.
    fn called(&self) -> anyhow::Result<Call> {
        Ok(match (&self.conversation, &self.call) {
            (Some(conversation), Some(name)) => Call::named(conversation, name),
            _ => Call {
                conversation: self.conversation.clone(),
                log: format!("sandbox:{}", self.sandbox),
                id: link_files::random_token()?,
            },
        })
    }
    pub fn review(&self) -> PermissionReview {
        PermissionReview {
            capability: self.capability.clone(),
            targets: vec![self.sandbox.clone()],
            lifetime: ONCE.into(),
            consequences: [&self.notes[..], &[CAPABILITY_LIMIT.into()]].concat(),
            requester_reason: None,
            exact_operation: self.details.join("\n\n"),
        }
    }
    pub fn text(&self) -> String {
        render::escaped(&format!(
            "{} wants to {}.\n\n{}",
            self.sandbox,
            self.capability,
            [&self.details[..], &self.notes].concat().join("\n\n")
        ))
    }
}

pub fn timeout() -> Duration {
    if cfg!(test) {
        Duration::from_secs(2)
    } else {
        crate::settings::get().ask_wait
    }
}
/// The setting that says how long a question waits: an agent's spec's,
/// else the sandbox's own.
pub fn wait_setting(an_agents: bool) -> &'static str {
    match an_agents {
        true => "[connections] ask_wait",
        false => "the sandbox setting ask_wait",
    }
}

pub fn wait_of(asking: Option<&link_sandbox_client::routes::Asking>) -> Duration {
    asking
        .map(|a| Duration::from_secs(a.wait_secs).clamp(Duration::from_secs(1), MOST))
        .unwrap_or_else(timeout)
}
/// The machine's approvals ([`Hidden::Approvals`]), in the installation
/// folder whose sandboxes folder ([`Hidden::Sandboxes`]) is `dir`, as the
/// bridge's settings or this process's own place it. Refused for a `dir`
/// that is no installation folder's sandboxes folder: questions and stops
/// of its own would be read by no other surface.
///
/// [`Hidden::Approvals`]: link_files::layout::Hidden::Approvals
/// [`Hidden::Sandboxes`]: link_files::layout::Hidden::Sandboxes
pub fn approvals(dir: &Path) -> anyhow::Result<PathBuf> {
    let machine = installation(dir)?;
    Ok(link_files::layout::Hidden::Approvals.at(machine))
}

/// The installation folder whose sandboxes folder is `dir`.
pub fn installation(dir: &Path) -> anyhow::Result<&Path> {
    use link_files::layout::Hidden;
    let depth = Path::new(Hidden::Sandboxes.relative()).components().count();
    dir.ancestors()
        .nth(depth)
        .filter(|machine| Hidden::Sandboxes.at(machine) == dir)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "{} isn't an installation folder's sandboxes folder, so it has no interaction \
                 store",
                dir.display()
            )
        })
}

/// Where the owner can be asked, in the [`approvals`] of `dir`.
pub fn presences(dir: &Path) -> anyhow::Result<Presences> {
    Ok(Presences::at(approvals(dir)?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allowed,
    Refused,
    Unanswered,
    Unasked,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    Always,
    IfAnswered,
}

pub trait Dialog: Sync {
    fn show(
        &self,
        text: &str,
        desktop: &[(String, String)],
        wait: Duration,
        cancel: &AtomicBool,
    ) -> Option<Answer>;
    /// The owner's answer to `envelope`, shown by way of a file in `dir`.
    fn response(
        &self,
        _dir: &Path,
        envelope: &DeliveryEnvelope,
        desktop: &[(String, String)],
        wait: Duration,
        cancel: &AtomicBool,
    ) -> Option<ResponseValue> {
        match self.show(&render::shown(envelope), desktop, wait, cancel)? {
            Answer::Allowed => Some(yes_or_no(envelope, true)),
            Answer::Refused => Some(yes_or_no(envelope, false)),
            _ => None,
        }
    }
}
/// A plain yes or no to `envelope`.
fn yes_or_no(envelope: &DeliveryEnvelope, yes: bool) -> ResponseValue {
    ResponseValue::Submit(SetSubmission {
        answers: std::collections::BTreeMap::from([(
            envelope.question.questions[0].id.clone(),
            ItemAnswer::Confirmation { yes },
        )]),
        comment: None,
    })
}
pub struct Desktop;
impl Dialog for Desktop {
    fn show(&self, _: &str, _: &[(String, String)], _: Duration, _: &AtomicBool) -> Option<Answer> {
        None
    }
    fn response(
        &self,
        dir: &Path,
        envelope: &DeliveryEnvelope,
        desktop: &[(String, String)],
        _: Duration,
        cancel: &AtomicBool,
    ) -> Option<ResponseValue> {
        if cfg!(test) {
            return None;
        }
        let answered = native::answered(envelope, dir, &native::Session(desktop), &|| {
            cancel.load(Ordering::Relaxed)
        });
        // Another surface may still answer it.
        answered.unwrap_or_else(|err| {
            link_format::aside_failed("ask on the desktop", &format!("{err:#}"));
            None
        })
    }
}

/// Who waits on a call, and may leave while its owner is asked.
#[derive(Clone, Default)]
struct Caller(Arc<Mutex<Leaving>>);
#[derive(Default)]
struct Leaving {
    left: bool,
    waker: Option<watch::Waker>,
}
impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller")
            .field("left", &self.has_left())
            .finish()
    }
}
impl Caller {
    fn state(&self) -> std::sync::MutexGuard<'_, Leaving> {
        // Nothing here is left half changed by a thread that ends.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Nobody waits on the call any more, so its question ends and it's
    /// never made. Too late for one that's been handed over.
    fn leave(&self) {
        let mut state = self.state();
        state.left = true;
        if let Some(waker) = &state.waker {
            waker.wake();
        }
    }
    fn waits_with(&self, waker: watch::Waker) {
        let mut state = self.state();
        if state.left {
            waker.wake();
        }
        state.waker = Some(waker);
    }
    fn has_left(&self) -> bool {
        self.state().left
    }
    /// It, leaving as what's returned is dropped.
    fn until_dropped(&self) -> impl Drop + Send + use<> {
        struct Leaves(Caller);
        impl Drop for Leaves {
            fn drop(&mut self) {
                self.0.leave();
            }
        }
        Leaves(self.clone())
    }
}

/// Asks `proposal` once its sandbox's turn comes, and waits for its answer,
/// until its caller has `gone`: then it asks nothing, or its question goes
/// with it. It returns once the thread that asked is done, so a call holds
/// its place on the bridge for as long as it holds a thread. Dropped, its
/// caller has left too.
pub async fn ask(
    dir: &Path,
    proposal: Proposal,
    desktop: Vec<(String, String)>,
    waits: Waits,
    wait: Duration,
    gone: impl Future<Output = ()>,
) -> anyhow::Result<Reviewed> {
    let _waits = proposal.left.until_dropped();
    let left = proposal.left.clone();
    tokio::pin!(gone);
    let turn = tokio::select! {
        biased;
        () = &mut gone => anyhow::bail!(CALLER_LEFT),
        turn = Turn::of(dir, &proposal.sandbox, proposal.conversation.as_deref()) => turn?,
    };
    let dir = dir.to_owned();
    let mut asked = tokio::task::spawn_blocking(move || {
        // Held until its question is closed, whoever has left.
        let _turn = turn;
        ask_with(&Desktop, &dir, &proposal, &desktop, waits, wait)
    });
    tokio::select! {
        biased;
        () = &mut gone => {
            left.leave();
            // A yes that came as it left is dropped, which settles it.
            asked.await??;
            anyhow::bail!(CALLER_LEFT)
        }
        asked = &mut asked => asked?,
    }
}

/// Asks `proposal`, in its sandbox's turn ([`Turn`]).
fn ask_with(
    dialog: &dyn Dialog,
    dir: &Path,
    proposal: &Proposal,
    desktop: &[(String, String)],
    waits: Waits,
    wait: Duration,
) -> anyhow::Result<Reviewed> {
    let presences = presences(dir)?;
    let approvals = presences.approvals();
    let asker = proposal.asker();
    let questions = Questions::of(approvals, asker)?;
    // A sandbox that runs no agent has no bridge to settle what a program
    // that ended left.
    questions.sweep()?;
    let call = proposal.called()?;
    let stops = Stops::of(approvals, asker)?;
    // A stop from here on is of this call too.
    let asked_at = stops.make()?.number;
    let number = proposal.number.unwrap_or(asked_at);
    let made = call.conversation.clone().map(|conversation| {
        let owners = proposal.owners;
        (conversation, Work { number, owners })
    });
    // Looked at last: a question nobody waits for would push another out of
    // those kept.
    anyhow::ensure!(!proposal.left.has_left(), CALLER_LEFT);
    let mut waiting = questions.ask_once(Asked::of_call(question(proposal, wait)?, call))?;
    let waker = waiting.waker();
    proposal.left.waits_with(waker.clone());
    let envelope = questions.find(waiting.code())?.and_then(|open| {
        // One too long for a dialog is answered elsewhere.
        open.shown_on("native:owner", "native", &native::capabilities())
            .ok()
    });
    let desktop = link_sandbox_route::desktop::only_desktop(desktop);
    let alone = waits == Waits::IfAnswered && !anyone_there(&presences, proposal)?;
    let (over, nobody) = (AtomicBool::new(false), AtomicBool::new(false));
    let ending = std::thread::scope(|scope| -> anyhow::Result<Ending> {
        scope.spawn(|| {
            let value = envelope.as_ref().and_then(|envelope| {
                dialog
                    .response(approvals, envelope, &desktop, wait, &over)
                    .map(|value| (envelope, value))
            });
            match value {
                Some((envelope, value)) => {
                    let what = "take the answer given in the dialog";
                    match submit(&questions, envelope, value) {
                        // The dialog has closed, so it's said on the log.
                        Ok(said) if !counts(&said) => {
                            link_format::aside_failed(what, &why_not(said.as_ref()));
                        }
                        Ok(_) => {}
                        Err(err) => link_format::aside_failed(what, &format!("{err:#}")),
                    }
                }
                None if alone => {
                    nobody.store(true, Ordering::Relaxed);
                    waker.wake();
                }
                None => {}
            }
        });
        let ended = (|| {
            loop {
                if let Some(ending) = waiting.wait()? {
                    return Ok(ending);
                }
                if proposal.left.has_left() {
                    return waiting.end(How::CallerLeft);
                }
                if nobody.load(Ordering::Relaxed) {
                    return waiting.end(How::TimedOut);
                }
            }
        })();
        // Its dialog closes, however the wait went.
        over.store(true, Ordering::Relaxed);
        ended
    })?;
    let question = waiting.asked().question().clone();
    let answer = match &ending.how {
        _ if ending.is_yes(&question) => Answer::Allowed,
        How::TimedOut if nobody.load(Ordering::Relaxed) => Answer::Unasked,
        How::TimedOut => Answer::Unanswered,
        _ => Answer::Refused,
    };
    let allowed = match answer {
        Answer::Allowed => Some(Allowed {
            waiting,
            stops,
            made,
        }),
        _ => {
            let why = match &ending.how {
                How::Answered { .. } => "your answer wasn't a plain yes",
                how => how.why(),
            };
            settle(waiting, Outcome::NeverMade { why: why.into() });
            None
        }
    };
    Ok(Reviewed {
        answer,
        ending,
        question,
        allowed,
    })
}

/// The question that asks for `proposal`, for `wait`.
fn question(proposal: &Proposal, wait: Duration) -> anyhow::Result<QuestionSet> {
    let review = proposal.review();
    let mut requester = sources::requester(
        SOURCE,
        // A sandbox runs for this machine's owner, and asks as them.
        link_interactions::OWNER,
        &proposal.sandbox,
    )?;
    requester.routing_agent = proposal.agent.as_ref().map(|agent| agent.agent.clone());
    requester.tool_call = proposal.call.clone();
    let operation = sources::operation(
        requester.source.clone(),
        &proposal.payload,
        &review,
        Scope::OperationOnce,
    )?;
    let draft = sources::confirmation(
        proposal.capability.clone(),
        ALLOW_ONCE.into(),
        operation.id.to_string(),
        wait,
    );
    sources::question(
        requester,
        sources::owner(),
        DomainId::new("tool.operation").map_err(anyhow::Error::msg)?,
        draft,
        Effect::Authorize(Box::new(operation)),
        Some(review),
        now(),
    )
}

/// Whether a surface that can answer is present: a terminal the sandbox
/// was started from, or its agent's owner, on the chats its bridge asks on
/// (`agent:`) or in a turn a person started and waits on, such as `lnk
/// agent chat send` (`turn:`), whose questions `lnk agent question list`
/// answers.
fn anyone_there(presences: &Presences, proposal: &Proposal) -> anyhow::Result<bool> {
    let mut keys = vec![format!("sandbox:{}", proposal.sandbox)];
    if let Some(agent) = &proposal.agent {
        keys.extend(["agent", "turn"].map(|kind| format!("{kind}:{}", agent.agent)));
    }
    for key in keys {
        if !presences.active_routes(&key)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Answers `envelope`, one of `questions`, just shown whole here. `None` if
/// there's no such question any more.
fn submit(
    questions: &Questions,
    envelope: &DeliveryEnvelope,
    value: ResponseValue,
) -> anyhow::Result<Option<Said>> {
    let by = Ingress {
        actor: sources::owner(),
        route: envelope.delivery.route.clone(),
        surface: envelope.delivery.surface.clone(),
        input_kind: InputKind::Typed,
    };
    let event = TransportEventId::new(link_files::random_token()?).map_err(anyhow::Error::msg)?;
    let code = &envelope.response_code;
    questions.answer(code, by, value, event, Shown::Here)
}

#[cfg(test)]
pub(in crate::bridges) mod tests;
