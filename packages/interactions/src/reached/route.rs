//! A sandboxed program's end of the approvals route: one request at a
//! time, to its proxy on this machine's loopback, waited for. Its URL
//! holds the proxy's URL secret, so it's kept as a secret and never said.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use anyhow::{Context, ensure};
use link_secretive::Secret;

use super::{Answer, Ask, PROTOCOL, Request, Told, read};

/// How long a request waits to connect, and then for its answer: a call
/// that's given up is waited for less.
const WAIT: Duration = Duration::from_secs(30);

/// The most an answer is.
const ANSWER_MAX: u64 = 1 << 20;

/// The approvals route at its URL, on the agent's proxy.
#[derive(Clone, Debug)]
pub struct Route {
    url: std::sync::Arc<Secret>,
}

impl Route {
    /// The route at `url`: an error unless it's a plain `http://` URL of
    /// this machine, as a proxy's is.
    pub fn at(url: Secret) -> anyhow::Result<Self> {
        let route = Self {
            url: std::sync::Arc::new(url),
        };
        route.parts()?;
        Ok(route)
    }

    /// Its address and its path.
    fn parts(&self) -> anyhow::Result<(SocketAddr, String)> {
        let rest = self
            .url
            .expose()
            .strip_prefix("http://")
            .context("the approvals route's URL isn't an http:// URL")?;
        let (address, path) = rest.split_once('/').unwrap_or((rest, ""));
        let address: SocketAddr = address
            .parse()
            .ok()
            .filter(|a: &SocketAddr| a.ip().is_loopback())
            .context("the approvals route isn't on this machine's loopback")?;
        Ok((address, format!("/{path}")))
    }

    pub(super) fn ask(&self, ask: Ask) -> anyhow::Result<Told> {
        let body = serde_json::to_vec(&Request {
            protocol: PROTOCOL.current,
            ask,
        })?;
        let answer = self.post(&body).context("the approvals route")?;
        let answer: Answer =
            read(&answer, "the approvals route").context("reading the approvals route's answer")?;
        match answer.told {
            Told::Refused { why } => Err(anyhow::anyhow!(why)),
            told => Ok(told),
        }
    }

    /// The body of the answer to a `POST` of `body`.
    fn post(&self, body: &[u8]) -> anyhow::Result<Vec<u8>> {
        let (address, path) = self.parts()?;
        let mut stream = TcpStream::connect_timeout(&address, WAIT)?;
        stream.set_read_timeout(Some(WAIT))?;
        stream.set_write_timeout(Some(WAIT))?;
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes())?;
        stream.write_all(body)?;
        let mut answer = Vec::new();
        stream.take(ANSWER_MAX + 1).read_to_end(&mut answer)?;
        ensure!(answer.len() as u64 <= ANSWER_MAX, "its answer is too large");
        let split = answer
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .context("its answer has no head")?;
        let head = std::str::from_utf8(&answer[..split]).context("its answer's head")?;
        let status = head.split_whitespace().nth(1).unwrap_or_default();
        ensure!(status == "200", "it refused the call ({status})");
        Ok(answer[split + 4..].to_vec())
    }
}
