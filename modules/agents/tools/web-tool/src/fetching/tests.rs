use super::*;

/// A refusal names the proxy it came through, never the login in
/// its address.
#[test]
fn a_proxy_is_shown_without_its_login() {
    assert_eq!(
        shown_proxy("http://me:pw@10.0.0.1:3128/"),
        "http://10.0.0.1:3128"
    );
    assert_eq!(
        shown_proxy("http://127.0.0.1:3128"),
        "http://127.0.0.1:3128"
    );
    assert_eq!(shown_proxy("proxy.corp:8080"), "proxy.corp:8080");
}

/// A session's fetches share one client, its connections kept, and a
/// host is connected to at the addresses it was checked at, never
/// resolved again.
#[test]
fn fetches_share_a_client_pinned_to_the_addresses_checked() {
    // This fixture exercises a direct connection to a deliberately
    // unresolvable name. An inherited proxy would resolve it itself.
    // Isolate the test in a child rather than mutate the process-wide
    // environment while other tests use their HTTP clients.
    const PROXIES: &[&str] = &[
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "no_proxy",
    ];
    if PROXIES.iter().any(|name| std::env::var_os(name).is_some()) {
        let mut child =
            link_secretive::process::command(link_secretive::process::program().unwrap());
        child.args([
            "--exact",
            "fetching::tests::fetches_share_a_client_pinned_to_the_addresses_checked",
            "--nocapture",
        ]);
        for name in PROXIES {
            child.env_remove(name);
        }
        let output = child.output().unwrap();
        assert!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("1 passed;"),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    link_fetch::install_crypto_provider();
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = connections.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    loop {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if line == "\r\n" {
                            break;
                        }
                    }
                    let body = "kept";
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
        }
    });
    let web = Web {
        private_hosts: vec!["127.0.0.1".into()],
        ..Web::default()
    };
    let url = format!("http://{address}/");
    for _ in 0..3 {
        assert_eq!(web.fetch(&url, None).unwrap().text, "kept");
    }
    assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), 1);
    // A name is answered with its pinned addresses: one no resolver
    // knows reaches the server it was pinned to.
    let client = web.clients.pages("pinned.invalid", &[address]).unwrap();
    let body = client
        .get(format!("http://pinned.invalid:{}/", address.port()))
        .send()
        .unwrap()
        .text()
        .unwrap();
    assert_eq!(body, "kept");
}

#[test]
fn this_machine_and_its_networks_are_never_fetched() {
    // This network translates IPv4 under a prefix of its own.
    link_sandbox_contract::nat64::remember(&["2a00:64::c000:aa".parse().unwrap()]);
    let web = Web::default();
    for url in [
        "http://127.0.0.1/",
        "http://localhost:8080/admin",
        "http://10.0.0.1/",
        "http://192.168.1.1/",
        "http://172.16.0.5/",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://[fd00::1]/",
        "http://[2a00:64::a9fe:a9fe]/",
        "http://100.100.100.100/",
        "http://0.0.0.0/",
        "http://2130706433/",
        "http://0x7f.1/",
        "file:///etc/passwd",
        "ftp://example.com/",
        "http://user:secret@example.com/",
    ] {
        let url = Url::parse(url).unwrap();
        assert!(
            web.addresses(&url, crate::limits().timeout(), None)
                .is_err(),
            "{url}"
        );
    }
    // A host you named is fetched wherever it is.
    let web = Web {
        private_hosts: vec!["127.0.0.1".into(), "localhost".into()],
        ..Web::default()
    };
    for url in ["http://127.0.0.1:9/", "http://localhost:9/"] {
        assert!(
            web.addresses(&Url::parse(url).unwrap(), crate::limits().timeout(), None)
                .is_ok(),
            "{url}"
        );
    }
    // Naming one doesn't name another.
    assert!(
        web.addresses(
            &Url::parse("http://10.0.0.1/").unwrap(),
            crate::limits().timeout(),
            None
        )
        .is_err()
    );
}

/// A private host is named whole, or at one port of it.
#[test]
fn a_private_host_is_named_whole_or_at_a_port() {
    for (named, host, port) in [
        ("nas.lan", "NAS.lan", 80),
        ("nas.lan:8080", "nas.lan", 8080),
        ("::1", "[::1]", 9),
        ("[::1]", "[::1]", 9),
        ("[::1]:9", "[::1]", 9),
    ] {
        assert!(names(named, host, port), "{named} {host}:{port}");
    }
    for (named, host, port) in [
        ("nas.lan:8080", "nas.lan", 8081),
        ("nas.lan:", "nas.lan", 80),
        ("nas.lan:http", "nas.lan", 80),
        ("[::1]:9", "[::1]", 10),
        ("::1:9", "[::1]", 9),
    ] {
        assert!(!names(named, host, port), "{named} {host}:{port}");
    }
}

