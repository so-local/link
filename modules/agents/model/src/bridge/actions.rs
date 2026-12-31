//! Registry-owned model routes. The grant supplies the backend; bodies contain only model inputs.
use super::hosted::BODY_TIMEOUT;
use super::hosted::room::{Busy, Held, Room, Turn, Whose, unread};
use anyhow::ensure;
use link_format::WithinExt;
use link_measure_contract::client::Tokens;
use link_model_contract::chat::refusal::Limited;
use link_model_contract::{
    api, chat,
    route::actions::{Api, Backend},
};
use link_sandbox_binding::Identity;
use link_sandbox_route::{Hangup, Verdict, Verdicts, http::RequestHead};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

mod endpoint;
mod spend;
use endpoint::Credentials;
pub(super) use spend::Count;
use spend::Spend;

const REQUEST_MAX: usize = 32 << 20;
const ANSWER_MAX: usize = 8 << 20;
/// The most of a provider's own error message a refusal repeats.
const SAID_MAX: usize = 300;

/// Why an action was refused, in words safe to give its caller: Link's
/// own about the caller's request, or a provider's status and message
/// with its credential taken out. Every other error is refused in
/// general words, since it may name a URL, a host path or a credential.
#[derive(Debug)]
struct Said(String);

impl std::fmt::Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Said {}

/// `result`'s error as a [`Said`]: an error in Link's words about the
/// caller's own request.
fn said<T>(result: anyhow::Result<T>) -> anyhow::Result<T> {
    result.map_err(|error| Said(format!("{error:#}")).into())
}

