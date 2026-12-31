//! What the harness is handed behind its proxy: memory, the proxy's
//! addresses, a fallback and placeholder tokens on the wire.

use super::*;

#[test]
fn behind_its_proxy_the_harness_is_handed_its_memory() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.model = Some(Model {
        provider: "anthropic".into(),
        api_key: "sk-ant-api03-secret".to_string().into(),
        ..Model::default()
    });
    agent.upstream = Some("direct".into());
    // No memory: nothing to hand it.
    assert_eq!(agent.for_harness(&Rules::new()).unwrap().memory, None);
    agent.memory = Some(DEFAULT_MEMORY.into());
    // At its proxy, behind the agent's secret.
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().memory,
        Some(format!(
            "http://127.0.0.1:{}/_link/url/{}/mcp/memory-main",
            agent.proxy_port(),
            agent.url_secret().unwrap()
        ))
    );
    // With no sandbox, at its proxy beside it, on its own port of this
    // machine's loopback.
    agent.upstream = None;
    agent.sandbox = false;
    agent.port = Some(4000);
    let port = agent.proxy_port();
    assert_eq!(port, 4000 + agent.block() - 1);
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().memory,
        Some(format!(
            "http://127.0.0.1:{port}/_link/url/{}/mcp/memory-main",
            agent.url_secret().unwrap()
        ))
    );
}

/// A sandboxed harness on the network as it is (`--network.mode host`)
/// keeps Link's tools as one with no sandbox does: its proxy beside it,
/// on its own port of this machine's loopback, serves its memory, which
/// it's handed at that address. Its own traffic isn't pointed there.
#[test]
fn on_the_network_as_it_is_the_harness_is_handed_its_memory_beside_its_proxy() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.model = Some(Model {
        provider: "anthropic".into(),
        api_key: "sk-ant-api03-secret".to_string().into(),
        ..Model::default()
    });
    agent.memory = Some(DEFAULT_MEMORY.into());
    agent.port = Some(4000);
    Grants {
        spec: link_spec::parse("[network]\nmode = \"host\"\n").unwrap(),
        ..Grants::default()
    }
    .save(agent.harness())
    .unwrap();
    assert!(agent.sandbox);
    let port = agent.proxy_port();
    assert_eq!(port, 4000 + agent.block() - 1);
    let memory = Some(format!(
        "http://127.0.0.1:{port}/_link/url/{}/mcp/memory-main",
        agent.url_secret().unwrap()
    ));
    assert_eq!(agent.memory_url(), memory);
    assert_eq!(agent.for_harness(&Rules::new()).unwrap().memory, memory);
}

