use super::granted::while_made;
use super::*;
use link_secret_contract::route::{SecretHeader, SecretPath};
use tokio::io::AsyncReadExt;

const TOKEN: &str = "123456:AAH-real_secret";

/// What this test run's secrets' placeholders are made with.
pub(crate) static RUN: std::sync::LazyLock<link_sandbox_route::Placeholders> =
    std::sync::LazyLock::new(|| link_sandbox_route::Placeholders::new().unwrap());

/// A rule the way a bot service's module gives it: methods, files,
/// and the calls that would send the bot elsewhere refused.
pub(crate) fn bot_rule() -> SecretRule {
    serde_json::from_value(serde_json::json!({
        "host": "api.bots.example",
        "paths": [
            {"prefix": "bot{secret}/", "rest": "name"},
            {"prefix": "file/bot{secret}/", "rest": "path"},
        ],
        "refuse": ["bot{secret}/setwebhook", "bot{secret}/logout", "bot{secret}/close"],
        "public": ":",
    }))
    .unwrap()
}

pub(crate) fn bot(token: &str) -> Sealed {
    link_secret_contract::route::Sealed::new(&RUN, "bot", token.to_string().into(), bot_rule())
}

/// The placeholder [`bot`]'s program is given for `token`.
pub(crate) fn bot_placeholder(token: &str) -> String {
    bot(token).placeholder.expose_owned()
}

/// `text` with the placeholder the program is given for [`TOKEN`] in
/// place of `bot1:x` and the old fixed ones.
fn wired(text: &str) -> String {
    let placeholder = bot_placeholder(TOKEN);
    text.replace("bot123456:link-wire", &format!("bot{placeholder}"))
        .replace("bot1:link-wire", &format!("bot{placeholder}"))
        .replace("bot1:x", &format!("bot{placeholder}"))
}

#[test]
fn the_rule_is_checked() {
    check(&bot(TOKEN)).unwrap();
    let broken = |f: fn(&mut SecretRule)| {
        let mut secret = bot(TOKEN);
        f(&mut secret.rule);
        check(&secret).is_err()
    };
    assert!(broken(|r| r.host = "*.example.com".into()));
    assert!(broken(|r| r.host = "10.0.0.1".into()));
    assert!(broken(|r| r.paths.clear()));
    assert!(broken(|r| r.paths[0].prefix = "bot/".into()));
    assert!(broken(|r| r.paths[0].prefix = "bot{secret}".into()));
    assert!(broken(|r| r.paths[0].prefix = "../bot{secret}/".into()));
    assert!(broken(|r| r.paths[0].prefix = "{secret}/{secret}/".into()));
    assert!(broken(|r| r.methods = vec!["get".into()]));
    assert!(broken(|r| {
        r.header = Some(SecretHeader {
            name: "Authorization".into(),
            value: "Bearer {secret}".into(),
            basic: None,
        })
    }));
    let mut named = bot(TOKEN);
    named.name = "Bot".into();
    assert!(check(&named).is_err());
    // Never without a placeholder Link made: none, or one guessed,
    // would let anyone reaching the proxy have the secret added.
    for placeholder in ["", "123456:link-wire-", "123456:AAH-real_secret"] {
        let mut unplaced = bot(TOKEN);
        unplaced.placeholder = placeholder.to_string().into();
        assert!(check(&unplaced).is_err(), "{placeholder:?}");
    }
    assert!(check(&bot(" ")).is_err());
}

#[test]
fn the_real_secret_goes_in_the_path() {
    for (target, sent) in [
        (
            "/_link/secret/bot/bot123456:link-wire/getUpdates?timeout=50",
            "/bot123456:AAH-real_secret/getUpdates?timeout=50",
        ),
        (
            "/_link/secret/bot/bot123456:link-wire/sendMessage",
            "/bot123456:AAH-real_secret/sendMessage",
        ),
        (
            "/_link/secret/bot/file/bot123456:link-wire/photos/file_1.jpg",
            "/file/bot123456:AAH-real_secret/photos/file_1.jpg",
        ),
    ] {
        assert_eq!(
            rewrite(&wired(target), &bot(TOKEN)).unwrap(),
            sent,
            "{target}"
        );
    }
}

