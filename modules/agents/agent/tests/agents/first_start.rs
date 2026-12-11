//! The first start on a machine with no agent: Start Me, created
//! from the archive the agent module carries.

use super::*;

/// The first start on a machine with no agent, naming none, creates
/// `start-me` from the archive the module carries, with Link MCP, file
/// and scheduler tools on. Once a second agent is here, a start naming
/// none is refused, saying how to name one or start them all.
#[test]
fn a_first_start_creates_start_me_and_two_agents_need_a_name() {
    let world = World::new("first");
    // Created whether or not its harness then runs here: the fake honors
    // no scheduler, so the start itself may be refused.
    let started = world.start("start-me", &["start", "--harness", "fake"]);
    let said = String::from_utf8_lossy(&started.stderr);
    assert!(said.contains("start-me is your first agent"), "{said}");
    let settings = read(&world.home.join("Link/Safe/Agents/start-me/agent.toml"));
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
    let refused = failed(&world.start("start-me", &["start"]));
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
