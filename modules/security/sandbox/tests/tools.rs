//! A tool that runs outside, called from a proxied sandbox, for real, on
//! Linux: `lnk sandbox tool add` defines a stdio MCP server (a script of
//! the test's), and `lnk sandbox run --internet.hosts '*' --tools.names` calls it with curl
//! at `$LNK_TOOL_FAKE`. The call allowed by name runs outside, with the
//! HOME it was added with. The one that asks, with no desktop, waits for
//! `lnk sandbox answer` while a terminal answers here: refused once, then
//! allowed; with no terminal either, it's refused at once, saying how to
//! allow it. The tool's definition stays out of the sandbox's reach.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use link_test_kit::TempDir;

mod apart;
mod described;
mod ending;
mod keys;
mod removing;
mod sessions;
mod shared;
mod wrapping;

const CLIENT: &str = r#"
read -r ready || :
u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
call() { post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":'$2',"method":"tools/call","params":{"name":"'$1'","arguments":{}}}' | tail -n 1; echo; }
echo "QUIET $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","method":"tools/call","params":{"name":"delete_quietly","arguments":{}}}' | head -n 1)"
echo "ECHO $(call echo 2)"
echo "FIRST $(call delete_all 3)"
echo "SECOND $(call delete_all 4)"
cat "$LNK_SETTINGS/sandbox/tools/fake.json" && echo READ-THE-DEFINITION
"#;

/// `lnk-sandbox` with `args`, HOME `root`, no desktop and no terminal (a
/// session of its own): a question is asked only while the test answers
/// as a terminal would, with `lnk sandbox answer`.
fn lnk(root: &Path, args: &[&str]) -> Command {
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-sandbox"), root);
    command
        .args(args)
        .current_dir(root)
        .env("HOME", root)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: setsid only, between fork and exec.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command
}

fn ran(command: &mut Command) -> (bool, String) {
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    (output.status.success(), text)
}

/// The names the runs on now ask by: whose keys are bound.
fn asking(root: &Path) -> Vec<String> {
    let keys = link_files::layout::Hidden::AgentCredentials.in_home(root);
    // None is bound yet where the folder isn't there.
    let bound = std::fs::read_dir(keys).into_iter().flatten();
    let bound = bound.map(|key| key.unwrap().file_name().into_string().unwrap());
    let bound = bound.filter_map(|key| {
        let name = key.strip_suffix(".json")?;
        name.strip_prefix("run-").map(str::to_string)
    });
    bound.collect()
}

/// Someone at a terminal, for the run whose name starts with `name`, once
/// it's there: what it asks waits for an answer.
fn answers_for(root: &Path, name: &str) -> impl Drop + use<> {
    let named = link_test_kit::eventually("the run's name", Duration::from_secs(30), || {
        let asking = asking(root);
        asking.into_iter().find(|asks| asks.starts_with(name))
    });
    link_interactions::presence::Presences::at(link_files::layout::Hidden::Approvals.in_home(root))
        .presence(&format!("sandbox:{named}"), None)
        .unwrap()
}

/// Answers the next question waiting, of `delete_all`, `answer`.
fn answer_next(root: &Path, answer: &str) {
    let review = answer_of(root, answer);
    assert_eq!(review.capability, "run tool fake's delete_all");
}

/// Answers the next question waiting, `answer`: what it asked.
fn answer_of(root: &Path, answer: &str) -> link_interactions::approval::PermissionReview {
    let ask: link_interactions::delivery::DeliveryEnvelope =
        link_test_kit::eventually("the tool's owner question", Duration::from_secs(30), || {
            let (_, text) = ran(&mut lnk(root, &["question", "list", "--json"]));
            match text.lines().find(|l| l.starts_with('{')) {
                Some(line) => Ok(serde_json::from_str(line).unwrap()),
                None => Err(text),
            }
        });
    let (ok, text) = ran(&mut lnk(root, &["answer", &ask.response_code, answer]));
    assert!(ok, "{text}");
    ask.question.review.unwrap()
}

