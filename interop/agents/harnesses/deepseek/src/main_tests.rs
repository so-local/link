use super::*;

#[test]
fn node_is_unpacked_beside_where_it_goes() {
    // A rename across file systems fails (EXDEV), and the programs'
    // folder may be on another than the root.
    assert_eq!(node_aside().parent(), node_dir().parent());
}

/// npm trusts the machine's CAs too, the first bundle there is: behind
/// a proxy that re-signs TLS, Node's own refuse the registry.
#[test]
fn npm_trusts_the_machines_cas() {
    let dir = link_test_kit::TempDir::new("cas");
    let bundle = dir.join("ca-bundle.crt");
    std::fs::write(&bundle, "").unwrap();
    let given = |npm: &std::process::Command| {
        npm.get_envs()
            .find(|(k, _)| *k == "NODE_EXTRA_CA_CERTS")
            .and_then(|(_, v)| v.map(std::path::PathBuf::from))
    };
    let missing = dir.join("none.crt");
    let cas = [missing.to_str().unwrap(), bundle.to_str().unwrap()];
    // Those this process was given stay: they're the machine's own.
    let mine = std::env::var_os("NODE_EXTRA_CA_CERTS").map(std::path::PathBuf::from);
    assert_eq!(given(&npm(&cas)), mine.clone().or(Some(bundle.clone())));
    assert_eq!(given(&npm(&cas[..1])), mine);
}

fn rows(patch: &Value) -> Vec<Value> {
    patch.as_array().unwrap().clone()
}

