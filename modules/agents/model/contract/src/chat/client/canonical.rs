//! Typed client for an agent's proved model namespace URL.
use super::*;
use tokio::sync::watch;
const LIMIT: usize = 8 << 20;

/// Link's rules apply to its proved routes; native provider calls have their own client.
pub fn client() -> anyhow::Result<link_fetch::Client> {
    static CLIENT: std::sync::LazyLock<Result<link_fetch::Client, String>> =
        std::sync::LazyLock::new(|| {
            link_fetch::Client::with_timeout(std::time::Duration::from_secs(600))
                .map_err(|error| error.to_string())
        });
    CLIENT.as_ref().cloned().map_err(anyhow::Error::msg)
}

/// A model selected within a proved namespace endpoint.
pub struct Target<'a> {
    pub url: &'a str,
    pub name: Option<&'a str>,
}

/// What the model namespace is asked: the prompt, and the model by name.
#[derive(Serialize)]
pub(crate) struct Named<'a> {
    #[serde(flatten)]
    pub(crate) prompt: &'a Prompt<'a>,
    pub(crate) name: Option<&'a str>,
}

pub async fn answer(
    client: &link_fetch::Client,
    target: Target<'_>,
    prompt: &Prompt<'_>,
    pieces: &mpsc::Sender<String>,
    mut separate: bool,
    mut cancelled: watch::Receiver<bool>,
    first: Option<std::time::Duration>,
) -> anyhow::Result<Answered> {
    // The prompt and the model's name, written straight from the prompt.
    let body = Named {
        prompt,
        name: target.name,
    };
    let target = link_secretive::Secret::from(format!("{}/chat", target.url));
    let start = Instant::now();
    let mut tries = 0;
    let mut response = loop {
        let request = client
            .secret_url(link_fetch::Method::POST, &target, "model/chat")
            .json(&body)
            .limit(LIMIT as u64);
        let sending = async {
            Ok::<_, Unreached>(match first {
                Some(first) => {
                    tokio::time::timeout(first.saturating_sub(start.elapsed()), request.stream())
                        .await
                        .map_err(|_| Unreached("no answer in time".into()))?
                }
                None => request.stream().await,
            })
        };
        let sent = tokio::select! {
            sent = sending => sent?,
            _ = asked_to_end(&mut cancelled) => return Ok(Answered::ended()),
        };
        match sent {
            Err(error) if bridge_busy(&error) && tries < busy().tries => {
                tries += 1;
                #[expect(
                    clippy::disallowed_methods,
                    reason = "backs off before asking a busy bridge again"
                )]
                tokio::time::sleep(std::time::Duration::from_millis(
                    busy().step_ms * u64::from(tries),
                ))
                .await;
            }
            sent => break sent.map_err(request_error)?,
        }
    };
    let mut pending = Vec::new();
    let mut total = 0;
    let mut text = String::new();
    let mut began = false;
    loop {
        let reading = async {
            match (first, began) {
                (Some(first), false) => {
                    tokio::time::timeout(first.saturating_sub(start.elapsed()), response.chunk())
                        .await
                        .map_err(|_| Unreached("nothing back in time".into()))?
                }
                _ => response.chunk().await,
            }
            .map_err(anyhow::Error::from)
        };
        let chunk = tokio::select! {chunk=reading=>chunk?,_ = asked_to_end(&mut cancelled)=>return Ok(Answered{text,interrupted:true,..Default::default()})};
        let Some(chunk) = chunk else {
            bail!("model/chat ended without its answer");
        };
        total += chunk.len();
        anyhow::ensure!(total <= LIMIT, "model stream exceeds byte budget");
        pending.extend_from_slice(&chunk);
        while let Some(end) = pending.iter().position(|b| *b == b'\n') {
            let event: super::super::Stream = serde_json::from_slice(&pending[..end])?;
            pending.drain(..=end);
            began = true;
            match event {
                super::super::Stream::Text { text: piece } => {
                    text.push_str(&piece);
                    let piece = if std::mem::take(&mut separate) {
                        format!("\n\n{piece}")
                    } else {
                        piece
                    };
                    // not an error: whoever asked may be gone, and the answer is kept
                    drop(pieces.send(piece).await);
                }
                super::super::Stream::Answer { answer } => return Ok(*answer),
                // After its text went out, a failure is the answer cut
                // short, never one to ask again and repeat what was said.
                super::super::Stream::Error {
                    kind,
                    message,
                    tokens,
                    ..
                } if !text.is_empty() => {
                    return Err(CutShort {
                        kind,
                        why: message,
                        tokens,
                    }
                    .into());
                }
                super::super::Stream::Error {
                    kind,
                    message,
                    said,
                    limited,
                    tokens,
                } => {
                    let limited = limited.unwrap_or_default();
                    let error = refused(kind, message, said, limited);
                    return Err(spent(error, tokens.unwrap_or_default()));
                }
            }
        }
    }
}

