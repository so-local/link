//! A box whose Link home is this computer's own under another name (a box
//! here, a link, a mount): a move there has one place at both ends, so it
//! touches nothing.

use super::teams_on_boxes::{MEMBERS, agent_here, company_here};
use super::*;

/// What says why nothing moves between two places of one ID.
const SAME: &str = "carry the same installation ID";

/// A world whose boxes use this computer's home, by a link to it.
fn one_home(test: &str) -> World {
    let world = World::new(test);
    std::fs::remove_dir_all(&world.there).unwrap();
    std::fs::create_dir_all(&world.here).unwrap();
    std::os::unix::fs::symlink(&world.here, &world.there).unwrap();
    world
}

/// Nothing was copied, set aside, noted or readied, and `names` are here.
fn untouched(world: &World, names: &[&str]) {
    let hidden = world.here.join(".lnk");
    for gone in ["data/agents/move", "safe/agents/transfers/moved"] {
        assert!(!hidden.join(gone).exists(), "{gone}");
    }
    assert!(!world.journal().exists());
    assert!(!world.root.join("readied").exists());
    for name in names {
        assert!(agent_here(&world.here, name), "{name}");
    }
}

#[test]
fn an_agent_never_moves_to_the_home_its_in() {
    let world = one_home("one-home");
    an_agent_with_files(&world);
    let files = every_file(&world.files(&world.here));
    let moved = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    let said = text(&moved);
    assert_eq!(moved.status.code(), Some(2), "{said}");
    assert!(said.contains("main didn't move."), "{said}");
    assert!(said.contains(SAME), "{said}");
    assert!(said.contains("lnk box create <cloud>"), "{said}");
    untouched(&world, &["main"]);
    assert_eq!(every_file(&world.files(&world.here)), files);
}

/// From one box to a second name for it.
#[test]
fn an_agent_on_a_box_never_moves_to_the_same_box() {
    let world = World::new("one-home-boxes");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    world.mark("started");
    let files = every_file(&world.files(&world.there));
    let moved = world.lnk_agent(&[
        "move",
        "--on",
        "azure-1",
        "--agent",
        "main@b1",
        "--no-start",
    ]);
    let said = text(&moved);
    assert_eq!(moved.status.code(), Some(2), "{said}");
    assert!(said.contains(SAME), "{said}");
    assert!(!world.journal().exists());
    assert!(agent_here(&world.there, "main"));
    assert_eq!(every_file(&world.files(&world.there)), files);
}

#[test]
fn a_team_never_moves_to_the_home_its_in() {
    let world = one_home("one-home-team");
    company_here(&world);
    let moved = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    let said = text(&moved);
    assert_eq!(moved.status.code(), Some(2), "{said}");
    assert!(said.contains("company didn't move."), "{said}");
    assert!(said.contains(SAME), "{said}");
    untouched(&world, &MEMBERS);
}

/// Told the agent went to this very installation, as a cut move finished
/// later may say, this machine keeps its copy and says it didn't go.
#[test]
fn a_copy_never_leaves_for_its_own_home() {
    let world = World::new("one-home-left");
    an_agent_with_files(&world);
    let listed = world.lnk_agent(&["list", "--here", "--json"]);
    let listed: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let installation = listed["agents"][0]["machine"]["resource"].as_str().unwrap();
    let id = installation.strip_prefix("installation:").unwrap();
    let move_id = "0123456789abcdef0123456789abcdef";
    let left = world.lnk_agent(&[
        "-a",
        "main",
        "left",
        "--on",
        "b1",
        "--machine-id",
        id,
        "--move",
        move_id,
        "--agent-id",
        ID,
    ]);
    let said = text(&left);
    assert!(
        !left.status.success() && said.contains("it stays"),
        "{said}"
    );
    untouched(&world, &["main"]);
}

