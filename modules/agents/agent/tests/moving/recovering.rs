//! A move that ends at each of its boundaries without finishing: killed
//! (the computer off, out of battery), the network dropped, the box lost
//! or gone dark. Each ends with the agent answering in one place, at once
//! or at the next `lnk agent move` or `lnk agent start` of it here.

use super::*;

impl World {
    pub(super) fn mark(&self, name: &str) {
        write(&self.root.join(name), "");
    }

    pub(super) fn unmark(&self, name: &str) {
        std::fs::remove_file(self.root.join(name)).unwrap();
    }

    pub(super) fn journal(&self) -> PathBuf {
        self.here
            .join(format!(".lnk/safe/agents/transfers/moving/{ID}.toml"))
    }

    fn paused_here(&self) -> bool {
        self.here.join(".lnk/safe/agents/main/paused").exists()
    }

    pub(super) fn here_has_it(&self) -> bool {
        self.here.join("Link/Safe/Agents/main/agent.toml").exists()
    }

    pub(super) fn there_has_it(&self) -> bool {
        self.there.join("Link/Safe/Agents/main/agent.toml").exists()
    }
}

fn said(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Killed in its copy: the agent answered here throughout, and the next
/// move goes from the start.
#[test]
fn a_move_killed_in_its_copy_moves_on_the_next_try() {
    let world = World::new("kill-copy");
    an_agent_with_files(&world);
    world.mark("kill-at-copy");
    let killed = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    assert!(!killed.status.success(), "{}", said(&killed));
    assert!(world.journal().exists());
    assert!(world.here_has_it() && !world.paused_here());
    world.unmark("kill-at-copy");
    let moved = ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    assert!(moved.contains("It was still copying"), "{moved}");
    assert!(moved.contains("main runs on your box b1 now"), "{moved}");
    assert!(world.there_has_it() && !world.here_has_it());
    assert!(!world.journal().exists());
}

/// Killed once the agent is paused for its switch: it answers nowhere
/// until the next start here, which starts it, nothing of it left on the
/// box.
#[test]
fn a_move_killed_after_its_pause_answers_here_at_the_next_start() {
    let world = World::new("kill-switch");
    an_agent_with_files(&world);
    world.mark("kill-at-switch");
    let killed = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    assert!(!killed.status.success(), "{}", said(&killed));
    assert!(world.journal().exists());
    world.unmark("kill-at-switch");
    let started = said(&world.lnk_agent(&["start"]));
    assert!(started.contains("An earlier move of main"), "{started}");
    assert!(
        started.contains("nothing of it is left on your box b1"),
        "{started}"
    );
    assert!(!world.paused_here() && !world.journal().exists());
    assert!(world.here_has_it() && !world.there_has_it());
}

/// Killed after the agent landed on the box, before this computer heard
/// it answer there: the next start here finishes the move rather than
/// start a second copy, so it answers on the box alone.
#[test]
fn a_move_killed_before_its_acknowledgement_is_finished_not_started_twice() {
    let world = World::new("kill-answer");
    world.mark("starts-there");
    an_agent_with_files(&world);
    world.mark("kill-at-answer");
    let killed = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    assert!(!killed.status.success(), "{}", said(&killed));
    assert!(world.there_has_it());
    // Finished, the move is the start's success: it says where it runs.
    let started = world.lnk_agent(&["start"]);
    let text = said(&started);
    assert!(started.status.success(), "{text}");
    assert!(
        text.contains("main is on your box b1, stopped; this computer deleted its copy"),
        "{text}"
    );
    assert!(text.contains("main runs on your box b1"), "{text}");
    assert!(!world.here_has_it() && world.there_has_it());
    assert!(
        world
            .here
            .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"))
            .exists()
    );
    assert!(!world.journal().exists());
}

/// The network dropped once the switch landed on the box: the agent
/// answers here again at once, and its stopped copy there is removed
/// once the box answers, at the next start here.
#[test]
fn a_network_drop_after_the_switch_leaves_a_stopped_copy_removed_later() {
    let world = World::new("drop-switch");
    an_agent_with_files(&world);
    world.mark("drop-after-switch");
    let failed = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    let text = said(&failed);
    assert!(!failed.status.success(), "{text}");
    assert!(
        text.contains("main answers on this computer again"),
        "{text}"
    );
    assert!(text.contains("the next lnk agent move"), "{text}");
    assert!(world.here_has_it() && !world.paused_here());
    assert!(
        world.there_has_it(),
        "the copy that landed there stays, stopped"
    );
    assert!(world.journal().exists());
    world.unmark("dark-b1");
    let started = said(&world.lnk_agent(&["start"]));
    assert!(
        started.contains("nothing of it is left on your box b1"),
        "{started}"
    );
    assert!(!world.there_has_it() && !world.journal().exists());
    assert!(world.here_has_it());
}

/// The box lost as the switch starts: the agent answers here again, and
/// nothing is left to finish.
#[test]
fn a_box_lost_in_the_switch_leaves_the_agent_answering_here() {
    let world = World::new("lost");
    an_agent_with_files(&world);
    world.mark("lose-at-switch");
    let failed = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    let text = said(&failed);
    assert!(!failed.status.success(), "{text}");
    assert!(
        text.contains("main answers on this computer again"),
        "{text}"
    );
    assert!(world.here_has_it() && !world.paused_here());
    assert!(!world.journal().exists());
}

/// The box stops answering once the agent started there: it may answer
/// there, so it stays stopped here rather than answer in both; once the
/// box answers, the next start here finds it stopped there, where it may
/// have worked since, and finishes the move: it's started there.
#[test]
fn a_box_gone_dark_after_the_start_holds_the_agent_stopped_here() {
    let world = World::new("dark");
    if !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    an_agent_with_files(&world);
    world.mark("dark-after-start");
    let failed = world.lnk_agent(&["move", "--on", "b1", "--yes"]);
    let text = said(&failed);
    assert!(!failed.status.success(), "{text}");
    assert!(text.contains("stays stopped on this computer"), "{text}");
    assert!(world.here_has_it() && world.journal().exists());
    // Asked again while the box is dark, it still holds.
    let held = world.lnk_agent(&["start"]);
    assert!(!held.status.success(), "{}", said(&held));
    assert!(world.journal().exists());
    world.unmark("dark-after-start");
    world.unmark("dark-b1");
    let started = said(&world.lnk_agent(&["start"]));
    assert!(
        started.contains("this computer deleted its copy"),
        "{started}"
    );
    assert!(!world.journal().exists());
    assert!(!world.here_has_it() && world.there_has_it());
}

/// A move that ended `back`, its stopped copy on a box gone dark, then
/// another move of the agent: the journal of the first stays beside the
/// second's, so the stopped copy is still removed once the box answers.
#[test]
fn a_move_after_one_ended_back_keeps_its_stopped_copy_to_remove() {
    let world = World::new("back-kept");
    an_agent_with_files(&world);
    world.mark("drop-after-switch");
    let failed = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
    assert!(!failed.status.success(), "{}", said(&failed));
    assert!(world.there_has_it() && world.journal().exists());
    // Moved elsewhere while the box is dark: its copy there is kept.
    let moved = ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    assert!(
        moved.contains("is removed once your box b1 answers"),
        "{moved}"
    );
    assert!(world.journal().exists(), "the back journal stays");
    assert!(world.there_has_it());
    world.unmark("dark-b1");
    // Its stopped copy on the box is listed beside it until then.
    let back = ok(&world.lnk_agent(&["move", "--here", "--agent", "main@host", "--no-start"]));
    assert!(
        back.contains("nothing of it is left on your box b1"),
        "{back}"
    );
    assert!(!world.there_has_it() && !world.journal().exists());
    assert!(world.here_has_it());
}

/// The box the agent moved to is deleted in its cloud's console: the next
/// command here says where the agent was and how to bring it back,
/// in words, never only that the box didn't answer (`move-box-went-away`).
#[test]
fn a_box_deleted_in_its_cloud_says_where_the_agent_was() {
    let world = World::new("box-gone");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    world.mark("gone-b1");
    let shown = world.lnk_agent(&["show"]);
    let text = said(&shown);
    assert!(!shown.status.success(), "{text}");
    assert!(
        text.contains("main was on your box b1, which its cloud no longer has"),
        "{text}"
    );
    assert!(text.contains("lnk agent restore --agent main"), "{text}");
    assert!(text.contains("lnk box delete b1"), "{text}");
    // Here can't tell what its bucket holds: a backup brings the agent
    // back, files pushed alone only its files (`restore-files-only-names-what-comes-back`).
    assert!(
        text.contains("when lnk agent backup saved it there"),
        "{text}"
    );
    assert!(text.contains("only its files come back"), "{text}");
}

/// Killed while it paused the agent on its box, on a move home, then the
/// same move typed again: the agent is listed on the box throughout and
/// comes home whole, never deleted on the box by a take-back meant for
/// this computer (`move-home-cut-at-pause`). Each move runs in its own
/// process group under the test's deadline, so whatever a cut move leaves
/// running ends with the test.
#[test]
fn a_move_home_killed_at_its_pause_moves_on_the_next_try() {
    let world = World::new("kill-pause-home");
    let deadline = link_test_kit::deadline::Deadline::new(
        "a move home killed at its pause",
        std::time::Duration::from_secs(120),
    );
    let move_home = || {
        deadline.output(&mut world.lnk_agent_command(&[
            "move",
            "--here",
            "--agent",
            "main",
            "--no-start",
        ]))
    };
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    world.mark("kill-at-pause");
    let killed = move_home();
    assert!(!killed.status.success(), "{}", said(&killed));
    assert!(world.journal().exists());
    assert!(world.there_has_it() && !world.here_has_it());
    world.unmark("kill-at-pause");
    let again = move_home();
    let text = said(&again);
    assert!(again.status.success(), "{text}");
    assert!(text.contains("main runs on this computer now"), "{text}");
    assert!(world.here_has_it() && !world.there_has_it(), "{text}");
    assert!(!world.journal().exists());
}

/// Killed just as it lands on its box, once the box answered and this
/// computer's copy left but before the move heard it: the agent answers on
/// the box, and every command typed next finishes the move rather than
/// refuse for good. `lnk agent left` here finishes it, never run on the
/// box, and the move home brings it back whole (`move-cut-as-it-lands`).
/// Nothing the cut move started is left running.
#[test]
fn a_move_killed_as_it_lands_finishes_on_the_next_try() {
    let world = World::new("kill-after-left");
    let deadline = link_test_kit::deadline::Deadline::new(
        "a move killed as it lands",
        std::time::Duration::from_secs(120),
    );
    let run = |args: &[&str]| deadline.output(&mut world.lnk_agent_command(args));
    an_agent_with_files(&world);
    world.mark("kill-after-left");
    let killed = run(&["move", "--on", "b1", "--no-start"]);
    assert!(!killed.status.success(), "{}", said(&killed));
    assert!(world.journal().exists(), "{}", said(&killed));
    assert!(world.there_has_it() && !world.here_has_it());
    world.unmark("kill-after-left");
    // As the person typed it: finished here, the box's copy kept.
    let left = run(&["left", "--on", "b1", "--agent", "main"]);
    let text = said(&left);
    assert!(left.status.success(), "{text}");
    assert!(
        text.contains("main is on your box b1, stopped; this computer deleted its copy"),
        "{text}"
    );
    assert!(!world.journal().exists(), "{text}");
    assert!(world.there_has_it(), "{text}");
    let home = run(&["move", "--here", "--agent", "main", "--no-start"]);
    let text = said(&home);
    assert!(home.status.success(), "{text}");
    assert!(!text.contains("Usage:"), "{text}");
    assert!(text.contains("main runs on this computer now"), "{text}");
    assert!(world.here_has_it() && !world.there_has_it(), "{text}");
    assert!(!world.journal().exists());
    // Reading another process's command line is Linux's `/proc`.
    #[cfg(target_os = "linux")]
    {
        let resuming: Vec<String> = link_test_kit::process::left_under(&world.root)
            .into_iter()
            .filter(|line| line.contains("resume --move"))
            .collect();
        assert!(resuming.is_empty(), "{resuming:?}");
    }
}

/// [`a_move_killed_as_it_lands_finishes_on_the_next_try`], the same move
/// typed again: it finishes the cut move instead of refusing, and says
/// the agent is on the box already.
#[test]
fn a_move_killed_as_it_lands_finishes_when_typed_again() {
    let world = World::new("kill-after-left-again");
    let deadline = link_test_kit::deadline::Deadline::new(
        "a move killed as it lands, typed again",
        std::time::Duration::from_secs(120),
    );
    let run = |args: &[&str]| deadline.output(&mut world.lnk_agent_command(args));
    an_agent_with_files(&world);
    world.mark("kill-after-left");
    let killed = run(&["move", "--on", "b1", "--no-start"]);
    assert!(!killed.status.success(), "{}", said(&killed));
    world.unmark("kill-after-left");
    let again = run(&["move", "--on", "b1", "--no-start"]);
    let text = said(&again);
    assert!(again.status.success(), "{text}");
    assert!(text.contains("main runs on your box b1 now"), "{text}");
    assert!(
        text.contains("main is on your box b1, stopped; this computer deleted its copy"),
        "{text}"
    );
    assert!(!text.contains("couldn't be removed"), "{text}");
    assert!(!text.contains("Usage:"), "{text}");
    assert!(!world.journal().exists(), "{text}");
    assert!(world.there_has_it() && !world.here_has_it(), "{text}");
}

/// A move cut as it lands, then each command its refusal names, typed
/// while the cut move's own `lnk agent left` here still runs: its copy
/// here was there when the command looked, and gone by the time it
/// removed it. The move finishes, never refused for a copy already gone
/// (`move-cut-as-it-lands`).
#[test]
fn a_copy_gone_while_the_move_removes_it_finishes_the_move() {
    for next in [&["move", "--on", "b1", "--no-start"][..], &["start"][..]] {
        let world = World::new("left-meanwhile");
        an_agent_with_files(&world);
        world.mark("never-leaves-here");
        let cut = world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
        assert!(said(&cut).contains("couldn't be removed"), "{}", said(&cut));
        assert!(
            world.journal().exists() && world.here_has_it(),
            "{}",
            said(&cut)
        );
        world.unmark("never-leaves-here");
        world.mark("left-meanwhile");
        let again = world.lnk_agent(next);
        let text = said(&again);
        assert!(!text.contains("couldn't be removed"), "{next:?}: {text}");
        assert!(!world.journal().exists(), "{next:?}: {text}");
        assert!(
            world.there_has_it() && !world.here_has_it(),
            "{next:?}: {text}"
        );
    }
}

/// A move that answers on the box, its copy here started again since: the
/// next move or start stops that copy by its ID, then removes it.
#[test]
fn a_copy_started_again_where_it_was_is_stopped_and_removed() {
    for next in [&["move", "--on", "b1", "--no-start"][..], &["start"][..]] {
        let world = World::new("started-again");
        an_agent_with_files(&world);
        world.mark("never-leaves-here");
        world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
        assert!(world.journal().exists() && world.here_has_it());
        world.unmark("never-leaves-here");
        let Some(running) = super::to_a_box::in_a_terminal(&world) else {
            return;
        };
        let text = said(&world.lnk_agent(next));
        assert!(!text.contains("couldn't be removed"), "{next:?}: {text}");
        assert!(!world.journal().exists(), "{next:?}: {text}");
        assert!(world.there_has_it() && !world.here_has_it(), "{text}");
        assert!(running.try_status().unwrap().is_some(), "{text}");
    }
}

/// The last step of a move fails: the agent answers on the box the move
/// made, but this computer can't delete its copy. The box is kept (it
/// holds the agent), the journal stays, and the next start here finishes
/// the move, never a second copy and never a deleted box.
#[test]
fn a_last_step_that_fails_keeps_the_box_and_the_next_start_finishes() {
    let world = World::new("last-step");
    an_agent_with_files(&world);
    world.mark("never-leaves-here");
    let moved = world.lnk_agent(&["move", "--cloud", "azure", "--no-start"]);
    let text = said(&moved);
    assert!(text.contains("couldn't be removed"), "{text}");
    assert!(
        !text.contains("deleting azure-1"),
        "the box holding the agent is never deleted: {text}"
    );
    let deleted = std::fs::read_to_string(world.root.join("deleted")).unwrap_or_default();
    assert!(!deleted.contains("azure-1"), "{deleted}");
    assert!(world.there_has_it(), "{text}");
    assert!(world.journal().exists(), "the journal stays: {text}");
    world.unmark("never-leaves-here");
    let started = world.lnk_agent(&["start"]);
    let text = said(&started);
    assert!(!text.contains("didn't finish"), "{text}");
    assert!(!world.here_has_it() && world.there_has_it(), "{text}");
    assert!(!world.journal().exists(), "{text}");
    let deleted = std::fs::read_to_string(world.root.join("deleted")).unwrap_or_default();
    assert!(!deleted.contains("azure-1"), "{deleted}");
}

/// The last step of a move fails, then the box it went to is gone, from
/// its cloud or from this computer's boxes: the copy here is the last, so
/// whatever ends the move keeps it, saying what's lost.
#[test]
fn the_last_copy_is_kept_when_its_box_is_gone() {
    for gone in ["gone-b1", "lost-b1", "vanished-b1"] {
        for command in [&["start"][..], &["restart"], &["move", "--on", "b2"]] {
            let world = World::new("last-copy");
            an_agent_with_files(&world);
            world.mark("never-leaves-here");
            world.lnk_agent(&["move", "--on", "b1", "--no-start"]);
            assert!(world.journal().exists());
            world.unmark("never-leaves-here");
            world.mark(gone);
            let text = said(&world.lnk_agent(command));
            assert!(world.here_has_it(), "{gone}, {command:?}: {text}");
            assert!(!world.journal().exists(), "{gone}, {command:?}: {text}");
            assert!(
                text.contains("What it did there since is lost"),
                "{gone}, {command:?}: {text}"
            );
            assert!(
                !text.contains("answers on your box b1"),
                "{gone}, {command:?}: {text}"
            );
        }
    }
}

/// Main home from b1, the move killed once it landed here and before its
/// start: whole in both places, stopped.
fn landed_home(name: &str) -> World {
    let world = World::new(name);
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    write(&world.root.join("never-leaves-b1"), "not now\n");
    world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]);
    world.unmark("never-leaves-b1");
    assert!(world.here_has_it() && world.there_has_it());
    let noted = std::fs::read_to_string(world.journal()).unwrap();
    let cut = noted
        .replace("step = \"answered\"", "step = \"switched\"")
        .replace("no_start = true\n", "");
    assert_ne!(cut, noted);
    write(&world.journal(), &cut);
    world
}