#[test]
fn behind_its_proxy_the_harness_gets_the_proxys_addresses() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.upstream = Some("direct".into());
    agent.model = Some(Model {
        provider: "ollama".into(),
        name: Some("qwen3:8b".into()),
        base_url: Some("http://localhost:11434".into()),
        ..Model::default()
    });
    let model = agent.for_harness(&Rules::new()).unwrap().model;
    // On a Mac, on its proxy, behind the agent's URL secret.
    let expected = if cfg!(target_os = "macos") {
        link_model_contract::route::local_url(40781, 11434, &agent.url_secret().unwrap())
    } else {
        "http://localhost:11434".to_string()
    };
    assert_eq!(model.base_url, Some(expected));
    agent.port = Some(20200);
    let port = if cfg!(target_os = "macos") {
        20399
    } else {
        40781
    };
    assert_eq!(agent.proxy_port(), port);

    agent.model = Some(Model {
        provider: "anthropic".into(),
        api_key: "sk-ant-api03-secret".to_string().into(),
        ..Model::default()
    });
    // The agent's own choice: the harness holds the key.
    agent.wire_keys = Some(false);
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().model.api_key,
        link_secretive::Secret::from("sk-ant-api03-secret".to_string())
    );
    // A harness not shown to take the proxy's address (one from
    // outside Link) holds it unless the agent says otherwise.
    agent.wire_keys = None;
    agent.harness = Some("my-harness".into());
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().model.api_key,
        link_secretive::Secret::from("sk-ant-api03-secret".to_string())
    );
    agent.wire_keys = Some(true);
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().model.api_key,
        link_model_contract::route::placeholder(
            &agent.placeholders().unwrap(),
            &"sk-ant-api03-secret".to_string().into()
        )
    );
    // Link Harness: on the wire by default.
    agent.wire_keys = None;
    agent.harness = None;
    let model = agent.for_harness(&Rules::new()).unwrap().model;
    assert_eq!(
        model.api_key,
        link_model_contract::route::placeholder(
            &agent.placeholders().unwrap(),
            &"sk-ant-api03-secret".to_string().into()
        )
    );
    assert!(
        model
            .api_key
            .expose()
            .starts_with("sk-ant-api03-link-wire-")
    );
    assert_eq!(
        model.base_url,
        Some(format!("http://127.0.0.1:{port}/_link/model"))
    );
    // With no route of its own, still behind its proxy; on the network
    // as it is, its proxy beside it holds the key all the same.
    agent.upstream = None;
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().model.api_key,
        link_model_contract::route::placeholder(
            &agent.placeholders().unwrap(),
            &"sk-ant-api03-secret".to_string().into()
        )
    );
    Grants {
        spec: link_spec::parse("[network]\nmode = \"host\"\n").unwrap(),
        ..Grants::default()
    }
    .save(DEFAULT_HARNESS)
    .unwrap();
    assert_eq!(
        agent.for_harness(&Rules::new()).unwrap().model.api_key,
        link_model_contract::route::placeholder(
            &agent.placeholders().unwrap(),
            &"sk-ant-api03-secret".to_string().into()
        )
    );
}

#[test]
fn a_fallback_is_handed_on_the_wire_as_the_model_is() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    // A model here, and a hosted fallback: the proxy holds its key.
    agent.model = Some(Model {
        provider: "ollama".into(),
        name: Some("qwen3".into()),
        base_url: Some("http://localhost:11434".into()),
        ..Model::default()
    });
    agent.fallback = Some(Model {
        provider: "openrouter".into(),
        api_key: "sk-or-v1-secret".to_string().into(),
        name: Some("qwen/qwen3-32b".into()),
        ..Model::default()
    });
    // Its fallback's, by name: the route holds no key.
    assert_eq!(
        agent.wire_key().unwrap().unwrap().key,
        link_model_contract::route::HostedKey::Fallback
    );
    assert_eq!(agent.fallback_unwired().unwrap(), None);
    let handed = agent.for_harness(&Rules::new()).unwrap();
    // The model here as it was; the fallback at the proxy, keyless.
    assert_eq!(handed.model.provider, "ollama");
    assert!(handed.model.api_key.is_empty());
    assert_ne!(
        handed.model.base_url,
        link_model_contract::route::url("openrouter", agent.proxy_port())
    );
    let fallback = handed.fallback.unwrap();
    assert_eq!(fallback.name.as_deref(), Some("qwen/qwen3-32b"));
    assert_eq!(
        fallback.base_url,
        link_model_contract::route::url("openrouter", agent.proxy_port())
    );
    assert_eq!(
        fallback.api_key,
        link_model_contract::route::placeholder(
            &agent.placeholders().unwrap(),
            &"sk-or-v1-secret".to_string().into()
        )
    );
    assert!(
        !serde_json::to_string(&agent.for_harness(&Rules::new()).unwrap())
            .unwrap()
            .contains("sk-or-v1-secret")
    );

    // A hosted model and a fallback of another key: the proxy holds
    // one, so it's refused rather than handed to the harness.
    agent.model = Some(Model {
        provider: "anthropic".into(),
        api_key: "sk-ant-api03-secret".to_string().into(),
        ..Model::default()
    });
    assert_eq!(
        agent.wire_key().unwrap().unwrap().key,
        link_model_contract::route::HostedKey::Model
    );
    // Its reason names the command that keeps keys in the harness, `lnk
    // agent secret agent`: there is no `lnk agent keys`.
    let why = agent.fallback_unwired().unwrap().unwrap();
    assert!(why.contains("(lnk agent secret agent)"), "{why}");
    assert!(agent.for_harness(&Rules::new()).is_err());
    // Keys in the harness: both handed as they are.
    agent.wire_keys = Some(false);
    assert_eq!(agent.fallback_unwired().unwrap(), None);
    let handed = agent.for_harness(&Rules::new()).unwrap();
    assert_eq!(
        handed.fallback.unwrap().api_key,
        link_secretive::Secret::from("sk-or-v1-secret".to_string())
    );
    // None: none handed.
    agent.fallback = None;
    assert_eq!(agent.for_harness(&Rules::new()).unwrap().fallback, None);
}

