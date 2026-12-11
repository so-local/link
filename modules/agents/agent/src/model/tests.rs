use super::*;

#[test]
fn installing_a_local_model_lets_the_models_module_ask() {
    let args = install_args("qwen3:8b");
    assert_eq!(args, ["model", "install", "qwen3:8b"]);
    assert!(!args.contains(&"--yes"));
}

/// A model of a provider a module adds is the route's provider's, its
/// key checked against the declared prefix and never read for its
/// provider.
#[test]
fn a_declared_providers_key_is_the_routes_providers() {
    example_models();
    let route = Route::parse("link/auto").unwrap();
    let model = hosted_at(&route, &Secret::from(" ex_key_abc ".to_string())).unwrap();
    assert_eq!(model.provider, "link");
    assert_eq!(model.name.as_deref(), Some("auto"));
    assert_eq!(model.api_key.expose(), "ex_key_abc");
    assert_eq!(model.base_url, None);
    // Another provider's key never goes to its address.
    assert!(hosted_at(&route, &Secret::from("sk-proj-abc".to_string())).is_err());
    // Nor its key to OpenAI.
    let openai = Route::parse("openai/gpt-6-luna").unwrap();
    assert!(hosted_at(&openai, &Secret::from("ex_key_abc".to_string())).is_err());
}

#[test]
fn model_selection_recovery_names_the_agent_and_a_supported_command() {
    use clap::Parser;
    let actions: toml::Value = crate::navigation::navigation();
    for (action, typed) in [
        ("agent start", "lnk agent start --agent writer"),
        ("agent create", "lnk agent create writer"),
        ("agent restart", "lnk agent restart --agent writer"),
        (
            "agent harness set",
            "lnk agent harness set link --agent writer",
        ),
        ("agent team start", "lnk agent team start research"),
    ] {
        let words: Vec<_> = typed.split_whitespace().collect();
        let (mut out, _) = Out::capture(false, &words);
        let refusal = ask_model_of(
            &mut out,
            "writer",
            true,
            vec![(Value::from("qa-standin"), phrase!("on this machine"))],
        )
        .unwrap_err();
        assert_eq!(refusal.next.0.len(), 1);
        let recovery = &refusal.next.0[0].command;
        assert_eq!(
            recovery.text(),
            "lnk agent model set <model> --agent writer"
        );
        let fail: Vec<_> = actions[action]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        assert!(
            link_format::nexts::declares(&fail, recovery, &out.typed()),
            "{action}"
        );
    }
    // A refused create made no agent: the recovery makes it again.
    let words = ["lnk", "agent", "create", "writer"];
    let (mut out, _) = Out::capture(false, &words);
    let refusal = ask_model_of(
        &mut out,
        "writer",
        false,
        vec![(Value::from("qa-standin"), phrase!("on this machine"))],
    )
    .unwrap_err();
    let recovery = &refusal.next.0[0].command;
    assert_eq!(
        recovery.text(),
        "lnk agent create writer --model.default <model>"
    );
    // The name the recovery names is looked up as the command line
    // looks one up, here a stand-in finding every name.
    link_actions::cli::names(link_agent::settings::ids::KIND, |_| {
        Ok("agent:k7m2p9q4r8s3".into())
    });
    assert!(
        link_agent::cli::Cli::try_parse_from([
            "lnk-agent",
            "model",
            "set",
            "local/qa-standin",
            "--agent",
            "writer"
        ])
        .is_ok()
    );
    assert!(
        link_agent::cli::Cli::try_parse_from([
            "lnk-agent",
            "team",
            "start",
            "research",
            "--model",
            "local/qa-standin"
        ])
        .is_err()
    );
}

/// A fallback's key comes from its variable, off the command line.
#[test]
fn a_fallback_key_from_its_variable() {
    let set = |var: &str| (var == FALLBACK_CREDENTIAL).then(|| " sk-or-1 ".to_string());
    let unset = |_: &str| None;
    let empty = |_: &str| Some("  ".to_string());
    assert_eq!(fallback_key(set).unwrap().expose(), "sk-or-1");
    assert!(fallback_key(unset).is_none());
    assert!(fallback_key(empty).is_none());
}

