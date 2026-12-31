//! What the proxy answers itself, and how it reads the requests it
//! carries: on the one HTTP parser, [`link_sandbox_route::http`].

mod request;

pub use link_sandbox_route::http::*;

pub use request::{Browser, from_a_browser, one_request, proxy_authorized};
use tokio::io::AsyncWriteExt;

pub fn refusal(err: &anyhow::Error) -> &'static str {
    if format!("{err:#}").contains("refused:") {
        "403 Forbidden"
    } else {
        "502 Bad Gateway"
    }
}

/// Tells the client why its host couldn't be dialed: an upstream's 429
/// with what the upstream said of it, else [`refusal`]'s status alone.
pub async fn refuse<S: tokio::io::AsyncWrite + Unpin>(client: &mut S, err: &anyhow::Error) {
    match err.downcast_ref::<link_sandbox_route::dial::TooMany>() {
        Some(said) => {
            let text = format!("Link's sandbox: {said}\n");
            crate::bridged::answer(client, "429 Too Many Requests", &text).await;
        }
        None => reply(client, refusal(err)).await,
    }
}

/// A 407: a request without the run's proxy secret, and how to send it.
pub async fn unauthorized<S: tokio::io::AsyncWrite + Unpin>(client: &mut S) {
    let _ = client
        .write_all(
            b"HTTP/1.1 407 Proxy Authentication Required\r\n\
              Proxy-Authenticate: Basic realm=\"lnk sandbox\"\r\n\
              Content-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
}

/// A 429: over the wire's calls a minute, and when to try again.
pub async fn too_many<S: tokio::io::AsyncWrite + Unpin>(client: &mut S, wait: u64) {
    let _ = client
        .write_all(
            format!(
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {wait}\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    /// What a client is told when an upstream answers its CONNECT with
    /// `answer`.
    async fn told(answer: &'static str) -> String {
        let (near, mut far) = tokio::io::duplex(1024);
        tokio::spawn(async move {
            far.read_u8().await.unwrap();
            far.write_all(answer.as_bytes()).await.unwrap();
            // Held until the near end has read it.
            let _closed = far.read_to_end(&mut Vec::new()).await;
        });
        let err = link_sandbox_route::dial::http_connect(near, "example.org", 443)
            .await
            .err()
            .unwrap()
            .context("dialing");
        let mut client = Vec::new();
        refuse(&mut client, &err).await;
        String::from_utf8(client).unwrap()
    }

    /// An upstream that says its caller has used its share for now is
    /// passed on as it is, its reason in the body; any other refusal is
    /// the gateway's.
    #[tokio::test]
    async fn an_upstreams_429_reaches_the_client_with_its_reason() {
        let said = told("HTTP/1.1 429 It has more in 3 min\r\n\r\n").await;
        assert!(said.starts_with("HTTP/1.1 429 "), "{said}");
        assert!(said.contains("It has more in 3 min"), "{said}");
        let said = told("HTTP/1.1 503 Busy\r\n\r\n").await;
        assert!(said.starts_with("HTTP/1.1 502 "), "{said}");
    }
}
