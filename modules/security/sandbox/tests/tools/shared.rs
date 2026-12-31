//! Shared tools: one server for every sandbox, kept by its hub, and when
//! the two end.

use super::*;

/// A shared tool runs one server for every session of every sandbox
/// naming it: two sandboxes, one after the other, call one server; it
/// stops once no session has been open for the sandbox's `shared_idle`,
/// and the next session starts it again.
#[test]
fn a_shared_tool_runs_once_for_every_sandbox() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-shared");
    std::fs::create_dir_all(root.join(".lnk/safe/sandboxes")).unwrap();
    std::fs::write(
        root.join(".lnk/safe/sandboxes/settings.toml"),
        "schema = 1\nshared_idle = \"3s\"\ntool_idle = \"1s\"\n",
    )
    .unwrap();
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "tool", "add", "fake", "--shared", "--add", "echo", "--", "sh", server,
        ],
    ));
    assert!(ok, "{text}");
    let client = r#"
u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
echo "LIST $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":7,"method":"tools/list"}' | tail -n 1)"
echo "ECHO $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"echo","arguments":{}}}' | tail -n 1)"
"#;
    let session = || {
        let (ok, text) = ran(&mut lnk(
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
        assert!(ok, "{text}");
        let line = |tag: &str| {
            text.lines()
                .find(|l| l.starts_with(tag))
                .unwrap_or_default()
                .to_string()
        };
        // Each session's answers carry its own ids.
        assert!(line("LIST").contains(r#""id":7"#), "{text}");
        assert!(line("LIST").contains("delete_all"), "{text}");
        assert!(line("ECHO").contains(r#""id":8"#), "{text}");
        assert!(line("ECHO").contains("home="), "{text}");
    };
    let starts = || {
        std::fs::read_to_string(root.join("starts"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    session();
    session();
    assert_eq!(starts(), 1, "two sandboxes, one server");
    let calls = std::fs::read_to_string(root.join("calls")).unwrap();
    assert_eq!(calls.lines().count(), 2, "{calls}");
    // Idle past shared_idle: stopped, its socket gone.
    let sockets =
        || {
            std::fs::read_dir(link_files::layout::Runtime::SharedTools.at(
                &link_files::layout::Root::Runtime.default_in(&link_test_kit::env::runtime(&root)),
            ))
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "sock"))
            .count()
        };
    let soon = Duration::from_secs(30);
    link_test_kit::wait::eventually("the hub stops", soon, || sockets() == 0);
    session();
    assert_eq!(starts(), 2, "started again for the next session");
}

/// The hub of a tool shared in the home `root`.
#[cfg(target_os = "linux")]
fn hub_of(root: &std::path::Path) -> Option<u32> {
    let home = root.display().to_string();
    std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .find_map(|entry| {
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            let line = String::from_utf8_lossy(&line).into_owned();
            let hub = line.contains("mcp-shared") && line.contains(&home);
            hub.then(|| entry.file_name().to_string_lossy().parse().ok())?
        })
}

/// How often each thread of process `pid` has waited and been woken.
#[cfg(target_os = "linux")]
fn wakes(pid: u32) -> std::collections::BTreeMap<std::ffi::OsString, u64> {
    let threads = std::fs::read_dir(format!("/proc/{pid}/task")).unwrap();
    threads
        .flatten()
        .filter_map(|thread| {
            let status = std::fs::read_to_string(thread.path().join("status")).ok()?;
            let line = status
                .lines()
                .find_map(|line| line.strip_prefix("voluntary_ctxt_switches:"))?;
            Some((thread.file_name(), line.trim().parse().ok()?))
        })
        .collect()
}

/// A shared tool's hub that served while an agent was bound ends once
/// its keyring binds no one and no session is open, however long its
/// `shared_idle`: an agent's stop leaves nothing of its tools running.
#[test]
fn a_shared_tool_ends_once_no_agent_is_bound() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-unbound");
    std::fs::create_dir_all(root.join(".lnk/safe/sandboxes")).unwrap();
    std::fs::write(
        root.join(".lnk/safe/sandboxes/settings.toml"),
        "schema = 1\nshared_idle = \"1h\"\ntool_idle = \"1s\"\n",
    )
    .unwrap();
    // An agent bound, as its start binds it.
    let keys = link_files::layout::Hidden::AgentCredentials.at(&root.join(".lnk"));
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("a1b2c3d4e5f6.json"), "{}").unwrap();
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "tool", "add", "fake", "--shared", "--add", "echo", "--", "sh", server,
        ],
    ));
    assert!(ok, "{text}");
    let client = r#"
u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
echo "LIST $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":7,"method":"tools/list"}' | tail -n 1)"
"#;
    let (ok, text) = ran(&mut lnk(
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
    assert!(ok, "{text}");
    assert!(text.contains("delete_all"), "{text}");
    let sockets =
        || {
            std::fs::read_dir(link_files::layout::Runtime::SharedTools.at(
                &link_files::layout::Root::Runtime.default_in(&link_test_kit::env::runtime(&root)),
            ))
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "sock"))
            .count()
        };
    // Bound: it serves on past its session's `tool_idle`.
    assert_eq!(sockets(), 1, "it never served");
    #[cfg(target_os = "linux")]
    let (hub, before) = {
        let hub = hub_of(&root).expect("the hub runs");
        (hub, wakes(hub))
    };
    assert!(
        link_test_kit::within("the hub ending while bound", Duration::from_secs(1), || {
            sockets() == 0
        })
        .is_err(),
        "it ended while an agent was bound"
    );
    // Waiting, it's woken by what it waits for, not by a clock.
    #[cfg(target_os = "linux")]
    {
        // Of the threads there both times: one that ended counts no more.
        let woke: u64 = wakes(hub)
            .iter()
            .filter_map(|(thread, now)| Some(now - before.get(thread)?))
            .sum();
        assert!(
            woke < 20,
            "it woke {woke} times in a second with nothing to do"
        );
    }
    // The agent stopped: its key gone, the hub ends.
    std::fs::remove_file(keys.join("a1b2c3d4e5f6.json")).unwrap();
    link_test_kit::eventually(
        "the hub ending once no agent is bound",
        Duration::from_secs(10),
        || sockets() == 0,
    );
}

