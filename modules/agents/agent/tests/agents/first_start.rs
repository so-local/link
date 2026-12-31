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
            "openrouter/nobody/no-such-model",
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

/// A kept credential answers only its service's credential question. A new
/// agent still needs an explicit service when no terminal can choose one.
#[test]
fn a_kept_key_never_selects_a_new_agents_service_without_a_terminal() {
    let world = World::new("kept-model");
    crate::common::write_agent(
        &world.home,
        "first",
        "harness = \"fake\"\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-kept\"\n",
    );
    let said = failed(&world.start_keyed("work", &["create", "work", "--harness", "fake"], false));
    assert!(
        said.contains("Which model service") && said.contains("--model.service"),
        "{said}"
    );
    assert!(!world.home.join("Link/Safe/Agents/work/agent.toml").exists());
}

impl World {
    pub(super) fn start_keyed(&self, name: &str, args: &[&str], variable: bool) -> Output {
        let files = self.agent(name).join("home").display().to_string();
        let mut args = args.to_vec();
        // Most scenarios test running agents rather than selection. Their
        // fixture chooses a service explicitly for a new, unselected agent.
        let saved = self
            .home
            .join(format!("Link/Safe/Agents/{name}/agent.toml"));
        let has_model = std::fs::read_to_string(saved)
            .ok()
            .and_then(|text| text.parse::<toml::Table>().ok())
            .is_some_and(|table| table.contains_key("model"));
        if variable && !has_model && !args.iter().any(|arg| arg.starts_with("--model")) {
            args.extend(["--model.service", "anthropic"]);
        }
        args.extend(["--foreground", "--run.files", &files]);
        if !self.sandboxed {
            args.push("--no-sandbox");
        }
        self.lnk_keyed(&args, variable)
    }
}