#[test]
fn with_keys_on_the_wire_the_harness_holds_a_placeholder_bot_token() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.harness = Some(DEFAULT_HARNESS.into());
    agent.model = Some(Model {
        provider: "anthropic".into(),
        api_key: "sk-ant-api03-secret".to_string().into(),
        ..Model::default()
    });
    agent.connections.insert(
        "telegram".into(),
        Connection {
            settings: serde_json::json!({"bot_token": "123456:AAH-secret", "allowed_users": [42]})
                .into(),
            ..Connection::default()
        },
    );
    // Not asked for its rule: never handed as it is.
    assert!(agent.for_harness(&Rules::new()).is_err());
    assert!(agent.wire_secrets(&Rules::new(), &[]).is_err());
    let rules = bot_rules();
    let telegram = agent.for_harness(&rules).unwrap().telegram.unwrap();
    assert_eq!(
        telegram.bot_token,
        link_secret_contract::route::placeholder(
            &agent.placeholders().unwrap(),
            "telegram",
            &"123456:AAH-secret".to_string().into(),
            Some(":")
        )
    );
    assert!(!telegram.bot_token.expose().contains("secret"));
    assert_eq!(
        telegram.api_root,
        Some(link_secret_contract::route::url(
            agent.proxy_port(),
            "telegram"
        ))
    );
    let secrets = agent.wire_secrets(&rules, &[]).unwrap();
    assert_eq!(secrets.len(), 1);
    assert_eq!(
        (
            secrets[0].named.name.as_str(),
            secrets[0].value.expose().as_str()
        ),
        ("telegram", "123456:AAH-secret")
    );
    // Its route names the token, its connection's own, never holds it.
    assert_eq!(
        secrets[0].named.kept,
        link_secret_contract::route::Kept::Own(
            link_agent_identity::own::OwnSecret::Connection {
                connection: "telegram".into(),
                field: rules["telegram"].clone().unwrap().field,
            }
            .to_use()
            .unwrap()
        )
    );
    assert_eq!(
        secrets[0].named.rule,
        rules["telegram"].clone().unwrap().wire
    );
    // What its proxy checks is what its harness holds, until its next
    // start makes new ones.
    assert_eq!(secrets[0].named.placeholder, telegram.bot_token);
    agent.new_placeholders().unwrap();
    let again = agent.for_harness(&rules).unwrap().telegram.unwrap();
    assert_ne!(again.bot_token, telegram.bot_token);
    assert_eq!(
        agent.wire_secrets(&rules, &[]).unwrap()[0]
            .named
            .placeholder,
        again.bot_token
    );
    // A connection Link carries: the harness never gets it, nor its proxy.
    assert!(
        agent
            .wire_secrets(&rules, &["telegram".into()])
            .unwrap()
            .is_empty()
    );
    // A connection without a rule: the harness holds its secret.
    let unruled = Rules::from([("telegram".to_string(), None)]);
    assert!(agent.wire_secrets(&unruled, &[]).unwrap().is_empty());
    let telegram = agent.for_harness(&unruled).unwrap().telegram.unwrap();
    assert_eq!(
        telegram.bot_token,
        link_secretive::Secret::from("123456:AAH-secret".to_string())
    );
    // The agent's own choice: the harness holds it, and no rule is
    // needed.
    agent.wire_keys = Some(false);
    let telegram = agent.for_harness(&Rules::new()).unwrap().telegram.unwrap();
    assert_eq!(
        telegram.bot_token,
        link_secretive::Secret::from("123456:AAH-secret".to_string())
    );
    assert_eq!(telegram.api_root, None);
    assert!(agent.wire_secrets(&rules, &[]).unwrap().is_empty());
    // On the network as it is, its proxy beside it adds it as before.
    agent.wire_keys = None;
    Grants {
        spec: link_spec::parse("[network]\nmode = \"host\"\n").unwrap(),
        ..Grants::default()
    }
    .save(DEFAULT_HARNESS)
    .unwrap();
    assert!(!agent.wire_secrets(&rules, &[]).unwrap().is_empty());
}