/// A proved action call, of `who`: its key is what the store grants the
/// service `who` acts as. Neither URL, key, provider nor agent
/// identity comes from its body.
pub async fn serve<S>(
    stream: S,
    head: &[u8],
    rest: Vec<u8>,
    grant: &Api,
    settings: &Path,
    who: &Identity,
    via: &str,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Hangup + Unpin,
{
    let count = Count::Agent {
        settings,
        agent: &who.agent,
    };
    serve_counting(stream, head, rest, grant, settings, who, via, count).await
}

/// [`serve`], what its request spends counted as `count` says.
#[expect(
    clippy::too_many_arguments,
    reason = "the request, its grant, who it's for and where it's counted, each set apart by the callers"
)]
pub(super) async fn serve_counting<S>(
    mut stream: S,
    head: &[u8],
    rest: Vec<u8>,
    grant: &Api,
    settings: &Path,
    who: &Identity,
    via: &str,
    count: Count<'_>,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Hangup + Unpin,
{
    let agent = who.agent.as_str();
    let request = RequestHead::parse(head).map_err(anyhow::Error::msg)?;
    let path = if grant.fallback {
        request.path().replacen("/model/fallback/", "/model/", 1)
    } else {
        request.path().to_owned()
    };
    let action = link_model_contract::program_route(&path).within("model action is not granted")?;
    ensure!(
        action.bridge.as_deref() == Some("model"),
        "wrong action bridge"
    );
    let limits = action.limits.within("model action has no budget")?;
    let whose = Whose(agent.to_owned());
    let mut streaming = false;
    let result=tokio::time::timeout(Duration::from_millis(limits.time_ms),async {
        let read=matches!(path.as_str(),"/_link/model/show"|"/_link/model/list"|"/_link/model/usage");
        ensure!(request.method==if read {"GET"} else {"POST"},"wrong action method");
        ensure!(request.path()==request.target || path==chat_show(),"unexpected action query");
        let length=usize::try_from(request.length().map_err(anyhow::Error::msg)?)?;
        ensure!(length<=REQUEST_MAX && rest.len()<=length,"model request exceeds its byte budget");
        ensure!(!read || length==0,"read actions take no body");
        let mut body=rest;
        let turn=match Room::shared().turn(&whose,length).await {
            Ok(turn)=>turn,
            Err(busy)=>{unread(&mut stream,length-body.len()).await;return Err(busy.into());}
        };
        if length>body.len() {
            let old=body.len();
            body.resize(length,0);
            tokio::time::timeout(BODY_TIMEOUT,stream.read_exact(&mut body[old..])).await.within("the request's body didn't arrive in time")??;
        }
        // A chat's refusal comes in its stream, as every failure of one does.
        if !read && !matches!(path.as_str(),"/_link/model/chat"|"/_link/model/context")
            && let Backend::Hosted{hosted}=&grant.backend
            && let Some(why)=super::hosted::refused(&link_model_contract::policy::load()?,&hosted.provider,hosted.at.as_deref(),None) {
            return Err(Said(why).into());
        }
        let mut endpoint=endpoint::target(grant,who,via,&whose).await?;
        let client=endpoint.client()?;
        let (model,sent)=(&mut endpoint.model,&endpoint.credentials);
        if path=="/_link/model/chat" {
            // Read, checked and made its provider's request in one place's
            // hold, each copy gone once the next is made.
            let room=Room::shared().enter(turn,body.len()).await?;
            let mut input:chat::Chat=said(room.run(body,|body|serde_json::from_slice(&body)).await?.map_err(Into::into))?;
            said(input.check())?;
            if let Some(max)=grant.window.filter(|max|input.window>*max) {return Err(Said(format!("the request's window, {} tokens, is more than the {max} granted",input.window)).into());}
            if let Some(max)=grant.answer.filter(|max|input.answer>*max) {return Err(Said(format!("the request's answer, {} tokens, is more than the {max} granted",input.answer)).into());}
            model.name=Some(said(grant.name(input.name.as_deref()).map(str::to_owned))?);
            let facts=link_model_contract::known(model.name.as_deref().unwrap_or_default())?.map(|known|known.facts).unwrap_or_default();
            input.price=facts.price;
            input.above=facts.above;
            input.offers=facts.cache;
            if !model.provider.is_empty() {ensure!(!link_model_contract::route::searches_by_nature(&model.provider,model.name.as_deref().unwrap_or_default()),"server search is not granted");}
            let asker=chat::client::Model{provider:model.provider.clone(),name:model.name.clone(),base_url:model.base_url.clone(),..Default::default()};
            // The chat's own rule, which the provider's place here hides from
            // the client that asks it.
            let refused=match &grant.backend {
                Backend::Hosted{hosted} if input.data.is_some()=>super::hosted::refused(&link_model_contract::policy::load()?,&hosted.provider,hosted.at.as_deref(),input.data),
                _=>None,
            };
            let made=match refused {
                Some(why)=>Err(chat::client::NoHost(why).into()),
                None=>room.run(input,move|input|ready(&asker,&input)).await?,
            };
            let (ask,asked)=match made {
                Ok((ask,request,asked))=>(endpoint.body(request,length,room).await.map(|body|(ask,body)),asked),
                Err(error)=>(Err(error),None),
            };
            let (model,sent)=(&endpoint.model,&endpoint.credentials);
            stream.say(&Verdict::allowed("model/chat")).await?;
            streaming=true;
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n").await?;
            return chatting(&mut stream,&client,model,sent,&grant.backend,ask,asked,limits.bytes,count,agent).await;
        }
        let answer=match path.as_str() {
            "/_link/model/show"=> {
                let name=match request.target.split_once('?') {Some((_,query))=>Some(query.strip_prefix("name=").within("show takes only name")?),None=>None};
                let name=grant.name(name)?;
                let mut shown=match &grant.backend {
                    Backend::Local{port}=>super::show::ask(*port,name).await?,
                    Backend::Hosted{..}=>link_model_contract::show::Shown{name:name.into(),context:link_model_contract::known(name)?.and_then(|f|f.facts.window),..Default::default()},
                };
                shown.facts=link_model_contract::known(name)?.map(|known|known.facts);
                // Whether the endpoint is ready, and what it has loaded.
                let available=listed(&client,model,grant).await;
                let loaded=if let Backend::Local{port}=grant.backend {
                    let ps=get(&client,&format!("http://127.0.0.1:{port}/api/ps")).await.ok();
                    ps.into_iter().flat_map(|ps|ps["models"].as_array().cloned().unwrap_or_default()).filter_map(|model|model["name"].as_str().map(str::to_owned)).filter(|name|grant.name(Some(name)).is_ok()).collect()
                } else {Vec::new()};
                shown.fields_left_out=super::hosted::dropped::of(agent);
                shown.endpoint=Some(api::Status{ready:available.is_ok(),loaded});
                serde_json::to_vec(&shown)?
            }
            "/_link/model/list"=>serde_json::to_vec(&listed(&client,model,grant).await?)?,
            "/_link/model/embed"=> {
                let (input,room)=parse(turn,body).await?;
                let input:api::Embed=input?;
                model.name=Some(grant.name(input.name.as_deref())?.to_owned());
                if model.provider=="anthropic" {return unsupported(&mut stream).await;}
                ensure!(!input.texts.is_empty(),"embed needs texts");
                let texts=input.texts.len();
                let url=format!("{}/embeddings",chat::client::openai_base(model)?);
                let mut spend=Spend::open(count,None);
                let data=spend.check(post(&client,model,sent,&url,json!({"model":model.name,"input":input.texts}),&room).await)?;
                spend.measured(Tokens{uncached:data["usage"]["prompt_tokens"].as_u64().unwrap_or(0),..Default::default()});
                let vectors=data["data"].as_array().within("no embeddings")?.iter().map(|row|serde_json::from_value::<Vec<f64>>(row["embedding"].clone())).collect::<Result<Vec<_>,_>>()?;
                ensure!(vectors.len()==texts && vectors.iter().all(|v|!v.is_empty() && v.iter().all(|n|n.is_finite())),"invalid embeddings");
                serde_json::to_vec(&api::Embedded{vectors})?
            }
            "/_link/model/transcribe"=> {
                let input:api::Transcribe=parse(turn,body).await?.0?;
                ensure!(link_model_contract::show::plain_name(&input.name),"invalid transcriber");
                ensure!(grant.transcribe.as_deref()==Some(input.name.as_str()) || grant.name(Some(&input.name)).is_ok(),"transcriber is outside the grant");
                ensure!(input.audio.kind==chat::Kind::Voice,"transcribe needs audio");
                let audio=chat::Media::new(&input.audio.media,input.audio.name.as_deref(),input.audio.bytes).map_err(anyhow::Error::msg)?;
                if model.provider=="anthropic" {return unsupported(&mut stream).await;}
                let mut spend=Spend::open(count,None);
                let text=spend.check(chat::client::heard::heard(&client,model,&input.name,&audio).await)?;
                // Its words come without its usage.
                spend.measured(Tokens::default());
                serde_json::to_vec(&api::Heard{text})?
            }
            "/_link/model/count"=> {
                let (input,room)=parse(turn,body).await?;
                let input:api::Count=input?;
                model.name=Some(grant.name(input.name.as_deref())?.to_owned());
                let count=if model.provider=="anthropic" {
                    let url=chat::client::anthropic_url(model).replace("/messages","/messages/count_tokens");
                    post(&client,model,sent,&url,json!({"model":model.name,"messages":[{"role":"user","content":input.text}]}),&room).await.ok().and_then(|v|v["input_tokens"].as_u64())
                } else if let Backend::Local{port}=grant.backend {
                    let mut count=None;
                    for path in ["/tokenize","/v1/tokenize"] {
                        if let Ok(value)=post(&client,model,sent,&format!("http://127.0.0.1:{port}{path}"),json!({"model":model.name,"content":input.text,"prompt":input.text}),&room).await {
                            count=value["count"].as_u64().or_else(||value["tokens"].as_array().map(|tokens|tokens.len() as u64));
                            if count.is_some() {break;}
                        }
                    }
                    count
                } else {None};
                let Some(tokens)=count else {return unsupported(&mut stream).await;};
                serde_json::to_vec(&api::Counted{tokens})?
            }
            "/_link/model/context"=> {
                let input:api::ContextOf=if body.is_empty() {api::ContextOf::default()} else {parse(turn,body).await?.0?};
                spend::settled(settings,agent).await;
                let settings=settings.to_owned();
                let agent=agent.to_owned();
                let read=tokio::task::spawn_blocking(move||super::context::read(&settings,&agent,input.chat.as_deref())).await??;
                serde_json::to_vec(&read)?
            }
            "/_link/model/usage"=> {
                spend::settled(settings,agent).await;
                let usage=link_measure_contract::client::tokens::read(settings,agent).unwrap_or_default();
                serde_json::to_vec(&api::Usage{requests:usage.requests,unmetered:usage.unmetered,tokens:super::usage::metered(&usage),credits:Default::default()})?
            }
            _=>anyhow::bail!("unknown model action"),
        };
        ensure!(answer.len()<=limits.bytes,"model answer exceeds byte budget");
        stream.say(&Verdict::allowed(path.clone())).await?;
        json_answer(&mut stream,"200 OK",&answer).await
    }).await;
    let served = match result {
        Ok(Ok(())) => Ok(()),
        _ if streaming => Err(anyhow::anyhow!("model stream ended before completion")),
        Ok(Err(error)) if error.is::<Busy>() => {
            super::local::busy(&mut stream, "model".into()).await
        }
        // What it's said is safe to give; anything else is refused in
        // general words, never disclosing a provider URL, host path or
        // credential.
        Ok(Err(error)) => {
            let why = match error.downcast_ref::<Said>() {
                Some(said) => format!("model action refused: {said}"),
                None => "model action failed or its input was refused".into(),
            };
            super::local::refuse(&mut stream, String::new(), &why).await
        }
        Err(_) => {
            super::local::refuse(
                &mut stream,
                String::new(),
                "model action exceeded its time budget",
            )
            .await
        }
    };
    if let Count::Agent { settings, agent } = count {
        // The answer ends for its caller here. The call lasts until its
        // count is kept, so no more run at once than its limit says. A
        // caller that already left has nothing to be told.
        if let Err(why) = stream.shutdown().await
            && served.is_ok()
        {
            link_format::aside_failed("end a model action's answer", &why);
        }
        spend::settled(settings, agent).await;
    }
    served
}
fn chat_show() -> &'static str {
    "/_link/model/show"
}
/// A call's `body` read as its input, once there's room for it ([`Room`]),
/// and the room it's in.
async fn parse<T: DeserializeOwned + Send + 'static>(
    turn: Turn,
    body: Vec<u8>,
) -> anyhow::Result<(serde_json::Result<T>, Held)> {
    let room = Room::shared().enter(turn, body.len()).await?;
    let read = room.run(body, |body| serde_json::from_slice(&body)).await?;
    Ok((read, room))
}
async fn listed(
    client: &reqwest::Client,
    model: &chat::client::Model,
    grant: &Api,
) -> anyhow::Result<Vec<String>> {
    Ok(chat::client::listed(client, model)
        .await?
        .into_iter()
        .filter(|name| grant.name(Some(name)).is_ok())
        .collect())
}
async fn read(response: reqwest::Response) -> anyhow::Result<Value> {
    read_as(response, &Credentials::default()).await
}
/// A provider's answer: its JSON, or, refused, its status and its own
/// message as a [`Said`], with the credentials it was `sent` taken out.
async fn read_as(mut response: reqwest::Response, sent: &Credentials) -> anyhow::Result<Value> {
    let status = response.status();
    if !status.is_success() {
        let mut bytes = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > ANSWER_MAX {
                break;
            }
        }
        return Err(Said(refused_by_provider(status, &bytes, sent)).into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= ANSWER_MAX,
            "provider answer exceeds byte budget"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}
async fn get(client: &reqwest::Client, url: &str) -> anyhow::Result<Value> {
    read(
        client
            .get(url)
            .timeout(Duration::from_secs(2))
            .send()
            .await?,
    )
    .await
}
/// The JSON `url` answers `body`, which is written in the `room` of the call
/// it was made from.
async fn post(
    client: &reqwest::Client,
    model: &chat::client::Model,
    sent: &Credentials,
    url: &str,
    mut body: Value,
    room: &Held,
) -> anyhow::Result<Value> {
    // OpenRouter routes by the request, so every body to it carries the
    // owner's data rule.
    if model.provider == "openrouter" {
        let rule = link_model_contract::policy::data(&link_model_contract::policy::load()?);
        chat::client::privacy::route_private(&mut body, rule);
    }
    let request = chat::client::authorized(
        client
            .post(url)
            .header("content-type", "application/json")
            .body(room.run(body, |body| serde_json::to_vec(&body)).await??),
        model,
        None,
    );
    read_as(request.send().await?, sent).await
}
/// What a provider that answered `status` with `body` said: its status,
/// and the message of its JSON error when it gave one, cleaned, cut short
/// and with the credentials it was `sent` taken out.
fn refused_by_provider(status: reqwest::StatusCode, body: &[u8], sent: &Credentials) -> String {
    let value: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let message = [
        &value["error"]["message"],
        &value["error"],
        &value["message"],
    ]
    .into_iter()
    .find_map(|v| v.as_str())
    .map(|m| {
        let m = link_format::clean(sent.taken_out(m).trim());
        match m.char_indices().nth(SAID_MAX) {
            Some((at, _)) => format!("{}...", &m[..at]),
            None => m,
        }
    })
    .filter(|m| !m.is_empty());
    match message {
        Some(message) => format!("the model provider answered {status}: {message}"),
        None => format!("the model provider answered {status}"),
    }
}
pub(super) async fn json_answer<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: &str,
    body: &[u8],
) -> anyhow::Result<()> {
    stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",body.len()).as_bytes()).await?;
    stream.write_all(body).await?;
    Ok(())
}
async fn unsupported<S: AsyncWrite + Verdicts + Unpin>(stream: &mut S) -> anyhow::Result<()> {
    stream.say(&Verdict::allowed("model")).await?;
    json_answer(
        stream,
        "501 Not Implemented",
        br#"{"error":"the granted model has no mapping for this action"}"#,
    )
    .await
}
#[expect(
    clippy::too_many_arguments,
    reason = "the chat, where it goes and whose it is, each the caller's"
)]
async fn chatting<S: AsyncRead + AsyncWrite + Hangup + Unpin>(
    stream: &mut S,
    client: &reqwest::Client,
    model: &chat::client::Model,
    credentials: &Credentials,
    backend: &Backend,
    ask: anyhow::Result<(chat::client::Ask, Vec<u8>)>,
    asked: Option<super::context::Asked>,
    limit: usize,
    count: Count<'_>,
    agent: &str,
) -> anyhow::Result<()> {
    let socket = stream.hangup_socket();
    let (mut read, mut write) = tokio::io::split(stream);
    let gone = async {
        let mut byte = [0; 1];
        if let Ok(0) = read.read(&mut byte).await
            && let Some(socket) = socket
        {
            link_sandbox_route::io::until_hung_up(socket).await;
        }
    };
    tokio::pin!(gone);
    let (pieces, mut events) = tokio::sync::mpsc::channel(32);
    let (_cancel, cancelled) = tokio::sync::watch::channel(false);
    let mut spend = Spend::open(count, asked);
    let answering = async {
        let (ask, body) = ask?;
        ask.send(client, model, body, &pieces, false, cancelled, None, None)
            .await
    };
    tokio::pin!(answering);
    let mut sent = 0;
    // Whether any of the answer's text went out to the caller.
    let mut streamed = false;
    let answer = loop {
        tokio::select! {
            answer=&mut answering=>break answer,
        _=&mut gone=>anyhow::bail!("model caller left"),
            Some(text)=events.recv()=>{
                streamed = true;
                write_event(&mut write,&chat::Stream::Text{text},&mut sent,limit).await?
            }
        }
    };
    // The final text pieces can be queued when the answer resolves.
    while let Ok(text) = events.try_recv() {
        streamed = true;
        write_event(&mut write, &chat::Stream::Text { text }, &mut sent, limit).await?;
    }
    let event = match answer {
        Ok(mut answer) => {
            answer.model = model.name.clone();
            spend.measured(super::usage::meter(&answer.tokens));
            chat::Stream::Answer {
                answer: Box::new(answer),
            }
        }
        Err(error) => {
            let (kind, cut) = failure(&error, streamed);
            // One that streamed was answered, so it stays a request whose
            // usage never came.
            let error = match cut {
                true => error,
                false => spend.check(Err::<(), _>(error)).unwrap_err(),
            };
            // A provider bills an attempt that failed for what it used
            // before it did.
            let tokens = chat::client::used(&error).cloned();
            match &tokens {
                Some(used) => spend.stopped(super::usage::meter(used)),
                None => drop(spend),
            }
            let limited = limited(&error);
            chat::Stream::Error {
                kind,
                message: match cut {
                    true => cut_short(kind, backend),
                    // Link's own words, which name what to do.
                    false if error.is::<chat::client::NoHost>() => error.to_string(),
                    false => caused(&error, failed(kind, &limited, backend, model, agent)),
                },
                said: chat::client::said(&error).map(|said| credentials.taken_out(said)),
                limited: Some(limited).filter(|limited| !limited.is_empty()),
                tokens,
            }
        }
    };
    write_event(&mut write, &event, &mut sent, limit).await
}

