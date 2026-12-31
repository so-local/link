//! Native provider carriers retain the caller's approved exit, key checks and server-tool filter.
use crate::bridge::hosted::Body;
use crate::bridge::hosted::room::{Held, Whose};
use link_format::WithinExt;
use link_model_contract::{
    chat,
    route::{
        HostedKey,
        actions::{Api, Backend},
    },
};
use link_sandbox_binding::Identity;
use link_secretive::Duplicate;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

pub(super) struct Endpoint {
    pub model: chat::client::Model,
    pub credentials: Credentials,
    relay: Option<Relay>,
}
/// A request built here for the relay, in the room it was read in, taken
/// by the one call that sends it.
type Handed = Arc<Mutex<Option<(Body, Held)>>>;
/// The credentials a call was sent with, which nothing said of it repeats:
/// the placeholder the action's client sends, and the real key the relay
/// puts in its place.
#[derive(Default)]
pub(super) struct Credentials(Vec<link_secretive::Secret>);
impl Credentials {
    /// `text`, a provider's own words, with each taken out.
    pub fn taken_out(&self, text: &str) -> String {
        self.0
            .iter()
            .map(|credential| credential.expose().as_str())
            .filter(|credential| !credential.is_empty())
            .fold(text.to_owned(), |text, credential| {
                text.replace(credential, "<credential>")
            })
    }
}
struct Relay {
    socket: PathBuf,
    handed: Handed,
    serving: tokio::task::JoinHandle<()>,
}
impl Drop for Relay {
    fn drop(&mut self) {
        self.serving.abort();
        link_format::aside_unless_missing(&self.socket, std::fs::remove_file(&self.socket));
    }
}
/// The relay's socket in the temporary folder, `secret` in its name: short,
/// as a Mac's own such folder, `/private/var/folders/<2>/<30>/T/`, leaves 46
/// bytes of the 103 a socket's path may have there.
fn socket_name(secret: &str) -> String {
    format!("lnk-{secret}.sock")
}
impl Endpoint {
    /// The body the client sends for `request`, built from a call of
    /// `length` bytes. A hosted provider's relay is handed the request
    /// itself, to check, write once and send in place of the empty body
    /// the client sends it, and `room` with it, so it never waits for that
    /// twice. A runtime here is sent it as it is.
    pub async fn body(&self, request: Value, length: usize, room: Held) -> anyhow::Result<Vec<u8>> {
        let stood_in = link_model_contract::stand_in::stood_in(&self.model.provider)?;
        match &self.relay {
            Some(relay) if !stood_in => {
                *relay.handed.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some((Body::Built { request, length }, room));
                Ok(Vec::new())
            }
            _ => {
                let write = move |request| crate::bridge::hosted::written_from(&request, length);
                Ok(room.run(request, write).await??)
            }
        }
    }

    pub fn client(&self) -> anyhow::Result<reqwest::Client> {
        if let Some(relay) = &self.relay {
            // This carrier belongs to this grant and lives only as long as
            // its endpoint. Never pool it with another grant's relay.
            return Ok(client().unix_socket(relay.socket.clone()).build()?);
        }
        static LOCAL: std::sync::LazyLock<reqwest::Client> =
            std::sync::LazyLock::new(|| client().build().expect("static loopback client is valid"));
        Ok(LOCAL.clone())
    }
}

