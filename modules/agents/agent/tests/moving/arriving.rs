//! A copy still being put in place where a move takes it: never taken for
//! a whole one, never started, and never landed once its move is over.

use super::teams_on_boxes::{company_here, journal, shared, team_file};
use super::*;

/// The box and this computer both stop while the box puts the agent in
/// place, whichever step they were at: what's there isn't whole, a start of
/// it there is refused, and the next start here takes the move back, the
/// whole copy here kept.
#[test]
fn a_copy_cut_as_it_arrives_is_never_taken_for_whole() {
    let mut cuts = 0;
    for step in 0.. {
        let world = World::new(&format!("cut-arriving-{step}"));
        an_agent_with_files(&world);
        write(&world.root.join("cut-arriving"), &step.to_string());
        let moved = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
        if !world.root.join("was-cut").exists() {
            ok(&moved);
            break;
        }
        cuts += 1;
        world.unmark("cut-arriving");
        let there = text(&world.lnk_agent_there(&["start"]));
        assert!(there.contains("not all of it is here"), "{step}: {there}");
        // What the refusal says to do there when this computer is lost.
        if step == 3 {
            let gone = ok(&world.lnk_agent_there(&["delete", "main", "--yes"]));
            assert!(!world.there_has_it(), "{gone}");
            let left = link_files::layout::Hidden::Moving.at(&world.there.join(".lnk"));
            assert!(!left.join(format!("{ID}.toml")).exists(), "{gone}");
        }
        // Though it runs there all the same, as one asked for by an earlier
        // Link would.
        if step != 3 {
            world.mark("runs-on-b1");
        }
        let here = text(&world.lnk_agent(&["start"]));
        assert!(world.here_has_it(), "{step}: {here}");
        assert!(!world.journal().exists(), "{step}: {here}");
        let notes = world.files(&world.here).join("notes.txt");
        assert_eq!(std::fs::read_to_string(notes).unwrap(), "from the Mac");
        assert!(!world.there_has_it(), "{step}: {here}");
        assert!(!world.files(&world.there).exists(), "{step}: {here}");
    }
    assert!(cuts > 4, "{cuts}");
}

/// The box took in all of the agent when the move was killed, and goes on
/// only once a start here took the move back: nothing of it is put in place
/// there.
#[test]
fn a_copy_slow_to_land_never_lands_once_its_move_is_over() {
    let world = World::new("slow-to-land");
    an_agent_with_files(&world);
    world.mark("slow-to-land");
    // The box's end lives on, so only the move itself is waited for.
    let mut moves = world.lnk_agent_command(&["move", "--on", "b1", "--no-start"]);
    moves
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    assert!(!moves.status().unwrap().success());
    let second = std::time::Duration::from_secs(1);
    link_test_kit::wait::eventually("all of it sent", second * 20, || {
        world.root.join("all-sent").exists()
    });
    let here = text(&world.lnk_agent(&["start"]));
    assert!(
        here.contains("nothing of it is left on your box b1"),
        "{here}"
    );
    world.mark("go-on");
    link_test_kit::wait::eventually("the box going on", second * 20, || {
        world.root.join("ended-there").exists()
    });
    let there = std::fs::read_to_string(world.root.join("said-there")).unwrap();
    assert!(world.here_has_it() && !world.there_has_it(), "{there}");
    assert!(!world.files(&world.there).exists(), "{there}");
    assert!(there.contains("that move is over"), "{there}");
    // And another move brings it there.
    world.unmark("slow-to-land");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    assert!(world.there_has_it());
}

/// The team's own folder, as slow, never lands either.
#[test]
fn a_teams_folder_slow_to_land_never_lands_once_its_move_is_over() {
    let world = World::new("slow-team");
    company_here(&world);
    world.mark("slow-team");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    let mut moves = world.lnk_agent_command(&to_b1);
    moves
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    assert!(!moves.status().unwrap().success());
    let second = std::time::Duration::from_secs(1);
    link_test_kit::wait::eventually("all of it sent", second * 20, || {
        world.root.join("all-sent").exists()
    });
    let here = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(!journal(&world).exists(), "{here}");
    world.mark("go-on");
    link_test_kit::wait::eventually("the box going on", second * 20, || {
        world.root.join("ended-there").exists()
    });
    let there = std::fs::read_to_string(world.root.join("said-there")).unwrap();
    assert!(!team_file(&world.there).exists(), "{there}");
    assert!(!shared(&world.there).exists(), "{there}");
    assert!(shared(&world.here).join("goals.md").exists());
    assert!(there.contains("that move is over"), "{there}");
}

/// A move of a team cut once its folder came, the team deleted since where
/// it was: the folder that came is the last, so it's kept.
#[test]
fn a_teams_folder_that_came_is_kept_when_the_one_it_left_is_gone() {
    let world = World::new("team-folder-came");
    company_here(&world);
    world.mark("kill-at-switch");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!world.lnk_agent(&to_b1).status.success());
    world.unmark("kill-at-switch");
    assert!(shared(&world.there).join("goals.md").exists());
    std::fs::remove_file(team_file(&world.here)).unwrap();
    std::fs::remove_dir_all(shared(&world.here)).unwrap();
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(shared(&world.there).join("goals.md").exists(), "{said}");
    assert!(team_file(&world.there).exists(), "{said}");
    assert!(!journal(&world).exists(), "{said}");
    assert!(said.contains("has none any more"), "{said}");
}

/// A move of a team that went whole, its last step cut, the team deleted
/// since where it went: its folder where it was stays there.
#[test]
fn a_teams_folder_stays_where_it_was_when_the_one_that_came_is_gone() {
    let world = World::new("team-folder-stays");
    company_here(&world);
    world.mark("never-leaves-here");
    let to_b1 = ["team", "move", "company", "--on", "b1", "--no-start"];
    assert!(!world.lnk_agent(&to_b1).status.success());
    world.unmark("never-leaves-here");
    std::fs::remove_file(team_file(&world.there)).unwrap();
    std::fs::remove_dir_all(shared(&world.there)).unwrap();
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(shared(&world.here).join("goals.md").exists(), "{said}");
    assert!(team_file(&world.here).exists(), "{said}");
    assert!(!journal(&world).exists(), "{said}");
    assert!(said.contains("has none any more"), "{said}");
}

/// A copy that half arrived and was removed by a leave cut at its very end
/// leaves nothing of its move once a start here ends it.
#[test]
fn a_copy_removed_by_a_cut_leave_leaves_nothing_of_its_move() {
    let world = World::new("cut-leave-end");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let by = "0123456789abcdef0123456789abcdef";
    write(
        &world.journal(),
        &format!(
            "schema = 1\narriving = \"{by}\"\n\n[[move]]\nname = \"main\"\nid = \"{ID}\"\n\
             move_id = \"{by}\"\nfrom = {{ kind = \"box\", name = \"b1\" }}\n\
             to = {{ kind = \"here\" }}\nstep = \"paused\"\n"
        ),
    );
    let claim = world.journal().with_extension("claim");
    write(&claim, by);
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(world.there_has_it() && !world.here_has_it(), "{said}");
    assert!(!world.journal().exists() && !claim.exists(), "{said}");
}