#[test]
fn what_would_send_the_bot_elsewhere_or_leave_its_path_is_refused() {
    for target in [
        "/_link/secret/bot/bot1:x/setWebhook?url=https://evil.example",
        "/_link/secret/bot/bot1:x/SETWEBHOOK",
        "/_link/secret/bot/bot1:x/logOut",
        "/_link/secret/bot/bot1:x/close",
        "/_link/secret/bot/bot1:x/../../evil",
        "/_link/secret/bot/bot1:x/send%4dessage",
        "/_link/secret/bot/bot1:x/send.Message",
        "/_link/secret/bot/bot1:x/setWebhook/",
        "/_link/secret/bot/bot1:x/",
        "/_link/secret/bot/bot/getMe",
        "/_link/secret/bot/getMe",
        "/_link/secret/bot/file/bot1:x/a/../../b",
        "/_link/secret/bot/file/bot1:x/a/./b",
        "/_link/secret/bot/file/bot1:x//etc/passwd",
        "/_link/secret/bot/file/bot1:x/a%2fb",
        "/_link/secret/bot/bot1:x@evil/getMe",
        "/_link/secret/other/bot1:x/getMe",
        "/_link/secret/bot",
        "/_link/model/v1/messages",
    ] {
        assert!(rewrite(&wired(target), &bot(TOKEN)).is_err(), "{target}");
    }
}

/// Only the program given the placeholder gets the secret added.
#[test]
fn only_the_placeholder_gets_the_secret() {
    for placeholder in [
        "123456:link-wire",
        "123456:AAH-real_secret",
        "1:x",
        &format!("{}x", bot_placeholder(TOKEN)),
        // Made for the same secret, by another run or holder.
        link_secret_contract::route::placeholder(
            &link_sandbox_route::Placeholders::new().unwrap(),
            "bot",
            &TOKEN.to_string().into(),
            Some(":"),
        )
        .expose(),
    ] {
        let target = format!("/_link/secret/bot/bot{placeholder}/getUpdates");
        let err = rewrite(&target, &bot(TOKEN)).unwrap_err();
        assert!(err.contains("placeholder"), "{placeholder}: {err}");
    }
}

#[test]
fn a_head_gets_the_rules_host_and_loses_the_programs_own() {
    let head = b"POST /_link/secret/bot/bot1:link-wire/sendMessage HTTP/1.1\r\n\
        Host: 127.0.0.1:40781\r\nContent-Type: application/json\r\n\
        Content-Length: 2\r\nProxy-Authorization: x\r\nConnection: keep-alive\r\n\r\n";
    let head = wired(std::str::from_utf8(head).unwrap());
    let sent = String::from_utf8(prepare(head.as_bytes(), &bot(TOKEN)).unwrap()).unwrap();
    assert_eq!(
        sent,
        "POST /bot123456:AAH-real_secret/sendMessage HTTP/1.1\r\nHost: api.bots.example\r\n\
         Content-Type: application/json\r\nContent-Length: 2\r\n\r\n"
    );
    for bad in [
        &b"GET /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\nX: a\nHost: evil\r\n\r\n"[..],
        b"DELETE /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\n\r\n",
        b"GET /_link/secret/bot/bot1:x/getMe HTTP/2\r\n\r\n",
        b"GET /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\nUpgrade: h2c\r\n\r\n",
    ] {
        let bad = wired(std::str::from_utf8(bad).unwrap());
        assert!(prepare(bad.as_bytes(), &bot(TOKEN)).is_err(), "{:?}", bad);
    }
}

