//! Model protocol client and provider mappings shared by the bridge and standalone callers.
use super::*;
use anyhow::{anyhow, bail};
use link_format::WithinExt;
use serde_json::json;
use std::time::Instant;
use tokio::sync::mpsc;
mod bodies;
mod reply;
use super::lines::SseLines;
pub use crate::context::Api;
pub use bodies::{
    anthropic_body, anthropic_url, api, models_url, openai_base, openai_body, openai_url,
    responses_body, responses_url,
};
pub use reply::Reply;
pub mod canonical;
pub mod heard;
/// An endpoint supplied by the caller's grant, never by a model/chat request.
#[derive(Debug, Default)]
pub struct Model {
    pub provider: String,
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub api_key: link_secretive::Secret,
}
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

    /// Which a provider's HTTP `status` says, if it says one.
    pub fn of_status(status: u16) -> Option<Self> {
        match status {
            429 => Some(Unavailable::RateLimited),
            503 | 529 => Some(Unavailable::Busy),
            500..=599 => Some(Unavailable::Failing),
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
}

impl Overloaded {
    /// The provider's own words, `said`, shown as they are.
    pub fn said(why: Unavailable, said: String) -> Self {
        Self {
            why,
            message: said.clone(),
            said: Some(said),
        }
    }
}

impl std::fmt::Display for Overloaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Overloaded {}

/// The model's provider refused the request as its account has no credit
/// left, before anything of an answer went out. Shown as `message`;
/// `said` is what the provider said, for the agent's log.
#[derive(Debug)]
pub struct NoCredit {
    pub message: String,
    pub said: Option<String>,
}

impl std::fmt::Display for NoCredit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for NoCredit {}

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

/// `no_credit.toml`: the statuses and words of a refusal that says the
/// account has no credit left.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Credit {
    statuses: Vec<u16>,
    words: Vec<String>,
}

/// Whether a refusal with `status` and its provider's `why` says the
/// account has no credit left.
fn no_credit(status: u16, why: &str) -> bool {
    static CREDIT: std::sync::LazyLock<Credit> = std::sync::LazyLock::new(|| {
        toml::from_str(include_str!("client/no_credit.toml")).expect("no_credit.toml is a Credit")
    });
    let why = why.to_lowercase();
    CREDIT.statuses.contains(&status) && CREDIT.words.iter().any(|word| why.contains(word))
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

/// The model's provider answered 402, payment required, before anything
/// of an answer went out: the account the key bills is out of credit, a
/// refusal its owner settles with the provider, never a key to hand over
/// again or a request to change.
#[derive(Debug)]
pub struct OutOfCredit(pub String);

impl std::fmt::Display for OutOfCredit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OutOfCredit {}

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
}

impl std::fmt::Display for CutShort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for CutShort {}

/// `err`, which stopped an answer as `kind`: a [`CutShort`] once some of
/// its text went out (`began`), else `err` as it was.
fn stopped(began: bool, kind: Failure, err: anyhow::Error) -> anyhow::Error {
    match began {
        true => CutShort {
            kind,
            why: format!("the answer was cut short: {err:#}"),
        }
        .into(),
        false => err,
    }
}

/// Asks `model` to answer `prompt`, sending each piece of its text to
/// `pieces` as it comes, the first after a blank line when `separate`
/// (text went out before it this turn); the answer, as an event to keep
/// (its `seq` for the caller to set, and its calls' ids when the
/// provider gave none).
pub async fn answer(
    client: &reqwest::Client,
    model: &Model,
    prompt: &Prompt<'_>,
    pieces: &mpsc::Sender<String>,
    separate: bool,
    cancelled: tokio::sync::watch::Receiver<bool>,
) -> anyhow::Result<Answered> {
    answer_within(client, model, prompt, pieces, separate, cancelled, None).await
}