/// Both carriers use plain HTTP: loopback, or an already proved Unix
/// socket. The hosted relay owns TLS to its provider, outside this client.
fn client() -> reqwest::ClientBuilder {
    link_fetch::install_crypto_provider();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .tls_certs_only(std::iter::empty())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(600))
}
/// Where `grant`'s model is reached, with the key the store grants
/// the service `who` acts as when the grant hands none, for a request of
/// `whose`.
pub(super) async fn target(
    grant: &Api,
    who: &Identity,
    via: &str,
    whose: &Whose,
) -> anyhow::Result<Endpoint> {
    match &grant.backend {
        Backend::Local { port } => Ok(Endpoint {
            model: chat::client::Model {
                provider: "local".into(),
                base_url: Some(format!("http://127.0.0.1:{port}")),
                name: Some(grant.name.clone()),
                ..Default::default()
            },
            credentials: Credentials::default(),
            relay: None,
        }),
        Backend::Hosted { hosted } => {
            let key = match &hosted.key {
                HostedKey::Handed(key) => key.duplicate(),
                _ => {
                    let service = who.service.clone();
                    let named = hosted.duplicate();
                    tokio::task::spawn_blocking(move || super::super::granted_key(&service, &named))
                        .await??
                        .map_err(anyhow::Error::msg)?
                }
            };
            // Its refusal is Link's own words, naming no key.
            let key = super::said(hosted.with_key(key))?;
            let upstream = link_sandbox_route::dial::upstream(via)?;
            let socket = std::env::temp_dir().join(socket_name(&link_sandbox_route::url_secret()?));
            let listener = link_sandbox_route::socket::listen_async(&socket, Default::default())?;
            let model = chat::client::Model {
                provider: key.provider.clone(),
                name: Some(grant.name.clone()),
                api_key: key.placeholder.duplicate(),
                base_url: Some(
                    if key.provider == "anthropic" {
                        "http://model/_link/model"
                    } else {
                        "http://model/_link/model/v1"
                    }
                    .into(),
                ),
                names_requests: false,
            };
            let credentials = Credentials(vec![key.key.duplicate(), key.placeholder.duplicate()]);
            let handed = Handed::default();
            let to_send = handed.clone();
            let whose = whose.clone();
            #[cfg(test)]
            let test_provider = TEST_PROVIDER.try_with(|port| *port).ok();
            let way = link_sandbox_route::pool::WayOut::new(who, via);
            let serving = tokio::spawn(async move {
                let mut calls = tokio::task::JoinSet::new();
                loop {
                    tokio::select! {
                        accepted=listener.accept()=>{
                            let Ok((mut stream,_))=accepted else {return;};let key=key.duplicate();let way=way.clone();let whose=whose.clone();let to_send=to_send.clone();
                            calls.spawn(async move {
                                let (head,rest)=tokio::time::timeout(link_sandbox_route::http::HEAD_TIMEOUT,link_sandbox_route::http::read_head(&mut stream)).await.within("no native request in time")??;
                                // Only the call that sends one takes it, never the models' list.
                                let built=if head.starts_with(b"POST ") {to_send.lock().unwrap_or_else(PoisonError::into_inner).take()} else {None};
                                let counter=super::super::usage::Counter::new();
                                #[cfg(test)]
                                if let Some(port)=test_provider {
                                    let pool=link_sandbox_route::pool::Pool::new();
                                    return super::super::hosted::relay_built(link_sandbox_route::Unsaid(stream),&head,rest,built,&whose,&key,true,&pool,way,&counter,|_| async move {Ok(tokio::net::TcpStream::connect(("127.0.0.1",port)).await?)}).await;
                                }
                                // The canonical action records its usage once, after its typed answer.
                                super::super::hosted::relay_built(link_sandbox_route::Unsaid(stream),&head,rest,built,&whose,&key,true,&super::super::KEPT,way,&counter,|host| async move {link_sandbox_route::tls::connect(&host,upstream).await}).await
                            });
                        },
                        Some(done)=calls.join_next(),if !calls.is_empty()=>{
                            // Its action says only that the call failed.
                            let done=done.map_err(anyhow::Error::from).and_then(|carried|carried);
                            link_format::Reported::reported(done,"carry a model action's request to its provider");
                        },
                    }
                }
            });
            Ok(Endpoint {
                model,
                credentials,
                relay: Some(Relay {
                    socket,
                    handed,
                    serving,
                }),
            })
        }
    }
}

#[cfg(test)]
tokio::task_local! {
    /// The port of this machine a test's provider answers on, dialed in
    /// place of a hosted provider's own host, without TLS.
    pub(super) static TEST_PROVIDER: u16;
}

