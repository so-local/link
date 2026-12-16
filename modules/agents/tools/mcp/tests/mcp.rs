//! The real stdio server runs any command line through its one function.

link_test_kit::program!(system);

use link_test_kit::{TempDir, env, link_program, process::ChildGroup, wait, write_program};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::Path,
    process::Stdio,
    time::Duration,
};

fn fixture() -> TempDir {
    let dir = TempDir::new("link-mcp-protocol");
    link_program(
        Path::new(env!("CARGO_BIN_EXE_lnk-mcp")),
        &dir.join("lnk-mcp"),
    )
    .unwrap();
    write_program(
        &dir.join("lnk"),
        r#"#!/bin/sh
case "$1" in
agent)
  case "$2" in
    list) echo 'main' ;;
    create) echo "created $3" ;;
    *) echo "no command agent $2" >&2; exit 2 ;;
  esac ;;
secret) printf 'kept %s=' "$3"; cat ;;
slow) /bin/sleep 600 & touch "$HOME/started"; wait ;;
*) exit 9 ;;
esac
"#,
    )
    .unwrap();
    dir
}

fn command(dir: &Path) -> std::process::Command {
    let mut command = env::command(dir.join("lnk-mcp"), dir);
    command
        .env("LNK_EXE", dir.join("lnk"))
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()));
    command
}

fn call(id: u64, arguments: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"lnk","arguments":arguments}})
}

#[test]
fn any_command_runs_through_the_one_function_with_its_output_and_status() {
    let dir = fixture();
    let mut command = command(&dir);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    let mut input = child.take_stdin().unwrap();
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
        call(2, json!({"command":"agent list"})),
        call(3, json!({"command":"lnk agent create 'my helper'"})),
        call(4, json!({"command":"secret set weather","stdin":"k-123"})),
        call(5, json!({"command":"agent fly"})),
    ];
    for message in messages {
        writeln!(input, "{message}").unwrap();
    }
    drop(input);
    assert!(
        wait::eventually(
            "MCP server exits after stdin closes",
            Duration::from_secs(10),
            || child.try_status().unwrap()
        )
        .success()
    );
    let mut text = String::new();
    child
        .take_stdout()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let mut replies: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    replies.sort_by_key(|reply| reply["id"].as_u64());
    assert_eq!(replies.len(), 5);
    let tools = replies[0]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    let text = |reply: &Value| {
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(text(&replies[1]), "main\n");
    assert_eq!(replies[1]["result"]["isError"], false);
    assert_eq!(text(&replies[2]), "created my helper\n");
    assert_eq!(text(&replies[3]), "kept weather=k-123");
    assert_eq!(replies[4]["result"]["isError"], true);
    assert_eq!(text(&replies[4]), "no command agent fly\n(exit status 2)");
}

#[test]
fn cancellation_stops_the_command_and_discovery_stays_responsive() {
    if !cfg!(target_os = "linux") {
        link_test_kit::gate::lacks(
            "Linux process inspection",
            "this cleanup proof requires /proc",
            None,
        );
        return;
    }
    let dir = fixture();
    let mut command = command(&dir);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    let mut input = child.take_stdin().unwrap();
    writeln!(input, "{}", call(1, json!({"command":"slow"}))).unwrap();
    wait::appears(
        "the command starts before cancellation",
        &dir.join("started"),
        Duration::from_secs(10),
    );
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}})
    )
    .unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})
    )
    .unwrap();
    drop(input);
    assert!(
        wait::eventually(
            "cancelled server drains and exits",
            Duration::from_secs(10),
            || child.try_status().unwrap()
        )
        .success()
    );
    let mut output = String::new();
    child
        .take_stdout()
        .unwrap()
        .read_to_string(&mut output)
        .unwrap();
    assert!(
        output
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .any(|reply| reply["id"] == 2 && reply["result"]["tools"].is_array())
    );
    // Only Linux shows each process's folder to look under.
    #[cfg(target_os = "linux")]
    wait::eventually(
        "cancelled command leaves no live descendants",
        Duration::from_secs(10),
        || link_test_kit::process::left_under(&dir).is_empty(),
    );
}