/// What kind of failure `error` is, and whether it cut an answer short:
/// some of its text went out first (`streamed`). A cut short answer is
/// never a refusal, since its request was answered: what stopped it is its
/// provider failing partway, the stream dropping or its size.
fn failure(error: &anyhow::Error, streamed: bool) -> (chat::Failure, bool) {
    if let Some(cut) = error.downcast_ref::<chat::client::CutShort>() {
        return (cut.kind, true);
    }
    let kind = if error.is::<chat::client::Unreached>() {
        chat::Failure::Unreached
    } else if error.is::<chat::client::TooLong>() {
        chat::Failure::TooLong
    } else if error.is::<chat::client::TooLarge>() {
        chat::Failure::TooLarge
    } else if error.is::<chat::client::Unauthorized>() && !streamed {
        chat::Failure::Unauthorized
    } else if streamed {
        chat::Failure::Overloaded
    } else if let Some(unavailable) = error.downcast_ref::<chat::client::Overloaded>() {
        unavailable.why.kind()
    } else if error.is::<chat::client::NoCredit>() {
        chat::Failure::NoCredit
    } else if error.is::<chat::client::ModelGone>() {
        chat::Failure::ModelGone
    } else if error.is::<chat::client::NoHost>() {
        chat::Failure::DataRule
    } else {
        chat::Failure::Refused
    };
    (kind, streamed)
}