/// A move home that landed, its box gone since: the copy here is the last,
/// so whatever ends the move finishes it here.
#[test]
fn a_move_home_that_landed_is_finished_when_its_box_is_gone() {
    for gone in ["gone-b1", "lost-b1", "vanished-b1"] {
        for command in [
            &["start"][..],
            &["restart"],
            &["move", "--here", "--agent", "main"],
        ] {
            let world = landed_home("landed-home");
            world.mark(gone);
            let text = said(&world.lnk_agent(command));
            assert!(world.here_has_it(), "{gone}, {command:?}: {text}");
            assert!(!world.journal().exists(), "{gone}, {command:?}: {text}");
            assert!(
                !text.contains("runs on your box b1"),
                "{gone}, {command:?}: {text}"
            );
        }
        // One to delete it takes that copy, and says so.
        let world = landed_home("landed-home-delete");
        world.mark(gone);
        let deleted = said(&world.lnk_agent(&["delete", "main", "--yes"]));
        assert!(deleted.contains("Removed"), "{gone}: {deleted}");
        assert!(!world.here_has_it(), "{gone}: {deleted}");
    }
}

/// While its box is silent, nobody knows it still has the agent: neither
/// copy goes, and nothing starts until the box says.
#[test]
fn a_move_home_that_landed_waits_for_a_silent_box() {
    let world = landed_home("landed-home-dark");
    world.mark("dark-b1");
    let start = world.lnk_agent(&["start"]);
    let text = said(&start);
    assert!(!start.status.success(), "{text}");
    assert!(world.here_has_it() && world.there_has_it(), "{text}");
    assert!(world.journal().exists(), "{text}");
    assert!(text.contains("lnk box start b1"), "{text}");
    world.unmark("dark-b1");
    let text = said(&world.lnk_agent(&["start"]));
    assert!(world.there_has_it() && !world.here_has_it(), "{text}");
}

