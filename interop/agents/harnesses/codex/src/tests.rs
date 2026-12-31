use super::*;

fn openai(base_url: Option<&str>) -> Settings {
    Settings {
        model: harness::Model {
            provider: "openai".into(),
            base_url: base_url.map(str::to_string),
            api_key: "sk-proj-secret".to_string().into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The model is a provider of its own at the proxy's address, its key
/// read from a variable, in its mode that never asks.
#[test]
fn the_model_is_at_the_proxy_with_its_key_out_of_the_config() {
    let config = own_config(&openai(Some("http://127.0.0.1:9/openai"))).unwrap();
    let text = toml::to_string(&config).unwrap();
    assert!(!text.contains("secret"), "{text}");
    let link = &config["model_providers"]["link"];
    assert_eq!(link["base_url"].as_str(), Some("http://127.0.0.1:9/openai"));
    assert_eq!(link["env_key"].as_str(), Some(KEY_ENV));
    assert_eq!(link["wire_api"].as_str(), Some("responses"));
    assert_eq!(config["model_provider"].as_str(), Some("link"));
    assert_eq!(
        config["model"].as_str(),
        harness::default_model("openai").as_deref()
    );
    assert_eq!(config["approval_policy"].as_str(), Some("never"));
    assert_eq!(config["sandbox_mode"].as_str(), Some("danger-full-access"));
    let config = own_config(&openai(None)).unwrap();
    assert_eq!(
        config["model_providers"]["link"]["base_url"].as_str(),
        Some("https://api.openai.com/v1")
    );
    assert_eq!(
        model_key(&openai(None).model),
        link_secretive::Secret::from("sk-proj-secret".to_string())
    );
}

/// A runtime on this machine is reached at its address's `/v1`; a
/// hosted model of another provider's is refused.
#[test]
fn a_local_model_is_reached_and_anthropic_s_refused() {
    let mut settings = openai(Some("http://127.0.0.1:11434/"));
    settings.model.provider = "ollama".into();
    settings.model.name = Some("qwen3".into());
    let config = own_config(&settings).unwrap();
    assert_eq!(
        config["model_providers"]["link"]["base_url"].as_str(),
        Some("http://127.0.0.1:11434/v1")
    );
    settings.model.provider = "anthropic".into();
    let err = own_config(&settings).unwrap_err();
    assert_eq!(err.exit, Exit::Usage);
    let err = err.headline.to_string();
    assert!(err.contains("OpenAI"), "{err}");
}

/// What its owner wrote in `AGENTS.md` comes out as the persona; Link's
/// block doesn't.
#[test]
fn its_own_agents_md_comes_out_without_link_s_block() {
    let dir = link_test_kit::TempDir::new("codex-export");
    let root = dir.join(".lnk/data/harnesses/codex");
    let md = codex_dir(&root).join("AGENTS.md");
    std::fs::create_dir_all(md.parent().unwrap()).unwrap();
    std::fs::write(&md, "Be brief.\n").unwrap();
    identity::write_block(&md, Some("From the spec."), None).unwrap();
    let state = export(&root).unwrap();
    let text = state.instructions.unwrap();
    assert!(text.contains("Be brief."), "{text}");
    assert!(!text.contains("From the spec."), "{text}");
}

/// On a team, `AGENTS.md`'s Link block names its teammates, by the agent IDs
/// their messages carry, and the team's folder on disk, beside what its
/// owner wrote; off every team, the block goes and the owner's text stays.
#[test]
fn its_agents_md_names_its_team_and_teammates() {
    let dir = link_test_kit::TempDir::new("codex-team");
    let root = dir.join(".lnk/data/harnesses/codex");
    let folder = codex_dir(&root);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("AGENTS.md"), "Be brief.\n").unwrap();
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
    let text = std::fs::read_to_string(folder.join("AGENTS.md")).unwrap();
    for said in [
        "You're coder on team pair. Your teammates:\n- lead (agent iyb8n7ls34cg)\n",
        "you may change `/home/me/Link/Teams/pair/shared/`",
        "Be brief.",
    ] {
        assert!(text.contains(said), "{said:?} in {text}");
    }
    write_instructions(&folder, &Settings::default()).unwrap();
    let text = std::fs::read_to_string(folder.join("AGENTS.md")).unwrap();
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
    assert_eq!(root_in(home), home.join(".lnk/data/harnesses/codex"));
    assert_eq!(
        super::state().include,
        vec!["~/.lnk/data/harnesses/codex".to_string()]
    );
}

#[test]
fn uninstall_accounts_for_each_home_without_creating_it() {
    let home = link_test_kit::TempDir::new("codex-uninstall-paths");
    let agent = home.join("isolated-home");
    let paths = kept_paths(&[("work".into(), agent.clone())], &home);
    for dir in [home.as_ref(), agent.as_path()] {
        assert!(paths.contains(&dir.join(".lnk/data/harnesses/codex")));
    }
    assert!(std::fs::read_dir(&*home).unwrap().next().is_none());
}

#[test]
fn node_is_unpacked_beside_where_it_goes() {
    // A rename across file systems fails (EXDEV), and the programs' folder
    // may be on another than the root.
    assert_eq!(node_aside().parent(), node_dir().parent());
}

/// Codex waits for a tool as long as Link does. Its settings hold only how
/// long, for each tool a session is given: a call made without the
/// session's own address reaches nothing, and none is in the file.
#[test]
fn a_tool_s_own_limit_ends_its_call() {
    let mut settings = openai(None);
    let address = "http://127.0.0.1:9/_link/mcp/";
    settings.tools = [("gh".to_string(), format!("{address}gh"))].into();
    settings.memory = Some(format!("{address}memory-main"));
    let config = own_config(&settings).unwrap();
    let servers = config["mcp_servers"].as_table().unwrap();
    assert_eq!(servers.keys().collect::<Vec<_>>(), ["gh", "memory"]);
    for server in servers.values() {
        assert_eq!(server["url"].as_str(), Some("http://link.invalid/"));
        assert_eq!(server["tool_timeout_sec"].as_integer(), Some(604_800));
    }
    assert!(!toml::to_string(&config).unwrap().contains(address));
    assert!(
        own_config(&openai(None)).unwrap()["mcp_servers"]
            .as_table()
            .unwrap()
            .is_empty()
    );
}

/// A login of its own reaches nothing past Link: its one model provider
/// is Link's address, with a key of its own and no ask for a login.
#[test]
fn a_login_of_its_own_reaches_no_provider_past_link() {
    assert!(contract().logins);
    assert_eq!(logins(), harness::logins::Logins::default());
    let settings = Settings {
        model: harness::Model {
            provider: "openai".into(),
            base_url: Some("http://127.0.0.1:9/proxied".into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let config = own_config(&settings).unwrap();
    assert_eq!(config["model_provider"].as_str(), Some("link"));
    let providers = config["model_providers"].as_table().unwrap();
    assert_eq!(providers.len(), 1);
    let link = &providers["link"];
    assert_eq!(
        link["base_url"].as_str(),
        Some("http://127.0.0.1:9/proxied")
    );
    assert!(link["env_key"].is_str());
    assert!(link.get("requires_openai_auth").is_none());
}