/// A model's name on two runtimes goes to the one you added, said;
/// with neither or both yours, it's refused, naming each.
#[test]
fn a_name_two_runtimes_serve_is_yours_or_refused() {
    let runtime = |name: &str, url: &str, added: bool| Runtime {
        name: name.into(),
        base_url: url.into(),
        models: vec!["qa-standin".into(), "qwen3:8b".into()],
        added,
    };
    let ollama = runtime("Ollama", "http://localhost:11434", false);
    let yours = runtime("qa", "http://localhost:5000", true);
    let both = [ollama.clone(), yours.clone()];
    let found = find_local(&both, "qa-standin").unwrap();
    assert_eq!(found.base_url.as_deref(), Some("http://localhost:5000"));
    assert_eq!(found.provider, "local");
    let (mut out, said) = Out::capture(false, &["lnk-agent", "start"]);
    assert!(chosen_among(&mut out, &both, &found).is_ok());
    assert!(
        said.stderr().contains("takes the one you added"),
        "{}",
        said.stderr()
    );
    let found = [
        ollama.clone(),
        runtime("LM Studio", "http://localhost:1234", false),
    ];
    let picked = find_local(&found, "qa-standin").unwrap();
    let refusal = chosen_among(&mut out, &found, &picked).unwrap_err();
    let refused = refusal.headline.to_string();
    assert!(
        refused.contains("Ollama at http://localhost:11434 and LM Studio at"),
        "{refused}"
    );
    // Both yours: refused too.
    let added = [
        runtime("Ollama", "http://localhost:11434", true),
        yours.clone(),
    ];
    let picked = find_local(&added, "qa-standin").unwrap();
    assert!(chosen_among(&mut out, &added, &picked).is_err());
    let alone = [ollama];
    assert!(chosen_among(&mut out, &alone, &find_local(&alone, "qa-standin").unwrap()).is_ok());
    let actions: toml::Value = crate::navigation::navigation();
    for (action, typed) in [
        (
            "agent start",
            cmd!("lnk agent start --model.default local/qa-standin"),
        ),
        (
            "agent create",
            cmd!("lnk agent create another --model.default local/qa-standin"),
        ),
        (
            "agent restart",
            cmd!("lnk agent start --model.default local/qa-standin"),
        ),
        (
            "agent model set",
            cmd!("lnk agent model set local/qa-standin"),
        ),
    ] {
        let fail: Vec<String> = actions[action]["fail"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        for suggestion in &refusal.next.0 {
            assert!(
                link_format::nexts::declares(&fail, &suggestion.command, &typed),
                "{action} must declare its ambiguous-model refusal hint: {}",
                suggestion.command.text()
            );
        }
    }
}

#[test]
fn a_small_local_model_is_one_named_under_30_billion() {
    let model = |provider: &str, name: &str| Model {
        actions_url: None,
        provider: provider.into(),
        api_key: Secret::default(),
        name: Some(name.into()),
        base_url: None,
    };
    assert!(small_model(&model("ollama", "qwen3:8b")));
    assert!(small_model(&model("ollama", "llama3.2:3b")));
    assert!(small_model(&model("local", "qwen2.5-7b-instruct")));
    assert!(!small_model(&model("ollama", "qwen3:32b")));
    assert!(!small_model(&model("ollama", "qwen3:30b-a3b")));
    assert!(!small_model(&model("ollama", "qwen3")));
    // A hosted model isn't judged by its name.
    assert!(!small_model(&model("openrouter", "meta/llama-3-8b")));
}

#[test]
fn an_agent_whose_local_model_is_down_doesnt_start() {
    // A port that refuses: bound, and never listened on, held for the
    // test so no other test here takes it.
    let refusing = tokio::net::TcpSocket::new_v4().unwrap();
    refusing.bind(([127, 0, 0, 1], 0).into()).unwrap();
    let port = refusing.local_addr().unwrap().port();
    let local = Model {
        provider: "ollama".into(),
        name: Some("qwen3:8b".into()),
        base_url: Some(format!("http://localhost:{port}")),
        ..Default::default()
    };
    let err = model_ready(&local).unwrap_err();
    assert!(
        err.headline.to_string().contains("qwen3:8b is on Ollama")
            && err
                .next
                .0
                .iter()
                .any(|n| n.why.to_string() == "start Ollama, then run this again"),
        "{err:?}"
    );
    let hosted = Model {
        provider: "openai".into(),
        ..Default::default()
    };
    assert!(model_ready(&hosted).is_ok());
}
