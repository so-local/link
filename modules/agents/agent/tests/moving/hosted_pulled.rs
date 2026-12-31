//! An agent a cloud hosts, its files pulled to this computer: the agent's
//! own, never a second agent here, and deleted with it.

use super::hosted::ok_stdout;
use super::*;
#[test]
fn a_hosted_agents_files_pulled_here_are_its_own_never_a_second_agent() {
    let world = World::new("hosted-pulled");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    // Its Home's folder here, where `lnk storage pull` brings its files.
    write(
        &world.here.join("Link/Agents/main/home/work/pulled.md"),
        "pulled",
    );
    write(
        &world
            .here
            .join("Link/Agents/main/agent/skills/pulled/SKILL.md"),
        "pulled",
    );
    let mains = |world: &World| -> Vec<serde_json::Value> {
        let listed = ok_stdout(&world.lnk_agent(&["list", "--json"]));
        let listed: serde_json::Value =
            serde_json::from_str(listed.lines().last().unwrap()).unwrap();
        listed["agents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| a["name"] == "main")
            .cloned()
            .collect()
    };
    let listed = mains(&world);
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["machine"]["cloud"], true, "{listed:?}");
    // It comes back here, and once deleted, nothing of it is listed.
    let said = ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert!(said.contains("Switched in "), "{said}");
    ok(&world.lnk_agent(&["delete", "main", "--yes", "--delete-files"]));
    let listed = mains(&world);
    assert!(listed.is_empty(), "{listed:?}");
}

#[test]
fn a_hosted_agent_deleted_takes_its_files_pulled_here_with_it() {
    let world = World::new("hosted-pulled-deleted");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    let folder = world.here.join("Link/Agents/main");
    write(&folder.join("home/work/pulled.md"), "pulled");
    write(&folder.join("agent/skills/pulled/SKILL.md"), "pulled");
    let deleted = ok(&world.lnk_agent(&["delete", "main", "--yes", "--delete-files"]));
    assert!(
        deleted.contains("Removed its files pulled here"),
        "{deleted}"
    );
    // What it left here when it moved stays its days, and is said.
    let kept = format!("main-{}", link_agent::moved::date(link_agent::moved::now()));
    assert!(
        world
            .here
            .join(".lnk/data/agents/move")
            .join(&kept)
            .is_dir(),
        "{deleted}"
    );
    assert!(deleted.contains(&kept), "{deleted}");
    let listed = ok_stdout(&world.lnk_agent(&["list", "--json"]));
    let listed: serde_json::Value = serde_json::from_str(listed.lines().last().unwrap()).unwrap();
    let mains: Vec<_> = listed["agents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["name"] == "main" && a["machine"]["cloud"] != true)
        .collect();
    assert!(mains.is_empty(), "{mains:?}");
    assert!(!folder.exists(), "{}", folder.display());
}