/// A shared tool defined otherwise has a server of its own, and its old
/// one ends once no session is open, however long its `shared_idle`: an
/// agent started again with another grant never leaves its first browser
/// running beside its second.
#[test]
#[cfg(target_os = "linux")]
fn a_shared_tool_defined_otherwise_leaves_no_server_of_before() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tools-otherwise");
    std::fs::create_dir_all(root.join(".lnk/safe/sandboxes")).unwrap();
    std::fs::write(
        root.join(".lnk/safe/sandboxes/settings.toml"),
        "schema = 1\nshared_idle = \"1h\"\ntool_idle = \"1s\"\n",
    )
    .unwrap();
    // Another agent bound, whose tools keep running.
    let keys = link_files::layout::Hidden::AgentCredentials.at(&root.join(".lnk"));
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("a1b2c3d4e5f6.json"), "{}").unwrap();
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let define = |more: &[&str]| {
        let args = ["tool", "add", "fake", "--shared", "--add", "echo", "--"];
        let (ok, text) = ran(&mut lnk(
            &root,
            &[&args, &["sh", server][..], more].concat(),
        ));
        assert!(ok, "{text}");
    };
    let client = r#"curl -s --noproxy '*' -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' "$LNK_TOOL_FAKE""#;
    let args = [
        "run",
        "--commands.toolchains",
        "shell",
        "--internet.hosts",
        "*",
    ];
    let rest = ["--tools.names", "fake", "--", "sh", "-c", client];
    define(&[]);
    let (ok, text) = ran(&mut lnk(&root, &[&args[..], &rest[..]].concat()));
    assert!(ok && text.contains("protocolVersion"), "{text}");
    let hub = hub_of(&root).expect("the hub runs");
    // Defined again the same, it's the same server.
    define(&[]);
    assert!(
        link_test_kit::within("the same tool's hub ending", Duration::from_secs(8), || {
            hub_of(&root).is_none()
        })
        .is_err(),
        "it ended though nothing changed"
    );
    define(&["--more"]);
    link_test_kit::eventually("the old hub ending", Duration::from_secs(20), || {
        hub_of(&root) != Some(hub)
    });
}

/// A shared tool for a sandbox whose proxy runs with another HOME, as an
/// agent's runs with its harness's: wrapped with Link's settings, run
/// with the harness's home, where the harness planted a link to the
/// tool's definition and settings of its own. The hub is started with
/// Link's settings folder: it listens there, never in the harness's
/// home, and keeps Link's `shared_idle`, not the harness's.
#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn a_shared_tool_keeps_to_links_settings_whatever_its_proxys_home() {
    use std::io::Write;
    if !link_test_kit::gate::bubblewrap() || !link_test_kit::gate::program("curl", &["--version"]) {
        return;
    }
    let root = link_test_kit::TempDir::new("tools-apart");
    let (harness, net) = (root.join("harness"), root.join("net"));
    let real = root.join(".lnk/safe/sandboxes");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(
        real.join("settings.toml"),
        "schema = 1\nshared_idle = \"2s\"\ntool_idle = \"1s\"\n",
    )
    .unwrap();
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "tool", "add", "fake", "--shared", "--add", "echo", "--", "sh", server,
        ],
    ));
    assert!(ok, "{text}");
    // The harness's own: a link to the definition, and settings that
    // would keep the hub up.
    let planted = harness.join(".lnk/safe/sandboxes");
    std::fs::create_dir_all(planted.join("tools")).unwrap();
    std::fs::create_dir_all(&net).unwrap();
    std::os::unix::fs::symlink(
        real.join("tools/fake.json"),
        planted.join("tools/fake.json"),
    )
    .unwrap();
    std::fs::write(
        planted.join("settings.toml"),
        "schema = 1\nshared_idle = \"1h\"\n",
    )
    .unwrap();
    let client = r#"
