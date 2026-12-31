//! The secret bridge as a machine's helper runs it: a user of its own,
//! proving calls against a keyring another user keeps, which it may pass
//! but not list (`Keyring::passable`), and reaching the secret's host
//! through an HTTP upstream on a socket (`http://<socket>`), handed the
//! name. A streamed answer that outlasts the bridge's first look at who
//! is bound still comes back whole.
//!
//! The real bridge program, run as another user; this test stands in for
//! the sandbox's proxy, which opens the call and reads the answer as a
//! harness does, for the way out, an HTTP `CONNECT` proxy on a socket,
//! and for the secret's host, which streams a chunked answer over TLS
//! from a test authority the bridge trusts in a debug build.

use std::path::Path;
use std::time::Duration;

use link_sandbox_binding::{Binding, Identity, Keyring};
use link_sandbox_route::{Call, To, Verdict};
use link_secret_contract::route::{Given, Sealed, SecretRule};
use link_test_kit::{ChildGroup, TempDir};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The helper the bridge runs as, as a machine's helpers are: a user of
/// no one's, never root.
const HELPER: u32 = 65534;
/// The secret's host, named to the way out, never looked up.
const HOST: &str = "models.test.invalid";
/// The port it's reached at, one of its own.
const PORT: u16 = 8443;
/// The answer's chunks, and the pause between them: past the bridge's
/// first look at who's bound, five seconds after it starts.
const CHUNKS: usize = 30;
const PACE: Duration = Duration::from_millis(200);
/// What a whole call may take.
const DEADLINE: Duration = Duration::from_secs(30);

#[tokio::test(flavor = "multi_thread")]
async fn a_helpers_bridge_carries_a_long_streamed_answer_whole() {
    if !link_test_kit::gate::root() || !link_test_kit::gate::program("openssl", &["version"]) {
        return;
    }
    // Under `/run`, as a machine's own run folder: the helper passes
    // through every folder to its own, never root's home.
    let dir = TempDir::under(Path::new("/run"), "sbh");
    dir.set_mode(0o711).unwrap();
    let tls = Tls::make(&dir.join("tls"));

    // The keyring, root's, passable: the agent's file its helper's group
    // reads, and nothing the helper lists.
    let identity = Identity {
        agent: "agent0000001".into(),
        service: String::new(),
        owner: "acct-1".into(),
        teams: Vec::new(),
    };
    let key = link_secretive::Secret::from("k".repeat(32));
    let keys = dir.join("keys");
    let binding: Binding = Keyring::passable(&keys)
        .bind_shared(&identity, &key, HELPER)
        .unwrap();

    // The helper's own home and runtime folder.
    let home = dir.join("helper");
    let runtime = home.join("run");
    std::fs::create_dir_all(&runtime).unwrap();
    for folder in [&home, &runtime] {
        std::os::unix::fs::chown(folder, Some(HELPER), Some(HELPER)).unwrap();
    }
    let program = link_test_kit::programs().join("lnk-secret");
    link_test_kit::programs::require(&program, link_test_kit::programs::BUILD);
    let bridge = link_sandbox_route::Bridge::at(
        &runtime,
        &home.join(".lnk"),
        &program,
        "secret",
        None,
        &keys,
    );
    let log = dir.join("bridge.log");
    let mut command =
        link_test_kit::users::command_as(HELPER, HELPER, &[], &bridge.start[0], &home);
    command
        .args(&bridge.start[1..])
        .env(link_sandbox_route::tls::TEST_CA, &tls.ca)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(&log).unwrap());
    let _bridge = ChildGroup::spawn(&mut command).unwrap();
    link_test_kit::wait::accepting_unix("the helper's bridge", &bridge.socket, DEADLINE);

    let origin = Origin::serve(&tls).await;
    let upstream = dir.join("up.sock");
    way_out(&upstream, origin);

    // The call, as the proxy opens it, then the answer, as the harness
    // reads it.
    let rule: SecretRule = serde_json::from_value(serde_json::json!({
        "host": format!("{HOST}:{PORT}"),
        "paths": [{"prefix": "v1/", "rest": "path"}],
        "header": {"name": "x-api-key", "value": "{secret}"},
    }))
    .unwrap();
    let placeholders = link_sandbox_route::Placeholders::new().unwrap();
    let sealed = Sealed::new(&placeholders, "models", "real-key".to_string().into(), rule);
    let head = format!(
        "POST /_link/secret/models/v1/messages HTTP/1.1\r\nHost: proxy\r\nx-api-key: {}\r\n\
         Content-Length: 2\r\n\r\n",
        sealed.placeholder.expose()
    );
    let given = Given {
        secrets: vec![sealed],
        granted: Vec::new(),
    };
    let call = Call {
        route: "secret".into(),
        sandbox: "agent0000001-link".into(),
        upstream: format!("http://{}", upstream.display()),
        listed: true,
        given: serde_json::to_string(&given).unwrap().into(),
        to: To::Request { head },
        inbound: None,
    };
    let answer = tokio::time::timeout(DEADLINE, async {
        let mut stream = tokio::net::UnixStream::connect(&bridge.socket)
            .await
            .unwrap();
        link_sandbox_binding::stream::open(&mut stream, &binding, &call)
            .await
            .unwrap();
        stream.write_all(b"{}").await.unwrap();
        let verdict: Verdict = link_sandbox_binding::stream::verdict(&mut stream)
            .await
            .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer).await;
        (verdict, String::from_utf8_lossy(&answer).into_owned())
    })
    .await
    .expect("the call ended within its deadline");
    let (verdict, answer) = answer;
    let said = std::fs::read_to_string(&log).unwrap_or_default();
    assert_eq!(verdict.to, format!("{HOST}:{PORT}"), "{said}");
    assert!(
        answer.starts_with("HTTP/1.1 200 OK\r\n"),
        "{answer}\n{said}"
    );
    assert!(
        answer.ends_with(&format!("{}\r\n0\r\n\r\n", Origin::chunk(CHUNKS - 1))),
        "the answer was cut before its last chunk:\n{answer}\nthe bridge said:\n{said}"
    );
    assert!(!answer.contains("real-key"), "{answer}");
}

