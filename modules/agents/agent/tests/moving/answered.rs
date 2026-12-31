//! A move whose agent answered where it went, cut before its copy where it
//! was had gone: that copy goes only once the other place says, asked
//! again, that it has the whole agent.

use super::teams_on_boxes::{MEMBERS, agent_here, company_here, journal as team_journal};
use super::*;

/// Main moved to b1, where it answered, its copy here not removed yet.
fn answered_on_b1(name: &str) -> World {
    let world = World::new(name);
    an_agent_with_files(&world);
    world.mark("never-leaves-here");
    let said = text(&world.lnk_agent(&["move", "--on", "b1", "--no-start", "--yes"]));
    world.unmark("never-leaves-here");
    let journal = std::fs::read_to_string(world.journal()).unwrap();
    assert!(journal.contains("step = \"answered\""), "{journal}\n{said}");
    assert!(world.here_has_it() && world.there_has_it(), "{said}");
    world
}

/// Team company moved to b1, where every member answered, their copies here
/// not removed yet.
fn a_team_answered_on_b1(name: &str) -> World {
    let world = World::new(name);
    company_here(&world);
    world.mark("never-leaves-here");
    let said = text(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    world.unmark("never-leaves-here");
    let journal = std::fs::read_to_string(team_journal(&world)).unwrap();
    assert!(journal.contains("step = \"answered\""), "{journal}\n{said}");
    world
}

/// Agent `name` gone from the machine whose home is `home`, as if it had
/// never been there.
fn lose(home: &std::path::Path, name: &str) {
    for part in ["Link/Safe/Agents", "Link/Agents", ".lnk/data/agents"] {
        std::fs::remove_dir_all(home.join(part).join(name)).unwrap();
    }
}

/// While the box is silent, nothing here removes the copy, whatever an
/// earlier run heard; once it answers, the move is finished.
#[test]
fn a_silent_box_keeps_the_copy_here() {
    let world = answered_on_b1("answered-silent");
    world.mark("dark-b1");
    for args in [
        &["start", "--agent", "main"][..],
        &["restart", "--agent", "main"],
        &["delete", "main", "--yes"],
        &["move", "--here", "--agent", "main", "--yes"],
    ] {
        let refused = world.lnk_agent(args);
        let said = text(&refused);
        assert!(!refused.status.success(), "{args:?}: {said}");
        assert!(world.here_has_it(), "{args:?}: {said}");
        assert!(world.journal().exists(), "{args:?}: {said}");
    }
    world.unmark("dark-b1");
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(!world.here_has_it() && world.there_has_it(), "{said}");
    assert!(!world.journal().exists(), "{said}");
}

/// The box answers and hasn't the agent: the copy here may be the last, so
/// it's kept, and started only when that's asked for.
#[test]
fn a_box_without_the_agent_keeps_the_copy_here() {
    let world = answered_on_b1("answered-absent");
    lose(&world.there, "main");
    let refused = world.lnk_agent(&["start", "--agent", "main"]);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(world.here_has_it(), "{said}");
    assert!(said.contains("isn't whole there now"), "{said}");
    assert!(
        said.contains("lnk agent start --anyway --agent main"),
        "{said}"
    );
    let said = text(&world.lnk_agent(&["start", "--anyway", "--agent", "main"]));
    assert!(world.here_has_it(), "{said}");
    assert!(!world.journal().exists(), "{said}");
}

/// A team's copies stay as one agent's does.
#[test]
fn a_silent_box_keeps_a_teams_copies_here() {
    let world = a_team_answered_on_b1("team-answered-silent");
    world.mark("dark-b1");
    for args in [
        &["start", "--agent", "main"][..],
        &["delete", "main", "--yes"],
        &["team", "move", "company", "--here"],
    ] {
        let refused = world.lnk_agent(args);
        let said = text(&refused);
        assert!(!refused.status.success(), "{args:?}: {said}");
        for name in MEMBERS {
            assert!(agent_here(&world.here, name), "{args:?}, {name}: {said}");
        }
        assert!(team_journal(&world).exists(), "{args:?}: {said}");
    }
    world.unmark("dark-b1");
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    for name in MEMBERS {
        assert!(!agent_here(&world.here, name), "{name}: {said}");
        assert!(agent_here(&world.there, name), "{name}: {said}");
    }
    assert!(!team_journal(&world).exists(), "{said}");
}

/// One member its box hasn't keeps every member's copy, until it's told to
/// start here anyway.
#[test]
fn a_member_its_box_hasnt_keeps_every_copy() {
    let world = a_team_answered_on_b1("team-answered-absent");
    lose(&world.there, "cfo");
    let refused = world.lnk_agent(&["start", "--agent", "main"]);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    for name in MEMBERS {
        assert!(agent_here(&world.here, name), "{name}: {said}");
    }
    assert!(
        said.contains("lnk agent start --anyway --agent cfo"),
        "{said}"
    );
    let said = text(&world.lnk_agent(&["start", "--anyway", "--agent", "cfo"]));
    assert!(agent_here(&world.here, "cfo"), "{said}");
    assert!(!agent_here(&world.here, "main"), "{said}");
    assert!(agent_here(&world.there, "main"), "{said}");
    assert!(!team_journal(&world).exists(), "{said}");
}

/// A team home from a box that's gone, one member lost with it: what's
/// named next starts each who came, as the team can't start without all of
/// them.
#[test]
fn a_team_home_without_a_member_names_a_start_that_works() {
    let world = World::new("team-partly-home");
    company_here(&world);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    world.mark("never-leaves-b1");
    world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]);
    let journal = team_journal(&world);
    let noted = std::fs::read_to_string(&journal).unwrap();
    write(
        &journal,
        &noted.replace("step = \"answered\"", "step = \"switched\""),
    );
    lose(&world.here, "cfo");
    world.mark("gone-b1");
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(said.contains("cfo went with"), "{said}");
    assert!(said.contains("lnk agent start --agent main"), "{said}");
    assert!(said.contains("lnk agent start --agent cmo"), "{said}");
    assert!(!said.contains("lnk agent team start company"), "{said}");
}

