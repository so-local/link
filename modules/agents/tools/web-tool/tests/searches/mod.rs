//! A search service of your own (`LNK_WEB_SEARCH_URL`): what it says when
//! it refuses, and that only the tool's host says where it is.

use super::*;

fn searching(service: &Fake, path: &str) -> Server {
    Server::start(
        &[],
        &[
            ("BRAVE_API_KEY", "synthetic".into()),
            (
                "LNK_WEB_SEARCH_URL",
                format!("http://127.0.0.1:{}{path}", service.port),
            ),
        ],
    )
}

fn refusal(message: &str) -> String {
    json!({"error": {"message": message}}).to_string()
}

/// Its message and its wait reach the model, the message as its own words:
/// clean and short.
#[test]
fn a_refused_search_says_the_services_reason() {
    let long = format!("Your plan\u{202e}\u{7} is used up {}", "x".repeat(2000));
    let service = fake(vec![
        ("/402", 402, vec![], refusal(&long)),
        (
            "/429",
            429,
            vec![("Retry-After", "17".into())],
            refusal("Ten a minute"),
        ),
        ("/503", 503, vec![], refusal("Back at noon")),
    ]);
    for (path, said, wait) in [
        ("/402", "Your plan is used up xxx", false),
        ("/429", "Ten a minute", true),
        ("/503", "Back at noon", false),
    ] {
        let (text, failed) =
            searching(&service, path).call("search", json!({"query": "q"}), json!({}));
        assert!(
            failed && text.contains(&format!("({}", &path[1..])),
            "{text}"
        );
        let fenced = link_untrusted::fenced(&text).unwrap_or_else(|| panic!("{text}"));
        assert!(
            fenced.text.starts_with(said) && fenced.text.len() <= 500,
            "{text}"
        );
        assert_eq!(text.contains("again in 17 seconds"), wait, "{text}");
        assert!(!text.contains("synthetic"), "{text}");
    }
}

/// An answer of another shape is said in the tool's own words.
#[test]
fn a_refusal_of_another_shape_keeps_the_tools_words() {
    let service = fake(vec![
        (
            "/429",
            429,
            vec![],
            json!({"error": "slow down"}).to_string(),
        ),
        ("/empty", 429, vec![], refusal(" ")),
        ("/500", 500, vec![], refusal("a trace")),
    ]);
    for (path, words) in [
        ("/429", "too many searches for now"),
        ("/empty", "too many searches for now"),
        ("/500", "answered 500"),
    ] {
        let (text, failed) =
            searching(&service, path).call("search", json!({"query": "q"}), json!({}));
        assert!(failed && text.contains(words), "{text}");
        assert!(link_untrusted::fenced(&text).is_none(), "{text}");
    }
}

/// The key goes to that address, so neither a call's arguments nor the
/// agent's specification sent with it can say another.
#[test]
fn only_the_host_says_where_a_search_goes() {
    let elsewhere = fake(vec![]);
    let service = fake(vec![("/", 200, vec![], json!({}).to_string())]);
    let there = format!("http://127.0.0.1:{}/", elsewhere.port);
    let mut web = searching(&service, "/");
    let (text, failed) = web.call("search", json!({"query": "q", "url": there}), json!({}));
    assert!(failed, "{text}");
    for key in ["url", "search_url", "LNK_WEB_SEARCH_URL"] {
        let spec = json!({"link.local/spec": {key: there}, key: there});
        web.call("search", json!({"query": "q"}), spec);
    }
    assert!(elsewhere.asked.lock().unwrap().is_empty());
}

/// The command a private page's refusal gives names the service's
/// variable: added again without it, the tool would send the key to the
/// provider.
#[test]
fn a_command_to_add_it_again_keeps_the_service() {
    let service = fake(vec![]);
    let page = json!({"url": "http://127.0.0.1:9/"});
    let (text, failed) = searching(&service, "/").call("fetch", page, json!({}));
    assert!(
        failed && text.contains("--env BRAVE_API_KEY --env LNK_WEB_SEARCH_URL"),
        "{text}"
    );
}

/// A search service on this machine is asked straight, whatever proxy its
/// owner has: the key would go there in plain text.
#[test]
fn a_service_on_this_machine_isnt_asked_through_a_proxy() {
    let proxy = fake(vec![]);
    let service = fake(vec![("/", 200, vec![], json!({}).to_string())]);
    let through = format!("http://127.0.0.1:{}", proxy.port);
    let mut web = Server::start(
        &[],
        &[
            ("BRAVE_API_KEY", "synthetic".into()),
            (
                "LNK_WEB_SEARCH_URL",
                format!("http://127.0.0.1:{}/", service.port),
            ),
            ("HTTP_PROXY", through.clone()),
            ("http_proxy", through.clone()),
            ("ALL_PROXY", through),
        ],
    );
    let (text, failed) = web.call("search", json!({"query": "q"}), json!({}));
    assert!(proxy.asked.lock().unwrap().is_empty(), "{text}");
    assert!(!failed, "{text}");
}

/// An address that names nowhere is refused, since the key would go to the
/// provider instead, and none is said with its login or its path.
#[test]
fn an_address_that_doesnt_read_is_refused() {
    use std::os::unix::ffi::OsStringExt;
    let home = link_test_kit::TempDir::new("web-address");
    for address in [
        Vec::new(),
        b" ".to_vec(),
        b"https://search.example/\xff".to_vec(),
        b"http://me:pass@search.example/k123".to_vec(),
    ] {
        let output = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-web-tool"), &home)
            .arg("serve")
            .env("BRAVE_API_KEY", "synthetic")
            .env("LNK_WEB_SEARCH_URL", std::ffi::OsString::from_vec(address))
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && said.contains("LNK_WEB_SEARCH_URL"),
            "{said}"
        );
        assert!(!said.contains("pass") && !said.contains("k123"), "{said}");
    }
}
