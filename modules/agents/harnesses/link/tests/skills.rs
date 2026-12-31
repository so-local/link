//! Link Harness using a skill, for real, on Linux: a skill in the files
//! folder's `skills/`, as `lnk agent skill add` copies one, listed in
//! the prompt, and read through Link Memory (`lnk-memory-tool serve
//! <files>`) by Link Harness in a proxied sandbox, reaching it at
//! `$LNK_MEMORY` as `lnk agent start` gives it.
//!
//! The model is the stand-in on this machine, which knows no skill: it
//! picks one from the prompt's list by the words of what it's asked,
//! reads its `SKILL.md` and answers with what it read. So an answer
//! holding the step found the skill in the prompt and read it through
//! memory.
//!
//! It runs `lnk-sandbox` and `lnk-memory-tool`, built in `link-core` and
//! `link-tools` beside this folder (`tests/common`).

use crate::common;

use std::path::Path;
use std::process::Stdio;

use serde_json::json;

mod evidence;

/// The model: it reads the skill the prompt lists whose description
/// shares a word with the question, then answers with what it read. It
/// keeps every request.
fn fake_model() -> common::Model {
    common::model(common::scripted(
        "[skills]\ntool = \"memory__read\"\nsay = \"From {result}\"\n",
    ))
}

/// In the sandbox: Link Harness as `lnk agent start` runs it, and each
/// message after the first three arguments sent to it in turn, each
/// answer printed after ANSWER.
const INSIDE: &str = r#"
export HOME="$1" LNK_FILES="$2" LNK_AGENT=main LNK_PORT=18800 LNK_MEMORY="$LNK_TOOL_MEMORY"
PROGRAM=$3
"$PROGRAM" serve 2>"$HOME/harness.log" &
shift 3
for _ in $(seq 50); do curl -s --noproxy '*' http://127.0.0.1:18800/health >/dev/null && break; sleep 0.1; done
for message in "$@"; do
  printf 'ANSWER %s\n' "$(printf 'test-key\n%s' "$message" | "$PROGRAM" ask telegram:42)"
done
kill %1
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_skill_is_listed_and_read_when_asked() {
    let (sandbox, memory) = (common::sandbox(), common::memory());
    if !common::sandboxed(&[&sandbox, &memory]) {
        return;
    }
    let root = link_test_kit::TempDir::new("skills");
    let (home, harness_home, files) = (root.join("home"), root.join("harness"), root.join("files"));
    for dir in [&home, &harness_home, &files] {
        std::fs::create_dir_all(dir).unwrap();
    }
    // Two skills, and a folder that isn't one: no SKILL.md.
    for (name, about, step) in [
        (
            "sourdough",
            "Bake sourdough bread from a starter. Use for baking questions.",
            "1. Feed the starter at 8 pm, 1:5:5.",
        ),
        (
            "tides",
            "Read a tide table for sailing.",
            "1. Find the harbour's datum.",
        ),
    ] {
        let folder = files.join("skills").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {about}\n---\n\n# Steps\n\n{step}\n"),
        )
        .unwrap();
    }
    std::fs::create_dir_all(files.join("skills/drafts")).unwrap();

    let model = fake_model();
    let port = model.port();
    std::fs::write(
        harness_home.join("config.json"),
        json!({"schema": 1, "endpoint_key": "test-key", "model": {"provider": "local", "name": "fake",
            "base_url": format!("http://127.0.0.1:{port}")}})
        .to_string(),
    )
    .unwrap();

    let lnk = |args: Vec<String>| {
        // The kit's environment: its own runtime folder, so no bridge a
        // test before it left serves it.
        let mut command = link_test_kit::env::command(&sandbox, &home);
        command.args(args).current_dir(&root).stdin(Stdio::null());
        command
    };
    let path = |p: &Path| p.display().to_string();
    let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    let mut add = args(&["tool", "add", "memory"]);
    add.extend(args(&[
        "--add", "search", "--add", "read", "--add", "list", "--",
    ]));
    add.extend([path(&memory), "serve".into(), path(&files)]);
    let output = lnk(add).output().unwrap();
    assert!(output.status.success(), "{output:?}");

    let program = path(Path::new(env!("CARGO_BIN_EXE_lnk-harness")));
    let bin = path(Path::new(&program).parent().unwrap());
    let mut run = args(&[
        "run",
        "--commands.toolchains",
        "shell",
        "--internet.hosts",
        "*",
        "--tools.names",
        "memory",
    ]);
    run.extend(["--localhost.models".into(), port.to_string()]);
    run.extend(["--files.read".into(), bin]);
    // The harness itself runs inside, named.
    run.extend(["--commands.allow".into(), program.clone()]);
    run.extend(["--files.write".into(), path(&files)]);
    run.extend(["--files.write".into(), path(&harness_home)]);
    run.extend(args(&["--", "sh", "-c", INSIDE, "sh"]));
    run.extend([path(&harness_home), path(&files), program]);
    run.extend(args(&["How do I start baking sourdough?"]));
    let mut command = lnk(run);
    let output = tokio::task::spawn_blocking(move || command.output().unwrap())
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let log = std::fs::read_to_string(harness_home.join("harness.log")).unwrap_or_default();
    // Its answer, whole: every line after ANSWER, what memory read.
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let said = stdout
        .split_once("ANSWER ")
        .map(|(_, answer)| answer.trim_end())
        .unwrap_or_else(|| panic!("{text}\n{log}"));
    assert!(said.starts_with("From "), "{said}\n{log}");
    for read in [
        "skills/sourdough/SKILL.md",
        "1. Feed the starter at 8 pm, 1:5:5.",
    ] {
        assert!(said.contains(read), "{said}\n{log}");
    }
    // Read through memory, the skill the question's words picked.
    let asked = model.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    let read = (asked[1]["messages"].as_array().unwrap().iter())
        .find_map(|message| message["tool_calls"].get(0))
        .unwrap_or_else(|| panic!("no call: {}", asked[1]))["function"]
        .clone();
    assert_eq!(read["name"], "memory__read", "{read}");
    assert_eq!(
        read["arguments"],
        json!({"path": "skills/sourdough/SKILL.md"}).to_string()
    );

    // The prompt listed both skills, by name, and only the skills: the
    // folder without a SKILL.md is none.
    let system = asked[0]["messages"][0]["content"].as_str().unwrap();
    assert!(
        system.contains(
            "- sourdough: Bake sourdough bread from a starter. Use for baking questions.\n\
             - tides: Read a tide table for sailing."
        ),
        "{system}"
    );
    assert!(!system.contains("drafts"), "{system}");
    // ... and never the skill's own instructions, until it's read.
    assert!(!system.contains("Feed the starter"), "{system}");
}
