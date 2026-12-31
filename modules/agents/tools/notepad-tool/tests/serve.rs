//! `serve`, as a harness reaches it over MCP: `remember` writes the
//! agent's notes and nothing else, as large as `--most` says, and with
//! `--from-others` only in the owner's own conversations.

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;

use serde_json::{Value, json};

/// A `serve` session over `root`'s `memory/notes.md`, with `flags`: its
/// input, its output read a line a message, and the server, owned.
struct Session {
    input: std::process::ChildStdin,
    output: BufReader<std::process::ChildStdout>,
    server: link_test_kit::process::ChildGroup,
    id: u64,
}

impl Session {
    fn start(root: &std::path::Path, flags: &[&str]) -> Session {
        let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-notepad-tool"), root);
        command
            .arg("serve")
            .arg(root)
            .args(["--notes", "memory/notes.md"])
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut server = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
        let input = server.take_stdin().unwrap();
        let output = BufReader::new(server.take_stdout().unwrap());
        Session {
            input,
            output,
            server,
            id: 0,
        }
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let message = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        self.line(&message.to_string())
    }

    fn line(&mut self, message: &str) -> Value {
        writeln!(self.input, "{message}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn remember(&mut self, arguments: Value, meta: Option<Value>) -> Value {
        let mut params = json!({"name": "remember", "arguments": arguments});
        if let Some(meta) = meta {
            params["_meta"] = meta;
        }
        self.ask("tools/call", params)["result"].clone()
    }

    fn end(self) {
        let Session { input, server, .. } = self;
        drop(input);
        let status = link_test_kit::wait::eventually(
            "notepad server exits after input closes",
            std::time::Duration::from_secs(5),
            || server.try_status().unwrap(),
        );
        assert!(status.success());
    }
}

#[test]
fn remember_writes_the_notes_over_mcp() {
    let root = link_test_kit::TempDir::new("notepad");
    std::fs::create_dir_all(root.join("memory")).unwrap();
    let notes = root.join("memory/notes.md");
    let mut session = Session::start(&root, &["--most", "60"]);

    let init = session.ask("initialize", json!({"protocolVersion": "2025-06-18"}));
    assert!(init["result"]["instructions"].is_null(), "{init}");
    let tools = session.ask("tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap().clone();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["remember"]);
    let about = tools[0]["description"].as_str().unwrap();
    assert!(
        !about.contains("notes.md") && about.contains("60 bytes"),
        "{about}"
    );

    let added = session.remember(json!({"note": "Maya is my sister."}), None);
    assert_eq!(
        added["structuredContent"],
        json!({"done": "added", "path": "memory/notes.md", "bytes": 21, "most": 60})
    );
    // Past its most: refused, the model told how to make room.
    let full = session.remember(json!({"note": "x".repeat(50)}), None);
    assert_eq!(full["isError"], true);
    assert!(
        full["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("change or forget some first"),
        "{full}"
    );
    let changed = session.remember(
        json!({"note": "Maya is my older sister.", "replaces": "Maya"}),
        None,
    );
    assert_eq!(changed["structuredContent"]["done"], "changed");
    assert_eq!(
        std::fs::read_to_string(&notes).unwrap(),
        "- Maya is my older sister.\n"
    );
    // A call it doesn't have, or an argument of the wrong kind: refused.
    let search = session.ask("tools/call", json!({"name": "search", "arguments": {}}));
    assert!(
        search["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no tool"),
        "{search}"
    );
    let bad = session.remember(json!({"note": 4}), None);
    assert_eq!(bad["isError"], true);
    session.end();
}

/// With `--from-others`, `remember` writes only in a conversation of the
/// owner's that the call names: never a teammate's, a team's, a
/// subagent's or a stranger's, nor one the call doesn't name, and it says
/// why. Without it, every conversation is the owner's.
#[test]
fn remember_is_the_owners_alone_where_others_send_messages() {
    for from in [true, false] {
        let root = link_test_kit::TempDir::new("notepad-from");
        std::fs::create_dir_all(root.join("memory")).unwrap();
        let notes = root.join("memory/notes.md");
        let flags: &[&str] = match from {
            true => &["--from-others"],
            false => &[],
        };
        let mut session = Session::start(&root, flags);
        let thread = |t: &str| {
            Some(
                json!({"link.local/thread": t, "link.local/standing": "owner", "link.local/hops": 1}),
            )
        };
        let others = [
            (
                "a schedule a teammate set off",
                Some(json!({
                    "link.local/thread": "schedule-lex0xiz8n4uz-1796339940",
                    "link.local/standing": "member",
                })),
            ),
            (
                "one naming no standing",
                Some(json!({"link.local/thread": "telegram:123456789"})),
            ),
            ("a teammate's", thread("agent-g7h8j9k0m1n2")),
            ("a team's", thread("team-t4m9q2x7k1ab")),
            ("a subagent's", thread("task-a1b2c3d4e5f6")),
            ("a stranger's", thread("webhook:deploys")),
            ("one not named", None),
        ];
        for (whose, meta) in others {
            let said = session.remember(json!({"note": format!("Noted in {whose}.")}), meta);
            match from {
                true => {
                    assert_eq!(said["isError"], true, "{whose}: {said}");
                    let text = said["content"][0]["text"].as_str().unwrap();
                    assert!(text.contains("remembering is the owner's alone"), "{text}");
                }
                false => assert_ne!(said["isError"], true, "{whose}: {said}"),
            }
        }
        for owners in ["telegram:123456789", "chat:mainmainmain"] {
            let said = session.remember(
                json!({"note": format!("Noted in {owners}.")}),
                thread(owners),
            );
            assert_ne!(said["isError"], true, "{owners}: {said}");
        }
        let written = std::fs::read_to_string(&notes).unwrap();
        assert!(
            written.contains("Noted in telegram:123456789."),
            "{written}"
        );
        assert_eq!(
            written.contains("Noted in a teammate's."),
            !from,
            "{written}"
        );
        session.end();
    }
}

/// What it says to a model keeps to `tool-texts.toml`.
#[test]
fn it_says_only_how_its_call_is_used() {
    let dir = link_test_kit::TempDir::new("notepad-said");
    let mut session = Session::start(&dir, &[]);
    link_test_kit::tool_texts::check("notepad-tool", |line| Some(session.line(line)));
    session.end();
}
