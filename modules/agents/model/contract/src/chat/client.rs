//! Model protocol client and provider mappings shared by the bridge and standalone callers.
use super::*;
use anyhow::{anyhow, bail};
use link_format::WithinExt;
use serde_json::json;
use std::time::Instant;
use tokio::sync::mpsc;
mod bodies;
mod failures;
mod key;
pub mod privacy;
mod reply;
pub mod view;
use super::lines::SseLines;
pub use super::refusal::too_long;
use super::refusal::{self, Limited, Refusal};
use super::wait;
pub use crate::context::Api;
pub use bodies::{
    anthropic_betas, anthropic_body, anthropic_url, api, models_url, openai_base, openai_body,
    openai_url, responses_body, responses_url, taken_back, takes_back, thought,
};
use bodies::{
    anthropic_message, anthropic_rest, openai_items, openai_rest, provider_body, responses_items,
    responses_rest,
};
pub use failures::{
    CutShort, Declined, Halted, ModelGone, NoCredit, NoHost, Overloaded, TooLarge, TooLong,
    Unauthorized, Unavailable, Unreached, declined, no_host, refusal, said, used, with_causes,
};
use failures::{hidden, refused, spent, stopped};
pub use key::{authorized, refuses_key};
pub use reply::Reply;
pub mod canonical;
pub mod heard;
mod wire;
pub use wire::Wire;
/// An endpoint supplied by the caller's grant, never by a model/chat request.
#[derive(Debug, Default)]
pub struct Model {
    pub provider: String,
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub api_key: link_secretive::Secret,
    /// Whether the endpoint reads each request's own ID
    /// ([`REQUEST_HEADER`]): sent only where this says so, never to a
    /// provider by default. The ID is kept on the answer either way.
    pub names_requests: bool,
}

/// The data rule for a request to `model` that asks for `asked`: the
/// owner's, or the request's own where that's stricter. OpenRouter's
/// request carries it, and one to a service that breaks it is a
/// [`NoHost`], made before anything leaves.
fn data_rule(
    model: &Model,
    asked: Option<crate::policy::Data>,
) -> anyhow::Result<crate::policy::Data> {
    use crate::policy;
    let routed = model.provider == "openrouter";
    let service = policy::service(&model.provider, model.base_url.as_deref());
    if !routed && service.is_none() {
        return Ok(policy::Data::NoTraining);
    }
    let policy = match policy::load() {
        // A sandbox hides the owner's settings from what it runs, which
        // was held to the rule when it was started with its own key.
        // The request's own rule wasn't, so it's judged with none agreed.
        Err(err) if !routed && hidden(&err) => match asked {
            Some(policy::Data::ZeroRetention) => policy::shipped(),
            _ => return Ok(policy::Data::NoTraining),
        },
        policy => policy?,
    };
    if let Some(why) = service.and_then(|service| policy::refused_for(&policy, &service, asked)) {
        return Err(NoHost(why).into());
    }
    Ok(policy::held(&policy, asked))
}

/// The header a request names itself in, for an endpoint that reads it
/// ([`Model::names_requests`]): the harness's own ID for it, which the
/// answer's event keeps as `request_id` too.
pub const REQUEST_HEADER: &str = "x-link-request";

/// A request's own ID, `hr-` and 16 hex digits, unlike any other's.
fn new_request_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // A hasher keyed at random by the process, fed a count of its own.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u64(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    format!("hr-{:016x}", hasher.finish())
}

