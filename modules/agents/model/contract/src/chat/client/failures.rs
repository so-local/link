//! Why a model request failed, by kind, and what an attempt that failed
//! had used.

use super::*;

/// The model wasn't reached: its runtime refused the connection, or
/// answered nothing within the time it was given. Nothing of an answer
/// went out.
#[derive(Debug)]
pub struct Unreached(pub String);

impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "reaching the model: {}", self.0)
    }
}

impl std::error::Error for Unreached {}

/// `err` and what caused it, each after a colon: the HTTP client's own
/// words are only "error sending request", the same for a refused
/// connection, one closed before its answer, or a timeout.
pub fn with_causes(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut cause = err.source();
    while let Some(err) = cause {
        let more = err.to_string();
        if !text.ends_with(&more) {
            text = format!("{text}: {more}");
        }
        cause = err.source();
    }
    text
}

/// The model refused the prompt as longer than its window.
#[derive(Debug)]
pub struct TooLong(pub String);

impl std::fmt::Display for TooLong {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TooLong {}

/// The model's provider refused the request as more bytes than it takes at
/// once (413), whatever its tokens: one with fewer images and documents may
/// be taken.
#[derive(Debug)]
pub struct TooLarge(pub String);

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TooLarge {}

/// Why a model's provider didn't take a request it could take later: over
/// its rate limit (429), busy (503, Anthropic's 529, an overloaded event)
/// or failing (any other 5xx). A fallback model may answer each instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    RateLimited,
    Busy,
    Failing,
}

impl Unavailable {
    /// Its kind on the wire.
    pub fn kind(self) -> Failure {
        match self {
            Unavailable::RateLimited => Failure::RateLimited,
            Unavailable::Busy => Failure::Overloaded,
            Unavailable::Failing => Failure::Failing,
        }
    }

    /// The one `kind` is, if it's one.
    pub fn of(kind: Failure) -> Option<Self> {
        match kind {
            Failure::RateLimited => Some(Unavailable::RateLimited),
            Failure::Overloaded => Some(Unavailable::Busy),
            Failure::Failing => Some(Unavailable::Failing),
            _ => None,
        }
    }
}

/// The model's provider answered unavailable, as `why` says, before
/// anything of an answer went out. Shown as `message`; `said` is what the
/// provider said, for the agent's log.
#[derive(Debug)]
pub struct Overloaded {
    pub why: Unavailable,
    pub message: String,
    pub said: Option<String>,
    /// What it says of the account's limit.
    pub limited: Limited,
    /// What the attempt used before it failed, where its provider
    /// reported any (a stream that failed after its usage came).
    pub tokens: Option<Tokens>,
}

impl Overloaded {
    /// The provider's own words, `said`, shown as they are.
    pub fn said(why: Unavailable, said: String) -> Self {
        Self {
            why,
            message: said.clone(),
            said: Some(said),
            limited: Limited::default(),
            tokens: None,
        }
    }
}

impl std::fmt::Display for Overloaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Overloaded {}

/// The model's provider refused the request as its account can't pay for
/// it, before anything of an answer went out. Shown as `message`;
/// `said` is what the provider said, for the agent's log.
#[derive(Debug)]
pub struct NoCredit {
    pub message: String,
    pub said: Option<String>,
    /// Which limit is used up, and until when.
    pub limited: Limited,
}

impl std::fmt::Display for NoCredit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for NoCredit {}

/// No host of the model keeps the owner's data rule: OpenRouter has none,
/// or the direct provider's terms break it ([`crate::policy::refused`]).
/// Nothing of the prompt went out, and the request is never sent again
/// without the rule.
#[derive(Debug)]
pub struct NoHost(pub String);

impl std::fmt::Display for NoHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NoHost {}

/// Whether OpenRouter's answer says no host of the model keeps the data
/// rule it was asked for: a 404 naming the data policy.
pub fn no_host(provider: &str, status: u16, why: &str) -> bool {
    provider == "openrouter" && status == 404 && why.to_ascii_lowercase().contains("data policy")
}

/// Whether `err` is a file this process may not read.
pub(super) fn hidden(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|err| err.kind() == std::io::ErrorKind::PermissionDenied)
    })
}

/// What the model's provider said when it didn't answer, as `error`
/// carries it for the agent's log: an [`Overloaded`]'s or a
/// [`NoCredit`]'s, else nothing.
pub fn said(error: &anyhow::Error) -> Option<&str> {
    if let Some(error) = error.downcast_ref::<Overloaded>() {
        return error.said.as_deref();
    }
    error
        .downcast_ref::<NoCredit>()
        .and_then(|error| error.said.as_deref())
}

/// The refusal `error` is, for whoever tells a person: of the account, the
/// key, the model or the request's size. None for a failure of another
/// kind, and for a busy model that says nothing of the account, which may
/// be a runtime on this machine.
pub fn refusal(error: &anyhow::Error) -> Option<Refusal> {
    let busy = error.downcast_ref::<Overloaded>();
    let (kind, limited) = if let Some(busy) = busy.filter(|busy| !busy.limited.is_empty()) {
        (busy.why.kind(), busy.limited)
    } else if let Some(spent) = error.downcast_ref::<NoCredit>() {
        (Failure::NoCredit, spent.limited)
    } else {
        let kind = match () {
            () if error.is::<ModelGone>() => Failure::ModelGone,
            () if error.is::<Unauthorized>() => Failure::Unauthorized,
            () if error.is::<TooLarge>() => Failure::TooLarge,
            () if error.is::<TooLong>() => Failure::TooLong,
            () => return None,
        };
        (kind, Limited::default())
    };
    let mut refusal = Refusal::new(kind, limited);
    refusal.said = said(error).and_then(refusal::own_words);
    Some(refusal)
}