/// Telegram's rule, as `lnk-telegram rule --json` gives it.
fn bot_rules() -> Rules {
    let rule = serde_json::from_value(serde_json::json!({
        "field": "bot_token",
        "root": "api_root",
        "host": "api.telegram.org",
        "paths": [
            {"prefix": "bot{secret}/", "rest": "name"},
            {"prefix": "file/bot{secret}/", "rest": "path"},
        ],
        "refuse": ["bot{secret}/setwebhook", "bot{secret}/logout", "bot{secret}/close"],
        "public": ":",
    }))
    .unwrap();
    Rules::from([("telegram".to_string(), Some(rule))])
}

#[test]
fn every_sandboxed_harness_with_network_is_behind_its_proxy() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    let harness = DEFAULT_HARNESS;
    assert!(agent.behind_proxy(harness));
    assert_eq!(agent.proxy_upstream(), "direct");
    // With its harness's need of the network as it is, its proxy beside
    // it, not behind it.
    Grants {
        spec: link_spec::parse("[network]\nmode = \"host\"\n").unwrap(),
        ..Grants::default()
    }
    .save(harness)
    .unwrap();
    assert!(!agent.behind_proxy(harness));
    assert_eq!(agent.proxy_upstream(), "direct");
    // Without network, which you took from the agent: behind its proxy
    // still, reaching no host, which serves its harness's own port and
    // carries Link's ways in, so it starts.
    Grants::default().save(harness).unwrap();
    let only_tools =
        Sandbox::parse("schema = 1\n[commands.macos]\ndeveloper_tools = true\n").unwrap();
    crate::sandbox_file::replace("main", &only_tools).unwrap();
    assert!(agent.behind_proxy(harness));
    // The agent's own network as it is: the same, on any harness.
    let host =
        Sandbox::parse("schema = 1\n[network]\nmode = \"host\"\n[internet]\nhosts = [\"*\"]\n")
            .unwrap();
    crate::sandbox_file::replace("main", &host).unwrap();
    assert!(!agent.behind_proxy("other"));
    // A route (an exit) always keeps it behind its proxy.
    agent.upstream = Some("socks5://127.0.0.1:1080".into());
    assert!(agent.behind_proxy(harness));
    assert_eq!(agent.proxy_upstream(), "socks5://127.0.0.1:1080");
    // No sandbox: a proxy beside it, whatever its spec.
    let mut open = Settings::new("main");
    open.sandbox = false;
    assert!(!open.behind_proxy(harness));
    assert_eq!(open.proxy_upstream(), "direct");
    assert!(open.keys_wired().unwrap());
}

/// Each start makes the URLs' secret new: what's handed after holds the
/// new one, and an address read before carries one no longer kept.
#[test]
fn each_start_makes_its_urls_secret_new() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.upstream = Some("direct".into());
    agent.memory = Some(DEFAULT_MEMORY.into());
    let before = agent.url_secret().unwrap();
    assert_eq!(agent.url_secret().unwrap(), before, "kept within a start");
    let read = agent.memory_url().unwrap();
    let new = agent.new_url_secret().unwrap();
    assert_ne!(new, before);
    assert_eq!(agent.url_secret().unwrap(), new);
    let now = agent.memory_url().unwrap();
    assert!(now.contains(&new) && !read.contains(&new), "{read} {now}");
}