/// Where the agent's spec names hosts (`[tool.web] hosts`), a fetch
/// reaches those alone, a `*.` one holding the names under it, and a
/// private host you named is held to them too; naming none allows
/// any.
#[test]
fn a_fetch_reaches_only_the_specs_hosts() {
    let web = Web {
        private_hosts: vec!["127.0.0.1".into()],
        ..Web::default()
    };
    let hosts = ["docs.example.org".to_string(), "*.example.com".to_string()];
    let reaches = |url: &str, hosts: Option<&[String]>| {
        web.addresses(&Url::parse(url).unwrap(), crate::limits().timeout(), hosts)
    };
    for url in [
        "http://www.example.net/",
        "http://example.com/",
        "http://127.0.0.1:9/",
    ] {
        let refused = format!("{:#}", reaches(url, Some(&hosts)).unwrap_err());
        assert!(refused.contains("[tool.web] hosts"), "{url}: {refused}");
    }
    assert!(reaches("http://127.0.0.1:9/", None).is_ok());
    let named = ["127.0.0.1".to_string()];
    assert!(reaches("http://127.0.0.1:9/", Some(&named)).is_ok());
    // A kept page is held to them as a fetched one is.
    let url = "http://127.0.0.1:9/kept";
    web.pages.0.lock().unwrap().push((
        url.into(),
        Instant::now(),
        Page {
            url: url.into(),
            title: None,
            text: "kept".into(),
            cut: None,
        },
    ));
    assert_eq!(web.page(url, true, Some(&named)).unwrap().text, "kept");
    assert!(web.page(url, true, Some(&hosts)).is_err());
    assert!(listed(&Url::parse("https://a.example.com/").unwrap(), Some(&hosts)).is_ok());
    assert!(
        listed(
            &Url::parse("https://docs.example.org/x").unwrap(),
            Some(&hosts)
        )
        .is_ok()
    );
}

/// A page on this machine, refused, names the command that lets Web
/// reach it, the private hosts it reaches already and its search
/// kept: the one way in, as its developing page gives it.
#[test]
fn a_refusal_of_this_machine_names_the_command_that_reaches_it() {
    let web = Web::default();
    let refused = |web: &Web, url: &str| {
        format!(
            "{:#}",
            web.addresses(&Url::parse(url).unwrap(), crate::limits().timeout(), None)
                .unwrap_err()
        )
    };
    let said = refused(&web, "http://127.0.0.1:8000/terms.html");
    assert!(
        said.contains("\"lnk sandbox tool add web --add fetch -- lnk-web-tool serve --private-host 127.0.0.1\""),
        "{said}"
    );
    let web = Web {
        private_hosts: vec!["nas.lan".into()],
        ..Web::default()
    };
    let said = refused(&web, "http://192.168.1.9/");
    assert!(
        said.contains("serve --private-host nas.lan --private-host 192.168.1.9\""),
        "{said}"
    );
    assert_eq!(
        reaching(&[Provider::Tavily.key_env()], &[], "10.0.0.2"),
        "lnk sandbox tool add web --add fetch --add search --env TAVILY_API_KEY -- lnk-web-tool serve --private-host 10.0.0.2"
    );
}

/// A host off the spec's list, refused, names the start that adds it
/// with every host kept, since `--tool.web.hosts` replaces the list.
#[test]
fn a_refusal_of_an_unlisted_host_names_every_host_kept() {
    let hosts = ["docs.rs".to_string(), "*.example.org".to_string()];
    let said = format!(
        "{:#}",
        listed(
            &Url::parse("https://www.thekitchn.com/a").unwrap(),
            Some(&hosts)
        )
        .unwrap_err()
    );
    assert!(said.contains("[tool.web] hosts"), "{said}");
    assert!(
        said.contains(
            "\"lnk agent start --agent <agent> --tool.web.hosts docs.rs --tool.web.hosts '*.example.org' --tool.web.hosts www.thekitchn.com\""
        ),
        "{said}"
    );
}

