use super::*;

#[test]
fn only_plain_https_pages_elsewhere_open() {
    let page = check_url("https://github.com/login/device").unwrap();
    assert_eq!(page.host, "github.com");
    assert_eq!(page.callback, None);
    for bad in [
        "http://example.com/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://example.com/a b",
        "https://example.com/\x1b[2J",
        "https://exämple.com/",
        "https://bank.com@evil.com/",
        "https://localhost/",
        "https://app.localhost:3000/",
        "https://127.0.0.1/",
        "https://192.168.1.1/",
        "https://[::1]/",
        "https://169.254.169.254/latest/meta-data/",
        "https://",
        "https:///path",
        // This machine and its network as a browser reads them.
        "https://127.1/",
        "https://2130706433/",
        "https://0x7f000001/",
        "https://0177.0.0.1/",
        "https://127.0.0.1./",
        "https://0/",
        "https://0x/",
        "https://3232235777/admin",
        "https://192.168.257/",
        "https://0xa9.0xfe.0xa9.0xfe/",
        "https://localhost./",
        "https://LOCALHOST../",
        "https://app.localhost.:3000/",
        // What a browser refuses as an address.
        "https://1.2.3.4.5/",
        "https://256.1.1.1/",
        "https://example.09/",
        "https://[localhost]/",
    ] {
        assert!(check_url(bad).is_err(), "{bad:?}");
    }
    for good in [
        "https://8.8.8.8/",
        "https://134744072/",
        "https://example.com./",
    ] {
        assert!(check_url(good).is_ok(), "{good:?}");
    }
    let long = format!("https://example.com/{}", "a".repeat(MAX_URL));
    assert!(check_url(&long).is_err());
}

#[test]
fn a_logins_loopback_callback_is_found() {
    let port = |url: &str| check_url(url).unwrap().callback;
    assert_eq!(
        port(
            "https://accounts.example.com/o/oauth2/auth?client_id=x&redirect_uri=\
             http%3A%2F%2Flocalhost%3A8085%2Fcallback&state=y"
        ),
        Some(8085)
    );
    assert_eq!(
        port("https://id.example.com/authorize?redirect_uri=http://127.0.0.1:53682/"),
        Some(53682)
    );
    assert_eq!(
        port("https://id.example.com/a?redirect_uri=http%3A%2F%2F%5B%3A%3A1%5D%3A4000"),
        Some(4000)
    );
    for none in [
        // Not this machine's loopback, below 1024, a look-alike, broken.
        "https://id.example.com/a?redirect_uri=https%3A%2F%2Fapp.example.com%2Fcb",
        "https://id.example.com/a?redirect_uri=http%3A%2F%2Flocalhost%3A80%2F",
        "https://id.example.com/a?redirect_uri=http%3A%2F%2Flocalhost.evil.com%3A8080%2F",
        "https://id.example.com/a?redirect_uri=http%3A%2F%2Flocalhost%3A8080x",
        "https://id.example.com/a?redirect_uri=%zz",
        "https://id.example.com/a?next=http%3A%2F%2Flocalhost%3A8080%2F",
        "https://id.example.com/a#redirect_uri=http%3A%2F%2Flocalhost%3A8080%2F",
    ] {
        assert_eq!(port(none), None, "{none}");
    }
}

#[tokio::test]
async fn a_name_resolving_to_this_machine_is_refused() {
    // Resolved here, as `127.0.0.1.nip.io` would be.
    assert!(resolves_here("localhost").await.is_some());
    // An address under this network's own NAT64 prefix is the IPv4
    // one it reaches.
    link_sandbox_contract::nat64::remember(&["2a00:64::c000:aa".parse().unwrap()]);
    assert!(resolves_here("2a00:64::a00:5").await.is_some());
    // An address is check_url's to judge; a name that resolves
    // nowhere opens nothing here.
    assert!(resolves_here("1.1.1.1").await.is_none());
    assert!(resolves_here("[::1]").await.is_none());
    assert!(resolves_here("no-such-name.invalid").await.is_none());
}

fn scratch(name: &str) -> (link_test_kit::TempDir, std::path::PathBuf) {
    // Short: a sandbox's sockets are in it.
    let root = link_test_kit::TempDir::short(&format!("open-{name}"));
    let dir = link_files::layout::Hidden::Sandboxes.in_home(&root);
    link_files::create_private_dir(&dir).unwrap();
    (root, dir)
}