#[cfg(test)]
impl Credentials {
    pub fn of(credential: &str) -> Self {
        Self(vec![credential.to_string().into()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    /// Under a Mac's own temporary folder, the relay's socket can be bound.
    #[test]
    fn the_relays_socket_fits_a_macs_temporary_folder() {
        let folder = format!("/private/var/folders/zz/{}/T/", "x".repeat(30));
        let secret = link_sandbox_route::url_secret().unwrap();
        let socket = folder + &super::socket_name(&secret);
        assert!(socket.len() <= 103, "{} bytes: {socket}", socket.len());
    }

    #[tokio::test]
    async fn local_actions_reuse_transport_and_read_fresh_answers() {
        use axum::{Json, Router, extract::ConnectInfo, routing::get};
        use std::{
            collections::BTreeMap,
            net::SocketAddr,
            sync::{Arc, Mutex},
        };

        let peers = Arc::new(Mutex::new(BTreeMap::new()));
        let seen = peers.clone();
        let app = Router::new().route(
            "/v1/models",
            get(move |ConnectInfo(peer): ConnectInfo<SocketAddr>| {
                let seen = seen.clone();
                async move {
                    let mut seen = seen.lock().unwrap();
                    let requests = seen.entry(peer).or_insert(0);
                    *requests += 1;
                    Json(serde_json::json!({"requests": requests}))
                }
            }),
        );
        let listener = link_test_kit::Held::loopback();
        let port = listener.address().port();
        let listener = listener.listener();
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let serving = tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        let grant = Api {
            backend: Backend::Local { port },
            name: "test-model".into(),
            allow: None,
            fallback: false,
            transcribe: None,
            window: None,
            answer: None,
        };
        for expected in [1, 2] {
            // Each action gets a new endpoint; only the transport is shared.
            let endpoint = target(&grant, &Identity::default(), "direct", &Whose("one".into()))
                .await
                .unwrap();
            let answer = endpoint
                .client()
                .unwrap()
                .get(chat::client::models_url(&endpoint.model).unwrap())
                .send()
                .await
                .unwrap()
                .bytes()
                .await
                .unwrap();
            let answer: serde_json::Value = serde_json::from_slice(&answer).unwrap();
            assert_eq!(answer["requests"], expected);
        }
        assert_eq!(peers.lock().unwrap().len(), 1);
        serving.abort();
    }

    #[tokio::test]
    async fn hosted_actions_use_the_proved_upstream_and_remove_the_private_carrier() {
        let proxy = link_test_kit::Held::loopback();
        let via = format!("http://{}", proxy.address());
        let proxy = proxy.listener();
        proxy.set_nonblocking(true).unwrap();
        let proxy = tokio::net::TcpListener::from_std(proxy).unwrap();
        let contacted = tokio::spawn(async move {
            let (mut stream, _) = proxy.accept().await.unwrap();
            let (head, _) = link_sandbox_route::http::read_head(&mut stream)
                .await
                .unwrap();
            assert!(head.starts_with(b"CONNECT api.openai.com:443 "));
            stream
                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        let made = link_sandbox_route::Placeholders::new().unwrap();
        let secret = link_secretive::Secret::from("sk-proj-not-a-real-secret".to_string());
        let grant = Api {
            backend: Backend::Hosted {
                hosted: link_model_contract::route::Hosted::new(
                    &made,
                    "openai",
                    HostedKey::Handed(secret.duplicate()),
                    &secret,
                    false,
                ),
            },
            name: "test-model".into(),
            allow: None,
            fallback: false,
            transcribe: None,
            window: None,
            answer: None,
        };
        let endpoint = target(&grant, &Identity::default(), &via, &Whose("one".into()))
            .await
            .unwrap();
        let socket = endpoint.relay.as_ref().unwrap().socket.clone();
        // The client's production deadlines bound this request. Observe the
        // actual refusal instead of racing it against a second startup timer.
        let response = endpoint
            .client()
            .unwrap()
            .get(chat::client::models_url(&endpoint.model).unwrap())
            .bearer_auth(endpoint.model.api_key.expose())
            .send()
            .await
            .unwrap();
        assert!(!response.status().is_success());
        contacted.await.unwrap();
        drop(endpoint);
        assert!(!socket.exists());
    }
}
