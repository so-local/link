use super::*;

/// The tools Link adds are written in the home alone: a list of them,
/// or a settings file, that its agent made a link leaves what it leads
/// to as it was.
#[test]
fn its_tools_are_written_only_in_its_home() {
    let settings: Settings = serde_json::from_value(serde_json::json!({
        "files": "/work",
        "model": {"provider": "anthropic"},
        "tools": {"kit": "http://127.0.0.1:1/_link/mcp/kit"}
    }))
    .unwrap();
    for file in ["link-tools.json", "openclaw.json"] {
        let root = link_test_kit::TempDir::new("linked-tools");
        let (home, kept) = (root.join("home"), root.join("kept"));
        let folder = crate::installing::prefix_in(&home);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&kept, "{}").unwrap();
        std::os::unix::fs::symlink(&kept, folder.join(file)).unwrap();
        let wrote = endpoints_in(&home, &settings);
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{}", "{file}");
        // Written in the link's place, or refused.
        let own = folder.join(file).symlink_metadata().unwrap();
        assert!(own.is_file() || wrote.is_err(), "{file}");
    }
}

/// Only a key's profiles of the model's provider are logged out: an
/// API key's and a token's, never a login's, nor another provider's.
#[test]
fn only_the_provider_s_keys_are_forgotten() {
    let listed = serde_json::json!({"profiles": [
        {"id": "anthropic:manual", "provider": "anthropic", "type": "api_key"},
        {"id": "anthropic:setup", "provider": "anthropic", "type": "token"},
        {"id": "anthropic:me", "provider": "anthropic", "type": "oauth"},
        {"id": "openai:manual", "provider": "openai", "type": "api_key"},
    ]});
    assert_eq!(
        key_profiles(&listed, "anthropic"),
        ["anthropic:manual", "anthropic:setup"]
    );
    assert!(key_profiles(&serde_json::Value::Null, "anthropic").is_empty());
}

/// The old profiles file and doctor's backups of it go, nothing else.
#[test]
fn the_old_profiles_and_their_backups_are_found() {
    let folder = link_test_kit::TempDir::new("openclaw-profiles");
    for file in [
        "auth-profiles.json",
        "auth-profiles.json.1761500000.bak",
        "auth-state.json",
        "models.json",
    ] {
        std::fs::write(folder.join(file), "{}").unwrap();
    }
    let found = profile_files(&Dir::open(&folder).unwrap()).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
}

/// A secret Link took leaves every profiles file of a copy; a login's
/// profile and a file without it stay.
#[test]
fn a_taken_secret_leaves_the_profiles() {
    let home = link_test_kit::TempDir::new("clean");
    let agent = home.join(".openclaw/agents/main/agent");
    std::fs::create_dir_all(&agent).unwrap();
    let profile = |key: &str| json!({"type": "api_key", "provider": "anthropic", "key": key});
    let login = json!({"type": "oauth", "provider": "anthropic", "access": "a"});
    let write = |name: &str, profiles: serde_json::Value| {
        let file = json!({"version": 1, "profiles": profiles});
        std::fs::write(agent.join(name), file.to_string()).unwrap();
    };
    write(
        "auth-profiles.json",
        json!({"anthropic:default": profile("sk-taken"), "anthropic:me": login}),
    );
    write(
        "auth-profiles.json.1.bak",
        json!({"a:d": profile("sk-taken")}),
    );
    write(
        "auth-profiles.json.2.bak",
        json!({"a:d": profile("sk-other")}),
    );
    forget_values(&home, &[link_secretive::Secret::new("sk-taken".into())]).unwrap();
    let kept = std::fs::read_to_string(agent.join("auth-profiles.json")).unwrap();
    assert!(
        !kept.contains("sk-taken") && kept.contains("anthropic:me"),
        "{kept}"
    );
    assert!(!agent.join("auth-profiles.json.1.bak").exists());
    assert!(agent.join("auth-profiles.json.2.bak").exists());
}