/// A move from one box to another, the first gone since: finished on the
/// second where the agent is whole there, at whichever step it was cut;
/// one cut in its copy says what's where, and removes nothing.
#[test]
fn a_move_between_boxes_ends_on_the_second_when_the_first_is_gone() {
    for step in ["paused", "switched", "back", "copy"] {
        let world = World::new("box-to-box-gone");
        an_agent_with_files(&world);
        ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
        write(
            &world.journal(),
            &format!(
                "schema = 1\n\n[[move]]\nname = \"main\"\nid = \"{ID}\"\n\
                 move_id = \"fedcba9876543210fedcba9876543210\"\n\
                 from = {{ kind = \"box\", name = \"b1\" }}\n\
                 to = {{ kind = \"box\", name = \"azure-1\" }}\nstep = \"{step}\"\n"
            ),
        );
        world.mark("started");
        world.mark("gone-b1");
        let text = said(&world.lnk_agent(&["start", "--agent", "main"]));
        assert!(world.there_has_it(), "{step}: {text}");
        assert!(!world.journal().exists(), "{step}: {text}");
        let note = world
            .here
            .join(format!(".lnk/safe/agents/transfers/moved/{ID}.toml"));
        let note = std::fs::read_to_string(note).unwrap();
        assert_eq!(note.contains("azure-1"), step != "copy", "{step}: {text}");
        assert!(text.contains("which is gone"), "{step}: {text}");
        if step == "copy" {
            assert!(text.contains("isn't a whole agent"), "{text}");
            assert!(!text.contains("answers on your box b1"), "{text}");
        }
    }
}

