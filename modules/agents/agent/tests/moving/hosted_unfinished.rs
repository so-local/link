//! A move to or from a cloud that hosts agents, cut off or its answer
//! lost, finished or taken back later.

use super::*;

/// A move to an account that fails at its switch, the account not saying
/// it's over (`agent-abort` failing): the far copy isn't counted gone,
/// since an account starts the agent as it takes the switch, so it stays
/// stopped here, and the journal keeps the move for the next start here
/// to finish.
#[test]
fn a_move_to_an_account_that_doesnt_end_it_is_finished_later() {
    let world = World::new("hosted-abort-to");
    an_agent_with_files(&world);
    write(&world.root.join("host/fail-agent-receive-switch"), "no\n");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    let failed = world.lnk_agent(&["move", "--cloud", "host", "--yes"]);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&failed.stdout),
        String::from_utf8_lossy(&failed.stderr)
    );
    assert!(!failed.status.success(), "{said}");
    assert!(
        said.contains("may run on your cloud account host"),
        "{said}"
    );
    assert!(said.contains("stays stopped on this computer"), "{said}");
    let journal = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moving/{ID}.toml"));
    assert!(journal.exists());
    std::fs::remove_file(world.root.join("host/fail-agent-receive-switch")).unwrap();
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    let started = world.lnk_agent(&["start"]);
    let started = crate::moving::text(&started);
    assert!(
        started.contains("nothing of it is left on your cloud account host"),
        "{started}"
    );
    assert!(!journal.exists());
    assert_eq!(host_log(&world).last().unwrap(), "agent-abort");
}

/// A move to an account that switched, its answer lost: the account says
/// the move had switched, so the move ends as one whose answer came. One
/// that can't say so either is finished by the next start here. Nothing
/// of the agent stays here either way.
#[test]
fn a_switch_whose_answer_was_lost_is_finished() {
    let world = World::new("hosted-lost-switch");
    an_agent_with_files(&world);
    write(&world.root.join("host/lose-agent-receive-switch"), "");
    let moved = ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    assert!(
        moved.contains("The move had switched") && moved.contains("agent-place-fixture-1"),
        "{moved}"
    );
    there_alone(&world);

    let world = World::new("hosted-lost-later");
    an_agent_with_files(&world);
    write(&world.root.join("host/lose-agent-receive-switch"), "");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    let held = world.lnk_agent(&["move", "--cloud", "host", "--yes"]);
    let said = crate::moving::text(&held);
    assert!(!held.status.success(), "{said}");
    assert!(said.contains("stays stopped on this computer"), "{said}");
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    let started = crate::moving::text(&world.lnk_agent(&["start"]));
    assert!(
        started.contains("main answers on your cloud account host"),
        "{started}"
    );
    there_alone(&world);
}

/// The agent runs on the account, and neither it nor a move of it is here.
pub(super) fn there_alone(world: &World) {
    let there =
        std::fs::read_to_string(world.root.join(format!("host/agents/{ID}/agent.json"))).unwrap();
    assert!(there.contains("\"running\""), "{there}");
    assert!(!world.here.join("Link/Safe/Agents/main/agent.toml").exists());
    let journal = format!(".lnk/safe/agents/transfers/moving/{ID}.toml");
    assert!(!world.here.join(journal).exists());
}

/// A failed move an account took back, its answer lost: asked again, it
/// says so again, and the agent answers here.
#[test]
fn a_take_back_whose_answer_was_lost_leaves_the_agent_here() {
    let world = World::new("hosted-lost-abort");
    an_agent_with_files(&world);
    write(&world.root.join("host/fail-agent-receive-switch"), "no\n");
    write(&world.root.join("host/lose-agent-abort"), "");
    let failed = world.lnk_agent(&["move", "--cloud", "host", "--yes"]);
    let said = crate::moving::text(&failed);
    assert!(said.contains("stays stopped on this computer"), "{said}");
    std::fs::remove_file(world.root.join("host/lose-agent-abort")).unwrap();
    let started = crate::moving::text(&world.lnk_agent(&["start"]));
    assert!(started.contains("nothing of it is left"), "{started}");
    assert!(world.here.join("Link/Safe/Agents/main/agent.toml").exists());
    assert!(!world.here.join(".lnk/safe/agents/main/paused").exists());
    assert!(!world.root.join(format!("host/agents/{ID}")).exists());
}