/// The keys OpenClaw's onboarding keeps in its agents' auth profiles
/// are named by their provider's variable, each value once; a sign-in,
/// a backup file and an empty key aren't.
#[test]
fn its_profiles_keys_are_named_by_their_providers_variable() {
    let home = link_test_kit::TempDir::new("openclaw-stored");
    let root = home.join(".openclaw");
    let write = |agent: &str, name: &str, profiles: serde_json::Value| {
        let folder = root.join("agents").join(agent).join("agent");
        std::fs::create_dir_all(&folder).unwrap();
        let file = json!({"version": 1, "profiles": profiles});
        std::fs::write(folder.join(name), file.to_string()).unwrap();
    };
    let key =
        |provider: &str, key: &str| json!({"type": "api_key", "provider": provider, "key": key});
    write(
        "main",
        "auth-profiles.json",
        json!({
            "anthropic:default": key("anthropic", "sk-ant-one"),
            "anthropic:me": {"type": "oauth", "provider": "anthropic", "access": "a"},
            "openai:empty": key("openai", " "),
        }),
    );
    write(
        "ops",
        "auth-profiles.json",
        json!({"a:d": key("anthropic", "sk-ant-one")}),
    );
    write(
        "ops",
        "auth-profiles.json.1.bak",
        json!({"a:d": key("openai", "sk-old")}),
    );
    write(
        "sales",
        "auth-profiles.json",
        json!({"or": {"type": "token", "provider": "openrouter", "token": "sk-or-two"}}),
    );
    let said: serde_json::Value = serde_json::from_str(&stored(&root).unwrap()).unwrap();
    assert_eq!(
        said,
        json!({"variables": [
            {"name": "ANTHROPIC_API_KEY", "value": "sk-ant-one"},
            {"name": "OPENROUTER_API_KEY", "value": "sk-or-two"},
        ]})
    );
    let none = link_test_kit::TempDir::new("openclaw-stored-none");
    assert_eq!(stored(&none).unwrap(), r#"{"variables":[]}"#);
}

/// A change to what OpenClaw is never told (an address holding a start's
/// own secret, a key, the spec) leaves configure skipped; one to what it
/// is told doesn't.
#[test]
fn only_what_openclaw_is_told_decides_whether_it_is_configured() {
    let prefix = link_test_kit::TempDir::new("openclaw-told");
    let read = |mut settings: serde_json::Value| {
        settings["files"] = "/work".into();
        told(&serde_json::from_value(settings).unwrap(), &prefix).unwrap()
    };
    let start = |secret: &str, rounds: u32| {
        let at = |name: &str| format!("http://127.0.0.1:40781/{secret}/{name}");
        read(json!({
            "actions": {"urls": {"model": at("model")}, "actions": ["model chat"]},
            "endpoint_key": secret,
            "tools": {"kit": at("mcp/kit")},
            "tool_marks": [{"endpoint": at("mcp/kit"), "digest": "0", "whole": true}],
            "spec": {"turns": {"rounds": rounds}},
            "model": {
                "provider": "anthropic",
                "name": "claude",
                "api_key": secret,
                "base_url": at("model"),
                "actions_url": at("model"),
            },
        }))
    };
    let before = start("first-secret", 8);
    assert_eq!(before, start("rotated-secret", 9));
    assert!(
        !String::from_utf8(before.clone())
            .unwrap()
            .contains("first-secret")
    );
    let model = read(json!({"model": {"provider": "anthropic", "name": "other"}}));
    assert_ne!(before, model);
    // OpenClaw is told what Link knows of OpenRouter's model.
    let routed = |window: u32, price: f64| {
        read(json!({
            "model": {"provider": "openrouter", "name": "example/one", "base_url": "http://127.0.0.1:1"},
            "model_facts": {"name": "example/one", "window": window, "price": {"input": price, "output": 1.0}},
        }))
    };
    assert_eq!(routed(200_000, 1.0), routed(200_000, 2.0));
    assert_ne!(routed(200_000, 1.0), routed(400_000, 1.0));
}

/// The agent's own denials stay, its native cron tool added once.
#[test]
fn its_cron_tool_is_denied_beside_the_agent_s_own_denials() {
    let prefix = link_test_kit::TempDir::new("openclaw-denied");
    assert_eq!(denied(&prefix).unwrap(), ["cron"]);
    std::fs::write(
        prefix.join("openclaw.json"),
        r#"{"tools": {"deny": ["exec", "cron", 7]}}"#,
    )
    .unwrap();
    assert_eq!(denied(&prefix).unwrap(), ["exec", "cron"]);
    std::fs::write(
        prefix.join("openclaw.json"),
        r#"{"tools": {"deny": ["exec"]}}"#,
    )
    .unwrap();
    assert_eq!(denied(&prefix).unwrap(), ["exec", "cron"]);
}

#[test]
fn config_sections() {
    let settings = Settings {
        actions: Default::default(),
        files: "/Users/me/Link".into(),
        agent: None,
        data: None,
        model: harness::Model {
            provider: "anthropic".into(),
            api_key: "sk-ant-secret".to_string().into(),
            ..Default::default()
        },
        telegram: Some(harness::Telegram {
            bot_token: "123:secret".to_string().into(),
            allowed_users: vec![42],
            api_root: None,
        }),
        slack: None,
        discord: None,
        signal: None,
        endpoint_key: None,
        store: None,
        storage: None,
        tools: Default::default(),
        read_sources: Vec::new(),
        tool_marks: Vec::new(),
        memory: None,
        allowed: Vec::new(),
        unsandboxed: false,
        proxied: true,
        spec: None,
        identity: None,
        remembered: None,
        leaving: false,
        defaults: Vec::new(),
        model_facts: None,
        fallback: None,
        fallback_facts: None,
        environment: None,
        connections: Default::default(),
    };
    let sections = sections(&settings, Path::new("/Users/me/.openclaw")).unwrap();
    let all = serde_json::to_string(&sections).unwrap();
    // Keys stay out of the config (and off command lines).
    assert!(!all.contains("secret"), "{all}");
    let get = |name| sections.iter().find(|(k, _)| *k == name).unwrap().1.clone();
    // The gateway's token too: OpenClaw reads it from its `.env`.
    assert_eq!(
        get("gateway")["auth"]["token"],
        "${LNK_OPENCLAW_GATEWAY_TOKEN}"
    );
    assert!(get("agents.defaults").get("model").is_none());
    // Link's bridge carries Telegram, given or not.
    assert_eq!(get("channels.telegram"), json!({"enabled": false}));
    assert_eq!(get("cron"), json!({"enabled": false}));
    assert_eq!(
        get("tools"),
        json!({"deny": ["cron"], "exec": {"notifyOnExit": false}})
    );
    assert_eq!(
        get("gateway")["http"]["endpoints"]["chatCompletions"]["enabled"],
        false
    );
    assert_eq!(get("gateway")["bind"], "loopback");
    assert_eq!(get("gateway")["reload"]["mode"], "off");
    assert_eq!(get("commands")["restart"], false);
    // A message sent while it works on a goal is a turn of its own, whose
    // answer reaches the chat.
    assert_eq!(get("messages.queue"), json!({"mode": "followup"}));
    // Behind its proxy, its browser is on, set every time so a yes given
    // later turns it back on.
    assert_eq!(get("browser"), json!({"enabled": true}));
    assert!(!sections.iter().any(|(k, _)| *k == "channels.slack"));
    assert!(!sections.iter().any(|(k, _)| *k == "channels.discord"));
    assert!(!sections.iter().any(|(k, _)| *k == "channels.signal"));
}

#[test]
fn each_tool_is_an_mcp_server_at_its_proxy() {
    let settings = Settings {
        memory: Some("http://127.0.0.1:40781/_link/mcp/memory-main".into()),
        ..Default::default()
    };
    let all = settings.mcp_servers();
    let servers = mcp_servers(&all);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].0, "memory");
    assert_eq!(
        servers[0].1,
        // It waits for a tool as long as Link does.
        json!({
            "url": "http://127.0.0.1:40781/_link/mcp/memory-main",
            "transport": "streamable-http",
            "requestTimeoutMs": 604_800_000,
        })
    );
    // Written into its config: OpenClaw's own, and a server of the
    // user's, stay; Link's gone one is taken out.
    let dir = link_test_kit::TempDir::new("openclaw-mcp");
    let path = dir.join("openclaw.json");
    std::fs::write(
        &path,
        r#"{"gateway":{"port":1},"mcp":{"servers":{"mine":{"url":"http://mine"},"old":{"url":"http://old"}}}}"#,
    )
    .unwrap();
    write_mcp_servers(&Kept::theirs(&path), &all, &["old".to_string()]).unwrap();
    let config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(config["gateway"]["port"], 1);
    assert_eq!(config["mcp"]["servers"]["mine"]["url"], "http://mine");
    assert_eq!(
        config["mcp"]["servers"]["memory"]["url"],
        "http://127.0.0.1:40781/_link/mcp/memory-main"
    );
    assert!(config["mcp"]["servers"].get("old").is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

/// Settings with comments, which OpenClaw reads, stay in force wherever Link
/// changes them, at a start and as the agent moves out, and are never set
/// aside.
#[test]
fn settings_with_comments_stay_in_force() {
    let home = link_test_kit::TempDir::new("openclaw-json5");
    let prefix = crate::installing::prefix_in(&home);
    std::fs::create_dir(&prefix).unwrap();
    let path = prefix.join("openclaw.json");
    let text = "{\n  // Mine.\n  tools: {deny: ['exec', 'cron',]},\n}\n";
    let put = || std::fs::write(&path, text).unwrap();
    let read =
        || -> serde_json::Value { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };
    put();
    set_aside_unread(&home).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(denied(&prefix).unwrap(), ["exec", "cron"]);
    assert!(held(&path, &["tools", "deny"]) && !held(&path, &["channels", "telegram"]));
    let settings = Settings {
        identity: Some(Default::default()),
        ..Default::default()
    };
    crate::identity::configure(&home, &settings).unwrap();
    assert_eq!(read()["tools"]["deny"], json!(["exec", "cron"]));
    assert!(read()["skills"]["load"]["extraDirs"].is_array());
    put();
    write_mcp_servers(&Kept::theirs(&path), &Default::default(), &[]).unwrap();
    assert_eq!(read()["tools"]["deny"], json!(["exec", "cron"]));
    put();
    crate::standalone::set_up(&prefix, None).unwrap();
    assert_eq!(read()["tools"]["deny"], json!(["exec"]));
}

/// Settings that can't be read are named with what to do, and stay as
/// they were: never written anew.
#[test]
fn unreadable_settings_stop_it_and_stay() {
    let home = link_test_kit::TempDir::new("openclaw-unread");
    let path = home.join("openclaw.json");
    let kept = b"mine: \xff\n";
    std::fs::write(&path, kept).unwrap();
    let said = write_mcp_servers(&Kept::theirs(&path), &Default::default(), &[])
        .expect_err("unreadable settings");
    let said = format!("{said:#}");
    assert!(said.contains(&path.display().to_string()), "{said}");
    assert!(said.contains("move it aside"), "{said}");
    assert_eq!(std::fs::read(&path).unwrap(), kept);
}

/// What isn't an agent's folder among the agents is passed over, and a
/// link to nothing where an agent keeps its keys stops no other's.
#[test]
fn keys_are_read_past_what_holds_none() {
    let root = link_test_kit::TempDir::new("stored-stray");
    let agents = root.join("agents");
    std::fs::create_dir_all(agents.join("main/agent")).unwrap();
    std::fs::create_dir_all(agents.join("away/agent")).unwrap();
    std::fs::write(agents.join(".DS_Store"), "x").unwrap();
    std::os::unix::fs::symlink(root.join("gone"), agents.join("old")).unwrap();
    std::os::unix::fs::symlink(
        root.join("gone.json"),
        agents.join("away/agent/auth-profiles.json"),
    )
    .unwrap();
    let profiles = json!({"profiles": {"a:d": {
        "type": "api_key", "provider": "anthropic", "key": "sk-kept"
    }}});
    std::fs::write(
        agents.join("main/agent/auth-profiles.json"),
        profiles.to_string(),
    )
    .unwrap();
    let said: serde_json::Value = serde_json::from_str(&stored(&root).unwrap()).unwrap();
    assert_eq!(
        said,
        json!({"variables": [{"name": "ANTHROPIC_API_KEY", "value": "sk-kept"}]})
    );
}

/// Cleaning a copy never leaves it: a linked agents' folder, agent or
/// agent's own folder keeps its files and databases as they were.
#[test]
fn cleaning_never_follows_a_linked_folder() {
    use std::os::unix::fs::symlink;
    let root = link_test_kit::TempDir::new("clean-links");
    let elsewhere = root.join("elsewhere");
    let folder = elsewhere.join("main/agent");
    std::fs::create_dir_all(&folder).unwrap();
    let profiles = json!({"profiles": {"a:d": {"type": "api_key", "key": "sk-taken"}}});
    let file = folder.join("auth-profiles.json");
    std::fs::write(&file, profiles.to_string()).unwrap();
    let database = folder.join("openclaw-agent.sqlite");
    rusqlite::Connection::open(&database)
        .unwrap()
        .execute_batch(
            "CREATE TABLE auth_profile_store (store_key TEXT PRIMARY KEY, store_json TEXT);
             INSERT INTO auth_profile_store VALUES ('primary', '{\"profiles\":{\"a\":{\"key\":\"sk-taken\"}}}');",
        )
        .unwrap();
    let before = [&file, &database].map(|f| std::fs::read(f).unwrap());
    for (n, (at, to)) in [
        (".openclaw", &elsewhere),
        (".openclaw/agents", &elsewhere),
        (".openclaw/agents/main", &elsewhere.join("main")),
        (".openclaw/agents/main/agent", &folder),
    ]
    .into_iter()
    .enumerate()
    {
        let home = root.join(format!("home-{n}"));
        let at = home.join(at);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        if n == 0 {
            symlink(&elsewhere, elsewhere.join("agents")).unwrap();
        }
        symlink(to, &at).unwrap();
        // Said as an error or passed over: never followed.
        let done = forget_values(&home, &[link_secretive::Secret::new("sk-taken".into())]);
        let now = [&file, &database].map(|f| std::fs::read(f).ok());
        assert_eq!(now, before.clone().map(Some), "{}: {done:?}", at.display());
        if n == 0 {
            std::fs::remove_file(elsewhere.join("agents")).unwrap();
        }
    }
}

/// A channel or provider that isn't in its settings is never unset:
/// OpenClaw refuses one that's missing, and each refusal was said.
#[test]
fn only_what_its_settings_hold_is_unset() {
    let home = link_test_kit::TempDir::new("openclaw-unset");
    let config = home.join("openclaw.json");
    assert!(!held(&config, &["channels", "slack"]));
    std::fs::write(&config, r#"{"channels": {"discord": {}}}"#).unwrap();
    assert!(held(&config, &["channels", "discord"]));
    assert!(!held(&config, &["channels", "slack"]));
    assert!(!held(&config, &["models", "providers", "openai"]));
}

/// Each way its settings refer to the environment's key: by its bare name,
/// by an auth profile's reference, and from a file they include.
#[test]
fn a_key_referred_to_any_way_is_said_with_where_it_goes() {
    let home = link_test_kit::TempDir::new("openclaw-referred");
    let gateway = "https://gw.example.test/v1";
    let config = serde_json::json!({
        "$include": "./more.json5",
        "models": {"providers": {"openai": {"baseUrl": gateway, "apiKey": "OPENAI_API_KEY"}}},
    });
    std::fs::write(home.join("openclaw.json"), config.to_string()).unwrap();
    let said = stored(&home).unwrap();
    assert!(said.contains(r#""variables":[]"#), "{said}");
    for part in [r#""name":"OPENAI_API_KEY""#, r#""name":"*""#, gateway] {
        assert!(said.contains(part), "{part}: {said}");
    }
}

/// Indexing many notes never holds up a start past its limit, whatever it
/// started goes with it, and one that fails says why.
#[test]
fn a_command_is_ended_at_its_limit() {
    let run = |script: &str, most| {
        run_within(
            link_secretive::process::command("sh").args(["-c", script]),
            most,
        )
        .map_err(|err| format!("{err:#}"))
    };
    let slow = run("sleep 600 & wait", Duration::from_millis(200)).unwrap_err();
    assert!(slow.contains("wasn't done"), "{slow}");
    let long = Duration::from_secs(30);
    let failed = run("echo no notes >&2; exit 3", long).unwrap_err();
    assert!(failed.contains("no notes"), "{failed}");
    assert_eq!(run("true", long), Ok(()));
}