/// Two homes, one copied from the other ahead of the agent or the team
/// being made, carry one ID: neither moves, and nothing of them reaches the copy.
#[test]
fn nothing_moves_to_a_home_that_carries_the_same_id() {
    let refused = |test: &str, make: fn(&World), names: &[&str], a_move: &[&str]| {
        let world = World::new(test);
        make(&world);
        world.lnk_agent(&["list", "--here", "--json"]);
        let installation = ".lnk/safe/link/installation.toml";
        let id = std::fs::read_to_string(world.here.join(installation)).unwrap();
        write(&world.there.join(installation), &id);
        let moved = world.lnk_agent(a_move);
        let said = text(&moved);
        assert_eq!(moved.status.code(), Some(2), "{said}");
        assert!(said.contains(SAME), "{said}");
        untouched(&world, names);
        assert!(names.iter().all(|m| !agent_here(&world.there, m)));
    };
    let one = ["move", "--on", "b1", "--no-start"];
    refused("one-id", an_agent_with_files, &["main"], &one);
    let team = ["team", "move", "company", "--on", "b1", "--no-start"];
    refused("one-id-team", company_here, &MEMBERS, &team);
}

/// The refusal's next step works from there: the agent goes to a box just
/// made, the one that carries this computer's ID still listed.
#[test]
fn an_agent_goes_to_a_new_box_beside_a_copied_one() {
    let world = one_home("one-home-new-box");
    an_agent_with_files(&world);
    let refused = text(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    assert!(refused.contains("can't be told apart"), "{refused}");
    let azure = world.root.join("azure-1");
    std::fs::create_dir_all(&azure).unwrap();
    ok(&world.lnk_agent(&["move", "--cloud", "azure", "--no-start", "--yes"]));
    assert!(agent_here(&azure, "main") && !agent_here(&world.here, "main"));
}

/// An agent asked for on a box that uses this home is refused, not made
/// here and noted as there.
#[test]
fn no_agent_is_made_on_a_box_that_uses_this_home() {
    let world = one_home("one-home-create");
    an_agent_here(&world);
    let made = world.lnk_agent(&["create", "side", "--on", "b1", "--yes"]);
    let said = text(&made);
    assert_eq!(made.status.code(), Some(2), "{said}");
    assert!(said.contains("Didn't make side."), "{said}");
    assert!(said.contains(SAME), "{said}");
    untouched(&world, &["main"]);
    assert!(!agent_here(&world.here, "side"));
}

/// A box on this computer that can't run `lnk` can't hold an agent: a move
/// or a creation says so before what its harness needs is asked or granted.
#[test]
fn a_box_here_that_cant_run_lnk_is_refused_before_anything_is_asked() {
    let world = World::new("box-here");
    an_agent_here(&world);
    world.mark("sand");
    write(
        &world.bin.join("fake-needs.json"),
        r#"{"needs": [{"spec": {"network": {"mode": "host"}}, "why": "its sockets ignore the proxy"}]}"#,
    );
    for command in [
        vec!["move", "--on", "sand", "--no-start", "--yes"],
        vec!["create", "side", "--on", "sand", "--yes"],
    ] {
        let refused = world.lnk_agent(&command);
        let said = text(&refused);
        assert!(!refused.status.success(), "{said}");
        assert!(said.contains("so it can't hold an agent"), "{said}");
        assert!(!said.contains("its sockets ignore the proxy"), "{said}");
        assert!(!said.contains("Getting box"), "{said}");
    }
    untouched(&world, &["main"]);
}

/// A box made for a move that couldn't be deleted is named with what
/// deletes it, once what keeps it is dealt with.
#[test]
fn a_box_made_for_a_move_that_stays_says_how_to_end_it() {
    let world = World::new("made-box-stays");
    an_agent_here(&world);
    world.mark("stop-at-ready");
    world.mark("keeps-azure-1");
    let said = text(&world.lnk_agent(&["move", "--cloud", "azure", "--no-start"]));
    let kept = said.find("azure-1, made for this move").expect(&said);
    let told = &said[kept..];
    assert!(told.contains("run the command named there first"), "{said}");
    assert!(told.contains("lnk box delete azure-1"), "{said}");
}