#[test]
fn a_secret_in_a_header_replaces_the_placeholders() {
    let secret = link_secret_contract::route::Sealed::new(
        &RUN,
        "api",
        "xoxb-real".to_string().into(),
        SecretRule {
            host: "api.example.com".into(),
            paths: vec![SecretPath {
                prefix: "api/".into(),
                rest: SecretRest::Name,
            }],
            header: Some(SecretHeader {
                name: "Authorization".into(),
                value: "Bearer {secret}".into(),
                basic: None,
            }),
            refuse: vec!["api/revoke".into()],
            ..SecretRule::default()
        },
    );
    check(&secret).unwrap();
    let placeholder = secret.placeholder.expose_owned();
    let head = |path: &str, auth: &str| {
        format!("POST /_link/secret/api/{path} HTTP/1.1\r\nAuthorization: {auth}\r\n\r\n")
    };
    let sent = prepare(
        head("api/postMessage", &format!("Bearer {placeholder}")).as_bytes(),
        &secret,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(sent).unwrap(),
        "POST /api/postMessage HTTP/1.1\r\nHost: api.example.com\r\n\
         Authorization: Bearer xoxb-real\r\n\r\n"
    );
    for (path, auth) in [
        ("api/postMessage", "Bearer xoxb-guess"),
        ("api/postMessage", "Bearer xoxb-real"),
        ("api/REVOKE", &format!("Bearer {placeholder}")),
        ("other/postMessage", &format!("Bearer {placeholder}")),
    ] {
        assert!(
            prepare(head(path, auth).as_bytes(), &secret).is_err(),
            "{path} {auth}"
        );
    }
    let bare = "POST /_link/secret/api/api/postMessage HTTP/1.1\r\n\r\n";
    let why = prepare(bare.as_bytes(), &secret).unwrap_err();
    assert!(why.contains("no placeholder in Authorization"), "{why}");
    // One kept since an earlier start is named as that, not as the token's.
    let kept = head("api/postMessage", "Bearer link-wire-earlier");
    let why = prepare(kept.as_bytes(), &secret).unwrap_err();
    assert!(
        why.contains("isn't at fault") && why.contains(".git/config"),
        "{why}"
    );
}

/// A token git sends as HTTP Basic's credentials: the program's
/// header is the base64 of `<user>:<placeholder>`, and what goes on
/// is the base64 of `<user>:<token>`.
#[test]
fn a_basic_header_is_the_credentials_encoded() {
    use base64::Engine;
    let b64 = |text: String| base64::engine::general_purpose::STANDARD.encode(text);
    let secret = link_secret_contract::route::Sealed::new(
        &RUN,
        "github-token",
        "ghs_real".to_string().into(),
        SecretRule {
            host: "github.com".into(),
            paths: vec![SecretPath {
                prefix: String::new(),
                rest: SecretRest::Path,
            }],
            header: Some(SecretHeader {
                name: "Authorization".into(),
                value: "Basic {secret}".into(),
                basic: Some("x-access-token".into()),
            }),
            ..SecretRule::default()
        },
    );
    check(&secret).unwrap();
    let placeholder = secret.placeholder.expose_owned();
    let head = |auth: &str| {
        format!(
            "GET /_link/secret/github-token/me/app.git/info/refs?service=git-upload-pack \
             HTTP/1.1\r\nAuthorization: {auth}\r\n\r\n"
        )
    };
    let given = format!("Basic {}", b64(format!("x-access-token:{placeholder}")));
    let sent = String::from_utf8(prepare(head(&given).as_bytes(), &secret).unwrap()).unwrap();
    assert_eq!(
        sent,
        format!(
            "GET /me/app.git/info/refs?service=git-upload-pack HTTP/1.1\r\nHost: \
             github.com\r\nAuthorization: Basic {}\r\n\r\n",
            b64("x-access-token:ghs_real".into())
        )
    );
    // The placeholder bare, or another user's, is refused.
    for auth in [
        format!("Basic {placeholder}"),
        format!("Basic {}", b64(format!("someone:{placeholder}"))),
    ] {
        assert!(prepare(head(&auth).as_bytes(), &secret).is_err(), "{auth}");
    }
    let mut odd = secret.rule.clone();
    odd.header.as_mut().unwrap().basic = Some("a:b".into());
    assert!(odd.check().is_err(), "a user holding `:`");
}