/// [`answer`], [`Unreached`] when the model's runtime refuses the
/// connection or, with `first`, sends nothing back within it; [`TooLong`]
/// when it refuses the prompt as past its window; [`Unauthorized`] when
/// its provider refuses the key; [`OutOfCredit`] when it answers 402;
/// [`Overloaded`] when its provider answers 429 or a 5xx.
pub async fn answer_within(
    client: &reqwest::Client,
    model: &Model,
    prompt: &Prompt<'_>,
    pieces: &mpsc::Sender<String>,
    mut separate: bool,
    mut cancelled: tokio::sync::watch::Receiver<bool>,
    first: Option<std::time::Duration>,
) -> anyhow::Result<Answered> {
    let Some(name) = model.name.clone() else {
        return Err(link_format::refused(anyhow!(
            "no model named for {} (lnk agent start --model.default)",
            model.provider
        )));
    };
    let api = api(&model.provider);
    let (url, body) = match api {
        Api::Anthropic => (anthropic_url(model), anthropic_body(&name, prompt)),
        Api::Responses => (responses_url(model)?, responses_body(&name, prompt)),
        _ => (
            openai_url(model)?,
            openai_body(&name, &model.provider, prompt),
        ),
    };
    let mut request = client.post(&url).header("content-type", "application/json");
    if api == Api::Anthropic && body.get("speed").is_some() {
        request = request.header("anthropic-beta", super::FAST_BETA);
    }
    let request = authorized(request.body(serde_json::to_vec(&body)?), model);
    let started = Instant::now();
    let sent = match first {
        Some(first) => tokio::time::timeout(first, request.send())
            .await
            .map_err(|_| Unreached(format!("nothing back within {}s", first.as_secs())))?,
        None => request.send().await,
    };
    let mut response = sent.map_err(|err| {
        let unreached = err.is_connect() || err.is_timeout();
        let why = with_causes(&err.without_url());
        match unreached {
            true => anyhow::Error::new(Unreached(why)),
            false => anyhow::anyhow!("reaching the model: {why}"),
        }
    })?;
    let status = response.status();
    if !status.is_success() {
        let body = bounded(&mut response).await.unwrap_or_default();
        let why = serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
            .unwrap_or_default();
        if too_long(status.as_u16(), &why) {
            return Err(TooLong(format!(
                "the model refused the prompt as longer than its window ({}): the agent \
                 sends it {} tokens. Set a smaller [window] max in the agent's spec, or the \
                 model's window in ~/.lnk/safe/models/facts.toml",
                link_format::clean(&why),
                prompt.window
            ))
            .into());
        }
        let said = format!("the model answered {status} {}", link_format::clean(&why));
        if no_credit(status.as_u16(), &why) {
            return Err(NoCredit {
                message: said.clone(),
                said: Some(said),
            }
            .into());
        }
        if let Some(why) = Unavailable::of_status(status.as_u16()) {
            return Err(Overloaded::said(why, said).into());
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Unauthorized(said).into());
        }
        if status == reqwest::StatusCode::PAYMENT_REQUIRED {
            return Err(OutOfCredit(said).into());
        }
        bail!(said);
    }
    let mut send = async |piece: String| {
        let piece = match std::mem::take(&mut separate) {
            true => format!("\n\n{piece}"),
            false => piece,
        };
        let _ = pieces.send(piece).await;
    };
    let mut reply = Reply::default();
    let mut interrupted = false;
    let streamed = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    if streamed {
        let mut lines = SseLines::default();
        let mut received = 0;
        // Whether any of its text went out: a failure after is a cut short
        // answer, by what stopped it.
        let mut began = false;
        loop {
            // Asked to end: what it wrote so far is kept.
            let chunk = tokio::select! {
                chunk = response.chunk() => chunk
                    .within("reading the model's answer")
                    .map_err(|err| stopped(began, Failure::Unreached, err))?,
                _ = asked_to_end(&mut cancelled) => {
                    interrupted = true;
                    break;
                }
            };
            let Some(chunk) = chunk else {
                break;
            };
            received += chunk.len();
            if received > 8 << 20 {
                let err = anyhow!("model answer exceeds byte budget");
                return Err(stopped(began, Failure::TooLong, err));
            }
            for data in lines.push(&chunk) {
                if data == "[DONE]" {
                    continue;
                }
                let Ok(event) = serde_json::from_str::<Value>(&data) else {
                    continue;
                };
                // A provider's failure partway is its own, never a refusal
                // of the request it already answered.
                let taken = reply
                    .take(&event, api)
                    .map_err(|err| stopped(began, Failure::Overloaded, err))?;
                if let Some(piece) = taken {
                    began = true;
                    send(piece).await;
                }
            }
        }
    } else {
        let body: Value = serde_json::from_slice(&bounded(&mut response).await?)
            .within("reading the model's answer")?;
        reply.whole(&body, api);
        if !reply.text.is_empty() {
            send(reply.text.clone()).await;
        }
    }
    let calls = reply.calls();
    let thinking = reply.thinking.into_values().collect();
    // The provider's, else its tokens as the provider counted them at the
    // model's price.
    let cost = reply.cost.or_else(|| {
        prompt
            .price
            .map(|price| crate::price_at(price, prompt.above, reply.tokens.input))
            .map(|price| price.of(reply.tokens.input, reply.tokens.cached, reply.tokens.output))
    });
    Ok(Answered {
        text: reply.text,
        calls,
        model: Some(reply.model.unwrap_or(name)),
        response_id: reply.id,
        tokens: reply.tokens,
        latency_ms: started.elapsed().as_millis() as u64,
        cost,
        thinking,
        interrupted,
    })
}

