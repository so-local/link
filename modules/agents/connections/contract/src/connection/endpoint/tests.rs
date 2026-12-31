//! How a harness is reached: proved first, waited for while it starts, and
//! handed nothing it hasn't proved it should have.

use super::*;

/// A harness that comes up is found soon after, for how long it took,
/// and one that never does isn't asked without end.
#[test]
fn a_harness_coming_up_is_looked_for_as_often_as_its_start_is_short() {
    use std::time::Duration;
    let (mut waited, mut looks) = (Duration::ZERO, 0);
    while waited < Duration::from_secs(60) {
        let next = look_again(waited);
        let late = (waited / 10).max(STARTED_LOOK);
        assert!(next <= late, "up after {waited:?}, found {next:?} later");
        waited += next;
        looks += 1;
    }
    assert!(looks <= 300, "looked {looks} times in a minute");
}

/// What one connection to a stand-in endpoint carried, request by
/// request: each one's head and body.
type Carried = std::sync::Arc<std::sync::Mutex<Vec<Vec<String>>>>;

/// How a stand-in endpoint answers the challenge.
#[derive(Clone, Copy)]
enum Answer {
    /// 200 to everything, with no proof: a program that took the port.
    Anything,
    /// A proof made with another key.
    OtherKey,
    /// The proof, with the key: the harness.
    Harness,
}

/// A stand-in endpoint on a port of its own, answering `answer`, and
/// what each connection to it carried. Its ACP's WebSocket opens.
async fn stand_in(answer: Answer) -> (u16, Carried) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let carried: Carried = Default::default();
    let all = carried.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(stand_in_carries(stream, answer, all.clone()));
        }
    });
    (port, carried)
}

/// [`stand_in`] on a Unix socket at `path`, as a sandbox's `in.sock`
/// is when `port` (two bytes, which it checks) comes first.
async fn stand_in_socket(answer: Answer, path: &std::path::Path, port: Option<u16>) -> Carried {
    use tokio::io::AsyncReadExt;
    let listener = tokio::net::UnixListener::bind(path).unwrap();
    let carried: Carried = Default::default();
    let all = carried.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            if let Some(port) = port
                && stream.read_u16().await.ok() != Some(port)
            {
                continue;
            }
            tokio::spawn(stand_in_carries(stream, answer, all.clone()));
        }
    });
    carried
}

/// What a stand-in endpoint does with one connection: answers each
/// request, kept in `carried`.
async fn stand_in_carries<S>(stream: S, answer: Answer, carried: Carried)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
    let n = {
        let mut carried = carried.lock().unwrap();
        carried.push(Vec::new());
        carried.len() - 1
    };
    let mut stream = tokio::io::BufReader::new(stream);
    loop {
        let mut head = String::new();
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                return;
            }
            head.push_str(&line);
            if line == "\r\n" {
                break;
            }
        }
        let header = |name: &str| {
            head.lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
                })
                .unwrap_or_default()
        };
        let length: usize = header("content-length").parse().unwrap_or(0);
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.unwrap();
        let request = format!("{head}{}", String::from_utf8_lossy(&body));
        carried.lock().unwrap()[n].push(request);
        let answer = if head.starts_with("GET /_link/proof") {
            let challenge = header("link-challenge");
            let proof = match answer {
                Answer::Anything => String::new(),
                Answer::OtherKey => {
                    let proof = crate::harness::endpoint_proof(
                        &link_secretive::Secret::from("other".to_string()),
                        &challenge,
                    );
                    format!("Link-Proof: {proof}\r\n")
                }
                Answer::Harness => {
                    let proof = crate::harness::endpoint_proof(
                        &link_secretive::Secret::from("the-key".to_string()),
                        &challenge,
                    );
                    format!("Link-Proof: {proof}\r\n")
                }
            };
            format!("HTTP/1.1 200 OK\r\n{proof}Content-Length: 0\r\n\r\n")
        } else {
            // ACP's WebSocket, opened: what it then carries is the
            // ACP client's to test.
            let accept = tokio_tungstenite::tungstenite::handshake::derive_accept_key(
                header("sec-websocket-key").as_bytes(),
            );
            let _ = stream
                .get_mut()
                .write_all(
                    format!(
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                         Connection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await;
            return;
        };
        if stream.get_mut().write_all(answer.as_bytes()).await.is_err() {
            return;
        }
    }
}

/// [`stand_in`] that first closes `closed` connections unanswered,
/// as a sandbox's proxy does while its harness starts again.
async fn stand_in_after(closed: usize, answer: Answer) -> (u16, Carried) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let carried: Carried = Default::default();
    let all = carried.clone();
    tokio::spawn(async move {
        for _ in 0..closed {
            drop(listener.accept().await);
        }
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(stand_in_carries(stream, answer, all.clone()));
        }
    });
    (port, carried)
}

fn bridge_to(port: u16, proof: bool) -> Bridge {
    Bridge {
        agent: "main".into(),
        endpoint: format!("http://127.0.0.1:{port}/acp"),
        key: "the-key".to_string().into(),
        proof,
        ..Bridge::default()
    }
}

