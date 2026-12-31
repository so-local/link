//! Every tool Link hands the agent reaches OpenClaw, sandboxed or
//! started with `lnk agent start --no-sandbox`: `configure` writes its
//! memory, its scheduler and any other tool into OpenClaw's
//! `openclaw.json`, each an MCP server over HTTP at the address on its
//! proxy Link gave it. A shell script stands in for OpenClaw, whose
//! `config` and `doctor` it answers, where Link installs it, so nothing
//! is downloaded. Its contract says it honors schedules, which Link's
//! scheduler fires into it.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use link_harness_contract::harness::features::{Feature, Honor};
use link_harness_contract::harness::{Contract, Model, Settings};
use link_harness_contract::sandbox::routes::tool_url;
use link_test_kit::{Deadline, TempDir, env};

const PROGRAM: &str = env!("CARGO_BIN_EXE_lnk-openclaw");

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
fn handed(home: &Path, unsandboxed: bool) -> Settings {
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

/// `lnk-openclaw <args>` in `home`, with `input` on its stdin: what it
/// printed, once it succeeded.
fn run(home: &Path, args: &str, input: &str) -> String {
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
        "lnk-openclaw {args} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn configure_hands_it_every_tool_sandboxed_or_not() {
    for unsandboxed in [false, true] {
        let home = TempDir::new("openclaw-tools");
        std::fs::create_dir_all(home.join("files")).unwrap();
        let openclaw = link_files::layout::Hidden::OpenclawPrograms
            .in_home(&home)
            .join("bin/openclaw");
        std::fs::create_dir_all(openclaw.parent().unwrap()).unwrap();
        link_test_kit::write_program(&openclaw, "#!/bin/sh\nexit 0\n").unwrap();
        let settings = handed(&home, unsandboxed);
        run(
            &home,
            "configure",
            &serde_json::to_string(&settings).unwrap(),
        );
        let config = std::fs::read_to_string(home.join(".openclaw/openclaw.json")).unwrap();
        let config: serde_json::Value = serde_json::from_str(&config).unwrap();
        let servers: BTreeMap<String, String> = config["mcp"]["servers"]
            .as_object()
            .expect("its config names MCP servers")
            .iter()
            .map(|(name, server)| {
                assert_eq!(server["transport"], "streamable-http", "{name}: {server}");
                let url = server["url"].as_str().expect("each at its address");
                (name.clone(), url.to_string())
            })
            .collect();
        // At the hub, which says whose message each call answers; the hub
        // has where each answers.
        let given = link_harness_hub::Tools::of(&settings);
        let key = settings.endpoint_key.as_ref().unwrap();
        assert_eq!(
            servers.keys().collect::<Vec<_>>(),
            tools().keys().collect::<Vec<_>>()
        );
        assert_eq!(
            servers,
            given.addresses(18790, key),
            "unsandboxed: {unsandboxed}"
        );
        let kept = link_harness_hub::Tools::kept(&home.join(".openclaw/link-served.json")).unwrap();
        assert_eq!(kept, given);
    }
}

/// Link refuses a switch to a model it can't reach before installing it, by
/// what its contract names: of this machine's runtimes, Ollama alone. It
/// named none, so Link installed it for ten minutes first.
#[test]
fn its_contract_names_the_providers_it_reaches() {
    let root = TempDir::new("openclaw-providers");
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let contract: Contract = serde_json::from_str(&run(&home, "contract", "")).unwrap();
    assert_eq!(
        contract.providers,
        ["ollama", "anthropic", "openai", "openrouter"]
    );
}

#[test]
fn its_contract_honors_the_schedules_link_fires_into_it() {
    let home = TempDir::new("openclaw-schedules");
    let contract: Contract = serde_json::from_str(&run(&home, "contract", "")).unwrap();
    let honors = contract.features.expect("its contract lists its features");
    assert_eq!(honors.get(&Feature::Schedules), Some(&Honor::Spec));
}

/// OpenClaw's own memory search covers the agent's `memory` folder beside
/// its workspace, whose notes only it reads, and its index is built before
/// it's searched: one that isn't has the agent name a command its owner
/// doesn't have. Whether it's on, and the paths its owner added, stay.
#[test]
fn its_own_memory_search_finds_every_harnesss_notes() {
    let home = TempDir::new("openclaw-search");
    std::fs::create_dir_all(home.join("files")).unwrap();
    let openclaw = link_files::layout::Hidden::OpenclawPrograms
        .in_home(&home)
        .join("bin/openclaw");
    std::fs::create_dir_all(openclaw.parent().unwrap()).unwrap();
    std::fs::create_dir_all(home.join(".openclaw")).unwrap();
    std::fs::write(
        home.join(".openclaw/openclaw.json"),
        r#"{"memory": {"search": {"enabled": false, "extraPaths": ["/srv/theirs"]}}}"#,
    )
    .unwrap();
    let ran = home.join("ran");
    let standin = format!("#!/bin/sh\necho \"$*\" >> '{}'\n", ran.display());
    link_test_kit::write_program(&openclaw, &standin).unwrap();
    let served = handed(&home, false);
    let paths = serde_json::json!({
        "extraPaths": ["/srv/theirs", served.files.join("memory")],
        "provider": "none",
    });
    // One of the settings all set at once.
    let set = serde_json::json!({"path": "memory.search", "value": paths}).to_string();
    // With Link's memory or without it, each a model's change, which has
    // OpenClaw configured again.
    for (memory, model) in [(served.memory.clone(), "one"), (None, "two")] {
        std::fs::write(&ran, "").unwrap();
        let mut settings = handed(&home, false);
        settings.memory = memory;
        settings.model.name = Some(model.into());
        run(
            &home,
            "configure",
            &serde_json::to_string(&settings).unwrap(),
        );
        let ran = std::fs::read_to_string(&ran).unwrap();
        let of_memory: Vec<&str> = ran.lines().filter(|line| line.contains("memory")).collect();
        let [configured, "memory index"] = of_memory[..] else {
            panic!("{ran}");
        };
        assert!(configured.starts_with("config set --batch-json "), "{ran}");
        assert!(configured.contains(&set), "{ran}");
        assert!(configured.ends_with(" --merge"), "{ran}");
    }
}
