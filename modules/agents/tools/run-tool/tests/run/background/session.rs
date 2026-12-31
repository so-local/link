//! A background command and the session it's started in, ended as the
//! sandbox's own bridge ends one.

use std::io::{BufRead, Write};

use link_sandbox_client::namespace::{Action, Namespace, Target};

use super::*;

/// The sandbox's bridge ends the server of a session no call uses, with
/// all it started that's still its own. A background command isn't: it
/// runs to its end and is told, and the agent's stop ends it by its record.
#[test]
fn it_outlives_the_session_the_bridge_ends_never_the_agents_stop() {
    let program = lnk_sandbox();
    link_test_kit::programs::require(&program, link_test_kit::programs::BUILD);
    let dir = place("session");
    let way_in = WayIn::open(&dir);
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let sandboxes = link_files::layout::Hidden::Sandboxes.at(&home.join(".lnk"));
    let marker = format!("--state {}", dir.join("state").display());
    let server =
        |line: &str| line.starts_with(&format!("{PROGRAM} serve")) && line.contains(&marker);

    // `run`, defined as the agent's is, its session ended once it's idle.
    let under = |folder: &str| dir.join(folder).display().to_string();
    let serve = format!(
        "serve --as {AGENT} --background 2 --background-keep 1h --background-output 1024 \
         --background-per-day 9 --background-timeout 60s --hops 8 --output-bytes 1024 \
         --program sh --timeout 20s --files {} --keyring {} --state {} --way-in {} \
         --programs-path {PATH} -- /usr/bin/env",
        under("files"),
        under("keys"),
        under("state"),
        way_in.path.display(),
    );
    let added = link_test_kit::env::command(&program, &home)
        .args(["tool", "add", "run", "--ask", "none", "--", PROGRAM])
        .args(serve.split_whitespace())
        .output()
        .unwrap();
    assert!(added.status.success(), "{added:?}");
    std::fs::write(
        sandboxes.join("settings.toml"),
        "schema = 1\ntool_idle = \"1s\"\n",
    )
    .unwrap();
    let action = |server: &str, tool: &str| Action {
        select: false,
        targets: [(
            "command".into(),
            Target {
                server: server.into(),
                tool: tool.into(),
            },
        )]
        .into(),
        broadcast: false,
        unlisted: true,
    };
    let namespace = Namespace {
        asking: None,
        name: "task".into(),
        dir: sandboxes,
        timeout_ms: 20_000,
        actions: [
            ("run".into(), action("run", "command")),
            ("other".into(), action("none", "none")),
        ]
        .into(),
    };
    let file = dir.join("task.json");
    std::fs::write(&file, link_files::saved::print_json(&namespace).unwrap()).unwrap();
    let mut bridge = link_test_kit::ChildGroup::spawn(
        link_test_kit::env::command(&program, &home)
            .args(["mcp-namespace", "--by", "owner"])
            .arg(&file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped()),
    )
    .unwrap();
    let mut asked = bridge.take_stdin().unwrap();
    let mut answers = std::io::BufReader::new(bridge.take_stdout().unwrap()).lines();
    let mut call = |name: &str, arguments: Value| -> Value {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": name, "arguments": arguments, "_meta": {"link.local/thread": "telegram:42"}}});
        writeln!(asked, "{message}").unwrap();
        serde_json::from_str(&answers.next().unwrap().unwrap()).unwrap()
    };

    // One ends when it's let, once its session is gone; one never does.
    let let_go = dir.join("let-go");
    let waits = format!(
        "while [ ! -e {} ]; do sleep 0.1; done; echo done",
        let_go.display()
    );
    let id = call("run", background_of(&waits));
    let id = id["result"]["structuredContent"]["id"].as_str();
    let id = id.expect("the command started").to_string();
    let forever = format!("sleep 3108.{}", std::process::id());
    let stays = call("run", background_of(&forever));
    assert_ne!(stays["result"]["isError"], true, "{stays}");
    assert_eq!(running_as(server).len(), 1);
    link_test_kit::eventually("both to run", Duration::from_secs(20), || {
        running_with(&forever).len() == 1
            && background::load(&dir.join("state"), &id).unwrap().state
                == background::State::Running
    });
    link_test_kit::eventually("its session to end", Duration::from_secs(20), || {
        // A call of another provider ends the sessions no call uses.
        call("other", json!({}));
        running_as(server).is_empty()
    });
    std::fs::write(&let_go, "").unwrap();
    let told = way_in.wait_for(1);
    assert_eq!(told[0].from, format!("run:{id}"));
    assert!(told[0].text.contains("done\n"), "{}", told[0].text);

    assert_eq!(running_with(&forever).len(), 1);
    let stopped = link_test_kit::env::command(PROGRAM, &home)
        .args(
            link_run_tool_contract::cli::RunToolStopArgs {
                state: dir.join("state"),
            }
            .argv(),
        )
        .output()
        .unwrap();
    assert!(stopped.status.success(), "{stopped:?}");
    assert!(running_with(&forever).is_empty());
}
