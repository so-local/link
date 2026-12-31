//! A switch to a harness that can't reach the agent's model. It asked every
//! question and installed for minutes before it said so, and named no way
//! there that worked (mixed games, Dec 24 2026).

use super::agents_grants::running_with_a_grant;
use super::*;

/// A harness that reaches OpenAI's models alone.
const PICKY: &str = r#"#!/bin/sh
here=$(dirname "$0")
case "$1" in
  contract) printf '{"version":1,"proxy":false,"providers":["openai"],"state":{"export":["sessions"],"import":["sessions"]},"notes":true}' ;;
  install) : > "$here/picky-installed" ;;
  configure) cat > "$HOME/configure.in" ;;
  command) printf '{"argv":["/bin/true"],"ports":[]}' ;;
  *) exit 0 ;;
esac
"#;

/// Refused before anything is asked, installed or changed, naming the one
/// command that switches and gives it a model it reaches.
#[test]
fn a_harness_that_cannot_reach_the_model_is_refused_at_once() {
    let world = World::new("unreached");
    link_test_kit::write_program(&world.bin.join("lnk-picky"), PICKY).unwrap();
    running_with_a_grant(&world);
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let before = read(&settings);

    let said = failed(&world.lnk(&["harness", "set", "picky"]));
    assert!(said.contains("lnk agent harness set picky"), "{said}");
    assert!(said.contains("--model openai/"), "{said}");
    assert!(!said.contains("Switching from"), "{said}");
    assert!(!world.bin.join("picky-installed").exists(), "{said}");
    assert_eq!(read(&settings), before, "{said}");

    // Nor a model its harness can't reach, set on the harness it's on.
    let openai = [("OPENAI_API_KEY", Path::new("sk-test-openai"))];
    let args = [
        "harness",
        "set",
        "picky",
        "--model",
        "openai/gpt-6-luna",
        "--yes",
    ];
    let switched = ok(&world.lnk_with(&args, &openai));
    assert!(world.bin.join("picky-installed").exists(), "{switched}");
    assert!(read(&settings).contains("picky"), "{switched}");
    let said = failed(&world.lnk(&["model", "set", "anthropic/claude-haiku-5-5"]));
    assert!(
        said.contains("--model anthropic/claude-haiku-5-5"),
        "{said}"
    );

    // Nor one a start names: it's left as it was.
    let before = read(&settings);
    let model = ["--model.default", "anthropic/claude-haiku-5-5"];
    let said = failed(&world.lnk(&[&["start", "--agent", "main"][..], &model[..]].concat()));
    assert!(said.contains("can't reach a model"), "{said}");
    assert_eq!(read(&settings), before, "{said}");
}

/// Said of an agent being made too, before its harness is installed or the
/// agent kept, with a create that works. It installed first, then named a
/// command that found another agent.
#[test]
fn an_agent_made_on_a_model_its_harness_cannot_reach_is_refused_at_once() {
    let world = World::new("unreached-new");
    link_test_kit::write_program(&world.bin.join("lnk-picky"), PICKY).unwrap();
    let anthropic = [("ANTHROPIC_API_KEY", Path::new("sk-ant-test-only-key"))];
    let create = ["create", "work", "--harness", "picky", "--yes"];
    let model = ["--model.default", "anthropic/claude-haiku-5-5"];
    let said = failed(&world.lnk_with(&[&create[..], &model[..]].concat(), &anthropic));
    let next = "lnk agent create work --harness picky --model.default ";
    let (_, offered) = said.split_once(next).unwrap_or_else(|| panic!("{said}"));
    assert!(offered.starts_with("openai"), "{said}");
    assert!(!world.bin.join("picky-installed").exists(), "{said}");
    assert!(
        !world.home.join("Link/Safe/Agents/work/agent.toml").exists(),
        "{said}"
    );

    // Nor its service.
    let service = ["--model.service", "anthropic"];
    let said = failed(&world.lnk(&[&create[..], &service[..]].concat()));
    assert!(said.contains("can't reach a model"), "{said}");
}