/// Whatever else took the agent's port, answering anything, or with a
/// proof made with another key, gets neither the key nor the message.
#[tokio::test]
async fn a_stand_in_that_cant_prove_gets_neither_the_key_nor_the_message() {
    for answer in [Answer::Anything, Answer::OtherKey] {
        let (port, carried) = stand_in(answer).await;
        let (progress, _) = tokio::sync::watch::channel(Progress::default());
        let err = ask(
            &bridge_to(port, true),
            "telegram:42",
            "my secret plans",
            &progress,
        )
        .await
        .unwrap_err();
        assert!(format!("{err:#}").contains("isn't its harness"), "{err:#}");
        let carried = format!("{:?}", carried.lock().unwrap());
        assert!(carried.contains("/_link/proof"), "{carried}");
        for never in ["the-key", "my secret plans", "uthorization", "telegram:42"] {
            assert!(!carried.contains(never), "{never} reached it: {carried}");
        }
    }
}

/// The harness proves it holds the key, and the key and its ACP's
/// WebSocket go on the connection that proved it. Without `proof` (an
/// adapter that can't), the WebSocket opens as it always did.
#[tokio::test]
async fn the_harness_proves_it_and_gets_the_message_on_that_connection() {
    let (port, carried) = stand_in(Answer::Harness).await;
    upgraded(&bridge_to(port, true)).await.unwrap();
    let carried = carried.lock().unwrap().clone();
    let proved: Vec<&Vec<String>> = carried
        .iter()
        .filter(|c| c.iter().any(|r| r.starts_with("GET /_link/proof")))
        .collect();
    assert_eq!(proved.len(), 1, "{carried:?}");
    assert_eq!(proved[0].len(), 2, "{carried:?}");
    let opened = &proved[0][1];
    assert!(opened.starts_with("GET /acp"), "{opened}");
    assert!(opened.contains("authorization: Bearer the-key"), "{opened}");
    // Each names its agent, the proof too.
    for request in proved[0] {
        assert!(request.contains("link-agent: main"), "{request}");
    }

    let (port, carried) = stand_in(Answer::Anything).await;
    upgraded(&bridge_to(port, false)).await.unwrap();
    let carried = format!("{:?}", carried.lock().unwrap());
    assert!(!carried.contains("/_link/proof"), "{carried}");
    assert!(carried.contains("Bearer the-key"), "{carried}");
}

/// A harness starting again closes connections unanswered until it's
/// up; the message waits for it, and goes on the connection that
/// proved it, never "isn't its harness".
#[tokio::test]
async fn a_connection_closed_unanswered_is_tried_again() {
    let (port, carried) = stand_in_after(2, Answer::Harness).await;
    upgraded(&bridge_to(port, true)).await.unwrap();
    // Another test's probe of a port it once held can reach this one.
    let carried = carried.lock().unwrap().clone();
    let proved: Vec<&Vec<String>> = carried
        .iter()
        .filter(|c| c.iter().any(|r| r.starts_with("GET /_link/proof")))
        .collect();
    assert_eq!(proved.len(), 1, "{carried:?}");
    assert!(proved[0][1].contains("Bearer the-key"), "{carried:?}");
}

/// A harness stopping proves it's the harness, then closes the
/// connection as its ACP is opened: the next one is, and carries the
/// message.
#[tokio::test]
async fn a_connection_closed_once_proved_is_tried_again() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    // Closed as the proof goes, and as the WebSocket is asked for.
    for asked in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let carried: Carried = Default::default();
        let all = carried.clone();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = tokio::io::BufReader::new(stream);
            let mut challenge = String::new();
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("link-challenge:") {
                    challenge = value.trim().to_string();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let key = link_secretive::Secret::from("the-key".to_string());
            let proof = crate::harness::endpoint_proof(&key, &challenge);
            let answer =
                format!("HTTP/1.1 200 OK\r\nLink-Proof: {proof}\r\nContent-Length: 0\r\n\r\n");
            stream.get_mut().write_all(answer.as_bytes()).await.unwrap();
            if asked {
                stream.read_line(&mut String::new()).await.unwrap();
            }
            drop(stream);
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(stand_in_carries(stream, Answer::Harness, all.clone()));
            }
        });
        upgraded(&bridge_to(port, true)).await.unwrap();
        let carried = format!("{:?}", carried.lock().unwrap());
        assert!(carried.contains("GET /acp"), "asked: {asked}: {carried}");
    }
}

/// A harness slow to start again is waited for as long as one woken
/// from idle: nothing was sent, so the message is never given up as
/// one that couldn't be answered.
#[tokio::test]
async fn a_harness_slow_to_start_again_is_waited_for() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let carried: Carried = Default::default();
    let all = carried.clone();
    tokio::spawn(async move {
        for _ in 0..10 {
            let closed = listener.accept().await;
            tokio::time::pause();
            tokio::time::advance(std::time::Duration::from_secs(6)).await;
            tokio::time::resume();
            drop(closed);
        }
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(stand_in_carries(stream, Answer::Harness, all.clone()));
        }
    });
    upgraded(&bridge_to(port, true)).await.unwrap();
    assert!(format!("{carried:?}").contains("Bearer the-key"));
}