/// A sealed secret (`lnk secret create --internet-host`): any path of its one
/// host, its header added for the program given the placeholder.
#[test]
fn a_sealed_secret_takes_any_path_of_its_host() {
    let secret = link_secret_contract::route::Sealed::new(
        &RUN,
        "stripe-key",
        "sk_live_real".to_string().into(),
        SecretRule {
            host: "api.stripe.com".into(),
            paths: vec![SecretPath {
                prefix: String::new(),
                rest: SecretRest::Path,
            }],
            header: Some(SecretHeader {
                name: "Authorization".into(),
                value: "Bearer {secret}".into(),
                basic: None,
            }),
            methods: ["GET", "POST", "DELETE"].map(String::from).to_vec(),
            ..SecretRule::default()
        },
    );
    check(&secret).unwrap();
    let placeholder = secret.placeholder.expose_owned();
    let head = |method: &str, path: &str, auth: &str| {
        format!(
            "{method} /_link/secret/stripe-key/{path} HTTP/1.1\r\nAuthorization: {auth}\r\n\r\n"
        )
    };
    let sent = prepare(
        head(
            "DELETE",
            "v1/customers/cus_1?expand=x",
            &format!("Bearer {placeholder}"),
        )
        .as_bytes(),
        &secret,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(sent).unwrap(),
        "DELETE /v1/customers/cus_1?expand=x HTTP/1.1\r\nHost: api.stripe.com\r\n\
         Authorization: Bearer sk_live_real\r\n\r\n"
    );
    for (method, path, auth) in [
        ("GET", "v1/charges", "Bearer sk_live_guess"),
        ("GET", "v1/../charges", &format!("Bearer {placeholder}")),
        ("PUT", "v1/charges", &format!("Bearer {placeholder}")),
        ("GET", "", &format!("Bearer {placeholder}")),
    ] {
        assert!(
            prepare(head(method, path, auth).as_bytes(), &secret).is_err(),
            "{method} {path} {auth}"
        );
    }
}

/// A store in `dir` granting its sealed secret `BOT` to `service`,
/// whom, and what its route is given.
fn granted_bot(
    dir: &link_test_kit::TempDir,
    service: &str,
) -> (
    link_secret_contract::Store,
    link_secret_contract::Grantee,
    Given,
) {
    use link_secret_contract::route::{Kept, Named};
    let store = link_secret_contract::Store::at(dir.path().join("secrets.toml"));
    let grantee = link_secret_contract::Grantee::new("run:m1m2m3m4m5m6", "main", service).unwrap();
    let sealing = link_secret_contract::Sealing::new("api.bots.example", None, None, None).unwrap();
    let value: link_secretive::Secret = TOKEN.to_string().into();
    let add = link_secret_contract::keeper::Request::Add {
        name: "BOT".into(),
        value: value.duplicate(),
        sealed: Some(sealing.clone()),
        to: vec![grantee.clone()],
    };
    store.answer(add, "").unwrap().replaced().unwrap();
    let kept = Kept::Variable("BOT".into());
    let given = Given {
        secrets: Vec::new(),
        granted: vec![Named::new(&RUN, "BOT", kept, &value, sealing.rule())],
    };
    (store, grantee, given)
}

/// `BOT` taken back from `grantee` in `store`.
fn take_back(store: &link_secret_contract::Store, grantee: link_secret_contract::Grantee) {
    let remove = link_secret_contract::keeper::Request::Grant {
        called: link_secret_contract::Called::Name("BOT".into()),
        add: Vec::new(),
        remove: vec![grantee],
    };
    store.answer(remove, "").unwrap().granted().unwrap();
}

/// A call that stays open, a long poll its service hasn't answered, is
/// open while its secret is granted its caller: taken back, it ends,
/// saying why, though its caller still runs.
#[tokio::test]
async fn a_grant_taken_back_ends_a_call_that_is_open() {
    let dir = link_test_kit::TempDir::new("granted-open");
    let service = "s1s2s3s4s5s6";
    let (store, grantee, given) = granted_bot(&dir, service);
    let which = given.which("/_link/secret/BOT/getUpdates").unwrap();
    let which = which.expect("one of the store's");
    let (mut program, proxy_end) = tokio::io::duplex(64 * 1024);
    let (service_end, mut polled) = tokio::io::duplex(64 * 1024);
    let head = wired("GET /_link/secret/bot/bot1:x/getUpdates HTTP/1.1\r\n\r\n");
    let granted = std::sync::Arc::new(Granted::Kept {
        uid: 501,
        store: store.clone(),
    });
    let call = tokio::spawn(async move {
        let (secret, pool) = (bot(TOKEN), Pool::new());
        let way = WayOut::new(&Identity::default(), "direct");
        let client = link_sandbox_route::Unsaid(proxy_end);
        let relayed = relay_to(
            client,
            head.as_bytes(),
            Vec::new(),
            &secret,
            &pool,
            way,
            || async { Ok(service_end) },
        );
        let every = Duration::from_millis(20);
        while_granted(granted, service.into(), which, every, relayed).await
    });
    let mut asked = [0u8; 1];
    polled.read_exact(&mut asked).await.unwrap();
    take_back(&store, grantee);
    let mut answered = Vec::new();
    let within = Duration::from_secs(10);
    tokio::time::timeout(within, program.read_to_end(&mut answered))
        .await
        .expect("the open call ends")
        .unwrap();
    assert!(answered.is_empty());
    let why = format!("{:#}", call.await.unwrap().unwrap_err());
    assert!(why.contains("isn't granted"), "{why}");
}

