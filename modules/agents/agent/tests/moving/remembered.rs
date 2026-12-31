//! What an agent learned on another harness, as a move takes it along.

use super::*;

/// The agent's own folder on machine `at`.
fn own(at: &Path) -> PathBuf {
    at.join("Link/Agents/main/agent")
}

/// What Link keeps of `harness` for the agent on machine `at`, as a switch
/// away from it left it: `text` in its memory, and `order` of switches.
fn left(at: &Path, harness: &str, order: u64, text: &str) {
    let kept = serde_json::json!({
        "schema": 1,
        "order": order,
        "state": {"memory": [{"path": "MEMORY.md", "text": text, "source": harness}]},
    });
    write(
        &own(at).join(format!("harnesses/{harness}.json")),
        &kept.to_string(),
    );
}

/// What the agent on machine `at` remembers from other harnesses, the
/// earliest left first.
fn remembers(at: &Path) -> Vec<(String, String)> {
    let kept = link_agent::carried::kept(&own(at)).unwrap();
    kept.into_iter()
        .map(|(harness, state)| (harness, state.memory.unwrap()[0].text.clone()))
        .collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(harness, text)| (harness.to_string(), text.to_string()))
        .collect()
}

/// What an agent learned on harnesses it left goes with it, and comes back.
#[test]
fn a_move_takes_what_the_agent_learned_on_other_harnesses() {
    let world = World::new("remembered");
    an_agent_here(&world);
    left(&world.here, "openclaw", 0, "Sam has a cat");
    left(&world.here, "hermes", 1, "Sam likes tea");
    let all = pairs(&[("openclaw", "Sam has a cat"), ("hermes", "Sam likes tea")]);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    assert_eq!(remembers(&world.there), all);
    // Each whole, where its notes say it is.
    let documents = own(&world.there).join("memory/portable/harnesses");
    let mut texts: Vec<String> = std::fs::read_dir(documents)
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    texts.sort();
    assert_eq!(texts, ["Sam has a cat", "Sam likes tea"]);
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert_eq!(remembers(&world.here), all);
}

/// An agent home without what it learned on harnesses it left, as from a
/// release that didn't carry it, has it again, before what it left since.
#[test]
fn an_agent_home_without_what_it_learned_has_it_again() {
    let world = World::new("remembered-back");
    an_agent_here(&world);
    left(&world.here, "openclaw", 0, "Sam has a cat");
    left(&world.here, "hermes", 1, "Sam likes tea");
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    std::fs::remove_dir_all(own(&world.there).join("harnesses")).unwrap();
    left(&world.there, "deepseek", 0, "Sam moved to Oslo");
    left(&world.there, "openclaw", 1, "Sam has two cats");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert_eq!(
        remembers(&world.here),
        pairs(&[
            ("hermes", "Sam likes tea"),
            ("deepseek", "Sam moved to Oslo"),
            ("openclaw", "Sam has two cats"),
        ])
    );
}
