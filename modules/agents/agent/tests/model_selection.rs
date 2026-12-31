//! Service-first selection through the real CLI, without provider requests.

use link_test_kit::{TempDir, env};

struct Selection {
    root: TempDir,
    core: std::path::PathBuf,
}

impl Selection {
    fn new() -> Self {
        let root = TempDir::new("model-selection");
        let core = root.join("lnk");
        link_test_kit::write_core(&core, "#!/bin/sh\nprintf '[]\\n'\n").unwrap();
        Self { root, core }
    }

    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = env::command(env!("CARGO_BIN_EXE_lnk-agent"), &self.root);
        command
            .args(args)
            .env("LNK_EXE", &self.core)
            .env("LNK_SERVICES", "off");
        command
    }

    fn saved(&self) -> toml::Table {
        std::fs::read_to_string(self.root.join("Link/Safe/Agents/main/agent.toml"))
            .unwrap()
            .parse()
            .unwrap()
    }

    /// The terms of these OpenAI models, read as the owner's own facts
    /// (`facts.toml`), as Link ships none of them yet; and released today,
    /// so the six-month window never decides a test.
    fn licensed(&self, models: &[&str]) {
        let today = link_model_contract::today();
        let mut text = String::from("schema = 1\n");
        for model in models {
            text.push_str(&format!(
                "[model.\"{model}\"]\nreleased = \"{today}\"\n\
                 license = {{ name = \"mit\", source = \"the test's terms\", checked = \"{today}\" }}\n"
            ));
        }
        self.write(".lnk/safe/models/facts.toml", &text);
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }

    fn owner(&self, extra: &str) {
        crate::common::write_agent(
            &self.root,
            "main",
            &format!(
                "harness = 'link'\n[model]\nprovider = 'openai'\nname = 'gpt-6-luna'\napi_key = 'sk-proj-test-selection'\n{extra}"
            ),
        );
    }
}

#[test]
fn an_available_key_and_yes_never_answer_the_service_question() {
    let world = Selection::new();
    let output = world
        .command(&["create", "work", "--no-sandbox", "--yes"])
        .env("ANTHROPIC_API_KEY", "sk-ant-test-only-key")
        .env("HTTPS_PROXY", crate::common::UNREACHED)
        .env("NO_PROXY", "")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains("Which model service") && said.contains("--model.service"),
        "{said}"
    );
    assert!(!said.contains("What is your Anthropic API key"), "{said}");
    assert!(!world.root.join("Link/Safe/Agents/work/agent.toml").exists());
}

