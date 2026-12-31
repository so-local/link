//! Every tool Link hands the agent reaches Hermes, sandboxed or
//! started with `lnk agent start --no-sandbox`: `configure` writes its
//! memory, its scheduler and any other tool into Hermes's `config.yaml`,
//! each an MCP server at the address on its proxy Link gave it. A shell
//! script stands in for Hermes, whose `config set` it answers, in the
//! sealed payload Link installs, so nothing is downloaded. Its contract
//! says it honors schedules, which Link's scheduler fires into it.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use link_harness_contract::harness::features::{Feature, Honor};
use link_harness_contract::harness::{Contract, Model, Settings};
use link_harness_contract::sandbox::routes::tool_url;
use link_test_kit::{Deadline, TempDir, env};

const PROGRAM: &str = env!("CARGO_BIN_EXE_lnk-hermes");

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

/// Hermes's sealed payload, as Link installs it, its `hermes` and
/// `hermes-acp` scripts that answer every command they're given.
fn stand_in(home: &Path) {
    const PROGRAMS: &str = ".lnk/exec/harnesses/hermes";
    let files = [
        (
            "manifest.json",
            r#"{"repo":"hermes-agent","venv":"installs/0000000000000000/environments/selected","store":"tools"}"#,
        ),
        (
            "installs/0000000000000000/environments/selected/pyvenv.cfg",
            "version = 3.11\n",
        ),
        ("tools/fixture", ""),
        ("tools/python", "fixture interpreter"),
        (
            "pm-runtime/pm-runtime.json",
            r#"{"python":"../tools/python","sitePackages":"lib/python3.11/site-packages"}"#,
        ),
        ("pm-runtime/lib/python3.11/site-packages/fixture", ""),
    ];
    for (path, text) in files {
        let path = home.join(PROGRAMS).join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let bin = home.join(PROGRAMS).join("hermes-agent/.hermes/bin");
    std::fs::create_dir_all(&bin).unwrap();
    for program in ["hermes", "hermes-acp"] {
        link_test_kit::write_program(&bin.join(program), "#!/bin/sh\nexit 0\n").unwrap();
    }
}

/// `lnk-hermes <args>` in `home`, with `input` on its stdin: what it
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
        "lnk-hermes {args} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn configure_hands_it_every_tool_sandboxed_or_not() {
    for unsandboxed in [false, true] {
        let home = TempDir::new("hermes-tools");
        std::fs::create_dir_all(home.join("files")).unwrap();
        stand_in(&home);
        let settings = handed(&home, unsandboxed);
        run(
            &home,
            "configure",
            &serde_json::to_string(&settings).unwrap(),
        );
        let config = std::fs::read_to_string(home.join(".hermes/config.yaml")).unwrap();
        let config: serde_norway::Value = serde_norway::from_str(&config).unwrap();
        let servers: BTreeMap<String, String> = config["mcp_servers"]
            .as_mapping()
            .expect("its config names MCP servers")
            .iter()
            .map(|(name, server)| {
                let url = server["url"]
                    .as_str()
                    .expect("each over HTTP, at its address");
                (name.as_str().unwrap().to_string(), url.to_string())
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
            given.addresses(8642, key),
            "unsandboxed: {unsandboxed}"
        );
        let kept = link_harness_hub::Tools::kept(&home.join(".hermes/link-served.json")).unwrap();
        assert_eq!(kept, given);
    }
}

#[test]
fn its_contract_honors_the_schedules_link_fires_into_it() {
    let home = TempDir::new("hermes-schedules");
    let contract: Contract = serde_json::from_str(&run(&home, "contract", "")).unwrap();
    let honors = contract.features.expect("its contract lists its features");
    assert_eq!(honors.get(&Feature::Schedules), Some(&Honor::Spec));
}
