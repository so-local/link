//! What goes with a tool as it's taken away.

use super::*;

/// A tool taken away is taken from what was granted it too, asked of the
/// module that keeps grants: another added under its name later isn't
/// granted for the first. What couldn't be taken back is said with the
/// command that tries again, which asks though the tool is gone.
#[test]
fn removing_a_tool_takes_its_grants_with_it() {
    let root = TempDir::new("tool-grants");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    link_test_kit::write_program(
        &bin.join("lnk"),
        r#"#!/bin/sh
[ -e "$(dirname "$0")/unlisted" ] && exit 1
if [ -e "$(dirname "$0")/older" ]; then
  echo '[{"name": "keeper", "installed": true, "answers": ["sandbox.grants"]}]'
  exit
fi
echo '[{"name": "keeper", "installed": true, "answers": ["sandbox.grants", "sandbox.tool-removed"]}]'
"#,
    )
    .unwrap();
    link_test_kit::write_program(
        &bin.join("lnk-keeper"),
        r#"#!/bin/sh
here=$(dirname "$0")
echo "$* $(cat)" >> "$here/asked"
ls "$here/../.lnk/safe/sandboxes/tools" > "$here/there"
cat "$here/answer"
"#,
    )
    .unwrap();
    let answer = |took: &str| {
        let said = format!(r#"{{"protocol": 1, "answer": {took}}}"#);
        std::fs::write(bin.join("answer"), said).unwrap();
    };
    let run = |args: &[&str]| ran(lnk(&root, args).env("LNK_EXE", bin.join("lnk")));
    let asked_by = |args: &[&str]| {
        let asked = bin.join("asked");
        std::fs::write(&asked, "").unwrap();
        let (ok, text) = run(args);
        assert!(ok, "{text}");
        (!std::fs::read_to_string(&asked).unwrap().is_empty(), text)
    };
    // A grant that names it before it's here came with its agent, as an
    // import's does: it's this tool's. Added over itself, it keeps them.
    answer(r#"{"from": ["agent old"], "stays": []}"#);
    let add = ["tool", "add", "gh", "--", "sh"];
    for _ in 0..2 {
        let (asked, text) = asked_by(&add);
        assert!(!asked && !text.contains("agent old"), "{text}");
    }

    answer(r#"{"from": ["agent main"], "stays": ["The grants of agent side couldn't be read."]}"#);
    let (ok, text) = run(&["tool", "remove", "gh"]);
    let asked = std::fs::read_to_string(bin.join("asked")).unwrap_or_default();
    assert!(
        asked.contains("--link-answer sandbox.tool-removed") && asked.contains(r#""gh""#),
        "nothing took its grants: {asked}{text}"
    );
    assert!(!ok && text.contains("from agent main"), "{text}");
    // Cut short, it leaves a tool with no grant, never the reverse.
    let there = std::fs::read_to_string(bin.join("there")).unwrap();
    assert!(there.contains("gh.json"), "the tool went first: {there}");
    assert!(
        text.contains("agent side") && text.contains("lnk sandbox tool remove gh"),
        "{text}"
    );
    assert!(!root.join(".lnk/safe/sandboxes/tools/gh.json").exists());

    // Another added since isn't what the grant left was for: it's taken
    // back first, but never for a tool Link defines itself.
    answer(r#"{"from": ["agent side"], "stays": []}"#);
    let own = ["tool", "add", "gh", "--keep-grants", "--", "sh"];
    let (asked, text) = asked_by(&own);
    assert!(!asked && !text.contains("agent side"), "{text}");
    let file = root.join(".lnk/safe/sandboxes/tools/gh.json");
    std::fs::remove_file(&file).unwrap();
    let (asked, text) = asked_by(&add);
    assert!(asked && text.contains("agent side"), "{text}");
    // Once: taken back, none is left to take.
    std::fs::remove_file(&file).unwrap();
    assert!(!asked_by(&add).0);
    // Over a definition that can't be read, it's another tool too.
    std::fs::write(&file, "{").unwrap();
    assert!(!asked_by(&own).0);
    std::fs::write(&file, "{").unwrap();
    let (asked, text) = asked_by(&add);
    assert!(asked && text.contains("agent side"), "{text}");

    let (ok, text) = run(&["tool", "remove", "gh"]);
    assert!(ok && text.contains("from agent side"), "{text}");

    // Unasked is never taken for ungranted: one too old to be asked is said.
    std::fs::write(bin.join("older"), "").unwrap();
    let (ok, text) = run(&["tool", "remove", "gh"]);
    assert!(
        !ok && text.contains("keeper module here is too old"),
        "{text}"
    );
    assert!(text.contains("lnk upgrade"), "{text}");
    std::fs::write(bin.join("unlisted"), "").unwrap();
    let (ok, text) = run(&["tool", "remove", "gh"]);
    assert!(!ok && text.contains("may still be granted"), "{text}");
}

/// A sandbox reaches the tool it was started with: once that's removed,
/// another added under its name is refused, and one added over it isn't.
#[test]
fn a_running_sandbox_never_reaches_another_tool_by_the_name() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    let root = TempDir::new("tool-again");
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
    let add = || {
        let add = ["tool", "add", "fake", "--add", "echo", "--", "sh", server];
        let (ok, text) = ran(&mut lnk(&root, &add));
        assert!(ok, "{text}");
    };
    add();
    let client = r#"
u=$LNK_TOOL_FAKE
while read -r _; do
  echo "GOT $(curl -s --noproxy '*' -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' "$u")"
done
"#;
    let run = [
        "run",
        "--commands.toolchains",
        "shell",
        "--tools.names",
        "fake",
        "--",
        "sh",
        "-c",
        client,
    ];
    let mut running =
        link_test_kit::ChildGroup::spawn_session(lnk(&root, &run).stdin(Stdio::piped())).unwrap();
    let mut said = std::io::BufReader::new(running.take_stdout().unwrap());
    let mut typed = running.take_stdin().unwrap();
    let mut asks = || {
        typed.write_all(b"again\n").unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut said, &mut line).unwrap();
        line.trim().to_string()
    };
    assert_eq!(asks(), "GOT 200");
    add();
    assert_eq!(asks(), "GOT 200", "added over itself");
    let (_, text) = ran(&mut lnk(&root, &["tool", "remove", "fake"]));
    assert_eq!(asks(), "GOT 403", "{text}");
    add();
    assert_eq!(asks(), "GOT 403", "another tool by the name");
    running.stop();
}

/// A tool's server is started with its keys, so it ends as the tool is
/// removed, though the sandbox that started it runs on: a shared one too.
#[test]
fn a_removed_tools_server_ends_while_its_sandbox_runs() {
    if !link_test_kit::gate::sandbox_with_landlock()
        || !link_test_kit::gate::program("curl", &["--version"])
    {
        return;
    }
    for shared in [false, true] {
        let root = TempDir::new(&format!("tool-ends-{shared}"));
        let server = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mcp-server.sh");
        let note = root.join("pid");
        let script = format!("echo $$ > {}; exec sh {server}", note.display());
        let mut add = vec!["tool", "add", "fake", "--add", "echo"];
        if shared {
            add.push("--shared");
        }
        add.extend(["--", "sh", "-c", &script]);
        let (ok, text) = ran(&mut lnk(&root, &add));
        assert!(ok, "{text}");
        let client = r#"
curl -s --noproxy '*' -o /dev/null -w 'GOT %{http_code}\n' -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' "$LNK_TOOL_FAKE"
read -r _
"#;
        let run = [
            "run",
            "--commands.toolchains",
            "shell",
            "--tools.names",
            "fake",
            "--",
            "sh",
            "-c",
            client,
        ];
        let mut running =
            link_test_kit::ChildGroup::spawn_session(lnk(&root, &run).stdin(Stdio::piped()))
                .unwrap();
        let mut said = std::io::BufReader::new(running.take_stdout().unwrap());
        let mut line = String::new();
        std::io::BufRead::read_line(&mut said, &mut line).unwrap();
        assert_eq!(line.trim(), "GOT 200");
        let pid = std::fs::read_to_string(&note).unwrap();
        let runs = Path::new("/proc").join(pid.trim());
        assert!(runs.exists());
        let (_, text) = ran(&mut lnk(&root, &["tool", "remove", "fake"]));
        link_test_kit::eventually(
            &format!("its server ending (shared: {shared}): {text}"),
            Duration::from_secs(10),
            || !runs.exists(),
        );
        running.stop();
    }
}
