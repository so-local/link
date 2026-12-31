//! `lnk-openclaw conversations` as `lnk agent chat` runs it.

use link_test_kit::{Deadline, TempDir, env};
use std::time::Duration;

/// `lnk agent chat` asks with `--json` and reads the chats themselves, not
/// printed text about them.
#[test]
fn it_answers_its_chats_as_typed_json() {
    let home = TempDir::new("openclaw-chats");
    let data = home.join("data");
    let asked = |args: &[&str]| -> serde_json::Value {
        let deadline = Deadline::new("lnk-openclaw's chats", Duration::from_secs(60));
        let out = deadline.output(
            env::command(env!("CARGO_BIN_EXE_lnk-openclaw"), &home)
                .args(args)
                .env(link_harness_contract::harness::AGENT_DATA_ENV, &data),
        );
        assert!(
            out.status.success(),
            "lnk-openclaw {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let made = asked(&["conversations", "create", "--title", "Bikes", "--json"]);
    assert_eq!(made["title"], "Bikes", "{made}");
    let listed = asked(&["conversations", "list", "--json"]);
    assert_eq!(listed["chats"][0]["id"], made["id"], "{listed}");
    let chat = made["id"].as_str().unwrap();
    let shown = asked(&["conversation", chat, "--json"]);
    assert_eq!(shown["id"], made["id"], "{shown}");
}