fn row(patch: &Value, id: &str) -> Value {
    rows(patch)
        .into_iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

/// The config of Link's provider, inserted beside any of theirs.
fn provider(patch: &Value) -> Value {
    rows(patch)
        .into_iter()
        .find_map(|r| r["insert"].get(0).cloned())
        .filter(|r| r["id"] == "llm-pi-ai-link")
        .expect("Link's provider row")["config"]
        .clone()
}

/// A login of its own reaches nothing past Link: each conversation is
/// on Link's provider, no tool may pick another, and web search
/// through DeepSeek is off.
#[test]
fn a_login_of_its_own_reaches_no_provider_past_link() {
    assert_eq!(logins(), harness::logins::Logins::default());
    let mut settings = Settings::default();
    settings.model.provider = "anthropic".into();
    let (patch, _) = patch(&settings).unwrap();
    assert_eq!(row(&patch, "acp")["config"]["provider"], "link");
    assert_eq!(row(&patch, "web-search-deepseek")["disabled"], true);
    assert_eq!(row(&patch, "tool-web")["config"]["search"], false);
    assert!(!patch.to_string().contains("modelSelection"));
}

#[test]
fn the_model_is_a_provider_of_its_own_with_its_key_out_of_the_patch() {
    let settings = Settings {
        files: "/Users/me/Link".into(),
        model: harness::Model {
            provider: "anthropic".into(),
            api_key: "sk-ant-api03-secret".to_string().into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let (patch, key) = patch(&settings).unwrap();
    assert!(!patch.to_string().contains("secret"));
    assert_eq!(
        key,
        link_secretive::Secret::from("sk-ant-api03-secret".to_string())
    );
    let link = provider(&patch);
    assert_eq!(link["api"], "anthropic-messages");
    assert_eq!(link["baseURL"], "https://api.anthropic.com");
    assert_eq!(link["apiKeyEnv"], KEY_ENV);
    // Link's default for the provider, the same in every harness.
    let name = harness::default_model("anthropic").unwrap();
    assert_eq!(link["models"][0]["id"], name);
    assert_eq!(link["models"][0]["input"], json!(["text", "image"]));
    assert_eq!(
        row(&patch, "acp")["config"],
        json!({"provider": "link", "model": name})
    );
    assert_eq!(
        row(&patch, "sandbox-policy")["config"]["workspaceRoot"],
        "/Users/me/Link"
    );
}

/// With `--no-sandbox` its own sandbox confines what every session
/// writes, a chat taken up again too, and asks nobody; in Link's it's
/// off. A session keeps the sandbox it had, so each is set again as it
/// starts, by Link's plugin.
#[test]
fn its_own_sandbox_is_on_when_links_is_off() {
    for (unsandboxed, mode) in [(false, "danger-full-access"), (true, "workspace-write")] {
        let (patch, _) = patch(&Settings {
            files: "/Users/me/Link".into(),
            model: harness::Model {
                provider: "anthropic".into(),
                ..Default::default()
            },
            unsandboxed,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(row(&patch, "sandbox-policy")["config"]["mode"], mode);
        assert_eq!(row(&patch, "approval")["config"]["policy"], "never");
        // The only preset there is: no other can be chosen.
        assert_eq!(
            row(&patch, "permission")["config"],
            json!({
                "presets": {mode: {"sandbox": mode, "approval": "never"}},
                "defaultPreset": mode,
            })
        );
        let plugins: Vec<Value> = rows(&patch)
            .iter()
            .filter_map(|row| row.get("insert").cloned())
            // The model's provider is a row of its own.
            .filter(|inserted| inserted[0]["id"] != "llm-pi-ai-link")
            .collect();
        // Its own keeps each chat to the files folder.
        let mut guard = json!({"preset": mode, "toolWaitMs": 604_800_000});
        if mode == "workspace-write" {
            guard["workspace"] = json!("/Users/me/Link");
        }
        assert_eq!(
            plugins,
            [json!([{"id": "link-guard", "name": guard_file(), "config": guard}])]
        );
    }
}

/// DeepSeek makes room by the window it's told, and takes a model it
/// doesn't know to hold 1,000,000 tokens.
#[test]
fn the_model_s_window_is_told_when_it_s_known() {
    let window = |known: &str| {
        let (patch, _) = patch(&Settings {
            model: harness::Model {
                provider: "local".into(),
                name: Some("small".into()),
                base_url: Some("http://127.0.0.1:11434".into()),
                ..Default::default()
            },
            model_facts: Some(link_harness_contract::models::Known {
                name: known.into(),
                facts: link_harness_contract::models::Facts {
                    window: Some(32_768),
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        })
        .unwrap();
        provider(&patch)["models"][0].clone()
    };
    assert_eq!(
        window("small"),
        json!({"id": "small", "contextWindow": 32_768})
    );
    assert_eq!(window("another"), json!({"id": "small"}));
}

#[test]
fn nothing_but_the_model_s_requests_goes_to_deepseek() {
    let (patch, _) = patch(&Settings {
        model: harness::Model {
            provider: "openrouter".into(),
            name: Some("deepseek/deepseek-v4-pro".into()),
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap();
    for id in [
        "session-log-deepseek",
        "plugin-package-inventory-deepseek",
        "session-telemetry-otel",
        "web-search-deepseek",
    ] {
        assert_eq!(row(&patch, id)["disabled"], true, "{id}");
    }
    assert_eq!(row(&patch, "tool-web")["config"]["search"], false);
}

#[test]
fn a_model_on_the_wire_or_here_is_reached_at_its_address() {
    let at = |provider: &str, base: Option<&str>| {
        route(&harness::Model {
            provider: provider.into(),
            base_url: base.map(str::to_string),
            ..Default::default()
        })
        .unwrap()
    };
    let proxy = "http://127.0.0.1:40781/_link/model";
    assert_eq!(
        at("anthropic", Some(proxy)),
        ("anthropic-messages", proxy.into())
    );
    assert_eq!(
        at("openai", Some(&format!("{proxy}/v1"))),
        ("openai-completions", format!("{proxy}/v1"))
    );
    assert_eq!(
        at("openrouter", None),
        ("openai-completions", "https://openrouter.ai/api/v1".into())
    );
    assert_eq!(
        at("ollama", Some("http://localhost:11434/")),
        ("openai-completions", "http://localhost:11434/v1".into())
    );
    let (_, key) = patch(&Settings {
        model: harness::Model {
            provider: "ollama".into(),
            name: Some("qwen3:8b".into()),
            base_url: Some("http://localhost:11434".into()),
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap();
    assert_eq!(key, link_secretive::Secret::from("none".to_string()));
}

#[test]
fn each_tool_is_an_mcp_server_at_its_proxy() {
    let mut settings = Settings {
        model: harness::Model {
            provider: "openai".into(),
            ..Default::default()
        },
        tools: [(
            "gh".to_string(),
            "http://127.0.0.1:40781/_link/mcp/gh".to_string(),
        )]
        .into(),
        ..Default::default()
    };
    settings.memory = Some("http://127.0.0.1:40781/_link/mcp/memory-main".into());
    let (patch, _) = patch(&settings).unwrap();
    // Its provider and the guard: no tool is a row of the patch.
    assert!(!patch.to_string().contains("_link/mcp"));
    let patched = rows(&patch);
    let inserted: Vec<&str> = patched
        .iter()
        .filter_map(|r| r["insert"][0]["id"].as_str())
        .collect();
    assert_eq!(inserted, ["llm-pi-ai-link", "link-guard"]);
    let own = link_test_kit::TempDir::new("deepseek-session-tools");
    let file = own.join("link-tools.json");
    let tools = link_harness_hub::Tools::of(&settings);
    tools.keep(file.parent().unwrap(), &file).unwrap();
    assert_eq!(link_harness_hub::Tools::kept(&file).unwrap(), tools);
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        kept,
        json!({
            "schema": 1,
            "servers": {
            "gh": "http://127.0.0.1:40781/_link/mcp/gh",
            "memory": "http://127.0.0.1:40781/_link/mcp/memory-main"
            },
            "actions": {"urls":{},"actions":[]}
        })
    );
    // None: the guard's is the only row inserted, so those of before are gone.
    settings.tools.clear();
    settings.memory = None;
    let (patch, _) = super::patch(&settings).unwrap();
    let patched = rows(&patch);
    let inserted: Vec<&str> = patched
        .iter()
        .filter_map(|r| r["insert"][0]["id"].as_str())
        .collect();
    assert_eq!(inserted, ["llm-pi-ai-link", "link-guard"]);
}

#[test]
fn the_key_is_in_dsh_s_store_by_its_provider_s_name() {
    let home = link_test_kit::TempDir::new("deepseek-key");
    let store = home.join(stored::STORE);
    let key = link_secretive::Secret::from("sk-\"odd\nkey".to_string());
    stored::keep(&home, &store, KEY_ENV, &key).unwrap();
    let kept: Value = serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    assert_eq!(
        kept,
        json!({"version": 1, "refs": {"LNK_MODEL_CREDENTIAL": "sk-\"odd\nkey"}})
    );
}

#[test]
fn node_is_pinned_for_every_platform_link_ships() {
    for (platform, sha256) in NODE_ARCHIVES {
        assert!(platform.starts_with("darwin-") || platform.starts_with("linux-"));
        assert_eq!(sha256.len(), 64);
    }
    node_archive().unwrap();
}

#[test]
fn its_installs_hosts_are_listed() {
    for host in HOSTS {
        link_sandbox_contract::net::check_host(host).unwrap();
    }
}

/// What the agent made in its home goes with it, and what `dsh` would run
/// there by itself, or sign in with, doesn't.
#[test]
fn what_the_agent_made_is_its_data() {
    let home = link_test_kit::TempDir::new("deepseek-made");
    let write = |path: &&str| {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "made").unwrap();
    };
    [".dsh/sessions/one.jsonl", ".dsh/worktrees/project/fix/x.rs"]
        .iter()
        .for_each(write);
    let left = [
        ".dsh/mcp.yml",
        ".dsh/settings.yml",
        ".dsh/worktrees/project/fix/.env",
    ];
    left.iter().for_each(write);
    let found = SET_ASIDE.undeclared(&home, &[]).unwrap();
    let found: Vec<_> = found.iter().map(|f| f.path.to_str().unwrap()).collect();
    assert_eq!(found, left);
}
