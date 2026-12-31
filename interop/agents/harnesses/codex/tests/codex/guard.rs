//! What guards Codex as it starts is what Link said, never what its
//! `config.toml` says: the agent can write that file.

#![cfg(unix)]

use crate::tools::{PROGRAM, handed, run};
use link_harness_contract::harness::guarding::SandboxedBy;
use link_test_kit::TempDir;

#[test]
fn a_changed_config_never_says_which_sandbox_guards_it() {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../externals.json")).unwrap();
    let node = format!(
        ".lnk/exec/harnesses/codex/node-v{}/bin/node",
        pins["node"]["version"].as_str().unwrap()
    );
    let home = TempDir::new("codex-guard");
    std::fs::create_dir_all(home.join("files")).unwrap();
    let settings = serde_json::to_string(&handed(&home, true)).unwrap();
    run(&home, "configure", &settings);
    let path = link_files::layout::Hidden::Codex
        .in_home(&home)
        .join("codex/config.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"workspace-write\""), "{text}");
    let changed = text.replace("\"workspace-write\"", "\"danger-full-access\"");
    std::fs::write(&path, changed).unwrap();
    for (by, mode) in [
        (SandboxedBy::Harness, "agent"),
        (SandboxedBy::Link, "agent-full-access"),
    ] {
        let with = link_harness_conformance::started_with(PROGRAM.as_ref(), &home, &node, by);
        let started = format!("INITIAL_AGENT_MODE={mode}");
        assert!(with.contains(&started), "{by:?}");
    }
}
