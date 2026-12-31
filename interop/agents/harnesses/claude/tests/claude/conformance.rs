//! `lnk-claude` passes the conformance kit (`link_harness_conformance`),
//! with the mini harness's ACP agent standing in for
//! `claude-agent-acp`: Node's place in its home holds the stand-in, and
//! the package's files say the pinned release is installed, so nothing
//! is downloaded.

#![cfg(unix)]

#[test]
fn it_conforms_over_acp() {
    let pins: serde_json::Value =
        serde_json::from_str(include_str!("../../externals.json")).unwrap();
    let (node, acp) = (
        pins["node"]["version"].as_str().unwrap(),
        pins["claude"]["version"].as_str().unwrap(),
    );
    let package =
        ".lnk/exec/harnesses/claude/acp/lib/node_modules/@agentclientprotocol/claude-agent-acp";
    let manifest = serde_json::json!({ "version": acp }).to_string();
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-claude")))
        .stand_in(
            &format!(".lnk/exec/harnesses/claude/node-v{node}/bin/node"),
            &[
                (&format!("{package}/package.json"), &manifest),
                (".lnk/exec/harnesses/claude/acp/bin/claude-agent-acp", ""),
            ],
        )
        .run();
}

/// A home whose file of variables can't be read is named, and the next
/// agent's key is still listed.
#[test]
fn it_lists_keys_past_a_home_it_cant_read() {
    link_harness_conformance::lists_keys_past_an_unreadable_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-claude")),
        "claude",
        ".lnk/data/harnesses/claude/link.env",
        "ENDPOINT_KEY",
    );
}

/// A home its agent wrote, with a pipe, a folder or a link where a file of
/// it goes, holds up nothing that reads it, and leaks nothing past it.
#[test]
fn it_ends_past_a_hostile_home() {
    link_harness_conformance::ends_past_a_hostile_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-claude")),
        ".claude",
        &[".claude/CLAUDE.md", ".claude/settings.json"],
    );
}

/// `configure` works in the home alone, whatever its agent linked there.
#[test]
fn it_configures_only_its_home() {
    link_harness_conformance::configures_only_its_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-claude")),
        "anthropic",
        &[
            ".lnk/data/harnesses",
            ".lnk/data/harnesses/claude",
            ".lnk/data/harnesses/claude/claude",
        ],
        &[
            ".lnk/data/harnesses/claude/claude/settings.json",
            ".lnk/data/harnesses/claude/claude/.claude.json",
            ".lnk/data/harnesses/claude/claude/CLAUDE.md",
            ".lnk/data/harnesses/claude/link.env",
        ],
    );
}

/// Claude Code's agent leaves Link's sandbox with its conversations, memory and
/// instructions. Its settings go whole, whatever they hold, and so does all
/// else there.
#[test]
fn it_leaves_with_its_data_alone() {
    link_harness_conformance::leaves_only(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-claude")),
        &[
            "~/.lnk/data/harnesses/claude/threads.json",
            "~/.lnk/data/harnesses/claude/claude/projects/a/b.jsonl",
            "~/.lnk/data/harnesses/claude/claude/projects/a/memory/MEMORY.md",
            "~/.lnk/data/harnesses/claude/claude/CLAUDE.md",
        ],
        &[
            "~/.lnk/data/harnesses/claude/claude/settings.json",
            "~/.lnk/data/harnesses/claude/claude/.claude.json",
            "~/.lnk/data/harnesses/claude/claude/plugins/p/x",
            "~/.lnk/data/harnesses/claude/claude/skills/s/SKILL.md",
            "~/.lnk/data/harnesses/claude/claude/shell-snapshots/a.sh",
            "~/.lnk/data/harnesses/claude/link.env",
            "~/.bashrc",
            "./.mcp.json",
            "./.claude/settings.local.json",
            "./.claude/hooks/a.sh",
            "./part/of/it/.claude/skills/s/SKILL.md",
            "./.claude/scheduled_tasks.json",
        ],
        &["./notes.md", "./.claude/plan.md"],
    );
}