/// Milliseconds since `started`, at least 1: a figure of 0 is one never
/// seen.
fn elapsed_ms(started: Instant) -> u64 {
    (started.elapsed().as_millis() as u64).max(1)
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
/// its provider refuses the key; [`NoCredit`] when its account can't pay;
/// [`Overloaded`] when its provider answers 429 or a 5xx.
pub async fn answer_within(
    client: &reqwest::Client,
    model: &Model,
    prompt: &Prompt<'_>,
    pieces: &mpsc::Sender<String>,
    separate: bool,
    cancelled: tokio::sync::watch::Receiver<bool>,
    first: Option<std::time::Duration>,
) -> anyhow::Result<Answered> {
    let (ask, view) = Ask::of(model, prompt)?;
    let body = serde_json::to_vec(&view)?;
    drop(view);
    ask.send(
        client, model, body, pieces, separate, cancelled, first, None,
    )
    .await
}

/// A prompt as its provider is asked it, apart from the request's body:
/// where that goes, and what reading its answer needs. A caller drops the
/// prompt once the body is made, and holds none of it while the answer
/// comes.
#[derive(Debug)]
pub struct Ask {
    name: String,
    api: Api,
    url: String,
    data: crate::policy::Data,
    /// The betas the request asks for, named in a header.
    betas: Option<String>,
    window: u32,
    price: Option<crate::Price>,
    above: Vec<crate::Jump>,
    /// What its provider's cache offers, which prices its writes.
    offers: Vec<crate::Offer>,
    /// How long the prompt was asked cached, by the lifetime's name.
    asked: Option<String>,
}

impl Ask {
    /// How `model` is asked `prompt`, and the request's body, a view of it.
    pub fn of<'a>(model: &'a Model, prompt: &Prompt<'a>) -> anyhow::Result<(Self, view::Json<'a>)> {
        let Some(name) = model.name.as_deref() else {
            return Err(link_format::refused(anyhow!(
                "no model named for {} (lnk agent start --model.default)",
                model.provider
            )));
        };
        let api = api(&model.provider);
        let data = data_rule(model, prompt.data)?;
        let url = match api {
            Api::Anthropic => anthropic_url(model),
            Api::Responses => responses_url(model)?,
            _ => openai_url(model)?,
        };
        let body = provider_body(&model.provider, name, prompt, data);
        let ask = Self {
            name: name.to_owned(),
            api,
            url,
            data,
            betas: match api {
                Api::Anthropic => anthropic_betas(name, prompt),
                _ => None,
            },
            window: prompt.window,
            price: prompt.price,
            above: prompt.above.to_vec(),
            offers: prompt.offers.to_vec(),
            asked: prompt.cache.lasts().map(str::to_string),
        };
        Ok((ask, body))
    }

    /// The API it's asked in.
    pub fn api(&self) -> Api {
        self.api
    }

    /// Sends `model` the request's `body` and reads its answer, as
    /// [`answer_within`] says. With `received`, each byte of the provider's
    /// response is put in it as it arrives, so an attempt that fails keeps
    /// what came of it, and an answer's whole body is its
    /// [`Answered::body`] too; without, none of it is kept once read.
    #[expect(
        clippy::disallowed_methods,
        reason = "a stood-in provider's answer waits its own time, as a model's does"
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "each is a part of the answer as answer_within gives it"
    )]
    pub async fn send(
        self,
        client: &reqwest::Client,
        model: &Model,
        body: Vec<u8>,
        pieces: &mpsc::Sender<String>,
        separate: bool,
        mut cancelled: tokio::sync::watch::Receiver<bool>,
        first: Option<std::time::Duration>,
        received: Option<&mut Vec<u8>>,
    ) -> anyhow::Result<Answered> {
        let request_id = new_request_id();
        let started = Instant::now();
        // A provider stood in for answers here, as the stand-in model does.
        if crate::models::stand_in::stood_in(&model.provider)? {
            let path = self
                .url
                .split_once("://")
                .and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..]))
                .unwrap_or(self.url.as_str());
            let answer = crate::models::stand_in::model().answer(&link_model_stand_in::Request {
                method: "POST".into(),
                path: path.into(),
                body,
            });
            tokio::time::sleep(answer.delay).await;
            let status = reqwest::StatusCode::from_u16(answer.status)
                .map_err(|err| anyhow!("the stand-in answered status {}: {err}", answer.status))?;
            let source = Source::Here {
                status,
                streamed: answer.streamed(),
                pieces: answer.pieces.into_iter().map(|p| p.bytes).collect(),
            };
            return read_answer(
                source, self, model, pieces, separate, cancelled, started, request_id, received,
            )
            .await;
        }
        let mut request = client
            .post(&self.url)
            .header("content-type", "application/json");
        if model.names_requests {
            request = request.header(REQUEST_HEADER, &request_id);
        }
        let request = authorized(request.body(body), model, self.betas.as_deref());
        let sending = async {
            Ok::<_, Unreached>(match first {
                Some(first) => tokio::time::timeout(first, request.send())
                    .await
                    .map_err(|_| Unreached(format!("nothing back within {}s", first.as_secs())))?,
                None => request.send().await,
            })
        };
        let sent = tokio::select! {
            sent = sending => sent?,
            _ = asked_to_end(&mut cancelled) => return Ok(Answered::ended()),
        };
        let response = sent.map_err(|err| {
            let unreached = err.is_connect() || err.is_timeout();
            let why = with_causes(&err.without_url());
            match unreached {
                true => anyhow::Error::new(Unreached(why)),
                false => anyhow::anyhow!("reaching the model: {why}"),
            }
        })?;
        read_answer(
            Source::Http(response),
            self,
            model,
            pieces,
            separate,
            cancelled,
            started,
            request_id,
            received,
        )
        .await
    }
}