/// An endpoint over a Unix socket (`unix:`): the proof and the ACP's
/// WebSocket go on it, to a socket that speaks HTTP itself, and to a
/// sandbox's `in.sock`, told the port inside first. What can't prove
/// it's the harness there gets neither the key nor the message.
#[tokio::test]
async fn an_endpoint_on_a_unix_socket_is_asked_after_its_proof() {
    let dir = link_test_kit::TempDir::new("unix-endpoint");
    let (progress, _) = tokio::sync::watch::channel(Progress::default());
    for (name, port) in [("harness.sock", None), ("in.sock", Some(18800))] {
        let path = dir.join(name);
        let carried = stand_in_socket(Answer::Harness, &path, port).await;
        let endpoint = match port {
            None => format!("unix:{}", path.display()),
            Some(port) => format!("unix:{}:{port}", path.display()),
        };
        let bridge = Bridge {
            endpoint,
            ..bridge_to(0, true)
        };
        upgraded(&bridge).await.unwrap();
        let carried = carried.lock().unwrap().clone();
        let proved: Vec<&Vec<String>> = carried
            .iter()
            .filter(|c| c.iter().any(|r| r.starts_with("GET /_link/proof")))
            .collect();
        assert_eq!(proved.len(), 1, "{carried:?}");
        let opened = &proved[0][1];
        assert!(opened.starts_with("GET /acp"), "{opened}");
        assert!(opened.contains("authorization: Bearer the-key"), "{opened}");
        let host = match port {
            None => "host: localhost".to_string(),
            Some(port) => format!("host: 127.0.0.1:{port}"),
        };
        assert!(opened.contains(&host), "{opened}");
    }

    let path = dir.join("other.sock");
    let carried = stand_in_socket(Answer::OtherKey, &path, None).await;
    let bridge = Bridge {
        endpoint: format!("unix:{}", path.display()),
        ..bridge_to(0, true)
    };
    let err = ask(&bridge, "telegram:42", "my secret plans", &progress)
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("isn't its harness"), "{err:#}");
    let carried = format!("{:?}", carried.lock().unwrap());
    for never in ["the-key", "my secret plans"] {
        assert!(!carried.contains(never), "{never} reached it: {carried}");
    }

    for bad in [
        "unix:",
        "unix:relative.sock",
        "unix:/a\nb.sock",
        "unix:/x/in.sock:80",
        "unix:/x/in.sock:99999",
    ] {
        assert!(endpoint_parts(bad).is_err(), "{bad:?}");
    }
}

/// An endpoint's socket is reached as itself, and only when what
/// listens on it runs as its owner, who owns its folder too: a link
/// put in its place (by whoever writes that folder), a socket of
/// another user's there, or one whose listener is someone else, is
/// refused before anything is sent, so nothing else is handed the
/// key or the message.
#[tokio::test]
async fn an_endpoint_socket_swapped_for_another_gets_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = link_test_kit::TempDir::new("unix-swapped");
    let ask_at = |path: &std::path::Path| Bridge {
        endpoint: format!("unix:{}:18800", path.display()),
        ..bridge_to(0, true)
    };
    // Another socket on the machine, a harness that would prove.
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let target = elsewhere.join("in.sock");
    let carried = stand_in_socket(Answer::Harness, &target, Some(18800)).await;
    let folder = dir.join("unit");
    std::fs::create_dir(&folder).unwrap();
    let swapped = folder.join("in.sock");
    std::os::unix::fs::symlink(&target, &swapped).unwrap();
    let err = upgraded(&ask_at(&swapped)).await.unwrap_err();
    assert!(format!("{err:#}").contains("isn't"), "{err:#}");
    assert!(
        carried.lock().unwrap().is_empty(),
        "a link is never followed"
    );
    // The real one, there, is asked.
    std::fs::remove_file(&swapped).unwrap();
    let carried = stand_in_socket(Answer::Harness, &swapped, Some(18800)).await;
    upgraded(&ask_at(&swapped)).await.unwrap();
    assert!(!carried.lock().unwrap().is_empty());

    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } != 0 {
        return;
    }
    // Its folder another user's, the socket not: refused.
    let theirs = dir.join("theirs");
    std::fs::create_dir(&theirs).unwrap();
    std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = theirs.join("in.sock");
    let carried = stand_in_socket(Answer::Harness, &path, Some(18800)).await;
    std::os::unix::fs::chown(&theirs, Some(65534), Some(65534)).unwrap();
    assert!(upgraded(&ask_at(&path)).await.is_err());
    // Both that user's, but what listens isn't: refused too.
    std::os::unix::fs::chown(&path, Some(65534), Some(65534)).unwrap();
    let err = upgraded(&ask_at(&path)).await.unwrap_err();
    assert!(format!("{err:#}").contains("isn't"), "{err:#}");
    assert!(carried.lock().unwrap().is_empty(), "nothing reached it");
}