/// The second box silent too: what it has is unknown, so the move stands,
/// and is finished there once it answers.
#[test]
fn a_move_between_boxes_waits_for_the_second_when_the_first_is_gone() {
    let world = World::new("box-to-box-silent");
    an_agent_with_files(&world);
    world.mark("started");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    write(
        &world.journal(),
        &format!(
            "schema = 1\n\n[[move]]\nname = \"main\"\nid = \"{ID}\"\n\
             move_id = \"fedcba9876543210fedcba9876543210\"\n\
             from = {{ kind = \"box\", name = \"b1\" }}\n\
             to = {{ kind = \"box\", name = \"azure-1\" }}\nstep = \"switched\"\n"
        ),
    );
    world.mark("dark-azure-1");
    world.mark("gone-b1");
    let start = world.lnk_agent(&["start", "--agent", "main"]);
    let text = said(&start);
    assert!(!start.status.success(), "{text}");
    assert!(world.journal().exists(), "{text}");
    assert!(text.contains("lnk box start azure-1"), "{text}");
    assert!(!text.contains("answers on"), "{text}");
    world.unmark("dark-azure-1");
    let text = said(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(world.there_has_it(), "{text}");
    assert!(!world.journal().exists(), "{text}");
}

/// A person who starts an agent that went to a box is told where it runs
/// and the command that brings it back, never only that it isn't here:
/// this computer holds the agent's settings again, and its note of the
/// move says it went to b1.
#[test]
fn a_start_of_an_agent_that_runs_on_a_box_names_the_command_to_bring_it_back() {
    let world = World::new("refusal-start");
    world.mark("starts-there");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    an_agent_here(&world);
    let started = world.lnk_agent(&["start"]);
    let text = said(&started);
    assert!(text.contains("runs on your box b1"), "{text}");
    assert!(
        text.contains("lnk agent move here --agent main"),
        "the answer names the command that brings it back: {text}"
    );
    assert!(!text.contains("Report it: lnk issue create"), "{text}");
    assert!(!world.paused_here(), "{text}");
}

/// Every refusal of a switch that comes to this computer ends with what to
/// type from where it stands: the command that puts things right, never
/// only what is wrong.
#[test]
#[ignore = "known failure: the refusals of another agent with this name and of one with this ID are unmarked, offer lnk issue create and name no command"]
fn every_refusal_of_a_switch_here_names_a_command() {
    let world = World::new("refusal-admit");
    let (here, there) = (&world.here, &world.there);
    crate::common::write_agent(
        there,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"bare\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.files(there).display()
        ),
    );
    crate::common::write_adapter(&world.bin.join("lnk-bare"), BARE).unwrap();
    let receive = || switch_from_the_box(&world, "{}");
    // A refusal is no bug, so it never offers `lnk issue create`, and it
    // names the command to run next in its Next block.
    let names_a_command =
        |said: &str| !said.contains("Report it: lnk issue create") && said.contains("\n    lnk ");
    // Another agent here has the name: it isn't the one that came.
    crate::common::write_agent(
        here,
        "main",
        "id = \"agent:f6e5d4c3b2a1\"\nharness = \"bare\"\n",
    );
    let refused = receive();
    let said = String::from_utf8_lossy(&refused.stderr).to_string();
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("another agent named main"), "{said}");
    assert!(names_a_command(&said), "{said}");
    std::fs::remove_dir_all(here.join("Link/Safe/Agents/main")).unwrap();
    std::fs::remove_dir_all(here.join(".lnk/safe/agents/main")).unwrap();
    // Another agent here has its ID.
    crate::common::write_agent(
        here,
        "other",
        &format!("id = \"agent:{ID}\"\nservice = \"service:o2t3h4e5r6s7\"\nharness = \"bare\"\n"),
    );
    let refused = receive();
    let said = String::from_utf8_lossy(&refused.stderr).to_string();
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("has the ID of other"), "{said}");
    assert!(names_a_command(&said), "{said}");
}