/// A move from an account that fails, the account not saying the agent
/// answers there again: the journal keeps the move, and the next move
/// tells it again before it moves the agent.
#[test]
fn a_move_from_an_account_that_doesnt_end_it_is_finished_by_the_next() {
    let world = World::new("hosted-abort-from");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(&world.root.join("host/fail-agent-send-switch"), "no\n");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    let failed = world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]);
    let said = crate::moving::text(&failed);
    assert!(!failed.status.success(), "{said}");
    assert!(
        said.contains("didn't say main answers there again"),
        "{said}"
    );
    let journal = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moving/{ID}.toml"));
    assert!(journal.exists());
    std::fs::remove_file(world.root.join("host/fail-agent-send-switch")).unwrap();
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    let moved = ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert!(moved.contains("An earlier move of main"), "{moved}");
    assert!(moved.contains("main runs on this computer now"), "{moved}");
    assert!(!journal.exists());
}

/// Main here, and team finance, which it's the only member of.
fn finance_answers_here(world: &World) {
    an_agent_with_files(world);
    write(&world.root.join("host/teams.json"), "[]");
    write(
        &finance(world),
        &format!(
            "schema = 1\nid = \"f1n2a3n4c5e6\"\nname = \"finance\"\nlead = \"main\"\n\
             [files]\nshared = \"~/Link/Teams/finance/shared\"\n[member.main]\nid = \"{ID}\"\n"
        ),
    );
    write(
        &world.here.join("Link/Teams/finance/shared/ledger.csv"),
        "ours",
    );
    // As pausing one that runs leaves it: no harness runs in this world.
    write(&paused(world), "");
}

/// The mark that main takes no messages here: any start takes it away.
fn paused(world: &World) -> PathBuf {
    world.here.join(".lnk/safe/agents/main/paused")
}

/// Team finance's file here.
fn finance(world: &World) -> PathBuf {
    link_files::layout::Home::TeamSpecs
        .at(&world.here.join("Link"))
        .join("finance.toml")
}

/// The moves of teams this computer keeps unfinished.
fn team_moves(world: &World) -> usize {
    std::fs::read_dir(world.here.join(".lnk/safe/agents/transfers/teams"))
        .map_or(0, |moves| moves.count())
}

const TO_HOST: [&str; 6] = ["team", "move", "finance", "--cloud", "host", "--yes"];

/// A team's move to an account that fails at its switch, the account not
/// saying it's over: every member stays stopped here, said beside why the
/// move failed, and the move is kept. A start of a member asks again: while
/// the account can't say, nothing starts, and once it says the move is
/// over, the team answers here and moves as any.
#[test]
fn a_teams_move_an_account_doesnt_end_is_taken_back_by_a_start() {
    let world = World::new("hosted-team-held");
    finance_answers_here(&world);
    write(&world.root.join("host/fail-agent-receive-switch"), "no\n");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    let failed = world.lnk_agent(&TO_HOST);
    let said = crate::moving::text(&failed);
    assert!(!failed.status.success(), "{said}");
    assert!(said.contains("refused the team's switch"), "{said}");
    assert!(
        said.contains("may answer on your cloud account host"),
        "{said}"
    );
    assert!(said.contains("stays stopped on this computer"), "{said}");
    assert_eq!(team_moves(&world), 1);
    assert!(paused(&world).exists());

    let refused = world.lnk_agent(&["start"]);
    let said = crate::moving::text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("not now"), "{said}");
    assert_eq!(team_moves(&world), 1);
    assert!(paused(&world).exists());

    std::fs::remove_file(world.root.join("host/fail-agent-receive-switch")).unwrap();
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    let started = crate::moving::text(&world.lnk_agent(&["start"]));
    assert!(
        started.contains("nothing of it is left on your cloud account host"),
        "{started}"
    );
    assert_eq!(team_moves(&world), 0);
    assert!(!paused(&world).exists());
    assert!(finance(&world).exists());

    ok(&world.lnk_agent(&TO_HOST));
    team_there_alone(&world);
}