#[test]
fn a_level_change_uses_the_saved_service_and_pins_the_model() {
    let world = Selection::new();
    world.owner("");
    world.licensed(&["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol"]);
    let output = world.command(&["model", "set", "medium"]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let saved = world.saved();
    assert_eq!(saved["model"]["provider"].as_str(), Some("openai"));
    // The recommended model of medium's score floor, not Terra's.
    assert_eq!(saved["model"]["name"].as_str(), Some("gpt-6.2-sol"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("sk-proj-test-selection"));
}

#[test]
fn an_owner_policy_narrows_and_custom_agent_aliases_win() {
    let world = Selection::new();
    world.owner("[behavior.model.aliases]\nmedium='gpt-6-luna'\n");
    world.licensed(&["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol"]);
    world.write(
        ".lnk/safe/models/policy.toml",
        "schema=1\n[filter]\nmax_price = 7.0\n",
    );
    for (level, expected) in [("low", "gpt-6-luna"), ("medium", "gpt-6-luna")] {
        let output = world.command(&["model", "set", level]).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let saved = world.saved();
        assert_eq!(saved["model"]["name"].as_str(), Some(expected));
        assert!(
            saved["behavior"]["model"]["aliases"].get("low").is_none(),
            "generated aliases were persisted"
        );
    }
}

#[test]
fn a_policy_that_leaves_no_model_refuses_without_changing_the_agent() {
    let world = Selection::new();
    world.owner("");
    world.licensed(&["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol"]);
    world.write(
        ".lnk/safe/models/policy.toml",
        "schema=1\n[filter]\nmax_price = 0.1\n",
    );
    let before = world.saved();
    let output = world.command(&["model", "set", "low"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(world.saved(), before);
}

#[test]
fn a_maker_with_nothing_to_recommend_refuses_before_requesting_any_credential() {
    let world = Selection::new();
    world.write(
        ".lnk/safe/models/policy.toml",
        "schema=1\n[filter]\nmax_price = 0.1\n",
    );
    let output = world
        .command(&[
            "create",
            "work",
            "--no-sandbox",
            "--yes",
            "--model.service",
            "openrouter",
            "--model.maker",
            "amazon",
            "--model.level",
            "high",
        ])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains(
            "No model can be recommended through openrouter: your max_price filter matches no model"
        ),
        "{said}"
    );
    assert!(
        said.contains("--model.default") && said.contains("--model.maker"),
        "{said}"
    );
    assert!(
        !said.contains("What is your") && !said.contains("API key"),
        "{said}"
    );
    assert!(!world.root.join("Link/Safe/Agents/work/agent.toml").exists());
}

#[test]
fn an_exact_model_cannot_contradict_an_explicit_service() {
    let world = Selection::new();
    let output = world
        .command(&[
            "create",
            "work",
            "--no-sandbox",
            "--model.service",
            "openai",
            "--model.default",
            "anthropic/claude-haiku-5-5",
        ])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains("changes model service; choose a model served by openai"),
        "{said}"
    );
    assert!(!world.root.join("Link/Safe/Agents/work/agent.toml").exists());
}

#[test]
fn model_set_can_explicitly_change_a_previously_configured_service() {
    let world = Selection::new();
    world.owner("[behavior.model]\nservice='openai'\nmaker='openai'\nlevel='low'\n");
    let output = world
        .command(&["model", "set", "anthropic/claude-haiku-5-5"])
        .env("ANTHROPIC_API_KEY", "sk-ant-test-service-change")
        .env("HTTPS_PROXY", crate::common::UNREACHED)
        .env("NO_PROXY", "")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let saved = world.saved();
    assert_eq!(saved["model"]["provider"].as_str(), Some("anthropic"));
    assert_eq!(saved["model"]["name"].as_str(), Some("claude-haiku-5-5"));
    let changed = world.command(&["model", "set", "medium"]).output().unwrap();
    assert!(changed.status.success(), "{changed:?}");
    assert_eq!(
        world.saved()["model"]["provider"].as_str(),
        Some("anthropic")
    );
    assert_eq!(
        world.saved()["model"]["name"].as_str(),
        Some("claude-sonnet-5-6")
    );
}

#[test]
fn a_level_change_respects_allowed_models_before_saving() {
    let world = Selection::new();
    world.owner("[behavior.model]\nallow=['gpt-6-luna']\n");
    world.licensed(&["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol"]);
    let before = world.saved();
    let output = world.command(&["model", "set", "medium"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(world.saved(), before);
}

#[test]
fn a_new_custom_alias_keeps_its_specified_serving_service() {
    let world = Selection::new();
    let spec = world.root.join("custom.toml");
    std::fs::write(&spec, "schema=1\n[model]\nservice='openrouter'\ndefault='favorite'\n[model.aliases]\nfavorite='openai/gpt-6-luna'\n").unwrap();
    let output = world
        .command(&["create", "work", "--no-sandbox", "--spec"])
        .arg(spec)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains("What is your OpenRouter API key?") && said.contains("OPENROUTER_API_KEY"),
        "{said}"
    );
    assert!(!said.contains("What is your OpenAI API key?"), "{said}");
}

/// The refusal and the text around it for a level on OpenRouter, where
/// liquid is the one maker whose models are all guesses.
fn create_with(world: &Selection, extra: &[&str]) -> (std::process::Output, String) {
    let mut args = vec![
        "create",
        "work",
        "--no-sandbox",
        "--yes",
        "--model.service",
        "openrouter",
        "--model.level",
        "low",
    ];
    args.extend(extra);
    let output = world.command(&args).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).to_string();
    (output, said)
}

#[test]
fn a_refusal_in_an_agent_command_never_offers_the_listing_flag() {
    let world = Selection::new();
    let (output, said) = create_with(&world, &["--model.maker", "liquid"]);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains("No model can be recommended through openrouter"),
        "{said}"
    );
    assert!(!said.contains("--all"), "{said}");
    assert!(
        said.contains("--model.default") && said.contains("--model.maker"),
        "{said}"
    );
}

#[test]
fn a_maker_is_named_by_key_or_by_name_and_an_unknown_one_is_refused_by_name() {
    let world = Selection::new();
    let (_, key) = create_with(&world, &["--model.maker", "mistralai"]);
    let (_, name) = create_with(&world, &["--model.maker", "mistral"]);
    assert_eq!(key, name);
    let (output, said) = create_with(&world, &["--model.maker", "nobody"]);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("nobody") && said.contains("maker"), "{said}");
    assert!(!said.contains("your makers filter"), "{said}");
}

