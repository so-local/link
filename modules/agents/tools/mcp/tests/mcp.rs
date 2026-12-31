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
    // Two commands of a component's, one passing words along.
    let registry = json!({"example": {"protocol": 1,
        "component": {"id": "example", "cargo_name": "link-example", "program": "lnk-example",
            "kind": "harness", "version": "1.0.0", "license": "MIT", "description": "An example"},
        "commands": {"agent create": {"help": "Create an agent."},
            "box ssh": {"help": "Run a command on a box."}},
        "documentation": {"topic": "example", "root": "docs"}}});
    write_program(
        &dir.join("lnk"),
        r#"#!/bin/sh
case "$*" in
--link-registry) echo 'REGISTRY'; exit ;;
*--help) echo 'some help'; exit ;;
esac
case "$1" in
agent)
  case "$2" in
    list) echo 'main' ;;
    create) echo "created $3" ;;
    *) echo "no command agent $2" >&2; exit 2 ;;
  esac ;;
secret) printf 'kept %s=' "$3"; cat ;;
deaf) echo 'heard nothing' ;;
loud) head -c 2097152 /dev/zero | tr '\0' x; touch "$HOME/done" ;;
man) echo 'the manual' ;;
who) printf '%s' "$LNK_SANDBOX_CALLER_ID" ;;
asks) trap 'touch "$HOME/told"; exit 130' INT
  /bin/sleep 600 & touch "$HOME/started"; wait ;;
stays) trap '' INT
  touch "$HOME/started"; while :; do /bin/sleep 600; done ;;
slow) /bin/sleep 600 & touch "$HOME/started"; wait ;;
*) exit 9 ;;
esac
"#
        .replace("REGISTRY", &registry.to_string()),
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
    let printed = |reply: &Value| {
        let text = text(reply);
        let fenced = link_untrusted::fenced(&text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(fenced.kind, "output", "{text}");
        fenced.text.to_string()
    };
    assert_eq!(printed(&replies[1]), "main");
    assert_eq!(replies[1]["result"]["isError"], false);
    assert_eq!(printed(&replies[2]), "created my helper");
    assert_eq!(printed(&replies[3]), "kept weather=k-123");
    assert_eq!(replies[4]["result"]["isError"], true);
    assert_eq!(printed(&replies[4]), "no command agent fly");
    assert!(text(&replies[4]).ends_with(">\n(exit status 2)"));
}

/// A command's help is Link's own words. What `--help` gets of a program
/// the command passes it to is that program's.
#[test]
fn only_a_commands_own_help_comes_unmarked() {
    let dir = fixture();
    let replies = session(
        &dir,
        &[
            call(1, json!({"command": "agent create --help"})).to_string(),
            call(2, json!({"command": "box ssh spare ls --help"})).to_string(),
        ],
    );
    let text = |id: u64| {
        let reply = replies.iter().find(|reply| reply["id"] == id).unwrap();
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(text(1), "some help");
    let said = text(2);
    let fenced = link_untrusted::fenced(&said);
    assert_eq!(fenced.map(|f| f.text), Some("some help"), "{said}");
}

/// Serves `lines` in a session of their own: each reply, by its ID.
fn session(dir: &Path, lines: &[String]) -> Vec<Value> {
    let mut command = command(dir);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    let (mut input, mut output) = (child.take_stdin().unwrap(), child.take_stdout().unwrap());
    let read = std::thread::spawn(move || {
        let mut text = String::new();
        output.read_to_string(&mut text).unwrap();
        text
    });
    for line in lines {
        // A session that ended takes no more: its replies say so.
        if writeln!(input, "{line}").is_err() {
            break;
        }
    }
    drop(input);
    let mut replies: Vec<Value> = read
        .join()
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    replies.sort_by_key(|reply| reply["id"].as_u64());
    replies
}

/// A command that did its work is answered as it ended: one that never
/// read its input, and one that printed more than is kept.
#[test]
fn a_command_that_did_its_work_is_never_said_to_fail() {
    let dir = fixture();
    let unread = "x".repeat(900_000);
    let replies = session(
        &dir,
        &[
            call(1, json!({"command": "deaf", "stdin": unread})).to_string(),
            call(2, json!({"command": "loud"})).to_string(),
        ],
    );
    let text = |n: usize| replies[n]["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(replies[0]["result"]["isError"], false, "{}", text(0));
    assert!(text(0).contains("heard nothing"), "{}", text(0));
    let end = &text(1)[text(1).len().saturating_sub(200)..];
    assert_eq!(replies[1]["result"]["isError"], false, "{end}");
    assert!(end.contains("first 1048576 of 2097152 bytes"), "{end}");
    assert!(dir.join("done").exists());
}

/// A message past its limit is refused by its ID, and the session goes on.
#[test]
fn a_message_too_long_is_refused_alone() {
    let dir = fixture();
    let long = "x".repeat(2_000_000);
    let replies = session(
        &dir,
        &[
            call(1, json!({"command": "secret set a", "stdin": long})).to_string(),
            call(2, json!({"command": "agent list"})).to_string(),
        ],
    );
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(replies[0]["error"]["code"], -32600, "{}", replies[0]);
    assert_eq!(replies[1]["result"]["isError"], false, "{}", replies[1]);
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

/// A cancelled call's command is told as Ctrl-C tells it, so it can stop what
/// it began elsewhere, such as another agent's turn, before it ends.
#[test]
fn a_cancelled_command_can_stop_what_it_began() {
    let dir = fixture();
    let mut command = command(&dir);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    let mut input = child.take_stdin().unwrap();
    writeln!(input, "{}", call(1, json!({"command":"asks"}))).unwrap();
    let limit = Duration::from_secs(10);
    wait::appears("the command starts", &dir.join("started"), limit);
    let cancel =
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}});
    writeln!(input, "{cancel}").unwrap();
    drop(input);
    let ended = wait::eventually("the server exits", limit, || child.try_status().unwrap());
    assert!(ended.success());
    assert!(dir.join("told").exists(), "it was killed with no word");
    let mut output = String::new();
    let mut printed = child.take_stdout().unwrap();
    printed.read_to_string(&mut output).unwrap();
    assert_eq!(output, "", "a cancelled call has no answer");
}