/// A team's move an account took, neither its answer nor the end of the
/// move heard: a start of a member finds it there, and so does the team's
/// move given again. Nothing of the team stays here either way.
#[test]
fn a_teams_switch_whose_answer_was_lost_is_finished() {
    for next in [
        &["start"][..],
        &TO_HOST[..],
        &["move", "--cloud", "host", "--yes"][..],
    ] {
        let world = World::new("hosted-team-lost");
        finance_answers_here(&world);
        write(&world.root.join("host/lose-agent-receive-switch"), "");
        write(&world.root.join("host/fail-agent-abort"), "not now\n");
        let held = world.lnk_agent(&TO_HOST);
        let said = crate::moving::text(&held);
        assert!(!held.status.success(), "{said}");
        assert_eq!(team_moves(&world), 1);
        std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
        let said = crate::moving::text(&world.lnk_agent(next));
        assert!(said.contains("your cloud account host"), "{next:?}: {said}");
        team_there_alone(&world);
    }
}

/// The team's move given again once the account says the last one is over
/// takes that one back, and moves the team.
#[test]
fn a_teams_move_given_again_ends_the_last_and_moves_it() {
    let world = World::new("hosted-team-again");
    finance_answers_here(&world);
    write(&world.root.join("host/fail-agent-receive-switch"), "no\n");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    assert!(!world.lnk_agent(&TO_HOST).status.success());
    std::fs::remove_file(world.root.join("host/fail-agent-receive-switch")).unwrap();
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    ok(&world.lnk_agent(&TO_HOST));
    team_there_alone(&world);
}

/// A team's move that fails while it copies pauses nobody, so nothing of it
/// is kept even where the account can't say it's over, and why it failed
/// is what's said.
#[test]
fn a_teams_move_that_fails_copying_keeps_nothing() {
    let world = World::new("hosted-team-copying");
    finance_answers_here(&world);
    std::fs::remove_file(paused(&world)).unwrap();
    write(&world.root.join("host/fail-agent-receive-copy"), "no\n");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    let failed = world.lnk_agent(&TO_HOST);
    let said = crate::moving::text(&failed);
    assert!(!failed.status.success(), "{said}");
    assert!(said.contains("refused the team's copy"), "{said}");
    assert!(said.contains("Every member answers here"), "{said}");
    assert_eq!(team_moves(&world), 0);
    assert!(finance(&world).exists());
}

/// The team's one member runs on the account, and nothing of the team, or
/// of a move of it, is here.
fn team_there_alone(world: &World) {
    there_alone(world);
    assert!(!finance(world).exists());
    assert!(!world.here.join("Link/Teams/finance").exists());
    assert_eq!(team_moves(world), 0);
}