/// The secret's host: a TLS listener streaming one chunked answer to
/// each request, a chunk at a time.
#[derive(Clone, Copy)]
struct Origin {
    at: std::net::SocketAddr,
}

impl Origin {
    async fn serve(tls: &Tls) -> Self {
        use rustls::pki_types::pem::PemObject;
        let certs = rustls::pki_types::CertificateDer::pem_file_iter(&tls.cert)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let key = rustls::pki_types::PrivateKeyDer::from_pem_file(&tls.key).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(mut stream) = acceptor.accept(tcp).await else {
                        return;
                    };
                    // The whole request, its head and its two bytes,
                    // before any answer.
                    let mut request = Vec::new();
                    let mut byte = [0u8; 1];
                    while !request.ends_with(b"\r\n\r\n{}") {
                        if stream.read(&mut byte).await.unwrap_or(0) == 0 {
                            return;
                        }
                        request.push(byte[0]);
                    }
                    let _ = Origin::stream(&mut stream).await;
                });
            }
        });
        Origin { at }
    }

    /// Chunk `n`'s data.
    fn chunk(n: usize) -> String {
        format!(
            "data: {{\"part\":{n},\"text\":\"{}\"}}\n\n",
            "x".repeat(200)
        )
    }

    /// The answer, chunked, paced as a model streams one.
    #[expect(
        clippy::disallowed_methods,
        reason = "paces the stand-in's chunks past the bridge's first look, as a model's stream is"
    )]
    async fn stream<S: tokio::io::AsyncWrite + Unpin>(stream: &mut S) -> std::io::Result<()> {
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await?;
        for n in 0..CHUNKS {
            let data = Origin::chunk(n);
            stream
                .write_all(format!("{:x}\r\n{data}\r\n", data.len()).as_bytes())
                .await?;
            stream.flush().await?;
            tokio::time::sleep(PACE).await;
        }
        stream.write_all(b"0\r\n\r\n").await?;
        stream.flush().await
    }
}

/// The way out: an HTTP `CONNECT` proxy on a socket, root's, which the
/// helper may reach, handed the host's name and passing the tunnel to
/// `origin`.
fn way_out(socket: &Path, origin: Origin) {
    use std::os::unix::fs::PermissionsExt;
    let listener = tokio::net::UnixListener::bind(socket).unwrap();
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o666)).unwrap();
    tokio::spawn(async move {
        while let Ok((mut inside, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if inside.read(&mut byte).await.unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let named = format!("CONNECT {HOST}:{PORT} ");
                if !head.starts_with(named.as_bytes()) {
                    let _ = inside
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                        .await;
                    return;
                }
                let Ok(mut outside) = tokio::net::TcpStream::connect(origin.at).await else {
                    return;
                };
                let _ = inside
                    .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                    .await;
                let _ = tokio::io::copy_bidirectional(&mut inside, &mut outside).await;
            });
        }
    });
}

/// A test authority and the host's certificate from it, made by
/// `openssl`.
struct Tls {
    ca: std::path::PathBuf,
    cert: std::path::PathBuf,
    key: std::path::PathBuf,
}

impl Tls {
    fn make(dir: &Path) -> Self {
        // A folder every user passes through to the authority.
        let mut made = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o711);
        made.create(dir).unwrap();
        let ssl = |args: &[&str]| {
            let out = link_test_kit::env::command("openssl", dir)
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "openssl {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        ssl(&[
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
            "-days",
            "1",
            "-subj",
            "/CN=test authority",
        ]);
        ssl(&[
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            "host.key",
            "-out",
            "host.csr",
            "-subj",
            &format!("/CN={HOST}"),
        ]);
        std::fs::write(dir.join("ext"), format!("subjectAltName=DNS:{HOST}\n")).unwrap();
        ssl(&[
            "x509",
            "-req",
            "-in",
            "host.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-CAcreateserial",
            "-out",
            "host.pem",
            "-days",
            "1",
            "-extfile",
            "ext",
        ]);
        // The authority every user reads, as a machine's own is.
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("ca.pem"), std::fs::Permissions::from_mode(0o644))
            .unwrap();
        Tls {
            ca: dir.join("ca.pem"),
            cert: dir.join("host.pem"),
            key: dir.join("host.key"),
        }
    }
}