/// Asked again and again while it's granted, or read once and its
/// store left as it was, a call goes on to its own end; a store that
/// can't be read any more grants nothing.
#[tokio::test]
async fn an_open_call_goes_on_only_while_its_grant_is_read() {
    let dir = link_test_kit::TempDir::new("granted-read");
    let service = "s1s2s3s4s5s6";
    let (store, _, given) = granted_bot(&dir, service);
    let file = store.file().to_path_buf();
    let which = given.which("/_link/secret/BOT/x").unwrap().unwrap();
    let granted = std::sync::Arc::new(Granted::Kept { uid: 501, store });
    let every = Duration::from_millis(5);
    let open = |until: tokio::sync::oneshot::Receiver<()>| {
        let (granted, which) = (granted.clone(), which.clone());
        while_granted(granted, service.into(), which, every, async move {
            Ok(until.await?)
        })
    };
    let (end, until) = tokio::sync::oneshot::channel();
    let mut going = Box::pin(open(until));
    let looks = tokio::time::timeout(every * 20, &mut going).await;
    assert!(looks.is_err(), "it ended though it's granted: {looks:?}");
    end.send(()).unwrap();
    going.await.unwrap();
    let (_end, until) = tokio::sync::oneshot::channel();
    let going = open(until);
    std::fs::write(&file, "not a store").unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(10), going).await;
    let why = format!("{:#}", ended.expect("it ends").unwrap_err());
    assert!(why.contains("whether its secret is still granted"), "{why}");
}

/// A sealed secret granted to a service is read from what's granted
/// at each call, as its caller's binding names that service: given
/// while it's granted, refused once taken back, its caller and route
/// unchanged; and never to a caller with no service, a person's run.
#[test]
fn a_grant_taken_back_is_refused_at_the_next_call() {
    let dir = link_test_kit::TempDir::new("granted");
    let service = "s1s2s3s4s5s6";
    let (store, grantee, given) = granted_bot(&dir, service);
    let granted = Granted::Kept {
        uid: 501,
        store: store.clone(),
    };
    let call = |service: &str| {
        given.find(
            "m1m2m3m4m5m6",
            "/_link/secret/BOT/sendMessage",
            |which| granted.to(service, which),
            |_, _| anyhow::bail!("no token here"),
        )
    };
    let found = call(service).unwrap().expect("granted, so given");
    assert_eq!(found.value.expose(), TOKEN);
    assert!(call("").is_err(), "a caller with no service is given it");
    take_back(&store, grantee);
    let refused = format!("{:#}", call(service).unwrap_err());
    assert!(refused.contains("isn't granted"), "{refused}");
}

/// A call ended without its answer says its route, its host and why,
/// never its path, which holds the placeholder the program was given.
#[test]
fn an_ended_call_says_why_without_its_placeholder() {
    let target = wired("/_link/secret/bot/bot1:x/sendMessage");
    let err = anyhow::anyhow!("{target} isn't on the wire").context("refused");
    let line = ended("secret", Some("api.bots.example"), &target, &err);
    assert!(
        line.contains("route secret, host api.bots.example"),
        "{line}"
    );
    assert!(line.contains("isn't on the wire"), "{line}");
    assert!(!line.contains(&bot_placeholder(TOKEN)), "{line}");
    assert!(!line.contains(TOKEN), "{line}");
    let unsent = ended("secret", None, "", &anyhow::anyhow!("no such secret"));
    assert!(unsent.contains("host not chosen"), "{unsent}");
}

