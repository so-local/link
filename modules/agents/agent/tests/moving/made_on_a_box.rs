//! An agent made on a box from here (`lnk agent create <name> --on <box>`):
//! from its create until its delete, wherever that's typed, this computer's
//! note of it never outlives it.

use super::*;

/// `lnk agent create side --on b1`, its key in its provider's variable
/// here: what it said.
fn made_on_b1(world: &World) -> Output {
    // A harness that runs: its service is a program that does nothing.
    crate::common::write_adapter(
        &world.bin.join("lnk-plain"),
        "#!/bin/sh\n[ \"$1\" = command ] && printf '{\"argv\":[\"/bin/true\"],\"ports\":[]}'\nexit 0\n",
    )
    .unwrap();
    let files = world.there.join("Link/Agents/side/home");
    let files = files.display().to_string();
    world
        .lnk_agent_command(&[
            "create",
            "side",
            "--on",
            "b1",
            "--harness",
            "plain",
            "--model.service",
            "anthropic",
            "--no-sandbox",
            "--run.files",
            &files,
            "--yes",
        ])
        .env("ANTHROPIC_API_KEY", "sk-ant-handed")
        .env("HTTPS_PROXY", crate::common::UNREACHED)
        .env("NO_PROXY", "")
        .output()
        .unwrap()
}

#[test]
fn an_available_remote_key_never_selects_the_targets_service() {
    let world = World::new("remote-unselected-service");
    let made = world
        .lnk_agent_command(&["create", "side", "--on", "b1", "--no-sandbox", "--yes"])
        .env("ANTHROPIC_API_KEY", "sk-ant-unselected-service")
        .env("HTTPS_PROXY", crate::common::UNREACHED)
        .env("NO_PROXY", "")
        .output()
        .unwrap();
    let said = text(&made);
    assert!(!made.status.success(), "{said}");
    assert!(
        said.contains("Which model service") && said.contains("--model.service"),
        "{said}"
    );
    assert!(!on_b1(&world));
    let ran = std::fs::read_to_string(world.root.join("ran-there")).unwrap();
    assert!(
        !ran.contains("--key-on-stdin") && !ran.contains("sk-ant-unselected-service"),
        "{ran}"
    );
}

/// This computer's notes of where its agents went.
fn notes(world: &World) -> Vec<PathBuf> {
    std::fs::read_dir(world.here.join(".lnk/safe/agents/transfers/moved"))
        .map(|dir| dir.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default()
}

/// Whether box b1 has an agent named side.
fn on_b1(world: &World) -> bool {
    world.there.join("Link/Safe/Agents/side").exists()
}

/// The agents `lnk agent list --json` lists by the name `name`.
fn listed(world: &World, name: &str) -> Vec<serde_json::Value> {
    let listed = world.lnk_agent(&["list", "--json"]);
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    listed["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["name"] == name)
        .cloned()
        .collect()
}

/// `lnk box delete b1`'s question to this module: what lives only on b1.
fn held_on_b1(world: &World) -> serde_json::Value {
    held_on(world, "b1")
}

/// `lnk box delete <name>`'s question to this module: what lives only on
/// that box.
pub(super) fn held_on(world: &World, name: &str) -> serde_json::Value {
    let mut asking = world
        .lnk_agent_command(&["--link-answer", "box.held"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        &mut asking.stdin.take().unwrap(),
        serde_json::json!({"protocol": 1, "question": {"name": name, "machine_id": ""}})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    let answered = asking.wait_with_output().unwrap();
    assert!(answered.status.success(), "{}", text(&answered));
    let answered: serde_json::Value = serde_json::from_slice(&answered.stdout).unwrap();
    answered["answer"].clone()
}

/// Made on a box, its summary names the box it runs on, never "this
/// computer"; deleted from here, it's deleted on its box, and this
/// computer's note of it ends with it.
#[test]
fn an_agent_made_on_a_box_is_deleted_there_from_here() {
    let world = World::new("made-on-deleted-here");
    let made = made_on_b1(&world);
    ok(&made);
    // The box's summary names the machine as this computer says it.
    let ran = std::fs::read_to_string(world.root.join("ran-there")).unwrap();
    let create = ran
        .lines()
        .find(|l| l.contains("agent create side"))
        .unwrap();
    assert!(create.contains("--machine b1"), "{ran}");
    assert!(on_b1(&world));
    assert_eq!(notes(&world).len(), 1);
    let deleted = ok(&world.lnk_agent(&["delete", "side", "--yes"]));
    assert!(!on_b1(&world), "{deleted}");
    assert!(notes(&world).is_empty(), "{deleted}");
    assert!(deleted.contains("Removed side"), "{deleted}");
    assert!(listed(&world, "side").is_empty());
}

/// Deleted on its box, outside this computer: the box no longer holds it,
/// so `lnk box delete` isn't refused for it, and `lnk agent delete` here
/// forgets this computer's note of it, saying so.
#[test]
fn an_agent_deleted_on_its_box_is_forgotten_here() {
    let world = World::new("made-on-deleted-there");
    ok(&made_on_b1(&world));
    ok(&world.lnk_agent_there(&["delete", "side", "--yes"]));
    assert!(!on_b1(&world));
    assert_eq!(held_on_b1(&world), serde_json::json!({"lives": []}));
    let forgot = ok(&world.lnk_agent(&["delete", "side", "--yes"]));
    assert!(forgot.contains("no longer"), "{forgot}");
    assert!(notes(&world).is_empty(), "{forgot}");
    assert!(listed(&world, "side").is_empty());
}

/// Its box deleted in its cloud's console, unknown here until something
/// tries to reach it: `lnk agent delete` finds the box gone and deletes
/// the agent here, saying so, rather than refusing because the box didn't
/// answer (`agent-on-a-deleted-box`).
#[test]
fn an_agent_whose_box_was_deleted_outside_link_is_deleted_here() {
    let world = World::new("made-on-box-vanished");
    ok(&made_on_b1(&world));
    world.mark("vanished-b1");
    let deleted = ok(&world.lnk_agent(&["delete", "side", "--yes"]));
    assert!(deleted.contains("Deleted side here"), "{deleted}");
    assert!(notes(&world).is_empty(), "{deleted}");
    assert!(listed(&world, "side").is_empty());
}

/// Deleted on its box after the list learned its ID: the next list drops
/// this computer's note of it, saying so, rather than listing an agent
/// that's gone.
#[test]
fn the_list_drops_an_agent_its_box_no_longer_has() {
    let world = World::new("made-on-listed-gone");
    ok(&made_on_b1(&world));
    assert_eq!(listed(&world, "side").len(), 1);
    ok(&world.lnk_agent_there(&["delete", "side", "--yes"]));
    let said = ok(&world.lnk_agent(&["list"]));
    assert!(said.contains("no longer"), "{said}");
    assert!(notes(&world).is_empty(), "{said}");
    assert!(listed(&world, "side").is_empty());
}
