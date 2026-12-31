use super::*;

fn anthropic(base_url: Option<&str>) -> Settings {
    Settings {
        model: harness::Model {
            provider: "anthropic".into(),
            base_url: base_url.map(str::to_string),
            api_key: "sk-ant-api03-secret".to_string().into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The model is reached at the proxy's address, in its mode that never
/// asks, and its key stays out of the settings file.
#[test]
fn the_model_is_at_the_proxy_with_its_key_out_of_the_settings() {
    let (own, key) = own_settings(&anthropic(Some("http://127.0.0.1:9/anthropic"))).unwrap();
    assert!(!own.to_string().contains("secret"));
    assert_eq!(
        key,
        link_secretive::Secret::from("sk-ant-api03-secret".to_string())
    );
    assert_eq!(
        own["env"]["ANTHROPIC_BASE_URL"],
        "http://127.0.0.1:9/anthropic"
    );
    assert_eq!(own["permissions"]["defaultMode"], "bypassPermissions");
    assert_eq!(own["model"], harness::default_model("anthropic").unwrap());
    let (own, _) = own_settings(&anthropic(None)).unwrap();
    assert!(own["env"].get("ANTHROPIC_BASE_URL").is_none());
}

/// Claude Code asks for a login where its key is empty, and a runtime on
/// this machine has none: it's given one that says so. A hosted model
/// with no key is still given none.
#[test]
fn a_model_here_needs_no_login() {
    let keyless = |provider: &str| {
        let mut settings = anthropic(Some("http://127.0.0.1:9"));
        settings.model.provider = provider.into();
        settings.model.name = Some("qwen3:8b".into());
        settings.model.api_key = String::new().into();
        own_settings(&settings).unwrap().1
    };
    for here in ["local", "ollama"] {
        assert_eq!(
            keyless(here),
            link_secretive::Secret::from("none".to_string()),
            "{here}"
        );
    }
    assert!(keyless("anthropic").is_empty());
}

#[test]
fn a_model_not_anthropic_s_is_refused() {
    let mut settings = anthropic(None);
    settings.model.provider = "openai".into();
    let err = own_settings(&settings).unwrap_err();
    assert!(err.headline.to_string().contains("Anthropic"), "{err:?}");
    assert_eq!(err.exit, Exit::Usage);
}

/// Link's keys are set, the owner's others kept, and the file is the
/// owner's alone.
#[test]
fn settings_keep_the_owner_s_own_keys() {
    use std::os::unix::fs::PermissionsExt;
    let dir = link_test_kit::TempDir::new("claude-settings");
    let path = dir.join("settings.json");
    std::fs::write(
        &path,
        r#"{"theme": "dark", "env": {"MINE": "1"}, "permissions": {"allow": ["Bash"]}}"#,
    )
    .unwrap();
    let (own, _) = own_settings(&anthropic(None)).unwrap();
    merge_json(&Kept::in_home(&dir, &path), own).unwrap();
    let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["theme"], "dark");
    assert_eq!(file["env"]["MINE"], "1");
    assert_eq!(file["env"]["DISABLE_AUTOUPDATER"], "1");
    assert_eq!(file["permissions"]["allow"], json!(["Bash"]));
    assert_eq!(file["permissions"]["defaultMode"], "bypassPermissions");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// Claude Code defers tools only for Anthropic's models: a runtime on this
/// machine is handed each one whole, and a switch back says so again.
#[test]
fn tools_are_deferred_only_for_anthropic_s_models() {
    let search = |settings: &Settings| {
        let (own, _) = own_settings(settings).unwrap();
        own["env"]["ENABLE_TOOL_SEARCH"].clone()
    };
    let mut settings = anthropic(None);
    assert_eq!(search(&settings), "true");
    settings.model.provider = "ollama".into();
    settings.model.name = Some("made-up:8b".into());
    assert_eq!(search(&settings), "false");
}

/// What its owner wrote in `CLAUDE.md` comes out as the persona; Link's
/// block doesn't.
#[test]
fn its_own_claude_md_comes_out_without_link_s_block() {
    let dir = link_test_kit::TempDir::new("claude-export");
    let root = dir.join(".lnk/data/harnesses/claude");
    let md = claude_dir(&root).join("CLAUDE.md");
    std::fs::create_dir_all(md.parent().unwrap()).unwrap();
    std::fs::write(&md, "Be brief.\n").unwrap();
    identity::write_block(&md, Some("From the spec."), None).unwrap();
    let state = export(&root).unwrap();
    let text = state.instructions.unwrap();
    assert!(text.contains("Be brief."), "{text}");
    assert!(!text.contains("From the spec."), "{text}");
}

/// On a team, `CLAUDE.md`'s Link block names its teammates, by the agent IDs
/// their messages carry, and the team's folder on disk, beside what its
/// owner wrote; off every team, the block goes and the owner's text stays.
#[test]
fn its_claude_md_names_its_team_and_teammates() {
    let dir = link_test_kit::TempDir::new("claude-team");
    let root = dir.join(".lnk/data/harnesses/claude");
    let folder = claude_dir(&root);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("CLAUDE.md"), "Be brief.\n").unwrap();
    let mut environment = harness::Environment {
        teams: vec![harness::TeamPlace {
            name: "pair".into(),
            id: "t4m9q2x7k1ab".into(),
            member: "coder".into(),
            teammates: vec![harness::Teammate {
                name: "lead".into(),
                id: "iyb8n7ls34cg".into(),
                purpose: None,
            }],
            shared: Some("/home/me/Link/Teams/pair/shared".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    environment.folders.teams.insert(
        "pair".into(),
        harness::TeamFolders {
            write: vec![harness::WHOLE.into()],
            read: vec![],
        },
    );
    let on_team = Settings {
        environment: Some(environment),
        ..Default::default()
    };
    write_instructions(&folder, &on_team).unwrap();
    let text = std::fs::read_to_string(folder.join("CLAUDE.md")).unwrap();
    for said in [
        "You're coder on team pair. Your teammates:\n- lead (agent iyb8n7ls34cg)\n",
        "you may change `/home/me/Link/Teams/pair/shared/`",
        "Be brief.",
    ] {
        assert!(text.contains(said), "{said:?} in {text}");
    }
    write_instructions(&folder, &Settings::default()).unwrap();
    let text = std::fs::read_to_string(folder.join("CLAUDE.md")).unwrap();
    assert_eq!(text, "Be brief.\n");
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

/// A switch to or from it names its conversations as left behind: it
/// carries no ASP state.
#[test]
fn a_switch_names_its_conversations_as_left_behind() {
    use link_harness_contract::harness::switching::Behind;
    let other = harness::Contract::new(true);
    assert!(
        contract()
            .left_behind(&other)
            .contains(&Behind::Conversations)
    );
    assert!(
        other
            .left_behind(&contract())
            .contains(&Behind::Conversations)
    );
    assert!(contract().state.is_empty());
}

/// Its state is one folder of the home, below `.lnk`.
#[test]
fn its_state_is_kept_below_lnk() {
    let home = std::path::Path::new("/home/me");
    assert_eq!(root_in(home), home.join(".lnk/data/harnesses/claude"));
    assert_eq!(
        super::state().include,
        vec!["~/.lnk/data/harnesses/claude".to_string()]
    );
}

#[test]
fn uninstall_accounts_for_each_home_without_creating_it() {
    let home = link_test_kit::TempDir::new("claude-uninstall-paths");
    let agent = home.join("isolated-home");
    let paths = kept_paths(&[("work".into(), agent.clone())], &home);
    for dir in [home.as_ref(), agent.as_path()] {
        assert!(paths.contains(&dir.join(".lnk/data/harnesses/claude")));
    }
    assert!(std::fs::read_dir(&*home).unwrap().next().is_none());
}

#[test]
fn node_is_unpacked_beside_where_it_goes() {
    // A rename across file systems fails (EXDEV), and the programs' folder
    // may be on another than the root.
    assert_eq!(node_aside().parent(), node_dir().parent());
}

/// The model it asks for by itself is one its contract names, which an
/// agent's list can hold, and on this machine the agent's own.
#[test]
fn its_small_model_is_the_one_its_contract_names() {
    let small = |settings: &Settings| {
        let (own, _) = own_settings(settings).unwrap();
        own["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"].clone()
    };
    let mut settings = anthropic(None);
    assert_eq!(
        contract().small_models,
        [format!("anthropic/{}", small(&settings).as_str().unwrap())]
    );
    settings.model.provider = "ollama".into();
    settings.model.name = Some("made-up:8b".into());
    assert_eq!(small(&settings), "made-up:8b");
}

/// Claude Code waits for a tool as long as Link does: neither its limit on
/// a request nor its limit on a quiet call ends one sooner.
#[test]
fn a_tool_s_own_limit_ends_its_call() {
    let (own, _) = own_settings(&anthropic(None)).unwrap();
    let patience = harness::tool_limits::PATIENCE.as_millis().to_string();
    assert_eq!(own["env"]["MCP_TOOL_TIMEOUT"], patience);
    assert_eq!(own["env"]["CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT"], "0");
}

/// A login of its own reaches nothing past Link: every model request goes
/// to the address Link sets, which each wired configure writes.
#[test]
fn a_login_of_its_own_reaches_no_provider_past_link() {
    assert!(contract().logins);
    assert_eq!(logins(), harness::logins::Logins::default());
    let settings = Settings {
        model: harness::Model {
            provider: "anthropic".into(),
            base_url: Some("http://127.0.0.1:9/proxied".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let (own, _) = own_settings(&settings).unwrap();
    assert_eq!(
        own["env"]["ANTHROPIC_BASE_URL"],
        "http://127.0.0.1:9/proxied"
    );
}

/// A session whose file is there isn't lost, whatever claude-agent-acp says
/// when Claude Code ends before it starts.
#[test]
fn a_session_is_there_while_its_file_is() {
    let claude = link_test_kit::TempDir::new("claude-sessions");
    assert!(!has_session(&claude, "one"));
    let project = claude.join("projects/-agent");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("one.jsonl"), "{}\n").unwrap();
    assert!(has_session(&claude, "one"));
    assert!(!has_session(&claude, "two"));
    // What isn't a folder can't be looked through.
    std::fs::remove_dir_all(claude.join("projects")).unwrap();
    std::fs::write(claude.join("projects"), "").unwrap();
    assert!(has_session(&claude, "one"));
}