/// Whether a provider's refusal, `status` and its message `why`, says
/// the prompt is longer than the model's window: Anthropic's "prompt is
/// too long", OpenAI's and OpenRouter's "context length", a runtime's
/// "context window".
/// The models `model`'s provider offers, by their ids as it names them:
/// what `/model` switches between ([`crate::commands`]).
pub async fn listed(client: &reqwest::Client, model: &Model) -> anyhow::Result<Vec<String>> {
    let request = authorized(
        client
            .get(models_url(model)?)
            .timeout(std::time::Duration::from_secs(10)),
        model,
    );
    let mut response = request
        .send()
        .await
        .map_err(|err| anyhow::anyhow!(with_causes(&err.without_url())))?;
    let status = response.status();
    anyhow::ensure!(status.is_success(), "it answered {status}");
    let listed: Value =
        serde_json::from_slice(&bounded(&mut response).await?).within("its list isn't JSON")?;
    let mut ids: Vec<String> = listed["data"]
        .as_array()
        .within("its list has no data")?
        .iter()
        .filter_map(|m| m["id"].as_str().map(str::to_string))
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// The client for a request that carries a real key, outside a sandbox's
/// proxy: over HTTPS alone, and never after a redirect, which would carry
/// a key in a header other than `Authorization` (Anthropic's `x-api-key`)
/// on to whatever host the answer names.
pub fn keyed() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

/// `request` with `model`'s key, as its provider takes it: Anthropic's
/// header, else a bearer's, where it has one.
pub fn authorized(request: reqwest::RequestBuilder, model: &Model) -> reqwest::RequestBuilder {
    if model.provider == "anthropic" {
        request
            .header("x-api-key", model.api_key.expose())
            .header("anthropic-version", "2023-06-01")
    } else if !model.api_key.is_empty() {
        request.bearer_auth(model.api_key.expose())
    } else {
        request
    }
}

pub fn too_long(status: u16, why: &str) -> bool {
    let why = why.to_ascii_lowercase();
    matches!(status, 400 | 413 | 422)
        && [
            "prompt is too long",
            "context length",
            "context_length",
            "context window",
            "maximum context",
            "too many tokens",
        ]
        .iter()
        .any(|said| why.contains(said))
}

/// Waits until the turn is asked to end; for ever if it never is.
pub async fn asked_to_end(cancelled: &mut tokio::sync::watch::Receiver<bool>) {
    if cancelled
        .wait_for(|asked| *asked)
        .await
        .map(|_| ())
        .is_err()
    {
        std::future::pending::<()>().await;
    }
}

/// Read a bounded provider answer before parsing it.
pub async fn bounded(response: &mut reqwest::Response) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(piece) = response.chunk().await? {
        anyhow::ensure!(
            bytes.len() + piece.len() <= 8 << 20,
            "provider answer exceeds byte budget"
        );
        bytes.extend_from_slice(&piece);
    }
    Ok(bytes)
}

#[cfg(test)]
mod keyed_tests {
    /// A real key goes over HTTPS alone: a plain address is refused
    /// before anything is sent.
    #[tokio::test]
    async fn a_keyed_client_refuses_plain_http() {
        link_fetch::install_crypto_provider();
        let refused = super::keyed()
            .unwrap()
            .get("http://127.0.0.1:9/v1/models")
            .header("x-api-key", "sk-ant-not-sent")
            .send()
            .await
            .unwrap_err();
        assert!(refused.is_builder(), "{refused}");
    }
}