/// What an answer cut short as `kind` says, in Link's own words: that it
/// stopped partway, what stopped it, and what to do.
fn cut_short(kind: chat::Failure, backend: &Backend) -> String {
    let why = match (kind, backend) {
        (chat::Failure::Unreached, Backend::Local { port }) => {
            format!("the model's runtime on port {port} stopped answering")
        }
        (chat::Failure::Unreached, Backend::Hosted { .. }) => {
            "the connection to its provider dropped".into()
        }
        (chat::Failure::TooLong, _) => "it passed the most an answer may be".into(),
        (
            chat::Failure::RateLimited
            | chat::Failure::Overloaded
            | chat::Failure::Failing
            | chat::Failure::NoCredit
            | chat::Failure::ModelGone
            | chat::Failure::TooLarge
            | chat::Failure::Unauthorized
            | chat::Failure::DataRule
            | chat::Failure::Refused,
            Backend::Local { .. },
        ) => "the model's runtime failed partway".into(),
        (
            chat::Failure::RateLimited
            | chat::Failure::Overloaded
            | chat::Failure::Failing
            | chat::Failure::NoCredit
            | chat::Failure::ModelGone
            | chat::Failure::TooLarge
            | chat::Failure::Unauthorized
            | chat::Failure::DataRule
            | chat::Failure::Refused,
            Backend::Hosted { .. },
        ) => "its provider failed partway, busy or overloaded".into(),
    };
    format!("the answer was cut short: {why}: ask again")
}

