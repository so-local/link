//! The first start on a machine with no agent: Link Up, created
//! from the archive the agent module carries.

use super::*;

/// The first start on a machine with no agent, naming none, creates
/// `link-up` from the archive the module carries, with Link MCP, file
/// and scheduler tools on. Once a second agent is here, a start naming
/// none is refused, saying how to name one or start them all.
#[test]
fn a_first_start_creates_link_up_and_two_agents_need_a_name() {
    let world = World::new("first");
    // Created whether or not its harness then runs here: the fake honors
    // no scheduler, so the start itself may be refused.
    let started = world.start("link-up", &["start", "--harness", "fake"]);
    let said = String::from_utf8_lossy(&started.stderr);
    assert!(said.contains("link-up is your first agent"), "{said}");
    let settings = read(&world.home.join("Link/Safe/Agents/link-up/agent.toml"));
    let table: toml::Table = settings.parse().unwrap();
    for tool in ["mcp", "file", "scheduler"] {
        assert_eq!(
            table["behavior"]["tool"][tool]["enabled"].as_bool(),
            Some(true),
            "{tool}: {settings}"
        );
    }
    assert!(!world.home.join("Link/Safe/Agents/main").exists());

    ok(&world.start("second", &["create", "second", "--harness", "fake"]));
    let refused = failed(&world.start("link-up", &["start"]));
    assert!(
        refused.contains("--agent <name>") && refused.contains("--all"),
        "{refused}"
    );
}

/// A start with no terminal to ask in for its provider's key names the
/// question it would have asked and what answers it there: never only
/// that a question couldn't be asked.
#[test]
fn a_start_without_a_terminal_names_the_key_it_needs_and_how_to_give_it() {
    let world = World::new("no-terminal-key");
    let said = failed(&world.start(
        "work",
        &[
            "create",
            "work",
            "--harness",
            "fake",
            "--model.default",
            "nobody/no-such-model",
        ],
    ));
    // Its refusal's own line, which a caller keeping only that shows.
    let refusal = said
        .lines()
        .find(|line| line.starts_with('✗'))
        .unwrap_or_default();
    assert!(
        refusal.contains("What is your OpenRouter API key?"),
        "{said}"
    );
    assert!(refusal.contains("OPENROUTER_API_KEY"), "{said}");
}

/// A create with no terminal and no variable takes the key already kept on
/// this installation for the same provider, as Link Up's tool (which runs
/// `lnk` with a cleared environment) needs: nothing is asked.
#[test]
fn a_create_without_a_terminal_or_variable_takes_the_key_kept_for_its_provider() {
    let world = World::new("kept-key");
    crate::common::write_agent(
        &world.home,
        "first",
        "harness = \"fake\"\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-kept\"\n",
    );
    ok(&world.start_keyed(
        "work",
        &[
            "create",
            "work",
            "--harness",
            "fake",
            "--model.default",
            "anthropic/claude-haiku-5-5",
        ],
        false,
    ));
    let key = crate::common::kept_key(
        &world.home,
        "work",
        &link_agent_identity::own::OwnSecret::Model.to_use().unwrap(),
    );
    assert_eq!(key.as_deref(), Some("sk-ant-kept"));
}

/// A create naming no model, with no terminal and no variable, thinks with
/// the provider of the key already kept here, rather than asking which
/// model.
#[test]
fn a_create_naming_no_model_without_a_terminal_takes_the_provider_of_the_kept_key() {
    let world = World::new("kept-model");
    crate::common::write_agent(
        &world.home,
        "first",
        "harness = \"fake\"\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-kept\"\n",
    );
    ok(&world.start_keyed("work", &["create", "work", "--harness", "fake"], false));
    let key = crate::common::kept_key(
        &world.home,
        "work",
        &link_agent_identity::own::OwnSecret::Model.to_use().unwrap(),
    );
    assert_eq!(key.as_deref(), Some("sk-ant-kept"));
}