/// A module's provider is reached at its own address by the API it speaks,
/// so a harness that reaches OpenAI's reaches one that speaks it: switched
/// to, and started again on it. One that reaches only Anthropic's doesn't.
#[test]
fn a_modules_provider_is_reached_by_the_api_it_speaks() {
    let world = World::new("unreached-spoken");
    let anthropic = PICKY.replace(r#"["openai"]"#, r#"["anthropic"]"#);
    link_test_kit::write_program(&world.bin.join("lnk-picky"), PICKY).unwrap();
    link_test_kit::write_program(&world.bin.join("lnk-other"), anthropic).unwrap();
    link_test_kit::write_core(
        &world.core,
        "#!/bin/sh\n[ \"$1 $2\" = \"module list\" ] && echo '[{\"name\": \"models-example\", \
         \"installed\": true, \"answers\": [\"model.providers\"]}]'\nexit 0\n",
    )
    .unwrap();
    link_test_kit::write_program(
        &world.bin.join("lnk-models-example"),
        "#!/bin/sh\ncat > /dev/null\necho '{\"protocol\":1,\"answer\":{\"provider\":{\"link\":{\
         \"title\":\"Example Models\",\"base_url\":\"https://models.gw.example/v1\",\
         \"speaks\":\"openai\",\"key_prefix\":\"ex_key_\"}}}}'\n",
    )
    .unwrap();
    crate::common::write_agent(
        &world.home,
        "main",
        "harness = \"fake\"\n[model]\nprovider = \"link\"\nname = \"some-model\"\n",
    );
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");

    let said = failed(&world.lnk(&["harness", "set", "other", "--yes"]));
    assert!(said.contains("can't reach a model"), "{said}");
    // The switch goes on, past here to a sandbox this world has none of.
    let said = format!("{:?}", world.lnk(&["harness", "set", "picky", "--yes"]));
    assert!(said.contains("Switching from fake to picky"), "{said}");
    assert!(!said.contains("can't reach a model"), "{said}");
    std::fs::write(&settings, read(&settings).replace("\"fake\"", "\"picky\"")).unwrap();
    let said = format!("{:?}", world.lnk(&["start", "--agent", "main"]));
    assert!(said.contains("lnk sandbox wrap"), "{said}");
    assert!(!said.contains("can't reach a model"), "{said}");
}

/// OpenClaw, which of the runtimes on this machine reaches Ollama's alone,
/// installed for ten minutes before it refused a model another serves.
#[test]
fn a_runtime_here_the_harness_cannot_reach_is_refused_at_once() {
    let world = World::new("unreached-local");
    let ollama_alone = PICKY.replace(r#"["openai"]"#, r#"["anthropic","ollama"]"#);
    link_test_kit::write_program(&world.bin.join("lnk-picky"), &ollama_alone).unwrap();
    crate::common::write_agent(
        &world.home,
        "main",
        "harness = \"fake\"\n[model]\nprovider = \"local\"\nname = \"qwen3\"\nbase_url = \"http://127.0.0.1:9\"\n",
    );
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let before = read(&settings);

    let said = failed(&world.lnk(&["harness", "set", "picky", "--yes"]));
    assert!(
        said.contains("a runtime here other than Ollama") && said.contains("and Ollama's"),
        "{said}"
    );
    assert!(said.contains("--model anthropic/"), "{said}");
    // The one step that keeps the model, and needs no key.
    assert!(
        said.contains("lnk agent harness set hermes --agent main"),
        "{said}"
    );
    assert!(!world.bin.join("picky-installed").exists(), "{said}");
    assert_eq!(read(&settings), before, "{said}");
}

/// A stopped agent stays on the harness it had while the next one installs,
/// which can take minutes: a terminal closed then leaves nothing half
/// switched. It was said to be on a harness never installed, which going
/// back had to install first (seen on a Mac, Dec 28 2026).
#[test]
fn a_switch_cut_off_as_it_installs_leaves_the_agent_where_it_was() {
    let world = World::new("unreached-cut");
    let slow = PICKY.replace(
        r#": > "$here/picky-installed""#,
        r#": > "$here/picky-installed"; exec sleep 60"#,
    );
    link_test_kit::write_program(&world.bin.join("lnk-picky"), slow).unwrap();
    running_with_a_grant(&world);
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let before = read(&settings);
    let args = [
        "harness",
        "set",
        "picky",
        "--model",
        "openai/gpt-6-luna",
        "--yes",
    ];
    let openai = [("OPENAI_API_KEY", Path::new("sk-test-openai"))];
    let mut switch = world.command(&args, &openai);
    let switch = link_test_kit::ChildGroup::spawn(&mut switch).unwrap();
    link_test_kit::eventually(
        "the install begun",
        std::time::Duration::from_secs(30),
        || world.bin.join("picky-installed").exists(),
    );
    // Every program of it at once, as a killed terminal's are.
    drop(switch);
    assert_eq!(read(&settings), before);
}