#[test]
fn a_harness_holding_the_openrouter_key_is_refused_under_the_data_rule() {
    if !own_config() {
        return;
    }
    let mut agent = Settings::new("main");
    agent.model = Some(Model {
        provider: "openrouter".into(),
        name: Some("moonshotai/kimi-k3.1-pro".into()),
        api_key: "sk-or-secret".to_string().into(),
        ..Model::default()
    });
    // The proxy holds the key and puts the rule in each request.
    agent.wire_keys = Some(true);
    agent.data_rule_kept().unwrap();
    // The harness holds it: its requests go round the proxy.
    agent.wire_keys = Some(false);
    let said = format!("{:#}", agent.data_rule_kept().unwrap_err());
    assert!(said.contains("lnk agent secret wire"), "{said}");
    assert!(said.contains("training_allowed"), "{said}");
    // Another provider has no such route.
    agent.model.as_mut().unwrap().provider = "anthropic".into();
    agent.data_rule_kept().unwrap();
}

/// A harness holding a direct provider's key sends its prompts itself, so
/// one whose terms break the owner's rule isn't started, its fallback's
/// provider the same, until its agreement is confirmed. With the proxy
/// holding the key, each request is judged there.
#[test]
fn a_harness_holding_a_direct_providers_key_is_refused_under_zero_retention() {
    if !own_config() {
        return;
    }
    let model = |provider: &str| Model {
        provider: provider.into(),
        name: Some("m".into()),
        api_key: "sk-secret".to_string().into(),
        ..Model::default()
    };
    let rule = |agreed: &str| {
        let path = link_files::layout::Hidden::ModelPolicy.try_path().unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let filter = format!("data = \"zero_retention\"\nzero_retention_agreements = [{agreed}]");
        std::fs::write(path, format!("schema = 1\n[filter]\n{filter}\n")).unwrap();
    };
    let mut agent = Settings::new("main");
    agent.wire_keys = Some(false);
    agent.model = Some(model("anthropic"));
    agent.fallback = Some(model("openai"));
    agent.data_rule_kept().unwrap();
    rule("");
    let said = format!("{:#}", agent.data_rule_kept().unwrap_err());
    assert!(said.contains("[\"anthropic\"]"), "{said}");
    rule("\"anthropic\"");
    let said = format!("{:#}", agent.data_rule_kept().unwrap_err());
    assert!(said.contains("[\"anthropic\", \"openai\"]"), "{said}");
    rule("\"anthropic\", \"openai\"");
    agent.data_rule_kept().unwrap();
    // A gateway of the owner's own is confirmed by its host.
    agent.fallback = None;
    agent.model.as_mut().unwrap().base_url = Some("https://gw.example/v1".into());
    let said = format!("{:#}", agent.data_rule_kept().unwrap_err());
    assert!(said.contains("\"gw.example\"]"), "{said}");
    rule("\"gw.example\"");
    agent.data_rule_kept().unwrap();
    // Wired, the proxy judges each request to an address it has a route to.
    agent.wire_keys = Some(true);
    let mut at = |url: &str| {
        agent.model.as_mut().unwrap().base_url = Some(url.into());
        agent.data_rule_kept()
    };
    rule("");
    at("https://gw.example").unwrap();
    // Its harness reaches one with no route by itself: over plain HTTP, or
    // where Anthropic's clients would add a second /v1.
    for url in ["http://gw.example", "https://gw.example/v1"] {
        rule("");
        let said = format!("{:#}", at(url).unwrap_err());
        assert!(said.contains("\"gw.example\"]"), "{url}: {said}");
        rule("\"gw.example\"");
        at(url).unwrap();
    }
}