/// Where an answer comes from: a provider over HTTP, or the stand-in
/// here, its pieces in hand.
enum Source {
    Http(reqwest::Response),
    Here {
        status: reqwest::StatusCode,
        streamed: bool,
        pieces: std::collections::VecDeque<Vec<u8>>,
    },
}

impl Source {
    fn status(&self) -> reqwest::StatusCode {
        match self {
            Source::Http(response) => response.status(),
            Source::Here { status, .. } => *status,
        }
    }

    /// How long from `now` its headers ask `provider` to be left alone.
    fn wait(&self, provider: &str, now: std::time::SystemTime) -> Option<std::time::Duration> {
        let Source::Http(response) = self else {
            return None;
        };
        // One that isn't text says nothing.
        let said = |name: &str| response.headers().get(name)?.to_str().ok();
        wait::said(provider, said, now)
    }

    fn streamed(&self) -> bool {
        match self {
            Source::Http(response) => response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with("text/event-stream")),
            Source::Here { streamed, .. } => *streamed,
        }
    }

    async fn chunk(&mut self) -> anyhow::Result<Option<Vec<u8>>> {
        match self {
            Source::Http(response) => Ok(response
                .chunk()
                .await
                .within("reading the model's answer")?
                .map(|bytes| bytes.to_vec())),
            Source::Here { pieces, .. } => Ok(pieces.pop_front()),
        }
    }

    async fn whole(&mut self) -> anyhow::Result<Vec<u8>> {
        match self {
            Source::Http(response) => bounded(response).await,
            Source::Here { pieces, .. } => Ok(pieces.drain(..).flatten().collect()),
        }
    }
}

/// The most of a provider's own words for a failure that's kept, in bytes:
/// they're logged, shown, and kept in the conversation.
const TOLD_MAX: usize = 2 << 10;

/// What a provider says went wrong, on one line and held to its most.
fn told(why: &str) -> String {
    let kept = &why[..why.floor_char_boundary(TOLD_MAX)];
    let left = why.len() - kept.len();
    let kept = link_format::clean(kept);
    match left {
        0 => kept,
        left => format!("{kept} [{left} more bytes cut]"),
    }
}