/// The model's provider refused the key it was sent, HTTP 401, before
/// anything of an answer went out: a key the owner hands over again,
/// never a request to change.
#[derive(Debug)]
pub struct Unauthorized(pub String);

impl std::fmt::Display for Unauthorized {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unauthorized {}

/// The model's provider has no such model, or not for the key it was sent,
/// before anything of an answer went out.
#[derive(Debug)]
pub struct ModelGone(pub String);

impl std::fmt::Display for ModelGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModelGone {}

/// The model's provider answered with any other refusal than those
/// above, before anything of an answer went out: the request wasn't run.
#[derive(Debug)]
pub struct Declined {
    pub why: String,
    /// Its HTTP status and error code ([`refusal::cause`]), where it's a
    /// provider's answer.
    pub cause: Option<String>,
}

impl std::fmt::Display for Declined {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Declined {}

/// The error of a request refused as `kind`, before anything of an answer
/// went out: shown as `message`.
pub(super) fn refused(
    kind: Failure,
    message: String,
    said: Option<String>,
    limited: Limited,
) -> anyhow::Error {
    if let Some(why) = Unavailable::of(kind) {
        return Overloaded {
            why,
            message,
            said,
            limited,
            tokens: None,
        }
        .into();
    }
    match kind {
        Failure::Unreached => Unreached(message).into(),
        Failure::TooLong => TooLong(message).into(),
        Failure::TooLarge => TooLarge(message).into(),
        Failure::NoCredit => NoCredit {
            message,
            said,
            limited,
        }
        .into(),
        Failure::ModelGone => ModelGone(message).into(),
        Failure::Unauthorized => Unauthorized(message).into(),
        Failure::DataRule => NoHost(message).into(),
        // A bad request, over a file it holds perhaps: asked again without.
        _ => Declined {
            why: message,
            cause: None,
        }
        .into(),
    }
}

/// The answer stopped after some of its text went out, as `kind`: its
/// provider failed partway ([`Failure::Overloaded`]), the stream dropped
/// ([`Failure::Unreached`]) or it passed the most an answer may be
/// ([`Failure::TooLong`]). Never [`Unreached`], [`TooLong`] or
/// [`Overloaded`], which say nothing went out, so no caller asks again
/// and repeats what was said.
#[derive(Debug)]
pub struct CutShort {
    pub kind: Failure,
    pub why: String,
    /// What the attempt used before it stopped, where its provider
    /// reported any.
    pub tokens: Option<Tokens>,
}

impl std::fmt::Display for CutShort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for CutShort {}

/// An answer's stream failed before any of its text went out, after its
/// provider reported some of its usage: `err`, with the tokens it used.
/// Said as `err` is.
#[derive(Debug)]
pub struct Halted {
    pub err: anyhow::Error,
    pub tokens: Tokens,
}

impl std::fmt::Display for Halted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.err, f)
    }
}

impl std::error::Error for Halted {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.err.source()
    }
}

/// Whether `err` is a provider's refusal of the request itself
/// ([`Declined`]), with what it used or not.
pub fn declined(err: &anyhow::Error) -> bool {
    let halted = err.downcast_ref::<Halted>();
    err.is::<Declined>() || halted.is_some_and(|halted| halted.err.is::<Declined>())
}

/// The tokens the attempt that failed with `err` used, where its
/// provider reported any: a [`CutShort`]'s, an [`Overloaded`]'s or a
/// [`Halted`]'s.
pub fn used(err: &anyhow::Error) -> Option<&Tokens> {
    if let Some(cut) = err.downcast_ref::<CutShort>() {
        return cut.tokens.as_ref();
    }
    if let Some(busy) = err.downcast_ref::<Overloaded>() {
        return busy.tokens.as_ref();
    }
    err.downcast_ref::<Halted>().map(|halted| &halted.tokens)
}

/// `err`, which stopped an answer as `kind`: a [`CutShort`] once some of
/// its text went out (`began`), else `err` as it was; either with what
/// it used, where its provider reported any of `tokens`.
pub(super) fn stopped(
    began: bool,
    kind: Failure,
    err: anyhow::Error,
    tokens: &Tokens,
) -> anyhow::Error {
    if began {
        let tokens = tokens.reported().then(|| tokens.clone());
        return CutShort {
            kind,
            why: format!("the answer was cut short: {err:#}"),
            tokens,
        }
        .into();
    }
    spent(err, tokens.clone())
}

/// `err`, of an attempt nothing of whose answer went out, with the
/// `tokens` it used, where its provider reported any.
pub(super) fn spent(err: anyhow::Error, tokens: Tokens) -> anyhow::Error {
    if !tokens.reported() {
        return err;
    }
    match err.downcast::<Overloaded>() {
        Ok(busy) => Overloaded {
            tokens: Some(tokens),
            ..busy
        }
        .into(),
        Err(err) => Halted { err, tokens }.into(),
    }
}
