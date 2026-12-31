//! What an adapter's `serve` starts its harness with.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use link_harness_contract::harness::guarding::{SANDBOXED_BY_ENV, SandboxedBy};
use link_test_kit::{ChildGroup, env, wait};

/// The environment `adapter`'s `serve` starts its harness with in the
/// configured home `home`, a line a variable: `program` (its harness's, a
/// path in the home) stands in as a script that says its own and waits.
/// `by` is what Link says is around the agent.
pub fn started_with(adapter: &Path, home: &Path, program: &str, by: SandboxedBy) -> Vec<String> {
    let said = served(adapter, home, program, by, |said| {
        format!("#!/bin/sh\nenv > '{said}.part'\nmv '{said}.part' '{said}'\nexec sleep 300\n")
    });
    said.lines().map(str::to_string).collect()
}

/// The `_meta` of the first session `adapter`'s `serve` asks its harness
/// for, as [`started_with`] starts it: `program` stands in as a script
/// that answers `initialize`, says the next request and ends. `key` is the
/// endpoint's.
pub fn session_meta(
    adapter: &Path,
    home: &Path,
    program: &str,
    by: SandboxedBy,
    key: &str,
) -> serde_json::Value {
    let asked = served_to(adapter, home, program, by, Some(key), |said| {
        format!(
            r#"#!/bin/sh
IFS= read -r line
id=$(printf '%s' "$line" | sed 's/.*"id":\("[^"]*"\|[0-9]*\).*/\1/')
printf '{{"jsonrpc":"2.0","id":%s,"result":{{"protocolVersion":1,"agentCapabilities":{{}}}}}}\n' "$id"
IFS= read -r line
printf '%s\n' "$line" > '{said}.part'
mv '{said}.part' '{said}'
"#
        )
    });
    let asked: serde_json::Value = serde_json::from_str(&asked).expect("a request");
    assert_eq!(asked["method"], "session/new", "{asked}");
    asked["params"]["_meta"].clone()
}

/// [`served_to`], asked only its health.
fn served(
    adapter: &Path,
    home: &Path,
    program: &str,
    by: SandboxedBy,
    script: impl FnOnce(&str) -> String,
) -> String {
    served_to(adapter, home, program, by, None, script)
}

/// What `program`, standing in as `script` makes it of the file it says it
/// in, said once `adapter`'s `serve` ran it: for its health check, or with
/// the endpoint's `key`, a message to it.
fn served_to(
    adapter: &Path,
    home: &Path,
    program: &str,
    by: SandboxedBy,
    key: Option<&str>,
    script: impl FnOnce(&str) -> String,
) -> String {
    let program = home.join(program);
    std::fs::create_dir_all(program.parent().expect("its folder")).expect("its folder");
    let what = if key.is_some() { "asked" } else { "started" };
    let said = home.join(format!("{what}-{}", by.as_str()));
    let script = script(&said.display().to_string());
    link_test_kit::write_program(&program, &script).expect("the stand-in");
    let files = home.join("files");
    std::fs::create_dir_all(&files).expect("its files");
    // Its port, which it binds itself: held until this returns.
    let held = link_test_kit::HeldNumber::port();
    let port = held.port_number();
    let mut command = env::command(adapter, home);
    command
        .arg("serve")
        .env("LNK_FILES", &files)
        .env("LNK_PORT", port.to_string())
        .env(SANDBOXED_BY_ENV, by.as_str())
        .stdin(Stdio::null())
        .stderr(Stdio::inherit());
    let serve = ChildGroup::spawn(&mut command).expect("serve");
    // Its health check, asked once it listens, starts the harness.
    let mut asked = None;
    wait::eventually("the harness to start", Duration::from_secs(30), || {
        assert!(
            serve.try_status().expect("serve's status").is_none(),
            "serve ended"
        );
        if asked.is_none()
            && let Ok(mut tcp) = std::net::TcpStream::connect(("127.0.0.1", port))
        {
            tcp.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .expect("asking its health");
            asked = Some(tcp);
            if let Some(key) = key.map(str::to_string) {
                let url = format!("http://127.0.0.1:{port}/acp");
                // The stand-in answers no message: only its asking counts.
                std::thread::spawn(move || message(&url, &key));
            }
        }
        said.exists()
    });
    std::fs::read_to_string(&said).expect("what it said")
}

/// Says a message to the endpoint at `url`, however it's answered.
fn message(url: &str, key: &str) {
    let saying = crate::saying::Saying {
        key: Some(key),
        thread: "guarded",
        text: "Hello",
        ..Default::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    match runtime.block_on(crate::saying::say(url, saying)) {
        Ok(said) => eprintln!("it was answered {}: {}", said.status, said.text),
        Err(err) => eprintln!("it wasn't answered: {err:#}"),
    }
}
