//! An `https://` page through its owner's proxy, which refuses to open the
//! way to it: why, as the proxy says it, reaches the model.

use super::*;

/// A proxy that gives each connection the next of `answers`, the last one
/// for every one after, and keeps what each asked.
fn proxy(answers: Vec<String>) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while reader.read_line(&mut head).unwrap() > 2 {}
            kept.lock().unwrap().push(head);
            let answer = answers.get(n).or(answers.last()).unwrap();
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    Fake { port, asked }
}

fn answered(line: &str) -> String {
    format!("HTTP/1.1 {line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

const PAGE: &str = "https://a-page.invalid/a/path?word=synthetic";

/// The proxy is asked once more, as the client asks it and by hand, for
/// nothing but the page's host and port, and its reason is given as its
/// own words, clean and short.
#[test]
fn a_refused_tunnel_says_the_proxys_reason() {
    let long = "x".repeat(2000);
    let proxy = proxy(vec![answered(&format!(
        "429 Ten \u{202e}pages a minute {long}\r\nRetry-After: 17"
    ))]);
    let at = format!("http://me:p%40ss@127.0.0.1:{}", proxy.port);
    let mut server = Server::start(&[], &[("HTTPS_PROXY", at)]);
    let (text, error) = server.call("fetch", json!({"url": PAGE}), json!({}));
    assert!(error && text.contains("refused it (429)"), "{text}");
    assert!(text.contains("again in 17 seconds"), "{text}");
    let said = link_untrusted::fenced(&text).unwrap().text;
    assert!(said.starts_with("Ten pages a minute xxx"), "{text}");
    assert!(said.len() <= 500 && !text.contains("p%40ss"), "{text}");
    let asked = proxy.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2, "{asked:?}");
    for head in asked {
        assert!(
            head.starts_with("CONNECT a-page.invalid:443 HTTP/1.1\r\n"),
            "{head}"
        );
        // `me:p@ss`.
        let head = head.to_ascii_lowercase();
        assert!(
            head.contains("proxy-authorization: basic bwu6cebzcw=="),
            "{head}"
        );
        assert!(!head.contains("synthetic"), "{head}");
    }
}

/// A status that says it all is said in the tool's own words, and a search
/// API behind the proxy is no different.
#[test]
fn a_refused_search_says_the_proxys_status() {
    let proxy = proxy(vec![answered("403 Forbidden")]);
    let mut server = Server::start(
        &[],
        &[
            ("HTTPS_PROXY", format!("http://127.0.0.1:{}", proxy.port)),
            ("BRAVE_API_KEY", "synthetic".into()),
            ("LNK_WEB_SEARCH_URL", "https://search.invalid/api".into()),
        ],
    );
    let (text, error) = server.call("search", json!({"query": "words"}), json!({}));
    assert!(
        error && text.contains("refused it (403 Forbidden)"),
        "{text}"
    );
    assert!(link_untrusted::fenced(&text).is_none(), "{text}");
    // Any build asks the address its host gives, never the provider's.
    let asked = proxy.asked.lock().unwrap().clone();
    assert!(
        asked
            .iter()
            .all(|head| head.starts_with("CONNECT search.invalid:443 ")),
        "{asked:?}"
    );
}

/// A proxy that would open it the second time is asked for the page once
/// more, and never a third time.
#[test]
fn a_tunnel_that_opens_after_all_is_tried_once_more() {
    let proxy = proxy(vec![
        answered("503 Busy"),
        "HTTP/1.1 200 Connection established\r\n\r\n".into(),
        answered("503 Busy still"),
    ]);
    let at = format!("http://127.0.0.1:{}", proxy.port);
    let mut server = Server::start(&[], &[("HTTPS_PROXY", at)]);
    let (text, error) = server.call("fetch", json!({"url": PAGE}), json!({}));
    assert!(error && text.contains("through your proxy"), "{text}");
    assert_eq!(proxy.asked.lock().unwrap().len(), 3);
}

/// A page whose tunnel opens the second time is read, over it.
#[test]
fn a_page_is_read_once_its_tunnel_opens() {
    if !link_test_kit::gate::program("openssl", &["version"]) {
        return;
    }
    let dir = link_test_kit::TempDir::new("web-tunnel");
    let made = link_test_kit::env::command("openssl", &dir)
        .current_dir(&*dir)
        .args("req -x509 -newkey rsa:2048 -nodes -days 2 -keyout key.pem -out cert.pem".split(' '))
        .args("-subj /CN=a-page.invalid -addext basicConstraints=critical,CA:FALSE".split(' '))
        .args(["-addext", "subjectAltName=DNS:a-page.invalid"])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    std::fs::write(
        dir.join("page"),
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nThrough at last",
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let place = dir.to_path_buf();
    let serving = std::thread::spawn(move || {
        for n in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            while reader.read_line(&mut String::new()).unwrap() > 2 {}
            let answer = match n {
                0 => answered("503 Busy"),
                _ => "HTTP/1.1 200 Connection established\r\n\r\n".into(),
            };
            stream.write_all(answer.as_bytes()).unwrap();
            if n == 2 {
                let page = TcpListener::bind("127.0.0.1:0").unwrap();
                let at = page.local_addr().unwrap();
                drop(page);
                let mut tls = link_test_kit::env::command("openssl", &place)
                    .current_dir(&place)
                    .args([
                        "s_server", "-quiet", "-HTTP", "-cert", "cert.pem", "-key", "key.pem",
                    ])
                    .args(["-accept", &at.to_string(), "-naccept", "1"])
                    .stdin(Stdio::null())
                    .spawn()
                    .unwrap();
                let mut there = link_test_kit::wait::eventually(
                    "the page's server",
                    std::time::Duration::from_secs(10),
                    || std::net::TcpStream::connect(at).ok(),
                );
                let (mut from, mut to) = (stream.try_clone().unwrap(), there.try_clone().unwrap());
                std::thread::spawn(move || std::io::copy(&mut from, &mut to));
                std::io::copy(&mut there, &mut stream).unwrap();
                tls.wait().unwrap();
            }
        }
    });
    let mut server = Server::start(
        &[],
        &[
            ("HTTPS_PROXY", format!("http://127.0.0.1:{port}")),
            ("SSL_CERT_FILE", dir.join("cert.pem").display().to_string()),
        ],
    );
    let (text, error) = server.call(
        "fetch",
        json!({"url": "https://a-page.invalid/page"}),
        json!({}),
    );
    assert!(!error && text.contains("Through at last"), "{text}");
    serving.join().unwrap();
}