#[test]
fn a_maker_only_a_saved_model_names_is_no_filter() {
    let world = Selection::new();
    crate::common::write_agent(
        &world.root,
        "main",
        "harness = 'link'\n[model]\nprovider = 'openrouter'\nname = 'liquid/lfm-3-1.7b'\napi_key = 'sk-or-test-selection'\n",
    );
    let output = world.command(&["model", "set", "low"]).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(!said.contains("your filters"), "{said}");
    let saved = world.saved();
    assert!(
        !saved["model"]["name"]
            .as_str()
            .unwrap()
            .starts_with("liquid/"),
        "{saved:?}"
    );
}

fn create_on(world: &Selection, service: &str, extra: &[&str]) -> (std::process::Output, String) {
    let mut args = vec![
        "create",
        "work",
        "--no-sandbox",
        "--yes",
        "--model.service",
        service,
        "--model.level",
        "low",
    ];
    args.extend(extra);
    let output = world.command(&args).output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).to_string();
    (output, said)
}

#[test]
fn a_maker_set_in_the_specification_is_refused_like_the_flag() {
    let world = Selection::new();
    let (flag, said) = create_on(&world, "openai", &["--model.maker", "anthropic"]);
    assert_eq!(flag.status.code(), Some(2), "{said}");
    assert!(
        said.contains("maker anthropic is not served directly by openai"),
        "{said}"
    );
    // Set in the specification beside no service, the saved model's service
    // is the one asked of it.
    world.owner("[behavior.model]\nmaker='anthropic'\nlevel='low'\n");
    let output = world.command(&["model", "set", "low"]).output().unwrap();
    let set = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{set}");
    assert!(
        set.contains("No maker with key or name anthropic has models through openai."),
        "{set}"
    );
    // The service's own maker is no conflict.
    let (_, said) = create_on(&world, "openai", &["--model.maker", "OpenAI"]);
    assert!(!said.contains("No maker"), "{said}");
}

#[test]
fn a_maker_in_any_case_agrees_with_the_model_id() {
    let world = Selection::new();
    let (_, said) = create_on(
        &world,
        "openrouter",
        &[
            "--model.maker",
            "Google",
            "--model.default",
            "openrouter/google/gemini-3.5-flash-lite",
        ],
    );
    assert!(!said.contains("conflicts"), "{said}");
    let (_, said) = create_on(
        &world,
        "openai",
        &[
            "--model.maker",
            "OpenAI",
            "--model.default",
            "openai/gpt-6-luna",
        ],
    );
    assert!(!said.contains("conflicts"), "{said}");
    let (output, said) = create_on(
        &world,
        "openrouter",
        &[
            "--model.maker",
            "anthropic",
            "--model.default",
            "openrouter/google/gemini-3.5-flash-lite",
        ],
    );
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("conflicts with --model.maker"), "{said}");
}