/// The answer `source` gives, each byte of it put in `received`, where
/// there is one, as it arrives, using the request's model and data rule to classify a
/// provider's privacy refusal.
#[expect(
    clippy::too_many_arguments,
    reason = "each is a part of the answer as answer_within reads it"
)]
async fn read_answer(
    mut response: Source,
    ask: Ask,
    model: &Model,
    pieces: &mpsc::Sender<String>,
    mut separate: bool,
    mut cancelled: tokio::sync::watch::Receiver<bool>,
    started: Instant,
    request_id: String,
    mut received: Option<&mut Vec<u8>>,
) -> anyhow::Result<Answered> {
    let Ask {
        name,
        api,
        data,
        window,
        price,
        above,
        offers,
        asked,
        ..
    } = ask;
    let status = response.status();
    if !status.is_success() {
        let now = std::time::SystemTime::now();
        let wait = response.wait(&model.provider, now);
        // What the answer says went wrong: its error's message, or why
        // its body couldn't be read.
        let (why, body) = match response.whole().await {
            // One that isn't JSON is told by its status.
            Ok(body) => {
                keep(&mut received, &body);
                if let Some(why) = refused_here(model, status.as_u16(), &body) {
                    return Err(NoHost(why).into());
                }
                let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                let why = body["error"]["message"].as_str().unwrap_or_default();
                (why.to_string(), body)
            }
            Err(err) => (format!("(its body couldn't be read: {err:#})"), Value::Null),
        };
        if too_long(status.as_u16(), &why) {
            return Err(TooLong(format!(
                "the model refused the prompt as longer than its window ({}): the agent \
                 sends it {} tokens. Set a smaller [window] max in the agent's spec, or the \
                 model's window in ~/.lnk/safe/models/facts.toml",
                told(&why),
                window
            ))
            .into());
        }
        if status == reqwest::StatusCode::PAYLOAD_TOO_LARGE {
            let said = format!("the model answered {status} {}", told(&why));
            return Err(TooLarge(said.trim_end().to_string()).into());
        }
        if no_host(&model.provider, status.as_u16(), &why) {
            return Err(NoHost(format!(
                "no host of {name} keeps your data rule ({}), so Link sent nothing: choose another \
                 model, or loosen the rule only by choosing a model whose hosts keep it",
                match data {
                    crate::policy::Data::NoTraining => "no training on your prompts",
                    crate::policy::Data::ZeroRetention => "no training and nothing kept",
                    crate::policy::Data::TrainingAllowed => "training allowed",
                }
            ))
            .into());
        }
        let said = format!("the model answered {status} {}", told(&why));
        if let Some((kind, limited)) = refusal::read(status.as_u16(), &body, wait, now) {
            return Err(refused(kind, said.clone(), Some(said), limited));
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(Unauthorized(said).into());
        }
        return Err(Declined {
            why: said,
            cause: Some(refusal::cause(status.as_u16(), &body)),
        }
        .into());
    }
    let mut send = async |piece: String| {
        let piece = match std::mem::take(&mut separate) {
            true => format!("\n\n{piece}"),
            false => piece,
        };
        // not an error: whoever asked may be gone, and the answer is kept
        drop(pieces.send(piece).await);
    };
    let mut reply = Reply::default();
    reply.asked = asked;
    reply.unreturned = !takes_back(&model.provider);
    let mut first_token_ms = None;
    let mut interrupted = false;
    if response.streamed() {
        let mut lines = SseLines::default();
        // Whether any of its text went out: a failure after is a cut short
        // answer, by what stopped it.
        let mut began = false;
        let mut length = 0;
        loop {
            // Asked to end: what it wrote so far is kept.
            let chunk = tokio::select! {
                chunk = response.chunk() => chunk
                    .map_err(|err| stopped(began, Failure::Unreached, err, &reply.tokens))?,
                _ = asked_to_end(&mut cancelled) => {
                    interrupted = true;
                    break;
                }
            };
            let closed = chunk.is_none();
            let payloads = match chunk {
                Some(chunk) => {
                    keep(&mut received, &chunk);
                    length += chunk.len();
                    if length > 8 << 20 {
                        let err = anyhow!("model answer exceeds byte budget");
                        return Err(stopped(began, Failure::TooLong, err, &reply.tokens));
                    }
                    lines.push(&chunk)
                }
                None => lines.last().into_iter().collect(),
            };
            for data in payloads {
                if data == "[DONE]" {
                    reply.done();
                    continue;
                }
                let Ok(event) = serde_json::from_str::<Value>(&data) else {
                    continue;
                };
                // A provider's failure partway is its own, never a refusal
                // of the request it already answered.
                let taken = match reply.take(&event, api) {
                    Ok(taken) => taken,
                    Err(err) => {
                        return Err(stopped(began, Failure::Overloaded, err, &reply.tokens));
                    }
                };
                if let Some(piece) = taken {
                    began = true;
                    first_token_ms.get_or_insert_with(|| elapsed_ms(started));
                    send(piece).await;
                }
            }
            if closed {
                reply.closed(api);
                break;
            }
        }
    } else {
        let whole = response.whole().await?;
        keep(&mut received, &whole);
        let body: Value = serde_json::from_slice(&whole).within("reading the model's answer")?;
        drop(whole);
        reply.whole(&body, api);
        // Read whole, it's whole unless it says otherwise.
        reply.done();
        if !reply.text.is_empty() {
            first_token_ms = Some(elapsed_ms(started));
            send(reply.text.clone()).await;
        }
    }
    let calls = reply.calls();
    let unfinished = !interrupted && reply.unfinished();
    let thinking = reply.thought();
    let served = reply.served();
    // The provider's, else its tokens as the provider counted them at the
    // model's price.
    // A bucket the price has none for leaves the cost unknown.
    let cost = reply.cost.or_else(|| {
        let price = price?;
        // not an error: a prompt its provider didn't measure is past no jump
        let size = reply.tokens.prompt().unwrap_or(0);
        let price = crate::price_at(price, &above, size);
        // not an error: an unpriced bucket leaves the cost unknown, as none says
        price.of(&reply.tokens, &offers).ok()
    });
    Ok(Answered {
        text: reply.text,
        calls,
        model: Some(reply.model.unwrap_or(name)),
        response_id: reply.id,
        tokens: reply.tokens,
        latency_ms: started.elapsed().as_millis() as u64,
        first_token_ms,
        request_id: Some(request_id),
        cost,
        thinking,
        unfinished,
        interrupted,
        stop: reply.stop,
        refusal: reply.refusal,
        citations: reply.citations,
        served,
        tier: reply.tier,
        // A provider's response is UTF-8 JSON: a byte that isn't is kept
        // as the replacement character, the rest as it came.
        body: received
            .filter(|received| !received.is_empty())
            .map(|received| String::from_utf8_lossy(received).into_owned()),
    })
}