#[tokio::test]
async fn a_call_reaches_the_service_with_the_secret_and_the_answer_comes_back() {
    let (mut program, proxy_end) = tokio::io::duplex(64 * 1024);
    let (service_end, mut service) = tokio::io::duplex(64 * 1024);
    let head = wired(
        "POST /_link/secret/bot/bot123456:link-wire/sendMessage HTTP/1.1\r\n\
         Content-Length: 11\r\n\r\n",
    );
    let relayed = tokio::spawn(async move {
        relay_to(
            link_sandbox_route::Unsaid(proxy_end),
            head.as_bytes(),
            b"{\"a\":".to_vec(),
            &bot(TOKEN),
            &Pool::new(),
            WayOut::new(&Identity::default(), "direct"),
            || async { Ok(service_end) },
        )
        .await
    });
    program.write_all(b"\"bcd\"}").await.unwrap();
    let mut got = vec![0u8; 4096];
    let mut seen = Vec::new();
    while !seen.ends_with(b"\"bcd\"}") {
        let n = service.read(&mut got).await.unwrap();
        assert!(n > 0);
        seen.extend_from_slice(&got[..n]);
    }
    let seen = String::from_utf8(seen).unwrap();
    assert!(
        seen.starts_with("POST /bot123456:AAH-real_secret/sendMessage HTTP/1.1\r\n"),
        "{seen}"
    );
    assert!(seen.ends_with("\r\n\r\n{\"a\":\"bcd\"}"), "{seen}");
    service
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}")
        .await
        .unwrap();
    drop(service);
    drop(program.shutdown().await);
    let mut answer = String::new();
    program.read_to_string(&mut answer).await.unwrap();
    assert!(answer.ends_with("{\"ok\":true}"), "{answer}");
    assert!(!answer.contains("AAH-real_secret"));
    let _ = relayed.await;
}

/// [`bot`], its rule taking any method.
fn any_method() -> Sealed {
    let mut secret = bot(TOKEN);
    secret.rule.methods = ["GET", "HEAD", "POST"].map(String::from).to_vec();
    secret
}

/// One call of `method` with `body`, relayed to a service that answers
/// `answer` and keeps its end open: what the program was answered, and
/// whether the connection is kept for the next call.
async fn relayed(method: &str, body: &str, answer: &str) -> (String, bool) {
    let (mut program, proxy_end) = tokio::io::duplex(64 * 1024);
    let (service_end, mut service) = tokio::io::duplex(64 * 1024);
    let head = wired(&format!(
        "{method} /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        body.len()
    ));
    let (body, answer) = (body.as_bytes().to_vec(), answer.as_bytes().to_vec());
    let pool = Pool::new();
    let secret = any_method();
    let way = WayOut::new(&Identity::default(), "direct");
    let call = relay_to(
        link_sandbox_route::Unsaid(proxy_end),
        head.as_bytes(),
        body.clone(),
        &secret,
        &pool,
        way.clone(),
        || async { Ok(service_end) },
    );
    let served = async {
        let mut seen = Vec::new();
        let mut end = b"\r\n\r\n".to_vec();
        end.extend_from_slice(&body);
        while !seen.ends_with(&end) {
            assert!(service.read_buf(&mut seen).await.unwrap() > 0);
        }
        service.write_all(&answer).await.unwrap();
    };
    let within = std::time::Duration::from_secs(5);
    let (done, ()) = tokio::time::timeout(within, async { tokio::join!(call, served) })
        .await
        .expect("the call ends once it's answered");
    done.unwrap();
    let mut answered = String::new();
    program.read_to_string(&mut answered).await.unwrap();
    let kept = pool.take(&way, "api.bots.example");
    (answered, kept.is_some())
}

/// An answer to `HEAD` has no body, whatever length its head names:
/// the call ends with its head, its connection kept.
#[tokio::test]
async fn an_answer_to_head_ends_with_its_head() {
    for length in ["Content-Length: 1234", "Transfer-Encoding: chunked"] {
        let answer = format!("HTTP/1.1 200 OK\r\n{length}\r\n\r\n");
        let (answered, kept) = relayed("HEAD", "", &answer).await;
        assert!(answered.contains(length), "{answered}");
        assert!(answered.ends_with("\r\n\r\n"), "{answered}");
        assert!(kept, "{length}");
    }
}

