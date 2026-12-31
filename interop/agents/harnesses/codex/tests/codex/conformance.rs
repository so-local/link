//! `lnk-codex` passes the conformance kit (`link_harness_conformance`),
//! with the mini harness's ACP agent standing in for
//! `codex-acp`: Node's place in its home holds the stand-in, and
//! the package's files say the pinned release is installed, so nothing
//! is downloaded.

#![cfg(unix)]

#[test]
fn it_conforms_over_acp() {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../externals.json")).unwrap();
    let (node, acp) = (
        pins["node"]["version"].as_str().unwrap(),
        pins["codex"]["version"].as_str().unwrap(),
    );
    let package = ".lnk/exec/harnesses/codex/acp/lib/node_modules/@agentclientprotocol/codex-acp";
    let manifest = serde_json::json!({ "version": acp }).to_string();
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-codex")))
        .stand_in(
            &format!(".lnk/exec/harnesses/codex/node-v{node}/bin/node"),
            &[
                (&format!("{package}/package.json"), &manifest),
                (".lnk/exec/harnesses/codex/acp/bin/codex-acp", ""),
            ],
        )
        .run();
}

/// A home whose file of variables can't be read is named, and the next
/// agent's key is still listed.
#[test]
fn it_lists_keys_past_a_home_it_cant_read() {
    link_harness_conformance::lists_keys_past_an_unreadable_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-codex")),
        "codex",
        ".lnk/data/harnesses/codex/link.env",
        "ENDPOINT_KEY",
    );
}

/// A home its agent wrote, with a pipe, a folder or a link where a file of
/// it goes, holds up nothing that reads it, and leaks nothing past it.
#[test]
fn it_ends_past_a_hostile_home() {
    link_harness_conformance::ends_past_a_hostile_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-codex")),
        ".codex",
        &[".codex/AGENTS.md", ".codex/config.toml"],
    );
}

/// `configure` works in the home alone, whatever its agent linked there.
#[test]
fn it_configures_only_its_home() {
    link_harness_conformance::configures_only_its_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-codex")),
        "openai",
        &[
            ".lnk/data/harnesses",
            ".lnk/data/harnesses/codex",
            ".lnk/data/harnesses/codex/codex",
        ],
        &[
            ".lnk/data/harnesses/codex/codex/config.toml",
            ".lnk/data/harnesses/codex/codex/AGENTS.md",
            ".lnk/data/harnesses/codex/link.env",
        ],
    );
}

/// Codex's agent leaves Link's sandbox with its conversations, memory and
/// instructions. Its settings go whole, whatever they hold, and so does all
/// else there.
#[test]
fn it_leaves_with_its_data_alone() {
    link_harness_conformance::leaves_only(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-codex")),
        &[
            "~/.lnk/data/harnesses/codex/threads.json",
            "~/.lnk/data/harnesses/codex/codex/sessions/2026/a.jsonl",
            "~/.lnk/data/harnesses/codex/codex/AGENTS.md",
            "~/.lnk/data/harnesses/codex/codex/skills/s/SKILL.md",
        ],
        &[
            "~/.lnk/data/harnesses/codex/codex/config.toml",
            "~/.lnk/data/harnesses/codex/codex/p.config.toml",
            "~/.lnk/data/harnesses/codex/codex/rules/a.rules",
            "~/.lnk/data/harnesses/codex/codex/hooks.json",
            "~/.lnk/data/harnesses/codex/codex/skills/s/agents/openai.yaml",
            "~/.lnk/data/harnesses/codex/codex/state_5.sqlite",
            "~/.agents/plugins/a",
            "./.codex/config.toml",
            "./.agents/skills/agents/openai.yaml",
            "./.agents/skills/s/agents/openai.yaml",
            "./.agents/skills/a/b/c/d/e/f/agents/openai.yaml",
        ],
        &[
            "./notes.md",
            "./.agents/skills/README.md",
            "./.agents/skills/s/SKILL.md",
            "./.agents/skills/a/b/c/d/e/f/SKILL.md",
        ],
    );
}