/// A page is read in the character set it's written in: its byte
/// order mark's, its `Content-Type`'s, then its `<meta>`'s, else UTF-8.
#[test]
fn a_page_is_read_in_its_character_set() {
    let (shift_jis, _, _) = encoding_rs::SHIFT_JIS.encode("日本語のページ");
    assert_eq!(
        decoded(Some("text/html; charset=Shift_JIS"), &shift_jis),
        "日本語のページ"
    );
    let (windows, _, _) = encoding_rs::WINDOWS_1252.encode("café – naïve");
    assert_eq!(
        decoded(Some("text/plain; charset=\"windows-1252\""), &windows),
        "café – naïve"
    );
    let mut page = b"<html><head><meta charset='windows-1252'></head><body>".to_vec();
    page.extend_from_slice(&windows);
    assert!(decoded(Some("text/html"), &page).ends_with("café – naïve"));
    let mut equiv =
        b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=shift_jis\">".to_vec();
    equiv.extend_from_slice(&shift_jis);
    assert!(decoded(None, &equiv).ends_with("日本語のページ"));
    // A mark wins over what's declared, and is dropped.
    let marked = [b"\xEF\xBB\xBF".as_slice(), "é".as_bytes()].concat();
    assert_eq!(
        decoded(Some("text/plain; charset=windows-1252"), &marked),
        "é"
    );
    // Nothing said: UTF-8, a byte it can't read replaced.
    assert_eq!(decoded(None, b"ok \xff"), "ok \u{fffd}");
    // A parameter's name is any case, with space about its `=`.
    assert_eq!(
        decoded(Some("text/plain; Charset = windows-1252"), &windows),
        "café – naïve"
    );
    // A `<meta>` naming UTF-16 is read as UTF-8, x-user-defined as
    // windows-1252.
    let utf16 = "<meta charset=\"utf-16\"><p>café</p>";
    assert_eq!(decoded(None, utf16.as_bytes()), utf16);
    let mut user = b"<meta charset=x-user-defined>".to_vec();
    user.extend_from_slice(&windows);
    assert!(decoded(None, &user).ends_with("café – naïve"));
}

#[test]
fn a_response_is_read_by_its_kind() {
    assert_eq!(kind(Some("text/html; charset=utf-8"), b""), Kind::Html);
    assert_eq!(kind(Some("application/json"), b"{}"), Kind::Text);
    assert_eq!(kind(Some("text/markdown"), b"#"), Kind::Text);
    assert_eq!(kind(Some("application/rss+xml"), b"<"), Kind::Text);
    assert!(matches!(
        kind(Some("application/pdf"), b"%PDF"),
        Kind::Other(_)
    ));
    assert!(matches!(kind(Some("image/png"), b""), Kind::Other(_)));
    assert_eq!(kind(None, b"<!DOCTYPE html><p>"), Kind::Html);
    assert_eq!(kind(None, b"plain words"), Kind::Text);
    // A mark followed by what its set reads as NUL is no text.
    assert_eq!(kind(None, &[0xff, 0xfe, 0, 0]), Kind::Untyped);
    assert_eq!(kind(None, b"\xef\xbb\xbf\0\x01"), Kind::Untyped);
}

/// A name's lookup is held to the time left.
#[test]
fn a_lookup_is_held_to_the_time_left() {
    let err = resolved("example.invalid", 80, Duration::ZERO).unwrap_err();
    let words = format!("{err:#}");
    assert!(
        words.contains("didn't resolve") || words.contains("isn't a name"),
        "{words}"
    );
}

/// A body sent as octet-stream, a type that says nothing, is read by
/// how it begins: text and HTML are read, a binary file refused by
/// the type it was sent as, and nothing refused before its body.
#[test]
fn an_octet_stream_is_read_by_how_it_begins() {
    let octets = Some("application/octet-stream");
    assert_eq!(kind(octets, b""), Kind::Text);
    assert_eq!(kind(octets, b"# Notes\n\nplain words"), Kind::Text);
    assert_eq!(kind(Some("binary/octet-stream"), b"<html><p>"), Kind::Html);
    // A character cut where the read stopped is still text.
    assert_eq!(kind(octets, &"caf\u{e9}".as_bytes()[..4]), Kind::Text);
    assert_eq!(
        kind(octets, b"\x7fELF\x02\x01\x01\0"),
        Kind::Other("application/octet-stream".into())
    );
    // A UTF-16 page, its NULs and all, is read by its byte order mark,
    // as HTML when it reads as HTML in its set, and read whole.
    let utf16 = |text: &str, bom: [u8; 2], le: bool| {
        let mut bytes = bom.to_vec();
        for unit in text.encode_utf16() {
            bytes.extend(if le {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        bytes
    };
    let notes = utf16("plain words", [0xff, 0xfe], true);
    assert_eq!(kind(octets, &notes), Kind::Text);
    assert_eq!(decoded(octets, &notes), "plain words");
    let page = utf16("<!DOCTYPE html><p>hi", [0xfe, 0xff], false);
    assert_eq!(kind(octets, &page), Kind::Html);
}