u=$LNK_TOOL_FAKE
post() { curl -s --noproxy '*' -D - -H 'Content-Type: application/json' "$@" "$u"; }
id=$(post -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | tr -d '\r' | grep -i '^Mcp-Session-Id: ' | cut -d' ' -f2-)
echo "ECHO $(post -H "Mcp-Session-Id: $id" -d '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"echo","arguments":{}}}' | tail -n 1)"
"#;
    // Its tools' route, on the sandbox's bridge for Link's settings here.
    let bridge = link_sandbox_route::Bridge::at(
        &root.join("run"),
        &link_files::layout::Root::Hidden.default_in(&root),
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-sandbox")),
        "sandbox",
        None,
        &link_files::layout::Hidden::AgentCredentials.in_home(&root),
    );
    let tools = link_sandbox_client::routes::Tools {
        tools: vec!["fake".into()],
        ids: Default::default(),
        desktop: Vec::new(),
        asking: None,
        network: Default::default(),
    };
    let tools_route = link_sandbox_client::routes::tools(bridge, tools).unwrap();
    let request = serde_json::json!({
        "confinement": {
            "name": "apart",
            "write": [harness],
            "read": [],
            "commands": "any",
            "net": {"proxied": {
                "proxy": {"upstream": "direct", "dir": net, "routes": [tools_route]},
                "ports": [],
            }},
        },
        "argv": ["/bin/sh", "-c", client],
    });
    let mut wrap = lnk(&root, &["wrap"]).stdin(Stdio::piped()).spawn().unwrap();
    wrap.stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let wrapped = wrap.wait_with_output().unwrap();
    assert!(
        wrapped.status.success(),
        "{}",
        String::from_utf8_lossy(&wrapped.stderr)
    );
    let wrapped: serde_json::Value = serde_json::from_slice(&wrapped.stdout).unwrap();
    let argv: Vec<String> = serde_json::from_value(wrapped["argv"].clone()).unwrap();
    let env: std::collections::BTreeMap<String, String> =
        serde_json::from_value(wrapped["env"].clone()).unwrap();
    let (ok, text) = ran(Command::new(&argv[0])
        .args(&argv[1..])
        .envs(&env)
        .env("HOME", &harness)
        .env_remove("XDG_CONFIG_HOME")
        .current_dir(&harness)
        .stdin(Stdio::null()));
    assert!(ok, "{text}");
    let echo = text
        .lines()
        .find(|l| l.starts_with("ECHO"))
        .unwrap_or_default();
    assert!(echo.contains(&format!("home={}", root.display())), "{text}");
    // Where the bridge it was routed to keeps its hubs' sockets.
    let hubs = link_files::layout::Runtime::SharedTools.at(&root.join("run"));
    let sockets = || {
        std::fs::read_dir(&hubs)
            .unwrap_or_else(|err| panic!("{}: {err}", hubs.display()))
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "sock"))
            .count()
    };
    assert_eq!(sockets(), 1, "its hub listens in Link's runtime folder");
    let planted_run =
        link_files::layout::Root::Runtime.default_in(&link_test_kit::env::runtime(&harness));
    assert!(!planted_run.exists(), "never in the harness's home");
    // Link's shared_idle, not the harness's hour.
    link_test_kit::eventually(
        "the hub ending by Link's settings",
        Duration::from_secs(30),
        || sockets() == 0,
    );
}

/// A shared tool's server that doesn't end when its input closes is
/// ended with its hub, once idle: never left running.
#[test]
fn a_shared_server_ends_with_its_hub() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = link_test_kit::TempDir::short("stubborn");
    std::fs::create_dir_all(root.join(".lnk/safe/sandboxes")).unwrap();
    std::fs::write(
        root.join(".lnk/safe/sandboxes/settings.toml"),
        "schema = 1\nshared_idle = \"2s\"\ntool_idle = \"1s\"\n",
    )
    .unwrap();
    let server = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mcp-stubborn.sh"
    );
    let (ok, text) = ran(&mut lnk(
        &root,
        &["tool", "add", "stubborn", "--shared", "--", "sh", server],
    ));
    assert!(ok, "{text}");
    let client = r#"
u=$LNK_TOOL_STUBBORN
curl -s --noproxy '*' -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' "$u" >/dev/null
echo DONE
"#;
    let (ok, text) = ran(&mut lnk(
        &root,
        &[
            "run",
            "--commands.toolchains",
            "shell",
            "--internet.hosts",
            "*",
            "--tools.names",
            "stubborn",
            "--",
            "sh",
            "-c",
            client,
        ],
    ));
    assert!(ok && text.contains("DONE"), "{text}");
    let pid: i32 = std::fs::read_to_string(root.join("stubborn.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // SAFETY: signal 0 only asks whether the process is there.
    let alive = || unsafe { libc::kill(pid, 0) } == 0;
    let soon = Duration::from_secs(30);
    link_test_kit::wait::eventually("the server ends with its hub", soon, || !alive());
}