/// An account that deleted its copy, its answer lost with the messages it
/// held: asked again by the next move, it gives the same ones, and the
/// agent here gets them once.
#[test]
fn messages_held_there_survive_a_lost_answer() {
    let world = World::new("hosted-lost-left");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(
        &world.root.join("host/held.json"),
        r#"[{"connection": "telegram", "chat": "42", "from": "42", "text": "held"}]"#,
    );
    write(&world.root.join("host/lose-agent-left"), "");
    let back = ["move", "--here", "--agent", "main", "--no-start"];
    let said = crate::moving::text(&world.lnk_agent(&back));
    assert!(said.contains("didn't say it deleted its copy"), "{said}");
    let kept = world.here.join(".lnk/safe/agents/main/held.jsonl");
    assert!(!kept.exists());
    std::fs::remove_file(world.root.join("host/lose-agent-left")).unwrap();
    crate::moving::text(&world.lnk_agent(&back));
    let held = std::fs::read_to_string(&kept).unwrap_or_default();
    assert_eq!(held.matches(r#""text":"held""#).count(), 1, "{held}");
    assert!(!world.root.join(format!("host/agents/{ID}")).exists());
    let journal = format!(".lnk/safe/agents/transfers/moving/{ID}.toml");
    assert!(!world.here.join(journal).exists());
}

/// A move home whose start here failed, the account unable to say the
/// agent answers there again: the copy that came is kept, stopped, and
/// goes only once the account says it has the agent.
#[test]
fn a_copy_that_came_home_is_kept_until_the_account_has_the_agent() {
    let world = World::new("hosted-home-kept");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    let settings = world.here.join("Link/Safe/Agents/main/agent.toml");
    let journal = world
        .here
        .join(format!(".lnk/safe/agents/transfers/moving/{ID}.toml"));
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    let home = ["move", "--here", "--agent", "main", "--yes"];
    let failed = world.lnk_agent(&home);
    let said = crate::moving::text(&failed);
    assert!(!failed.status.success(), "{said}");
    assert!(settings.exists(), "the copy went before it asked: {said}");
    // Asked again by a start, it still can't say: the copy stays.
    let said = crate::moving::text(&world.lnk_agent(&["start"]));
    assert!(
        said.contains("didn't say main answers there again"),
        "{said}"
    );
    assert!(settings.exists() && journal.exists(), "{said}");
    // And once it says so, the copy here goes.
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    crate::moving::text(&world.lnk_agent(&["start"]));
    assert!(!settings.exists() && !journal.exists());
    let there = world.root.join(format!("host/agents/{ID}/agent.json"));
    let there = std::fs::read_to_string(there).unwrap();
    assert!(there.contains("\"running\""), "{there}");
}

/// The account deleted the agent after a move home, neither end of it
/// heard: the copy here is the last, and a refused start names the way to
/// start it.
#[test]
fn the_last_copy_that_came_home_starts_anyway() {
    let world = World::new("hosted-home-last");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(&world.root.join("host/fail-agent-abort"), "no such move\n");
    let home = ["move", "--here", "--agent", "main", "--yes"];
    assert!(!world.lnk_agent(&home).status.success());
    std::fs::remove_dir_all(world.root.join(format!("host/agents/{ID}"))).unwrap();
    starts_anyway(&world);
}

/// The agent is here whole, and its account can never say it deleted its
/// copy: a start isn't refused for good.
#[test]
fn an_agent_home_from_a_lost_account_starts_anyway() {
    let world = World::new("hosted-home-lost");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
    write(&world.root.join("host/fail-agent-left"), "no such move\n");
    let home = ["move", "--here", "--agent", "main", "--no-start"];
    crate::moving::text(&world.lnk_agent(&home));
    starts_anyway(&world);
}

/// An account that took an agent, both answers lost, and then deleted it
/// or was erased: it can't say how the move ended, now or ever, so a
/// refused start names the way to start the copy here.
#[test]
fn an_agent_an_account_forgot_starts_here_anyway() {
    let world = World::new("hosted-forgot");
    an_agent_with_files(&world);
    write(&world.root.join("host/lose-agent-receive-switch"), "");
    write(&world.root.join("host/fail-agent-abort"), "no such move\n");
    assert!(
        !world
            .lnk_agent(&["move", "--cloud", "host", "--yes"])
            .status
            .success()
    );
    std::fs::remove_dir_all(world.root.join(format!("host/agents/{ID}"))).unwrap();
    write(&paused(&world), "");
    starts_anyway(&world);
    assert!(!paused(&world).exists());
}

/// A start of main is refused, changing nothing, and says how to start it
/// here anyway; that says it could run twice, and ends the move.
fn starts_anyway(world: &World) {
    let journal = format!(".lnk/safe/agents/transfers/moving/{ID}.toml");
    let refused = world.lnk_agent(&["start"]);
    let said = crate::moving::text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(
        said.contains("lnk agent start --anyway --agent main"),
        "{said}"
    );
    assert!(world.here.join(&journal).exists());
    let said =
        crate::moving::text(&world.lnk_agent(&["start", "--anyway", "--agent", "main", "--yes"]));
    assert!(said.contains("could run in both places"), "{said}");
    assert!(!world.here.join(&journal).exists(), "{said}");
    assert!(world.here.join("Link/Safe/Agents/main/agent.toml").exists());
}

/// `--anyway` is for an account that can't say: one that says the agent
/// answers there is believed, and nothing starts here.
#[test]
fn anyway_still_believes_an_account_that_has_the_agent() {
    let world = World::new("hosted-anyway-there");
    an_agent_with_files(&world);
    write(&world.root.join("host/lose-agent-receive-switch"), "");
    write(&world.root.join("host/fail-agent-abort"), "not now\n");
    assert!(
        !world
            .lnk_agent(&["move", "--cloud", "host", "--yes"])
            .status
            .success()
    );
    std::fs::remove_file(world.root.join("host/fail-agent-abort")).unwrap();
    let said = crate::moving::text(&world.lnk_agent(&["start", "--anyway"]));
    assert!(
        said.contains("main answers on your cloud account host"),
        "{said}"
    );
    there_alone(&world);
}
