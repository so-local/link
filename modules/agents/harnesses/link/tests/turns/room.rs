//! The window a turn fills: one known (the model's, or a `[window] max`
//! you set) that the agent's instructions and tools fill is refused in
//! Link's words; one assumed for a model nobody described is sent.

use super::*;

/// A `[window] max` the agent's instructions and tools fill leaves the
/// conversation nothing: the turn is refused in Link's words, naming the
/// smallest window that fits, and the model is never asked.
#[tokio::test]
async fn a_window_its_instructions_fill_is_refused_naming_one_that_fits() {
    let root = TempDir::new("turns-too-small");
    let (model_url, asked) = fake_model().await;
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(files.join("instructions")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    // About 2,000 tokens of standing instructions.
    std::fs::write(
        files.join("instructions/instruction.md"),
        "Be brief. ".repeat(800),
    )
    .unwrap();
    let (mut spec, defaults) = common::never_compacting();
    spec.window.get_or_insert_default().max = Some(1000);
    let defaults = defaults.into_iter().filter(|k| k != "window.max").collect();
    let model = Model {
        provider: "local".into(),
        name: Some("fake".into()),
        base_url: Some(model_url),
        ..Model::default()
    };
    let config = Config {
        model,
        spec: Some(spec),
        defaults,
        ..Config::default()
    };
    keep_config(&home, &files, config);
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let harness = Harness::new(agents.clone(), Arc::new(Files::new(agents))).unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let (pieces, _) = tokio::sync::mpsc::channel(64);
    let err = harness
        .turn(&agent, &thread, "hello", pieces)
        .await
        .unwrap_err();
    let said = format!("{err:#}");
    assert!(
        said.contains("the window, 1000 tokens, is too small"),
        "{said}"
    );
    let named: u32 = said
        .split("--window.max ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .unwrap_or_else(|| panic!("{said}"));
    assert!(named > 1000 && named.is_multiple_of(1000), "{said}");
    assert!(!said.contains("refused"), "{said}");
    assert!(asked.lock().unwrap().is_empty());
}

/// A window assumed for a model nobody described (`[window] unknown`)
/// that the agent's instructions fill is sent as it is, never refused:
/// the model may well take more than Link guessed.
#[tokio::test]
async fn an_assumed_window_its_instructions_fill_is_still_sent() {
    let root = TempDir::new("turns-assumed-small");
    let (model_url, asked) = fake_model().await;
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(files.join("instructions")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    // About 2,000 tokens of standing instructions.
    std::fs::write(
        files.join("instructions/instruction.md"),
        "Be brief. ".repeat(800),
    )
    .unwrap();
    // Link's own `[window] max`, held to a small window assumed for the
    // model, which nobody described.
    let (mut spec, defaults) = common::never_compacting();
    spec.window.get_or_insert_default().unknown = Some(1000);
    assert!(defaults.iter().any(|k| k == "window.max"));
    let config = Config {
        model: Model {
            provider: "local".into(),
            name: Some("fake".into()),
            base_url: Some(model_url),
            ..Model::default()
        },
        spec: Some(spec),
        defaults,
        ..Config::default()
    };
    keep_config(&home, &files, config);
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    let harness = Harness::new(agents.clone(), Arc::new(Files::new(agents))).unwrap();
    let thread = Thread::new("telegram:42").unwrap();
    let (pieces, _) = tokio::sync::mpsc::channel(64);
    let answer = harness
        .turn(&agent, &thread, "hello", pieces)
        .await
        .unwrap();
    assert_eq!(answer.text, "Answer 1");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].to_string().contains("hello"), "{}", asked[0]);
}