/// The answer a provider's whole response, `body`, kept as the client
/// received it, reads as in `api`'s shape: its text, calls, thinking,
/// usage, why it stopped and its typed parts, read again as they were
/// read as it arrived. What a replay checks a kept answer by.
pub fn reread(api: Api, body: &str) -> anyhow::Result<Answered> {
    let mut reply = Reply::default();
    let streamed = body.starts_with("data:") || body.starts_with("event:");
    if streamed {
        let mut lines = SseLines::default();
        let mut payloads = lines.push(body.as_bytes());
        payloads.extend(lines.last());
        for data in payloads {
            if data == "[DONE]" {
                reply.done();
                continue;
            }
            let Ok(event) = serde_json::from_str::<Value>(&data) else {
                continue;
            };
            reply.take(&event, api)?;
        }
        reply.closed(api);
    } else {
        let body: Value = serde_json::from_str(body).within("reading the kept response")?;
        reply.whole(&body, api);
        reply.done();
    }
    let unfinished = reply.unfinished();
    let calls = reply.calls();
    let thinking = reply.thought();
    let served = reply.served();
    Ok(Answered {
        text: reply.text,
        calls,
        thinking,
        model: reply.model,
        response_id: reply.id,
        tokens: reply.tokens,
        stop: reply.stop,
        refusal: reply.refusal,
        citations: reply.citations,
        served,
        tier: reply.tier,
        unfinished,
        ..Answered::default()
    })
}

/// Adds `bytes` of a response to `received`, where its caller keeps it.
fn keep(received: &mut Option<&mut Vec<u8>>, bytes: &[u8]) {
    if let Some(received) = received {
        received.extend_from_slice(bytes);
    }
}

/// Why Link's proxy refused a request under the owner's data rule, from
/// its answer, `status` and `body`: none for any other answer, and for
/// one of a provider's own.
fn refused_here(model: &Model, status: u16, body: &[u8]) -> Option<String> {
    let proxied = crate::policy::service(&model.provider, model.base_url.as_deref()).is_none();
    let why = std::str::from_utf8(body)
        .map(|body| body.trim().strip_prefix("Link's sandbox: "))
        .unwrap_or_default()?;
    (proxied && status == 403 && why.contains(crate::policy::SENT_NOTHING))
        .then(|| link_format::clean(why).to_string())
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
        None,
    );
    let mut response = request
        .send()
        .await
        .map_err(|err| anyhow::anyhow!(with_causes(&err.without_url())))?;
    let status = response.status();
    anyhow::ensure!(status.is_success(), "it answered {status}");
    let listed: Value =
        serde_json::from_slice(&bounded(&mut response).await?).within("its list isn't JSON")?;
    let mut ids: Vec<String> = crate::show::entries(&listed)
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
        .build()
        .map_err(link_fetch::unmade)?)
}

/// Waits until the turn is asked to end; for ever if it never is.
pub async fn asked_to_end(cancelled: &mut tokio::sync::watch::Receiver<bool>) {
    let ends = cancelled.wait_for(|asked| *asked).await.is_ok();
    if !ends {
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

#[cfg(test)]
mod data_rule_tests;

#[cfg(test)]
mod stood_in_tests;

#[cfg(test)]
mod received_tests;