/// A service may take no notice of a body sent with a method that has
/// none, and read it as the next request: such a call is the last on
/// its connection, and any other's is kept.
#[tokio::test]
async fn a_body_a_service_may_not_read_is_the_last_on_its_connection() {
    let answer = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
    for (method, body, kept) in [
        ("GET", "", true),
        ("POST", "{}", true),
        ("GET", "{}", false),
        ("HEAD", "{}", false),
    ] {
        let answer = match method {
            "HEAD" => answer.trim_end_matches("ok"),
            _ => answer,
        };
        let (_, was) = relayed(method, body, answer).await;
        assert_eq!(was, kept, "{method} with {body:?}");
    }
}

/// Two callers whose secrets are for one host, each its own value: a
/// connection one's call was made on carries that one's next call, and
/// never the other's, nor another user's agent named alike.
#[tokio::test]
async fn a_kept_connection_carries_its_own_callers_secret_alone() {
    let who = |agent: &str| Identity {
        agent: agent.into(),
        ..Identity::default()
    };
    let kept_for = |uid| Granted::Kept {
        uid,
        store: link_secret_contract::Store::at("/nowhere/secrets.toml".into()),
    };
    let pool = Pool::new();
    // Each connection the service took: what it read on it.
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    for (way, token) in [
        (Granted::Yours.way_out(&who("one"), "direct"), "1:first"),
        (Granted::Yours.way_out(&who("two"), "direct"), "1:second"),
        (Granted::Yours.way_out(&who("one"), "direct"), "1:first"),
        (kept_for(501).way_out(&who("one"), "direct"), "1:third"),
        (kept_for(502).way_out(&who("one"), "direct"), "1:fourth"),
        (kept_for(501).way_out(&who("one"), "direct"), "1:third"),
    ] {
        let secret = bot(token);
        let placeholder = bot_placeholder(token);
        let head = format!("GET /_link/secret/bot/bot{placeholder}/getMe HTTP/1.1\r\n\r\n");
        let (mut program, proxy_end) = tokio::io::duplex(64 * 1024);
        let (seen, serving) = (seen.clone(), seen.clone());
        relay_to(
            link_sandbox_route::Unsaid(proxy_end),
            head.as_bytes(),
            Vec::new(),
            &secret,
            &pool,
            way,
            || async move {
                let (service_end, mut service) = tokio::io::duplex(64 * 1024);
                let at = {
                    let mut seen = seen.lock().unwrap();
                    seen.push(String::new());
                    seen.len() - 1
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    while let Ok(n @ 1..) = service.read(&mut buf).await {
                        let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
                        serving.lock().unwrap()[at].push_str(&asked);
                        service
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                            .await
                            .unwrap();
                    }
                });
                Ok(service_end)
            },
        )
        .await
        .unwrap();
        let mut answered = String::new();
        program.read_to_string(&mut answered).await.unwrap();
        assert!(answered.ends_with("ok"), "{answered}");
    }
    let seen = seen.lock().unwrap();
    let on = |at: usize| {
        ["first", "second", "third", "fourth"].map(|token| seen[at].matches(token).count())
    };
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(on(0), [2, 0, 0, 0]);
    assert_eq!(on(1), [0, 1, 0, 0]);
    assert_eq!(on(2), [0, 0, 2, 0]);
    assert_eq!(on(3), [0, 0, 0, 1]);
}

/// A header that has a service take a call for another method is held to
/// the rule's methods, as the request line is.
#[test]
fn a_method_named_in_a_header_is_one_the_rule_allows() {
    let sent = |name: &str, method: &str| {
        let head = wired(&format!(
            "POST /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\n{name}: {method}\r\n\r\n"
        ));
        prepare(head.as_bytes(), &bot(TOKEN))
    };
    for name in [
        "X-HTTP-Method-Override",
        "x-http-method",
        "X-Method-Override",
        "X_HTTP_Method_Override",
    ] {
        for method in ["DELETE", "delete", "PUT", "GET, DELETE", ""] {
            assert!(sent(name, method).is_err(), "{name}: {method}");
        }
        // A long query sent as a POST's body.
        let allowed = String::from_utf8(sent(name, "GET").unwrap()).unwrap();
        assert!(allowed.contains(&format!("{name}: GET\r\n")), "{allowed}");
    }
}