/// Deleting an agent an account hosts ends a move of it first: one that
/// answers on a box by now isn't deleted at the account alone.
#[test]
fn a_hosted_delete_ends_the_move_first() {
    let world = World::new("hosted-delete-moved");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(&world.root.join("host/fail-agent-left"), "not now\n");
    let said = text(&world.lnk_agent(&[
        "move",
        "--on",
        "b1",
        "--agent",
        "main",
        "--no-start",
        "--yes",
    ]));
    assert!(world.journal().exists() && world.there_has_it(), "{said}");
    world.unmark("host/fail-agent-left");
    let refused = world.lnk_agent(&["delete", "main", "--yes"]);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("main runs on your box b1"), "{said}");
    assert!(world.there_has_it(), "{said}");
    assert!(!world.journal().exists(), "{said}");
}

/// A team's start ends its move home first, cut as its box paused it:
/// started there with that move still to end, the next command here could
/// remove what then answers.
#[test]
fn a_teams_start_ends_its_move_first() {
    let world = World::new("team-start-moved");
    company_here(&world);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    world.mark("kill-at-pause");
    let said = text(&world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]));
    assert!(team_journal(&world).exists(), "{said}");
    world.unmark("kill-at-pause");
    let said = text(&world.lnk_agent(&["team", "start", "company"]));
    assert!(!team_journal(&world).exists(), "{said}");
    for name in MEMBERS {
        assert!(agent_here(&world.there, name), "{name}: {said}");
        assert!(!agent_here(&world.here, name), "{name}: {said}");
    }
}

/// An agent that arrives over a stopped copy of itself sets that aside,
/// and counts as whole, as it does over one whose removal was cut.
#[test]
fn an_arrival_keeps_the_copy_it_replaces() {
    for cut in [false, true] {
        let world = World::new("arrives-over");
        an_agent_with_files(&world);
        for part in ["Link", ".lnk/data/agents", ".lnk/safe/agents"] {
            std::fs::create_dir_all(world.there.join(part)).unwrap();
            let copied = link_test_kit::env::command("cp", &world.there)
                .arg("-a")
                .arg(world.here.join(part).join("."))
                .arg(world.there.join(part))
                .status();
            assert!(copied.unwrap().success());
        }
        write(&world.files(&world.there).join("only-there.txt"), "mine");
        if cut {
            let put_aside = world.there.join(".lnk/data/agents/move/main-2026-01-02");
            write(&put_aside.join("home/older.txt"), "older");
            let record = world.there.join("Link/Safe/Agents/main/here.toml");
            let before = std::fs::read_to_string(&record).unwrap_or("schema = 1\n".into());
            write(
                &record,
                &before.replacen(
                    "schema = 1\n",
                    "schema = 1\nput_aside = [\"main-2026-01-02\"]\n",
                    1,
                ),
            );
        }
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
        let kept = every_file(&world.there.join(".lnk/data/agents/move"));
        assert!(
            kept.keys().any(|at| at.ends_with("only-there.txt")),
            "{kept:?}"
        );
        let shown = ok(&world.lnk_agent_there(&["show", "--json"]));
        assert!(!shown.contains("\"partial\""), "{shown}");
    }
}

/// While a move of it hasn't ended, an agent's last backup isn't replaced
/// and none of its harnesses goes.
#[test]
fn a_move_keeps_a_backup_and_a_harness() {
    let world = answered_on_b1("answered-held");
    for args in [
        &["backup", "--yes"][..],
        &["harness", "delete", "--harness", "fake", "--yes"],
    ] {
        let refused = world.lnk_agent(args);
        let said = text(&refused);
        assert!(!refused.status.success(), "{args:?}: {said}");
        assert!(said.contains("its move hasn't ended"), "{args:?}: {said}");
    }
    assert!(!world.root.join("pushed").exists());
    assert!(world.agent(&world.here).exists());
}
