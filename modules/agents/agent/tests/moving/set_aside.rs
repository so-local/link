//! What an agent's copy knew stays 30 days where the copy goes from: its
//! harness's memory and chats beside its files, never its keys, whether
//! it left, was taken back or another took its place.

use super::workspaces::put_aside;
use super::*;

const TO_B1: [&str; 4] = ["move", "--on", "b1", "--no-start"];

/// The memory of each copy put aside on machine `home`.
fn remembered(home: &Path) -> Vec<String> {
    let mut found: Vec<_> = put_aside(home)
        .iter()
        .filter_map(|at| {
            let memory = at.join("data/harnesses/fake/.fake/memory/first");
            std::fs::read_to_string(memory).ok()
        })
        .collect();
    found.sort();
    found
}

/// Main whole here and on b1, stopped, with its move taken back: b1's copy
/// is to go once it's asked, and learned something since.
fn left_on_b1(test: &str) -> World {
    let world = World::new(test);
    an_agent_with_files(&world);
    world.mark("never-leaves-here");
    world.lnk_agent(&TO_B1);
    world.unmark("never-leaves-here");
    let journal = std::fs::read_to_string(world.journal()).unwrap();
    let back = journal.replace("step = \"answered\"", "step = \"back\"");
    assert_ne!(journal, back);
    write(&world.journal(), &back);
    write(
        &world.agent(&world.there).join("memory/first"),
        "learned on b1",
    );
    world
}

/// An agent that leaves keeps what its harness knew here, without its
/// install and its keys.
#[test]
fn an_agent_that_leaves_keeps_its_memory_where_it_was() {
    let world = World::new("aside-left");
    an_agent_with_files(&world);
    let home = world.agent(&world.here);
    write(&home.join(".env"), "KEY=sk-ant-test");
    write(&home.join("bin/fake"), "its install");
    ok(&world.lnk_agent(&TO_B1));
    assert_eq!(remembered(&world.here), ["remembered"]);
    let kept = put_aside(&world.here)[0].join("data/harnesses/fake/.fake");
    assert!(!kept.join(".env").exists() && !kept.join("bin").exists());
}

/// A copy a move left on a box, started there by hand, is removed by the
/// next start here: what it learned stays on the box, and it says where.
#[test]
fn a_copy_that_worked_on_its_box_keeps_what_it_learned_there() {
    let world = left_on_b1("aside-worked");
    world.mark("runs-on-b1");
    let said = text(&world.lnk_agent(&["start"]));
    assert!(!world.there_has_it(), "{said}");
    assert_eq!(remembered(&world.there), ["learned on b1"], "{said}");
    let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("set aside there, in ~/.lnk/data/agents/move"),
        "{said}"
    );
}

/// A stopped copy another takes the place of keeps what it learned too.
#[test]
fn a_copy_replaced_keeps_what_it_learned() {
    let world = left_on_b1("aside-replaced");
    std::fs::remove_file(world.journal()).unwrap();
    // Main is no more held here for the move that's forgotten.
    world.lnk_agent(&["start"]);
    let said = ok(&world.lnk_agent(&TO_B1));
    assert_eq!(remembered(&world.there), ["learned on b1"], "{said}");
    let now = std::fs::read_to_string(world.agent(&world.there).join("memory/first"));
    assert_eq!(now.unwrap(), "remembered", "{said}");
}

/// A move taken back once it asked for the start on b1 holds the copy
/// there, so a start still at work on b1 never runs it.
#[test]
fn a_start_still_at_work_there_never_runs_a_copy_taken_back() {
    let world = World::new("start-lingers");
    an_agent_with_files(&world);
    world.mark("never-leaves-b1");
    let said = text(&world.lnk_agent(&["move", "--on", "b1", "--yes"]));
    assert!(world.here_has_it() && world.there_has_it(), "{said}");
    let claims = link_files::layout::Hidden::Moving.at(&world.there.join(".lnk"));
    assert!(claims.join(format!("{ID}.claim")).exists(), "{said}");
}

/// An agent this computer knows on a box that answers and has it isn't
/// restored here, where it would run too, until the box is gone.
#[test]
fn an_agent_on_a_box_that_answers_isnt_restored_here() {
    let world = World::new("restore-on-box");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&TO_B1));
    let restore = ["restore", "main", "--id", ID, "--yes", "--no-start"];
    let refused = world.lnk_agent(&restore);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("lnk agent move here --agent main"), "{said}");
    assert!(!world.here_has_it(), "{said}");
    // What it says to do works from there.
    ok(&world.lnk_agent(&["move", "here", "--agent", "main", "--no-start"]));
    assert!(world.here_has_it());
}