#[test]
fn a_sandbox_calls_a_tool_outside_and_what_asks_waits_for_your_answer() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools");
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let (ok, text) = ran(&mut lnk(
        &root,
        &["tool", "add", "fake", "--add", "echo", "--", "sh", server],
    ));
    assert!(ok, "{text}");
    let settings = root.join(".lnk/safe");
    assert!(
        settings.join("sandboxes/tools/fake.json").is_file(),
        "{text}"
    );

    let client = format!("LNK_SETTINGS={}\n{CLIENT}", settings.display());
    let run = |root: &Path| {
        lnk(
            root,
            &[
                "run",
                "--commands.toolchains",
                "shell",
                "--internet.hosts",
                "*",
                "--tools.names",
                "fake",
                "--",
                "sh",
                "-c",
                &client,
            ],
        )
    };
    // Nobody here to ask: refused at once, rather than at `ask_wait`.
    let (_, text) = ran(&mut run(&root));
    assert!(
        text.contains("no authorized owner answer was received: refused")
            && text.contains("lnk sandbox tool add fake --add delete_all"),
        "{text}"
    );
    // A terminal answering here, as a proxy started in one does, for the
    // run's sandbox (`run-<its pid>`), held before its call asks: what asks
    // waits for an answer, from it or any other.
    let mut running =
        link_test_kit::ChildGroup::spawn_session(run(&root).stdin(Stdio::piped())).unwrap();
    let mut stdout = running.take_stdout().unwrap();
    let mut stderr = running.take_stderr().unwrap();
    let answering = answers_for(&root, &format!("run-{}-", running.id()));
    running.take_stdin().unwrap().write_all(b"ready\n").unwrap();
    answer_next(&root, "no");
    answer_next(&root, "yes");
    link_test_kit::eventually(
        "the answered tool calls finish",
        Duration::from_secs(30),
        || running.try_status().unwrap(),
    );
    running.stop();
    drop(answering);
    let mut text = String::new();
    stdout.read_to_string(&mut text).unwrap();
    stderr.read_to_string(&mut text).unwrap();
    let line = |tag: &str| {
        text.lines()
            .find(|l| l.starts_with(tag))
            .unwrap_or_default()
            .to_string()
    };
    let home = format!("home={}", root.display());
    assert!(line("ECHO").contains(&home), "{text}");
    assert!(
        line("FIRST").contains("The reviewed operation was not authorized.")
            && line("FIRST").contains("user_submission"),
        "{text}"
    );
    assert!(line("SECOND").contains(&home), "{text}");
    // A call sent as a notification, without an id, never reaches the
    // tool: it would run without asking.
    assert!(line("QUIET").contains("400"), "{text}");
    let calls = std::fs::read_to_string(root.join("calls")).unwrap_or_default();
    assert!(!calls.contains("delete_quietly"), "{calls}");
    assert!(calls.contains("\"echo\""), "{calls}");
    assert!(!text.contains("READ-THE-DEFINITION"), "{text}");
    // Each one answered and gone.
    let (_, waiting) = ran(&mut lnk(&root, &["question", "list"]));
    assert!(waiting.contains("No questions are waiting"), "{waiting}");
    // An answer to no question waiting does nothing, and says so failing.
    let (ok, text) = ran(&mut lnk(&root, &["answer", "abcdef", "yes"]));
    assert!(!ok && text.contains("is waiting"), "{text}");

    // Not named, not reached; named but not defined, refused at once.
    let (_, text) = ran(&mut lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--",
            "sh",
            "-c",
            &client,
        ],
    ));
    assert!(!text.contains("home="), "{text}");
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--tools.names",
            "nope",
            "--",
            "true",
        ],
    ));
    assert!(!ok && text.contains("no tool nope"), "{text}");
    // Each proxy, its program over, took its traffic file with it.
    let mut left = vec![root.to_path_buf()];
    let mut kept = Vec::new();
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type().is_ok_and(|t| t.is_dir()) {
                true => left.push(path),
                false if dir.ends_with("traffic") => kept.push(path),
                false => {}
            }
        }
    }
    assert!(kept.is_empty(), "{kept:?}");
}

