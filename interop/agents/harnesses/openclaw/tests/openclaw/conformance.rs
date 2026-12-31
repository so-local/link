//! `lnk-openclaw` passes the conformance kit (`link_harness_conformance`),
//! with the mini harness's ACP agent standing in for `openclaw acp` where
//! OpenClaw's launcher goes, in its programs folder, and a stand-in for its
//! gateway, so nothing is downloaded. OpenClaw takes a local model only
//! through Ollama.

#![cfg(unix)]

/// `openclaw gateway run`: it says it's ready in its log and listens.
const GATEWAY: &str = r#"case "$1" in gateway) exec python3 -c '
import os, socket
home = os.environ["HOME"] + "/.openclaw/"
port = int(os.environ["LNK_PORT"])
listening = socket.create_server(("127.0.0.1", port))
os.makedirs(home + "logs", exist_ok=True)
open(home + "logs/openclaw.log", "a").write("gateway ready\n")
while True:
    listening.accept()[0].close()
';; esac"#;

#[test]
fn it_conforms_over_acp() {
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")))
        .provider("ollama")
        .stand_in(
            &link_files::layout::Hidden::OpenclawPrograms
                .relative_to_home()
                .join("bin/openclaw")
                .display()
                .to_string(),
            &[],
        )
        .stand_in_prelude(GATEWAY)
        .tools_in_settings()
        .without_native_state()
        .run();
}

/// A home whose file of variables can't be read is named, and the next
/// agent's key is still listed.
#[test]
fn it_lists_keys_past_a_home_it_cant_read() {
    link_harness_conformance::lists_keys_past_an_unreadable_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")),
        "openclaw",
        ".openclaw/.env",
        "LNK_OPENCLAW_GATEWAY_TOKEN",
    );
}

/// A home its agent wrote, with a pipe, a folder or a link where a file of
/// it goes, holds up nothing that reads it, and leaks nothing past it.
#[test]
fn it_ends_past_a_hostile_home() {
    link_harness_conformance::ends_past_a_hostile_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")),
        ".openclaw",
        &[
            ".openclaw/openclaw.json",
            ".openclaw/workspace/SOUL.md",
            ".openclaw/workspace/MEMORY.md",
            ".openclaw/.env",
            ".openclaw/cron/jobs.json",
        ],
    );
}

/// `configure` works in the home alone, whatever its agent linked there.
#[test]
fn it_configures_only_its_home() {
    link_harness_conformance::configures_only_its_home(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")),
        "anthropic",
        &[".lnk/data/harnesses", ".openclaw", ".openclaw/workspace"],
        &[
            ".openclaw/openclaw.json",
            ".openclaw/.env",
            ".openclaw/link-tools.json",
            ".openclaw/workspace/SOUL.md",
            ".openclaw/workspace/AGENTS.md",
            ".lnk/data/harnesses/configured",
        ],
    );
}

/// OpenClaw's agent leaves Link's sandbox with its conversations, memory and
/// instructions. Its settings go whole, whatever they hold, and so does all
/// else there.
#[test]
fn it_leaves_with_its_data_alone() {
    link_harness_conformance::leaves_only(
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")),
        &[
            "~/.openclaw/link-threads.json",
            "~/.openclaw/agents/main/sessions/a.jsonl",
            "~/.openclaw/agents/main/agent/openclaw-agent.sqlite",
            // A brought-in home's agent keeps its own id.
            "~/.openclaw/agents/work/sessions/a.jsonl",
            "~/.openclaw/agents/work/agent/openclaw-agent.sqlite-wal",
            "~/.openclaw/workspace/SOUL.md",
            "~/.openclaw/workspace/memory/a.md",
        ],
        &[
            "~/.openclaw/openclaw.json",
            "~/.openclaw/x.json",
            "~/.openclaw/.env",
            "~/.openclaw/state/openclaw.sqlite",
            "~/.openclaw/agents/main/agent/models.json",
            "~/.openclaw/agents/work/agent/models.json",
            "~/.openclaw/extensions/a/index.js",
            "~/.openclaw/workspace/hooks/a/HOOK.md",
            "~/.openclaw/workspace/.env",
            "~/.config/openclaw/a",
            "./.env",
        ],
        &["./notes.md"],
    );
}

/// A turn of the real harness reaches the address Link hands it, for every
/// provider: the one installed where `LNK_TEST_HARNESS_HOME` says.
#[test]
fn a_turn_reaches_the_model_link_hands_it() {
    link_harness_conformance::Check::new(std::path::Path::new(env!("CARGO_BIN_EXE_lnk-openclaw")))
        .provider("ollama")
        .reaches_its_model();
}
