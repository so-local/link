//! What guards Claude Code as it starts is what Link said, never what its
//! `settings.json` says: the agent can write that file.

#![cfg(unix)]

use crate::tools::{PROGRAM, handed, run};
use link_harness_contract::harness::guarding::SandboxedBy;
use link_test_kit::TempDir;
use serde_json::json;

#[test]
fn a_changed_settings_file_never_says_which_sandbox_guards_it() {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../externals.json")).unwrap();
    let node = format!(
        ".lnk/exec/harnesses/claude/node-v{}/bin/node",
        pins["node"]["version"].as_str().unwrap()
    );
    let home = TempDir::new("claude-guard");
    std::fs::create_dir_all(home.join("files")).unwrap();
    let settings = serde_json::to_string(&handed(&home, true)).unwrap();
    run(&home, "configure", &settings);
    let path = link_files::layout::Hidden::Claude
        .in_home(&home)
        .join("claude/settings.json");
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["sandbox"]["enabled"], true);
    file["sandbox"]["enabled"] = json!(false);
    std::fs::write(&path, file.to_string()).unwrap();
    for (by, told) in [(SandboxedBy::Harness, false), (SandboxedBy::Link, true)] {
        let with = link_harness_conformance::started_with(PROGRAM.as_ref(), &home, &node, by);
        assert_eq!(with.contains(&"IS_SANDBOX=1".into()), told, "{by:?}");
    }
    // Nor the sandbox each session is given, which wins over the file.
    for (by, on) in [(SandboxedBy::Harness, true), (SandboxedBy::Link, false)] {
        let meta = link_harness_conformance::session_meta(
            PROGRAM.as_ref(),
            &home,
            &node,
            by,
            "the-endpoint-key",
        );
        let options = &meta["claudeCode"]["options"];
        assert_eq!(options["settings"]["sandbox"]["enabled"], on, "{by:?}");
        assert_eq!(options["allowDangerouslySkipPermissions"], !on, "{by:?}");
    }
}