/// `busy.toml`: how a call the sandbox's bridge answered busy is asked again.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Busy {
    tries: u32,
    step_ms: u64,
}

fn busy() -> &'static Busy {
    static BUSY: std::sync::LazyLock<Busy> = std::sync::LazyLock::new(|| {
        toml::from_str(include_str!("busy.toml")).expect("busy.toml is a Busy")
    });
    &BUSY
}

/// Whether `error` is the sandbox's bridge answering busy: a 503 in Link's
/// sandbox's own words, which it answers only when its bridge did nothing
/// with the call, so asking again repeats nothing. A provider's own 503
/// comes inside a 200's stream, never as this.
fn bridge_busy(error: &link_fetch::Error) -> bool {
    matches!(error, link_fetch::Error::Failed(refusal)
        if refusal.status == 503 && refusal.reason().starts_with("Link's sandbox:"))
}

/// A model/chat call that wasn't answered, by the contract's [`Failure`]
/// kinds, each saying what the service said (its route is named
/// `model/chat`, never by its URL): a 429, or a 5xx that's busy, is
/// overloaded; a gateway's that couldn't reach the model, unreached; any
/// other refusal, refused, as it was.
fn request_error(error: link_fetch::Error) -> anyhow::Error {
    let said = error.to_string();
    match &error {
        link_fetch::Error::Unreachable { .. } => Unreached(said).into(),
        link_fetch::Error::Later(_) => Overloaded::said(Unavailable::Busy, said).into(),
        link_fetch::Error::Failed(refusal) => match failure(refusal.status) {
            Failure::Overloaded => Overloaded::said(Unavailable::Busy, said).into(),
            Failure::TooLarge => TooLarge(said).into(),
            // The sandbox couldn't reach or start the model module's bridge.
            Failure::Unreached => {
                Unreached(format!("{said}; lnk mod list shows the modules lnk finds")).into()
            }
            _ => error.into(),
        },
        _ => error.into(),
    }
}

/// The contract's kind of what the model service answers: busy, a gateway
/// that couldn't reach it, a request larger than it takes, or a refusal.
fn failure(status: u16) -> Failure {
    match status {
        413 => Failure::TooLarge,
        503 => Failure::Overloaded,
        502 | 504 => Failure::Unreached,
        _ => Failure::Refused,
    }
}
pub async fn get<T: serde::de::DeserializeOwned>(
    client: &link_fetch::Client,
    url: &str,
    action: &str,
) -> anyhow::Result<T> {
    let target = link_secretive::Secret::from(format!("{url}/{action}"));
    Ok(client
        .secret_url(link_fetch::Method::GET, &target, "model action")
        .limit(LIMIT as u64)
        .answer()
        .await?)
}
pub async fn post<T: serde::de::DeserializeOwned>(
    client: &link_fetch::Client,
    url: &str,
    action: &str,
    input: &impl serde::Serialize,
) -> anyhow::Result<T> {
    let target = link_secretive::Secret::from(format!("{url}/{action}"));
    Ok(client
        .secret_url(link_fetch::Method::POST, &target, "model action")
        .json(input)
        .limit(LIMIT as u64)
        .answer()
        .await?)
}