/// What `error`, a provider's refusal, says of the account's limit.
fn limited(error: &anyhow::Error) -> Limited {
    if let Some(busy) = error.downcast_ref::<chat::client::Overloaded>() {
        return busy.limited;
    }
    error
        .downcast_ref::<chat::client::NoCredit>()
        .map_or_else(Limited::default, |spent| spent.limited)
}

/// The route `model` goes by, which names its provider.
fn whose(model: &chat::client::Model) -> Option<link_model_contract::selection::Route> {
    model
        .name
        .as_deref()
        .and_then(|name| link_model_contract::selection::Route::of_saved(&model.provider, name))
}

/// What a chat that failed as `kind` says, in Link's own words, never the
/// provider's or its client's, which may name a URL, a host path or a
/// credential: what went wrong, and what shows or fixes it. A hosted
/// model's refused key names the one command that hands over the right
/// one, `lnk agent model set` with `model` and `agent`'s ID, followed by
/// words, never by the sentence's end mark, which a person copying the
/// command would copy with it.
fn failed(
    kind: chat::Failure,
    limited: &Limited,
    backend: &Backend,
    model: &chat::client::Model,
    agent: &str,
) -> String {
    match (kind, backend) {
        (chat::Failure::Unreached, Backend::Local { port }) => format!(
            "nothing answers on port {port}: start the model's runtime there, and lnk model runtime list shows what runs here"
        ),
        (chat::Failure::RateLimited, Backend::Local { port }) => format!(
            "the model's runtime on port {port} refused it over its rate limit: wait a minute, and lnk agent log show has what it said"
        ),
        (chat::Failure::Overloaded, Backend::Local { port }) => {
            format!("the model's runtime on port {port} is busy: try again shortly")
        }
        (chat::Failure::Failing, Backend::Local { port }) => format!(
            "the model's runtime on port {port} is failing: lnk agent log show has what it said"
        ),
        (chat::Failure::ModelGone, Backend::Local { .. }) => {
            "the model's runtime doesn't have the model: lnk model runtime list shows what it serves"
                .into()
        }
        (chat::Failure::Unauthorized | chat::Failure::Refused, Backend::Local { .. }) => {
            "the model's runtime refused the request: lnk model runtime list shows what it serves"
                .into()
        }
        (chat::Failure::Unauthorized, Backend::Hosted { hosted })
            if hosted.key == link_model_contract::route::HostedKey::Model =>
        {
            let agent = match agent.is_empty() {
                true => String::new(),
                false => format!("agent:{agent}"),
            };
            chat::refusal::Keyed {
                provider: model.provider.clone(),
                model: model.name.clone().unwrap_or_default(),
                agent,
            }
            .refused()
        }
        (chat::Failure::Unauthorized, Backend::Hosted { .. }) => {
            "its provider refused the fallback model's key: lnk agent show shows the fallback model".into()
        }
        (kind, _) => {
            let whose = match backend {
                Backend::Hosted { .. } => whose(model),
                Backend::Local { .. } => None,
            };
            let whose = whose.map_or_else(
                || "its provider's".to_string(),
                |route| format!("{}'s", route.provider.title()),
            );
            chat::refusal::owner(kind, limited, &whose, std::time::SystemTime::now())
        }
    }
}