/// Answers the next question waiting in `dir`, `yes`, from a thread.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn answering(dir: &std::path::Path, yes: bool) -> std::thread::JoinHandle<bool> {
    let dir = dir.to_path_buf();
    // Within 30 s: other tests' questions take turns before it.
    std::thread::spawn(move || {
        for _ in 0..1500 {
            if let Some(ask) = crate::bridges::asks::waiting(&dir).unwrap().first() {
                assert!(ask.question.title.contains("open a page on id.example.com"));
                let said = crate::bridges::asks::answer(&dir, &ask.response_code, yes);
                return crate::bridges::asks::counts(&said.unwrap());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    })
}

/// `url` asked for with `opener`, as its route's call: its answer.
async fn opened(opener: &Opener, url: &str) -> String {
    opened_as(opener, url, Authority::Run).await
}

/// `url` asked for with `opener` by a caller of `authority`.
async fn opened_as(opener: &Opener, url: &str, authority: Authority) -> String {
    let now = authority.clone();
    opened_reaching(
        opener,
        url,
        authority,
        Reach::asking(move || Ok(now.clone())),
    )
    .await
}

/// [`opened_as`], what the caller may reach asked again as `reach`.
async fn opened_reaching(opener: &Opener, url: &str, authority: Authority, reach: Reach) -> String {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let request = format!(
        "POST {PREFIX} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
        url.len()
    );
    let opener = opener.clone();
    let serving = tokio::spawn(async move {
        let server = link_sandbox_route::Unsaid(server);
        serve(
            server,
            request.as_bytes(),
            Vec::new(),
            &opener,
            None,
            &authority,
            &reach,
        )
        .await
    });
    client.write_all(url.as_bytes()).await.unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    let _ = serving.await;
    answer
}

/// A page's host taken back while its question waits: a yes given
/// after opens nothing, and the caller hears why.
#[tokio::test]
async fn a_page_taken_back_while_it_asks_stays_shut() {
    let (_root, dir) = scratch("taken-back");
    let record = dir.join("opened");
    let opener = Opener {
        launcher: Some(vec![
            "sh".into(),
            "-c".into(),
            format!("printf %s \"$0\" > {}", record.display()),
        ]),
        ..opener(&dir)
    };
    let granted = |hosts: Option<Vec<String>>| {
        Authority::Agent(link_sandbox_client::grants::Current {
            tools: Vec::new(),
            browser: hosts,
            ..Default::default()
        })
    };
    let url = "https://id.example.com/auth";
    for (now, opens) in [(None, false), (Some(vec!["*".to_string()]), true)] {
        let answerer = answering(&dir, true);
        let now = granted(now);
        let reach = Reach::asking(move || Ok(now.clone()));
        let before = granted(Some(vec!["*".into()]));
        let answer = opened_reaching(&opener, url, before, reach).await;
        assert!(answerer.join().unwrap());
        assert_eq!(record.exists(), opens, "{answer}");
        assert_eq!(answer.starts_with("HTTP/1.1 200"), opens, "{answer}");
        assert_eq!(
            answer.contains("taken from this sandbox"),
            !opens,
            "{answer}"
        );
    }
}

/// A page's host taken away while its question waits isn't opened by the
/// yes; one still granted is.
#[tokio::test]
async fn a_host_taken_while_its_question_waits_isnt_opened() {
    use crate::bridges::reach::tests::{agent, changed_while_asked, still_yes};
    for (left, opens) in [
        (&["id.example.com"][..], true),
        (&["other.example.com"], false),
    ] {
        let (_root, dir) = scratch("taken");
        let opener = Opener {
            sandbox: "t".into(),
            asks_as: "t".into(),
            dir: dir.to_path_buf(),
            launcher: Some(vec!["true".into()]),
            inbound: None,
            hosts: vec!["*".into()],
            ports: Default::default(),
            desktop: Vec::new(),
            asking: None,
        };
        let (granted, left) = (agent(&[], &["id.example.com"]), agent(&[], left));
        let (reach, answering) = changed_while_asked(&dir, &opener.sandbox, granted.clone(), left);
        let answer = opened_reaching(&opener, "https://id.example.com/", granted, reach).await;
        assert!(!still_yes(&dir, &answering.join().unwrap()));
        assert_eq!(answer.starts_with("HTTP/1.1 200"), opens, "{answer}");
        assert_eq!(
            answer.contains("taken from this sandbox"),
            !opens,
            "{answer}"
        );
    }
}

#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn a_page_opens_once_you_allow_it_and_its_login_answers_inside() {
    let (_root, dir) = scratch("flow");
    // The sandbox's side of the sockets: what arrives for its port.
    let inbound = dir.join("in.sock");
    let sandbox = tokio::net::UnixListener::bind(&inbound).unwrap();
    tokio::spawn(async move {
        while let Ok((mut link, _)) = sandbox.accept().await {
            let port = link.read_u16().await.unwrap();
            let mut request = [0u8; 1024];
            let n = link.read(&mut request).await.unwrap();
            let line = String::from_utf8_lossy(&request[..n])
                .lines()
                .next()
                .unwrap()
                .to_string();
            let body = format!("port {port}: {line}");
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            link.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    // Nothing listens on it: held, so no other test takes it either.
    let held = link_test_kit::HeldNumber::port();
    let port = held.port_number();
    let record = dir.join("opened");
    let opener = Opener {
        sandbox: "main-otter".into(),
        asks_as: "main-otter".into(),
        dir: dir.to_path_buf(),
        launcher: Some(vec![
            "sh".into(),
            "-c".into(),
            format!("printf %s \"$0\" > {}", record.display()),
        ]),
        inbound: Some(Inbound {
            path: inbound,
            // SAFETY: geteuid has no preconditions.
            agent: unsafe { libc::geteuid() },
        }),
        hosts: vec!["*".into()],
        ports: Default::default(),
        desktop: Vec::new(),
        asking: None,
    };
    // As long as a login's may be, with a signed request in it.
    let signed = "a".repeat(7 * 1024);
    let url = format!(
        "https://id.example.com/auth?client_id=x&redirect_uri=http%3A%2F%2F127.0.0.1%3A{port}%2Fcb\
         &request={signed}"
    );

    // Refused: nothing opens, nothing listens.
    let answerer = answering(&dir, false);
    let answer = opened(&opener, &url).await;
    assert!(answerer.join().unwrap());
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(answer.contains("not authorized"), "{answer}");
    assert!(!record.exists());
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());

    // Allowed: opened with the whole URL, and the port served in.
    let answerer = answering(&dir, true);
    let answer = opened(&opener, &url).await;
    assert!(answerer.join().unwrap());
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(std::fs::read_to_string(&record).unwrap(), url);
    let mut browser = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    browser
        .write_all(b"GET /cb?code=secret HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let mut reply = String::new();
    browser.read_to_string(&mut reply).await.unwrap();
    assert!(
        reply.ends_with(&format!("port {port}: GET /cb?code=secret HTTP/1.1")),
        "{reply}"
    );
    // Its request arrived: the port is closed again.
    let mut closed = false;
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(closed, "the callback port closes once its request came");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What opens any page for a sandbox that runs no agent, with nothing to
/// open it with.
fn opener(dir: &std::path::Path) -> Opener {
    Opener {
        sandbox: "main-otter".into(),
        asks_as: "main-otter".into(),
        dir: dir.to_path_buf(),
        launcher: None,
        inbound: None,
        hosts: vec!["*".into()],
        ports: Default::default(),
        desktop: Vec::new(),
        asking: None,
    }
}

/// The questions kept for the sandboxes that run no agent.
fn kept(dir: &std::path::Path) -> link_interactions::questions::Questions {
    let store = crate::bridges::asks::presences(dir).unwrap();
    link_interactions::questions::Questions::of(store.approvals(), "sandbox").unwrap()
}

/// A page whose login answers on a port another program took is never
/// opened, and its question says that's why.
#[tokio::test]
async fn a_page_whose_login_port_is_taken_says_so() {
    let (_root, dir) = scratch("taken");
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let opener = Opener {
        launcher: Some(vec!["false".into()]),
        inbound: Some(Inbound {
            path: dir.join("in.sock"),
            // SAFETY: geteuid has no preconditions.
            agent: unsafe { libc::geteuid() },
        }),
        ..opener(&dir)
    };
    let url = format!("https://id.example.com/a?redirect_uri=http%3A%2F%2F127.0.0.1%3A{port}%2Fcb");
    let watched = dir.clone();
    let code = tokio::task::spawn_blocking(move || {
        let code = link_test_kit::wait::eventually("it asks", Duration::from_secs(10), || {
            crate::bridges::asks::waiting(&watched).unwrap().pop()
        });
        let code = code.response_code;
        crate::bridges::asks::answer(&watched, &code, true).unwrap();
        code
    });
    let answer = opened(&opener, &url).await;
    assert!(answer.contains("another program here"), "{answer}");
    let settled = kept(&dir).settled(&code.await.unwrap()).unwrap().unwrap();
    let link_interactions::questions::Outcome::NeverMade { why } = settled.outcome else {
        panic!("it was never opened, not {:?}", settled.outcome);
    };
    assert_eq!(
        why,
        "another program listens on the port its login answers on"
    );
}

/// A program that leaves while its page asks takes the question with it.
#[tokio::test]
async fn a_client_that_leaves_ends_its_pages_question() {
    let (_root, dir) = scratch("left");
    let opener = Opener {
        launcher: Some(vec!["false".into()]),
        ..opener(&dir)
    };
    let asking = tokio::spawn(async move {
        opened(&opener, "https://id.example.com/auth").await;
    });
    let on = dir.clone();
    let waits = tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("its question", Duration::from_secs(10), || {
            crate::bridges::asks::waiting(&on).unwrap().pop()
        })
    });
    let code = waits.await.unwrap().response_code;
    asking.abort();
    let settled = tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("it's settled", Duration::from_secs(10), || {
            kept(&dir).settled(&code).unwrap()
        })
    });
    let how = settled.await.unwrap().ending.how;
    assert_eq!(how, link_interactions::questions::How::CallerLeft);
}