/// An agent deleted here, whose box sends it all the same, is refused
/// before anything of it is made: no Home of it is left, which would be
/// listed as an agent.
#[test]
fn a_refused_arrival_leaves_nothing_here() {
    let world = World::new("refused-arrival");
    let (here, there) = (&world.here, &world.there);
    crate::common::write_agent(
        there,
        "main",
        &format!(
            "id = \"agent:{ID}\"\nharness = \"bare\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.files(there).display()
        ),
    );
    crate::common::write_adapter(&world.bin.join("lnk-bare"), BARE).unwrap();
    let ledger = here.join(".lnk/safe/agents/ids.toml");
    write(&ledger, &format!("schema = 1\nretired = [\"{ID}\"]\n"));
    let refused = switch_from_the_box(&world, "{}");
    let text = said(&refused);
    assert!(!refused.status.success(), "{text}");
    assert!(text.contains("since deleted"), "{text}");
    assert!(!here.join("Link/Agents/main").exists(), "{text}");
    // The box's own is listed, and none here.
    let listed = ok(&world.lnk_agent(&["list", "--json"]));
    assert!(!listed.contains(&here.display().to_string()), "{listed}");
}

/// The switch of `main` from the box to this computer, as `move` carries
/// it: `receive` here announces what to seal to, the box's `state-send`
/// is given it, and the stream goes back after `header`, what `move` sends
/// first.
pub(super) fn switch_from_the_box(world: &World, header: &str) -> Output {
    let (here, there) = (&world.here, &world.there);
    let mut receive = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-agent"), here)
        .args(["receive", "--no-start"])
        .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
        .env("LNK_EXE", world.bin.join("lnk"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut announced = std::io::BufReader::new(receive.stdout.take().unwrap());
    let seal_to = link_secretive::SealTo::read_announced(&mut announced, |_| {})
        .unwrap()
        .to_string();
    let sent = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-agent"), there)
        .args(["state-send", "--seal-to", &seal_to])
        .env("PATH", format!("{}:/usr/bin:/bin", world.bin.display()))
        .env("LNK_EXE", world.bin.join("lnk"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    ok(&sent);
    let stream = [header.as_bytes(), b"\n", &sent.stdout].concat();
    std::io::Write::write_all(&mut receive.stdin.take().unwrap(), &stream).unwrap();
    let mut printed = Vec::new();
    std::io::Read::read_to_end(&mut announced, &mut printed).unwrap();
    let mut output = receive.wait_with_output().unwrap();
    printed.extend(output.stdout);
    output.stdout = printed;
    output
}

/// The failure of a command on a box gone from its cloud names `lnk agent
/// restore`, so a person who types `lnk agent --help` to find the command
/// finds it there, and its own help says what it does.
#[test]
#[ignore = "known failure: lnk agent --help lists no restore (and no backup), which the box-gone message names"]
fn the_command_a_failure_names_is_offered_by_help() {
    let world = World::new("restore-help");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    world.mark("gone-b1");
    let shown = said(&world.lnk_agent(&["show"]));
    assert!(shown.contains("lnk agent restore --agent main"), "{shown}");
    let help = ok(&world.lnk_agent(&["--help"]));
    assert!(
        help.lines()
            .any(|line| line.trim_start().starts_with("restore ")),
        "the message names lnk agent restore, and lnk agent --help doesn't list it: {help}"
    );
    let own = ok(&world.lnk_agent(&["restore", "--help"]));
    assert!(own.contains("Bring back an agent"), "{own}");
}
