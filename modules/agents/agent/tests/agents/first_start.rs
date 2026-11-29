//! The first start on a machine with no agent: Starter, created
//! from the archive the agent module carries.

use super::*;

/// The first start on a machine with no agent, naming none, creates
/// `starter` from the archive the module carries, with Link MCP, file
/// and scheduler tools on. Once a second agent is here, a start naming
/// none is refused, saying how to name one or start them all.
#[test]
fn a_first_start_creates_starter_and_two_agents_need_a_name() {
    let world = World::new("first");
    // Created whether or not its harness then runs here: the fake honors
    // no scheduler, so the start itself may be refused.
    let started = world.start("starter", &["start", "--harness", "fake"]);
    let said = String::from_utf8_lossy(&started.stderr);
    assert!(said.contains("starter is your first agent"), "{said}");
    let settings = read(&world.home.join("Link/Safe/Agents/starter/agent.toml"));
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
    let refused = failed(&world.start("starter", &["start"]));
    assert!(
        refused.contains("--agent <name>") && refused.contains("--all"),
        "{refused}"
    );
}