/// `told`, what a chat refused with `error` says, with the provider's
/// status and code where its words name no cause.
fn caused(error: &anyhow::Error, told: String) -> String {
    let cause = error
        .downcast_ref::<chat::client::Declined>()
        .and_then(|declined| declined.cause.as_deref());
    match (cause, told.split_once("refused the request:")) {
        (Some(cause), Some((who, next))) => format!("{who}refused the request ({cause}):{next}"),
        _ => told,
    }
}

async fn write_event<S: AsyncWrite + Unpin>(
    stream: &mut S,
    event: &chat::Stream,
    sent: &mut usize,
    limit: usize,
) -> anyhow::Result<()> {
    let mut bytes = serde_json::to_vec(event)?;
    bytes.push(b'\n');
    *sent += bytes.len();
    ensure!(*sent <= limit, "model stream exceeds byte budget");
    stream.write_all(&bytes).await?;
    stream.flush().await?;
    Ok(())
}

/// How `model` is asked `input`: where, the request itself, and what it
/// asks, counted from that same request.
fn ready(
    model: &chat::client::Model,
    input: &chat::Chat,
) -> anyhow::Result<(chat::client::Ask, Value, Option<super::context::Asked>)> {
    let prompt = input.prompt();
    let (ask, body) = chat::client::Ask::of(model, &prompt)?;
    let body = body.into_value();
    let asked = asked(ask.api(), &body, &prompt);
    Ok((ask, body, asked))
}

/// What `body`, `prompt` as a request in `api`, asks: its parts, its
/// instructions split by its spans, in the chat it names.
fn asked(
    api: link_model_contract::context::Api,
    body: &Value,
    prompt: &chat::Prompt,
) -> Option<super::context::Asked> {
    let mut asked = super::context::Asked::of(api, body, prompt.chat)?;
    // The instructions as composed, in place of their one part, where
    // they are the system prompt whole.
    let whole = prompt.system.len() as u64;
    if let Some(split) = link_model_contract::context::split(prompt.system, prompt.spans)
        && let Some(at) = asked
            .parts
            .iter()
            .position(|p| p.path == "instructions" && p.bytes == whole)
    {
        asked.parts.splice(at..=at, split);
    }
    asked.window = Some(u64::from(prompt.window));
    if prompt.price.is_some() {
        asked.price = prompt.price;
        asked.above = prompt.above.to_vec();
        asked.offers = prompt.offers.to_vec();
    }
    asked.parent = prompt.parent.map(str::to_owned);
    Some(asked)
}

#[cfg(test)]
mod held;
#[cfg(test)]
mod tests;
