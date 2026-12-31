//! Every tool Link hands the agent reaches Claude Code, sandboxed or
//! started with `lnk agent start --no-sandbox`: `configure` keeps its
//! memory, its scheduler and any other tool, each at the address on its
//! proxy Link gave it, as the hub's tools (`link_harness_hub::Tools`),
//! which the hub gives each session as its `mcpServers`. Its contract
//! says it honors schedules, which Link's scheduler fires into it.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use link_harness_contract::harness::features::{Feature, Honor};
use link_harness_contract::harness::{Contract, Model, Settings};
use link_harness_contract::sandbox::routes::tool_url;
use link_test_kit::{Deadline, TempDir, env};

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_lnk-claude");

/// The agent's proxy and its URL secret, which every tool's address holds.
const PROXY: u16 = 18_831;
const SECRET: &str = "0123456789abcdef0123456789abcdef";

/// What Link hands it for each tool: memory, the scheduler (its
/// namespace, `cron`) and the web, by the names the harness is given.
fn tools() -> BTreeMap<String, String> {
    [
        ("memory", "memory-main"),
        ("cron", "namespace-cron-main"),
        ("web", "web"),
    ]
    .into_iter()
    .map(|(name, tool)| (name.to_string(), tool_url(PROXY, tool, SECRET)))
    .collect()
}

/// The settings Link hands it, `unsandboxed` or not.
pub fn handed(home: &Path, unsandboxed: bool) -> Settings {
    let mut tools = tools();
    Settings {
        files: home.join("files"),
        model: Model {
            provider: "anthropic".into(),
            api_key: "placeholder".to_string().into(),
            ..Model::default()
        },
        endpoint_key: Some("the-endpoint-key".to_string().into()),
        memory: tools.remove("memory"),
        tools,
        unsandboxed,
        proxied: !unsandboxed,
        ..Settings::default()
    }
}

/// `lnk-claude <args>` in `home`, with `input` on its stdin: what it
/// printed, once it succeeded.
pub fn run(home: &Path, args: &str, input: &str) -> String {
    let given = home.join("stdin.json");
    std::fs::write(&given, input).unwrap();
    let deadline = Deadline::new(args, Duration::from_secs(60));
    let out = deadline.output(env::command("sh", home).args([
        "-c",
        &format!("exec \"$0\" {args} < \"$1\""),
        PROGRAM,
        &given.display().to_string(),
    ]));
    assert!(
        out.status.success(),
        "lnk-claude {args} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn configure_hands_it_every_tool_sandboxed_or_not() {
    for unsandboxed in [false, true] {
        let home = TempDir::new("claude-tools");
        std::fs::create_dir_all(home.join("files")).unwrap();
        let settings = handed(&home, unsandboxed);
        run(
            &home,
            "configure",
            &serde_json::to_string(&settings).unwrap(),
        );
        let kept = link_files::layout::Hidden::Claude
            .in_home(&home)
            .join("tools.json");
        let kept: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&kept).unwrap()).unwrap();
        let servers: BTreeMap<String, String> =
            serde_json::from_value(kept["servers"].clone()).unwrap();
        assert_eq!(servers, tools(), "unsandboxed: {unsandboxed}");
    }
}

#[test]
fn its_contract_honors_the_schedules_link_fires_into_it() {
    let home = TempDir::new("claude-schedules");
    let contract: Contract = serde_json::from_str(&run(&home, "contract", "")).unwrap();
    let honors = contract.features.expect("its contract lists its features");
    assert_eq!(honors.get(&Feature::Schedules), Some(&Honor::Spec));
}