/// A browser that takes its time to start holds up no stop: the page is
/// out once its launcher runs.
#[tokio::test]
async fn a_slow_launcher_holds_up_no_stop() {
    let (_root, dir) = scratch("slow-launcher");
    let (running, go) = (dir.join("running"), dir.join("go"));
    let script = format!(
        "touch {}; while [ ! -e {} ]; do sleep 0.02; done",
        running.display(),
        go.display()
    );
    let opener = Opener {
        launcher: Some(vec!["sh".into(), "-c".into(), script]),
        ..opener(&dir)
    };
    let answerer = answering(&dir, true);
    let stopping = tokio::task::spawn_blocking(move || {
        link_test_kit::wait::eventually("it's launched", Duration::from_secs(10), || {
            running.exists()
        });
        let store = crate::bridges::asks::presences(&dir).unwrap();
        let stops = link_interactions::stops::Stops::of(store.approvals(), "sandbox").unwrap();
        let out = stops.none_going_out();
        std::fs::write(go, "").unwrap();
        out
    });
    let answer = opened(&opener, "https://id.example.com/auth").await;
    assert!(answerer.join().unwrap());
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        stopping.await.unwrap().unwrap(),
        "a stop waited for the browser"
    );
}

#[tokio::test]
async fn off_its_hosts_or_with_no_desktop_nothing_asks() {
    let url = "https://id.example.com/auth";
    let (_root, dir) = scratch("hosts");
    let opener = Opener {
        launcher: Some(vec!["false".into()]),
        hosts: vec!["api.anthropic.com".into()],
        ..opener(&dir)
    };
    let answer = opened(&opener, url).await;
    assert!(answer.contains("isn't one of the hosts"), "{answer}");
    let under = Opener {
        hosts: vec!["*.example.com".into()],
        launcher: None,
        ..opener.clone()
    };
    let answer = opened(&under, url).await;
    assert!(!answer.contains("isn't one of the hosts"), "{answer}");
    // No desktop: refused before asking.
    assert!(answer.contains("no desktop"), "{answer}");
    let answer = opened(&under, "http://id.example.com/").await;
    assert!(answer.contains("only https://"), "{answer}");
    assert!(crate::bridges::asks::waiting(&dir).unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A page on this machine opens only on a port the sandbox is granted
/// (`[localhost] ports`), and says so where it isn't.
#[tokio::test]
async fn a_page_on_this_machine_needs_its_port_granted() {
    let (_root, dir) = scratch("localhost");
    let closed = opener(&dir);
    let answer = opened(&closed, "http://localhost:3000/").await;
    assert!(answer.contains("--localhost.ports 3000"), "{answer}");
    let granted = Opener {
        ports: [3000].into(),
        hosts: vec!["example.com".into()],
        ..closed.clone()
    };
    for url in [
        "http://localhost:3000/a?b=1",
        "http://127.0.0.1:3000/",
        "https://[::1]:3000/",
    ] {
        // Past every check, to the desktop there isn't.
        let answer = opened(&granted, url).await;
        assert!(answer.contains("no desktop"), "{url}: {answer}");
    }
    for url in [
        "http://localhost:3001/",
        "http://localhost/",
        "http://10.0.0.1:3000/",
        "http://app.localhost:3000/",
        "http://127.0.0.1.nip.io:3000/",
        "http://localhost:3000\\@evil.com/",
        "http://evil.com@localhost:3000/",
    ] {
        let answer = opened(&granted, url).await;
        assert!(!answer.contains("no desktop"), "{url}: {answer}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An agent's page is on its route's hosts and the hosts it's
/// granted at the call: a browser grant taken back since its proxy
/// started opens nothing.
#[tokio::test]
async fn an_agents_page_is_on_what_its_granted_now() {
    let url = "https://id.example.com/auth";
    let (_root, dir) = scratch("granted");
    let opener = opener(&dir);
    let granted = |browser: Option<&[&str]>| {
        Authority::Agent(link_sandbox_client::grants::Current {
            tools: Vec::new(),
            browser: browser.map(|b| b.iter().map(|h| h.to_string()).collect()),
            ..Default::default()
        })
    };
    let answer = opened_as(&opener, url, granted(None)).await;
    assert!(answer.contains("isn't one of the hosts"), "{answer}");
    let answer = opened_as(&opener, url, granted(Some(&["github.com"]))).await;
    assert!(answer.contains("isn't one of the hosts"), "{answer}");
    // Granted now: past the hosts, then refused for no desktop.
    let answer = opened_as(&opener, url, granted(Some(&["*.example.com"]))).await;
    assert!(answer.contains("no desktop"), "{answer}");
    assert!(crate::bridges::asks::waiting(&dir).unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn it_asks_with_the_whole_url() {
    let url = format!("https://id.example.com/a?pad={}", "x".repeat(1500));
    let page = check_url(&url).unwrap();
    let text = question("main-otter", &url, &page, false).text();
    assert!(text.contains(&url), "the whole URL, never cut short");
    assert!(text.starts_with("main-otter wants to open a page on id.example.com"));
}

/// Two sessions of one specification share a wire and its name: each one's
/// question is its own, and a pause of the wire holds for both.
#[tokio::test]
async fn two_sessions_of_one_specification_ask_for_themselves() {
    let (_root, dir) = scratch("sessions");
    let record = dir.join("opened");
    let write = format!("printf x >> {}", record.display());
    let opener = |caller: &str| {
        let given = serde_json::from_value(serde_json::json!({"hosts": ["*"]})).unwrap();
        Opener {
            launcher: Some(vec!["sh".into(), "-c".into(), write.clone()]),
            ..Opener::here(("dev", caller), dir.clone(), None, given)
        }
    };
    let openers = [opener("run-dev-one"), opener("run-dev-two")];
    let url = "https://id.example.com/auth";
    let both = || async { tokio::join!(opened(&openers[0], url), opened(&openers[1], url)) };
    for paused in [false, true] {
        if paused {
            link_sandbox_proxy::wire::pause(&dir, "dev", "paused here").unwrap();
        }
        let on = dir.clone();
        let asked = tokio::task::spawn_blocking(move || {
            let asked = link_test_kit::eventually("both ask", Duration::from_secs(10), || {
                let asked = crate::bridges::asks::waiting(&on).unwrap();
                (asked.len() == 2).then_some(asked)
            });
            let mut names = Vec::new();
            for ask in asked {
                crate::bridges::asks::answer(&on, &ask.response_code, true).unwrap();
                names.extend(ask.question.review.unwrap().targets);
            }
            names.sort();
            names
        });
        let (one, two) = both().await;
        assert_eq!(asked.await.unwrap(), ["dev-one", "dev-two"]);
        for answer in [one, two] {
            assert_eq!(answer.starts_with("HTTP/1.1 200"), !paused, "{answer}");
        }
        assert_eq!(std::fs::read(&record).unwrap(), b"xx");
    }
}