/// A command at work as its client goes is told to stop, and the server
/// ends with it: once it's asked to, and once nobody reads it any more.
#[test]
fn a_client_that_goes_stops_what_its_commands_began() {
    for how in ["asked to end", "unread"] {
        let dir = fixture();
        let mut command = command(&dir);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = ChildGroup::spawn(&mut command).unwrap();
        let mut input = child.take_stdin().unwrap();
        writeln!(input, "{}", call(1, json!({"command":"asks"}))).unwrap();
        let limit = Duration::from_secs(10);
        wait::appears("the command starts", &dir.join("started"), limit);
        match how {
            "unread" => drop(child.take_stdout()),
            _ => child.terminate(),
        }
        // Its input is still open: a client that goes may leave it so.
        let ended = wait::eventually("the server exits", limit, || child.try_status().unwrap());
        assert!(ended.success(), "{how}: {ended}");
        assert!(dir.join("told").exists(), "{how}: killed with no word");
    }
}

/// A client that closes only what the server logs still reads its replies.
#[test]
fn a_client_that_reads_no_log_is_still_answered() {
    let dir = fixture();
    let mut command = command(&dir);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    drop(child.take_stderr());
    let mut input = child.take_stdin().unwrap();
    writeln!(input, "{}", call(1, json!({"command":"asks"}))).unwrap();
    let limit = Duration::from_secs(10);
    wait::appears("the command starts", &dir.join("started"), limit);
    assert!(child.try_status().unwrap().is_none(), "the server left");
}

/// A command that doesn't end when its client goes is ended with the server.
#[test]
fn a_client_that_goes_waits_for_no_command_that_stays() {
    let dir = fixture();
    let mut command = command(&dir);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    let mut input = child.take_stdin().unwrap();
    writeln!(input, "{}", call(1, json!({"command":"stays"}))).unwrap();
    let limit = Duration::from_secs(10);
    wait::appears("the command starts", &dir.join("started"), limit);
    drop(child.take_stdout());
    let ended = wait::eventually("the server exits", limit, || child.try_status().unwrap());
    assert!(ended.success(), "{ended}");
    #[cfg(target_os = "linux")]
    wait::eventually("the command is ended", limit, || {
        link_test_kit::process::left_under(&dir).is_empty()
    });
}

/// The command an agent typed says an agent's tool runs it, so it can give
/// none of the owner's yeses. Lost here, every such check would pass.
#[test]
fn the_command_an_agent_types_says_who_runs_it() {
    let dir = fixture();
    let mut command = command(&dir);
    command
        .env("LNK_SANDBOX_CALLER_ID", "a1b2c3d4e5f6")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGroup::spawn(&mut command).unwrap();
    let mut input = child.take_stdin().unwrap();
    writeln!(input, "{}", call(1, json!({"command":"who"}))).unwrap();
    drop(input);
    wait::eventually("MCP server exits", Duration::from_secs(10), || {
        child.try_status().unwrap()
    });
    let mut text = String::new();
    child
        .take_stdout()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.contains("a1b2c3d4e5f6"), "{text}");
}