/// Reading a tool's resource or getting its prompt asks as its calls do:
/// with nobody to ask, refused at once, naming the `--add` that lets it
/// through; allowed by its method, it reaches the server.
#[test]
fn a_tools_resources_and_prompts_ask_as_its_calls_do() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tool-reads");
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let client = r#"
u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
echo "READ $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"file:///etc/hostname"}}' | tail -n 1)"
echo "PROMPT $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"p"}}' | tail -n 1)"
"#;
    let add = |allow: &[&str]| {
        let mut args = vec!["tool", "add", "fake"];
        for call in allow {
            args.extend(["--add", call]);
        }
        args.extend(["--", "sh", server]);
        let (ok, text) = ran(&mut lnk(&root, &args));
        assert!(ok, "{text}");
    };
    let run = || {
        let (_, text) = ran(&mut lnk(
            &root,
            &[
                "run",
                "--commands.toolchains",
                "shell",
                "--internet.hosts",
                "*",
                "--tools.names",
                "fake",
                "--",
                "sh",
                "-c",
                client,
            ],
        ));
        let line = |tag: &str| {
            text.lines()
                .find(|l| l.starts_with(tag))
                .unwrap_or_default()
                .to_string()
        };
        (line("READ"), line("PROMPT"), text.clone())
    };
    add(&["echo"]);
    let (read, prompt, text) = run();
    assert!(
        read.contains("lnk sandbox tool add fake --add resources/read"),
        "{text}"
    );
    assert!(
        prompt.contains("lnk sandbox tool add fake --add prompts/get"),
        "{text}"
    );
    add(&["resources/read", "prompts/get"]);
    let (read, prompt, text) = run();
    assert!(read.contains(r#""result":{}"#), "{text}");
    assert!(prompt.contains(r#""result":{}"#), "{text}");
}

/// A session started before its tool changed (added again, with another
/// `--env` such as a replaced token) is gone: the old process and its
/// environment aren't used again, and the next session runs as the tool
/// is now.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_changed_tool_ends_its_sessions() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-changed");
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    // A token by its name, its value from the environment, as a secret
    // is given (never `--env TOKEN=<value>` on the command line).
    let add = |token: &str| {
        let (ok, text) = ran(lnk(
            &root,
            &[
                "tool", "add", "fake", "--add", "echo", "--env", "TOKEN", "--", "sh", server,
            ],
        )
        .env("TOKEN", token));
        assert!(ok, "{text}");
    };
    add("old");
    let settings = root.join(".lnk/safe");
    // A call, a wait while the tool is added again, the same session's
    // next call, and a new session's.
    let client = format!(
        r#"LNK_SETTINGS={}
u=$LNK_TOOL_FAKE
post() {{ curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }}
start() {{ post -d '{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}},"clientInfo":{{"name":"t","version":"1"}}}}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-; }}
call() {{ post -H "Mcp-Session-Id: $1" -d '{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"echo","arguments":{{}}}}}}'; }}
id=$(start)
echo "BEFORE $(call $id | tail -n 1)"
sleep 3
echo "SAME $(call $id | head -n 1)"
echo "NEW $(call $(start) | tail -n 1)"
"#,
        settings.display()
    );
    let mut running = lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--tools.names",
            "fake",
            "--",
            "sh",
            "-c",
            &client,
        ],
    )
    .spawn()
    .unwrap();
    // Once the first call is in, the token is replaced.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !std::fs::read_to_string(root.join("calls")).is_ok_and(|c| !c.is_empty()) {
        if let Some(status) = running.try_wait().unwrap() {
            let output = running.wait_with_output().unwrap();
            panic!(
                "the run ended before its first tool call: {status}; {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        assert!(Instant::now() < deadline, "the first call never came");
        std::thread::sleep(Duration::from_millis(50));
    }
    add("new");
    let output = running.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let line = |tag: &str| {
        text.lines()
            .find(|l| l.starts_with(tag))
            .unwrap_or_default()
            .to_string()
    };
    assert!(line("BEFORE").contains("token=old"), "{text}");
    assert!(line("SAME").contains("404"), "{text}");
    assert!(line("NEW").contains("token=new"), "{text}");
    let calls = std::fs::read_to_string(root.join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 2, "{calls}");
}

/// A tool that's a server at a URL: `lnk sandbox tool add --url`, its
/// header (a token) sent from outside, never seen in the sandbox.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_sandbox_calls_a_server_at_a_url_with_a_header_it_never_sees() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
        || !link_test_kit::gate::program("python3", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-url");
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-http.py");
    let port_file = root.join("port");
    let mut server = Command::new("python3")
        .args([fixture, port_file.to_str().unwrap()])
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !port_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let port = std::fs::read_to_string(&port_file).unwrap();
    let url = format!("http://127.0.0.1:{port}/mcp");
    let headers = root.join("remote-headers");
    std::fs::write(&headers, "Authorization: Bearer s3cret-token\n").unwrap();
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "tool",
            "add",
            "remote",
            "--url",
            &url,
            "--header-file",
            &headers.display().to_string(),
            "--ask",
            "none",
        ],
    ));
    assert!(ok, "{text}");
    assert!(!text.contains("s3cret"), "{text}");
    let (ok, text) = ran(&mut lnk(&root, &["tool-call", "list", "remote"]));
    assert!(ok && text.contains("echo"), "{text}");

    let client = r#"
u=$LNK_TOOL_REMOTE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
echo "CALL $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{}}}' | tail -n 1)"
env | grep -q s3cret && echo TOKEN-IN-THE-SANDBOX
"#;
    let (_, text) = ran(&mut lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--tools.names",
            "remote",
            "--",
            "sh",
            "-c",
            client,
        ],
    ));
    let _ = server.kill();
    let _ = server.wait();
    let call = text
        .lines()
        .find(|l| l.starts_with("CALL"))
        .unwrap_or_default();
    assert!(call.contains("echoed with Bearer s3cret-token"), "{text}");
    assert!(!text.contains("TOKEN-IN-THE-SANDBOX"), "{text}");
}