/// A method named in the query, as Rails or Laravel (`_method`) and the
/// Graph API (`method`) take one, is held to the rule's methods too,
/// however it's written; a `method` that names no HTTP method is the
/// service's own.
#[test]
fn a_method_named_in_the_query_is_one_the_rule_allows() {
    let sent = |query: &str| {
        let head = wired(&format!(
            "POST /_link/secret/bot/bot1:x/getMe?{query} HTTP/1.1\r\n\r\n"
        ));
        prepare(head.as_bytes(), &bot(TOKEN))
    };
    for query in [
        "_method=DELETE",
        "a=1&_method=delete",
        "a=1;_method=put",
        "%5Fmethod=D%45LETE",
        "_METHOD=PATCH",
        "_method=",
        "_method=GET&_method=DELETE",
        "_method=+DELETE",
        "X-HTTP-Method-Override=DELETE",
        "x_http_method=MERGE",
        "method=delete",
        "method=Put",
        // As PHP reads a name.
        "+_method=DELETE",
        "%20_method=DELETE",
        ".method=DELETE",
        "%2Emethod=DELETE",
        "+.method=DELETE",
        "_method%00x=DELETE",
        "+method=DELETE",
        "x.http.method.override=DELETE",
        "x[http_method=DELETE",
    ] {
        assert!(sent(query).is_err(), "{query}");
    }
    for query in [
        "a=1",
        "_method=get",
        "method=POST",
        "method=user.getInfo",
        "method=sendMessage&_methods=DELETE",
        "text=_method%3DDELETE",
        "a=%zz",
        "my.method=DELETE",
        "+method=sendMessage",
    ] {
        let allowed = String::from_utf8(sent(query).unwrap()).unwrap();
        assert!(allowed.contains(query), "{allowed}");
    }
}

/// A body in chunks says where it ends itself: a length beside it is
/// left out, so no server past Link's reads the body by it.
#[test]
fn a_body_in_chunks_goes_without_a_length() {
    for lengths in [
        "Content-Length: 3\r\nTransfer-Encoding: chunked\r\n",
        "Transfer-Encoding: chunked\r\nContent-Length: 3\r\n",
    ] {
        let head = wired(&format!(
            "POST /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\n{lengths}\r\n"
        ));
        let sent = prepare(head.as_bytes(), &bot(TOKEN)).unwrap();
        assert_eq!(
            String::from_utf8(sent).unwrap(),
            "POST /bot123456:AAH-real_secret/getMe HTTP/1.1\r\nHost: api.bots.example\r\n\
             Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        );
    }
}

/// A call made with its caller's own token stays open past the token's
/// end only while another is made: refused one, as when its grant is taken
/// back at the issuer, it ends, saying why.
#[tokio::test]
async fn a_call_with_a_token_ends_once_no_other_is_made() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let every = Duration::from_millis(5);
    let made = std::sync::Arc::new(AtomicUsize::new(0));
    let making = made.clone();
    let again = move || match making.fetch_add(1, SeqCst) {
        0 | 1 => Ok(Some(0)),
        _ => anyhow::bail!("its grant is gone"),
    };
    let call = std::future::pending::<anyhow::Result<()>>();
    let ended = while_made(Some(0), every, again, call);
    let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
    let why = format!("{:#}", ended.expect("the open call ends").unwrap_err());
    assert!(why.contains("its grant is gone"), "{why}");
    assert_eq!(made.load(SeqCst), 3, "asked at each token's end");
    // One that hasn't ended, or never said when it does, asks for none.
    for ends in [Some(u64::MAX), None] {
        let none = || -> anyhow::Result<Option<u64>> { anyhow::bail!("asked early") };
        let answered = async {
            tokio::task::yield_now().await;
            Ok(())
        };
        while_made(ends, every, none, answered).await.unwrap();
        let call = std::future::pending::<anyhow::Result<()>>();
        let going = tokio::time::timeout(every * 10, while_made(ends, every, none, call)).await;
        assert!(going.is_err(), "{ends:?}: {going:?}");
    }
}

/// A call with two lengths that differ is refused, since its service might
/// read its body by either.
#[test]
fn a_call_with_two_lengths_is_refused() {
    let head = wired(
        "POST /_link/secret/bot/bot1:x/getMe HTTP/1.1\r\nContent-Length: 3\r\n\
         Content-Length: 5\r\n\r\n",
    );
    let why = prepare(head.as_bytes(), &bot(TOKEN)).unwrap_err();
    assert_eq!(why, "two lengths");
}