impl Answered {
    /// What a model asked to end before it said anything answered.
    pub(super) fn ended() -> Self {
        Self {
            interrupted: true,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refusal the model's bridge gives no reason of its own for is told
    /// as one, so a request is asked again without its files.
    #[test]
    fn a_bridges_refusal_is_a_declined() {
        let error = refused(Failure::Refused, "no".into(), None, Limited::default());
        assert!(error.is::<Declined>());
    }

    use tokio::io::AsyncWriteExt;

    /// The namespace is asked the prompt's every field and the model's
    /// name, written straight from the prompt: the tree its prompt makes,
    /// with the name beside it, named or not.
    #[test]
    fn the_namespace_is_asked_the_prompt_and_the_name() {
        let messages = [Message {
            role: "user".into(),
            text: "hi".into(),
            ..Message::default()
        }];
        let prompt = Prompt {
            offers: &[],
            system: "s",
            messages: &messages,
            tools: &[],
            answer: 10,
            window: 100,
            price: None,
            above: &[],
            thinking: Think::default(),
            fast: false,
            chat: Some("c"),
            spans: &[],
            parent: None,
            data: Some(crate::policy::Data::ZeroRetention),
            cache: Cache::Lasts("1h"),
        };
        for name in [Some("claude-haiku-5-5"), None] {
            let mut tree = serde_json::to_value(prompt).unwrap();
            tree["name"] = json!(name);
            let written = serde_json::to_vec(&Named {
                prompt: &prompt,
                name,
            })
            .unwrap();
            let read: Value = serde_json::from_slice(&written).unwrap();
            assert_eq!(read, tree);
        }
    }

    #[tokio::test]
    async fn proved_reads_refuse_unknown_fields_and_redirects_without_disclosing_the_url() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/capability/model", listener.local_addr().unwrap());
        let replies = [
            (
                "200 OK",
                r#"{"ready":true,"loaded":[],"host_path":"private"}"#,
            ),
            ("302 Found", ""),
            ("200 OK", r#"["plain-model"]"#),
        ];
        let serving = tokio::spawn(async move {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                link_sandbox_route::http::read_head(&mut stream)
                    .await
                    .unwrap();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\nLocation: /followed\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let client = client().unwrap();
        let error = get::<crate::api::Status>(&client, &url, "status")
            .await
            .unwrap_err();
        assert!(!error.to_string().contains("capability"));
        let error = get::<Vec<String>>(&client, &url, "list").await.unwrap_err();
        assert!(error.to_string().contains("redirect"));
        assert!(!error.to_string().contains("capability"));
        assert_eq!(
            get::<Vec<String>>(&client, &url, "list").await.unwrap(),
            ["plain-model"]
        );
        serving.await.unwrap();
    }

    /// Each refusal of a model/chat call keeps what the service said,
    /// sorted into the contract's kinds the fallback acts on, and never
    /// names the route's URL.
    #[tokio::test]
    async fn a_refused_chat_says_why_by_its_kind() {
        let listener = tokio::net::TcpListener::from_std({
            let listener = link_test_kit::net::Held::loopback().listener();
            listener.set_nonblocking(true).unwrap();
            listener
        })
        .unwrap();
        let url = format!(
            "http://{}/capability/model/chat",
            listener.local_addr().unwrap()
        );
        let bridge = "Link's sandbox: the model-action-chat route's bridge couldn't be reached";
        let replies = [
            ("429 Too Many Requests", "Retry-After: 7\r\n", "slow down"),
            ("503 Service Unavailable", "", "busy"),
            ("502 Bad Gateway", "", bridge),
            ("500 Internal Server Error", "", "it broke"),
            (
                "403 Forbidden",
                "",
                "model action failed or its input was refused",
            ),
        ];
        let serving = tokio::spawn(async move {
            for (status, header, body) in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                // The whole request is read before it's answered.
                let (head, mut asked) = link_sandbox_route::http::read_head(&mut stream)
                    .await
                    .unwrap();
                let length = link_sandbox_route::http::RequestHead::parse(&head)
                    .unwrap()
                    .length()
                    .unwrap() as usize;
                let read = asked.len();
                asked.resize(length, 0);
                tokio::io::AsyncReadExt::read_exact(&mut stream, &mut asked[read..])
                    .await
                    .unwrap();
                let response = format!(
                    "HTTP/1.1 {status}\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let client = client().unwrap();
        let target = link_secretive::Secret::from(url);
        let mut errors = Vec::new();
        for _ in replies {
            let asked = client
                .secret_url(link_fetch::Method::POST, &target, "model/chat")
                .json(&json!({}))
                .stream()
                .await;
            let Err(error) = asked else {
                panic!("a refusal is an error");
            };
            errors.push(request_error(error));
        }
        serving.await.unwrap();
        for error in &errors {
            assert!(!error.to_string().contains("capability"), "{error}");
        }
        assert!(errors[0].is::<Overloaded>(), "{}", errors[0]);
        assert!(errors[0].to_string().contains("slow down"), "{}", errors[0]);
        assert!(errors[0].to_string().contains("7s"), "{}", errors[0]);
        assert!(errors[1].is::<Overloaded>(), "{}", errors[1]);
        assert!(errors[1].to_string().contains("busy"), "{}", errors[1]);
        assert!(errors[2].is::<Unreached>(), "{}", errors[2]);
        assert!(errors[2].to_string().contains(bridge), "{}", errors[2]);
        assert!(
            errors[2].to_string().contains("lnk mod list"),
            "{}",
            errors[2]
        );
        for (error, said) in [(&errors[3], "it broke"), (&errors[4], "input was refused")] {
            assert!(
                !error.is::<Overloaded>() && !error.is::<Unreached>(),
                "{error}"
            );
            assert!(error.to_string().contains(said), "{error}");
        }
    }

    /// A model/chat failure after some text came is the answer cut short,
    /// whatever its kind: never [`Overloaded`] or [`Unreached`], which a
    /// fallback would answer again, repeating what was said. Before any
    /// text, the same failure keeps its kind.
    #[tokio::test]
    async fn a_failure_after_text_is_the_answer_cut_short() {
        let listener = tokio::net::TcpListener::from_std({
            let listener = link_test_kit::net::Held::loopback().listener();
            listener.set_nonblocking(true).unwrap();
            listener
        })
        .unwrap();
        let url = format!("http://{}/capability/model", listener.local_addr().unwrap());
        let failed = r#"{"event":"error","kind":"overloaded","message":"the model is busy"}"#;
        let streams = [
            format!("{{\"event\":\"text\",\"text\":\"Runway is\"}}\n{failed}\n"),
            format!("{failed}\n"),
        ];
        let serving = tokio::spawn(async move {
            for body in streams {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (head, mut asked) = link_sandbox_route::http::read_head(&mut stream)
                    .await
                    .unwrap();
                let length = link_sandbox_route::http::RequestHead::parse(&head)
                    .unwrap()
                    .length()
                    .unwrap() as usize;
                let read = asked.len();
                asked.resize(length, 0);
                tokio::io::AsyncReadExt::read_exact(&mut stream, &mut asked[read..])
                    .await
                    .unwrap();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let client = client().unwrap();
        let chat: Chat =
            serde_json::from_value(json!({"system":"s","messages":[],"answer":512,"window":8192}))
                .unwrap();
        let mut errors = Vec::new();
        for _ in 0..2 {
            let (pieces, _kept) = mpsc::channel(8);
            let (_cancel, cancelled) = watch::channel(false);
            let target = Target {
                url: &url,
                name: None,
            };
            let prompt = chat.prompt();
            let asked = answer(&client, target, &prompt, &pieces, false, cancelled, None);
            errors.push(asked.await.unwrap_err());
        }
        serving.await.unwrap();
        let cut = errors[0].downcast_ref::<CutShort>().expect("cut short");
        assert!(matches!(cut.kind, Failure::Overloaded));
        assert!(!errors[0].is::<Overloaded>(), "{}", errors[0]);
        assert!(errors[1].is::<Overloaded>(), "{}", errors[1]);
    }

    /// A chat the sandbox's bridge answers busy, in its own words, did
    /// nothing, and is asked again until answered; a 503 not in its words
    /// (a service's own busy) is the provider's overload, said at once.
    #[tokio::test]
    async fn a_chat_the_bridge_answers_busy_is_asked_again() {
        let listener = tokio::net::TcpListener::from_std({
            let listener = link_test_kit::net::Held::loopback().listener();
            listener.set_nonblocking(true).unwrap();
            listener
        })
        .unwrap();
        let url = format!("http://{}/capability/model", listener.local_addr().unwrap());
        let busy = "Link's sandbox: the model bridge is busy: try again";
        let answered = r#"{"event":"text","text":"Runway is 14 months"}"#;
        let replies = [
            ("503 Service Unavailable", busy.to_string()),
            ("503 Service Unavailable", busy.to_string()),
            ("200 OK", format!("{answered}\n")),
            ("503 Service Unavailable", "busy".to_string()),
        ];
        let serving = tokio::spawn(async move {
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (head, mut asked) = link_sandbox_route::http::read_head(&mut stream)
                    .await
                    .unwrap();
                let length = link_sandbox_route::http::RequestHead::parse(&head)
                    .unwrap()
                    .length()
                    .unwrap() as usize;
                let read = asked.len();
                asked.resize(length, 0);
                tokio::io::AsyncReadExt::read_exact(&mut stream, &mut asked[read..])
                    .await
                    .unwrap();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let client = client().unwrap();
        let chat: Chat =
            serde_json::from_value(json!({"system":"s","messages":[],"answer":512,"window":8192}))
                .unwrap();
        let ask = || {
            let (pieces, kept) = mpsc::channel(8);
            let (cancel, cancelled) = watch::channel(false);
            (pieces, kept, cancel, cancelled)
        };
        let prompt = chat.prompt();
        let (pieces, mut kept, _cancel, cancelled) = ask();
        let target = Target {
            url: &url,
            name: None,
        };
        let first = answer(&client, target, &prompt, &pieces, false, cancelled, None).await;
        // The stream ended after its text: what came is the bridge's
        // answer, not a busy refusal.
        let said = kept.try_recv().expect("the text after two busy answers");
        assert!(said.contains("Runway is 14 months"), "{said}");
        if let Err(err) = &first {
            assert!(!err.to_string().contains("busy"), "{err}");
        }
        let (pieces, _kept, _cancel, cancelled) = ask();
        let target = Target {
            url: &url,
            name: None,
        };
        let error = answer(&client, target, &prompt, &pieces, false, cancelled, None)
            .await
            .unwrap_err();
        assert!(error.is::<Overloaded>(), "{error}");
        serving.await.unwrap();
    }
}