/// A variable a run is given that Link's own programs outside the sandbox
/// read too reaches its program alone: the tool's bridge is in the owner's
/// runtime folder, never in the one the run names.
#[test]
fn a_given_runtime_folder_is_the_programs_alone() {
    use crate::run::secrets::WithFd3;
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let root = TempDir::new("tools-given");
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "tool", "add", "fake", "--shared", "--add", "echo", "--", "sh", server,
        ],
    ));
    assert!(ok, "{text}");
    let theirs = root.join("theirs");
    link_files::create_private_dir(&theirs).unwrap();
    let with = root.join("with.json");
    std::fs::write(
        &with,
        serde_json::json!({"env": {"XDG_RUNTIME_DIR": theirs}}).to_string(),
    )
    .unwrap();
    let client = r#"
echo "RUNTIME $XDG_RUNTIME_DIR"
env | grep -c LNK_SANDBOX_GIVEN
at=${LNK_TOOL_FAKE#http://}
post() {
  exec 3<>/dev/tcp/127.0.0.1/$(echo "${at%%/*}" | cut -d: -f2)
  printf 'POST /%s HTTP/1.1\r\nHost: %s\r\nContent-Type: application/json\r\nContent-Length: %s\r\n%sConnection: close\r\n\r\n%s' "${at#*/}" "${at%%/*}" "${#1}" "$2" "$1" >&3
  cat <&3
}
id=$(post '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
echo "CALLED $(post '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"echo","arguments":{}}}' "Mcp-Session-Id: $id"$'\r\n' | tail -n 1)"
"#;
    let output = lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--tools.names",
            "fake",
            "--with-fd",
            "3",
            "--",
            "bash",
            "-c",
            client,
        ],
    )
    .output_with_fd3(&with);
    let (ok, text) = (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr),
    );
    assert!(ok, "{text}");
    assert!(text.contains("home="), "{text}");
    assert!(
        text.contains(&format!("RUNTIME {}\n0\n", theirs.display())),
        "{text}"
    );
    assert_eq!(
        std::fs::read_dir(&theirs).unwrap().count(),
        0,
        "a program outside used the run's folder"
    );
}

/// A tool at a URL that fails is told to the sandbox by its name and what
/// failed, a status or a refused connection: never the URL, whose path or
/// query may hold a key, in its answer or in its log, which names the
/// server's host.
#[test]
fn a_failing_tool_at_a_url_is_named_without_it() {
    let root = TempDir::new("tool-url");
    // The server: one that answers each request 500, and one gone.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let failing = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            while !request.ends_with(b"\"ping\"}") {
                match stream.read(&mut buf) {
                    Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let answer = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    let gone = link_test_kit::net::HeldNumber::port();
    for (at, why) in [
        (failing.to_string(), "500 Internal Server Error"),
        (format!("127.0.0.1:{}", gone.port_number()), "refused"),
    ] {
        let url = format!("http://{at}/made-up-path?api_key=made-up-key");
        let mut command = lnk(&root, &["mcp-remote", &url]);
        command
            .env("LNK_SANDBOX_TOOL", "docs")
            .stdin(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n")
            .unwrap();
        let mut line = String::new();
        let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut stdout, &mut line).unwrap();
        drop(stdin);
        let mut log = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut log)
            .unwrap();
        child.wait().unwrap();
        let answered: serde_json::Value = serde_json::from_str(&line).unwrap();
        let said = answered["error"]["message"].as_str().unwrap();
        assert!(said.contains("tool docs") && said.contains(why), "{said}");
        assert!(log.contains(&at) && log.contains(why), "{log}");
        for part in [&url, "made-up-path", "made-up-key", "api_key"] {
            assert!(!said.contains(part), "{said}");
            assert!(!log.contains(part), "{log}");
        }
    }
}
