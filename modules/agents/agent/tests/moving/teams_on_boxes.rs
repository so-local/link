//! A whole team moved to one of your boxes and back: every member and the
//! team's file, shared folder and memory to the same box, this computer
//! keeping word of it while it's there; a failure at each step leaving
//! the team answering here; a member alone and an overlapping team
//! refused; what changed on the box carried back.

use super::*;

/// Team company's ID.
const TEAM: &str = "t4m9q2x7k1ab";
/// Its CFO's ID; main, `ID`, is its CEO and lead.
const CFO: &str = "k3m4n5p6q7r8";
/// Its CMO's ID, granted the company folder and never finance.
const CMO: &str = "c9m8o7x6y5z4";

const COMPANY: &str = "schema = 1\nid = \"t4m9q2x7k1ab\"\nname = \"company\"\nlead = \"ceo\"\n\
    [files]\nshared = \"~/Link/Teams/company/shared\"\n\
    [member.ceo]\nid = \"a1b2c3d4e5f6\"\n\
    [member.cfo]\nid = \"k3m4n5p6q7r8\"\n\
    [member.cmo]\nid = \"c9m8o7x6y5z4\"\n";

fn team_file(home: &Path) -> PathBuf {
    link_files::layout::Home::TeamSpecs
        .at(&home.join("Link"))
        .join("company.toml")
}

fn shared(home: &Path) -> PathBuf {
    home.join("Link/Teams/company/shared")
}

fn record(world: &World) -> PathBuf {
    world.here.join(".lnk/safe/agents/places/box-teams.toml")
}

fn journal(world: &World) -> PathBuf {
    link_files::layout::Hidden::Moving
        .at(&world.here.join(".lnk"))
        .join(format!("teams/{TEAM}.toml"))
}

/// Main, the CEO, and cfo here, team company kept here with its finance
/// folder the two of them write, and a runway in it.
fn company_here(world: &World) {
    an_agent_here(world);
    crate::common::write_agent(
        &world.here,
        "cfo",
        &format!(
            "id = \"agent:{CFO}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.here.join("Link/Agents/cfo/home").display()
        ),
    );
    crate::common::write_agent(
        &world.here,
        "cmo",
        &format!(
            "id = \"agent:{CMO}\"\nharness = \"fake\"\nfiles = \"{}\"\n\n[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant-test\"\n",
            world.here.join("Link/Agents/cmo/home").display()
        ),
    );
    write(
        &world.here.join("Link/Safe/Agents/cmo/sandbox.toml"),
        "schema = 1\n[teams.company]\nwrite = [\"company\"]\n",
    );
    write(&team_file(&world.here), COMPANY);
    for agent in ["main", "cfo"] {
        write(
            &world
                .here
                .join(format!("Link/Safe/Agents/{agent}/sandbox.toml")),
            "schema = 1\n[teams.company]\nwrite = [\"finance\"]\n",
        );
    }
    write(
        &shared(&world.here).join("finance/runway.md"),
        "cash: 412345\n",
    );
    write(&shared(&world.here).join("goals.md"), "# Goals\n");
}

/// The team's members, by their agents' names.
const MEMBERS: [&str; 3] = ["main", "cfo", "cmo"];

fn agent_here(home: &Path, name: &str) -> bool {
    home.join(format!("Link/Safe/Agents/{name}/agent.toml"))
        .exists()
}

/// The team as it was: both members and its file here, its folder as
/// written, nothing of it on the box, and no word of a box.
fn answers_here_alone(world: &World) {
    assert!(MEMBERS.iter().all(|a| agent_here(&world.here, a)));
    // Every member answering here again: no longer paused.
    for agent in MEMBERS {
        assert!(
            !world
                .here
                .join(format!(".lnk/safe/agents/{agent}/paused"))
                .exists(),
            "{agent} stays paused"
        );
    }
    assert_eq!(
        std::fs::read_to_string(team_file(&world.here)).unwrap(),
        COMPANY
    );
    assert_eq!(
        std::fs::read_to_string(shared(&world.here).join("finance/runway.md")).unwrap(),
        "cash: 412345\n"
    );
    assert!(!MEMBERS.iter().any(|a| agent_here(&world.there, a)));
    assert!(!team_file(&world.there).exists());
    assert!(!shared(&world.there).exists());
    assert!(!record(world).exists());
    assert!(!journal(world).exists());
}

/// The team goes to box b1 whole and comes back whole: its members, its
/// file, its folder byte for byte, and each member's grant of the
/// finance folder, there and back; while it's there, this computer
/// keeps word of it, lists it with its box, and the team's file and
/// folder here are gone from where the team was read.
#[test]
fn a_team_goes_to_a_box_whole_and_comes_back_whole() {
    let world = World::new("team-box-round-trip");
    company_here(&world);
    let went = ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    assert!(went.contains("company") && went.contains("b1"), "{went}");
    // On the box: both members, the team's file and its folder, and
    // each member's grant derived there from that file.
    assert!(agent_here(&world.there, "main") && agent_here(&world.there, "cfo"));
    let there = std::fs::read_to_string(team_file(&world.there)).unwrap();
    assert!(there.contains(TEAM) && there.contains(CFO), "{there}");
    assert_eq!(
        std::fs::read_to_string(shared(&world.there).join("finance/runway.md")).unwrap(),
        "cash: 412345\n"
    );
    for agent in ["main", "cfo"] {
        let sandbox = std::fs::read_to_string(
            world
                .there
                .join(format!("Link/Safe/Agents/{agent}/sandbox.toml")),
        )
        .unwrap();
        assert!(
            sandbox.contains("[teams.company]") && sandbox.contains("finance"),
            "{agent}: {sandbox}"
        );
    }
    let cmo =
        std::fs::read_to_string(world.there.join("Link/Safe/Agents/cmo/sandbox.toml")).unwrap();
    assert!(cmo.contains("company") && !cmo.contains("finance"), "{cmo}");
    // Here: neither member, no team file, the folder moved aside, and the
    // record naming the box.
    assert!(!agent_here(&world.here, "main") && !agent_here(&world.here, "cfo"));
    assert!(!team_file(&world.here).exists());
    assert!(!shared(&world.here).exists());
    let kept = std::fs::read_to_string(record(&world)).unwrap();
    assert!(
        kept.contains(TEAM) && kept.contains("box = \"b1\""),
        "{kept}"
    );
    assert!(!journal(&world).exists());
    let listed = ok(&world.lnk_agent(&["team", "list", "--json"]));
    let line = listed
        .lines()
        .find(|l| l.contains("\"box\""))
        .unwrap_or_else(|| panic!("{listed}"));
    let line: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(line["name"], "company");
    assert_eq!(line["box"], "b1");
    assert_eq!(line["answering"], true);
    assert_eq!(line["members"].as_array().map(Vec::len), Some(3), "{line}");

    // Back here whole.
    let back = ok(&world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]));
    assert!(
        back.contains("company") && !back.contains("being moved by another"),
        "{back}"
    );
    answers_here_alone(&world);
    let cmo =
        std::fs::read_to_string(world.here.join("Link/Safe/Agents/cmo/sandbox.toml")).unwrap();
    assert!(cmo.contains("company") && !cmo.contains("finance"), "{cmo}");
    for agent in ["main", "cfo"] {
        let sandbox = std::fs::read_to_string(
            world
                .here
                .join(format!("Link/Safe/Agents/{agent}/sandbox.toml")),
        )
        .unwrap();
        assert!(
            sandbox.contains("[teams.company]") && sandbox.contains("finance"),
            "{agent}: {sandbox}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(shared(&world.here).join("goals.md")).unwrap(),
        "# Goals\n"
    );
}

/// While the team is on its box, a member alone never moves, back here
/// or anywhere, and what would change the team here is refused, naming
/// the command on the box; once the box stops answering, the team is
/// still listed, from this computer's record.
#[test]
fn a_team_on_a_box_is_reached_and_kept_whole_from_here() {
    let world = World::new("team-box-away");
    company_here(&world);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    for to in [&["--here"][..], &["--on", "b2"]] {
        let alone = world.lnk_agent(&[&["move", "--agent", "main", "--no-start"][..], to].concat());
        assert!(!alone.status.success(), "{}", text(&alone));
        let said = text(&alone);
        assert!(
            said.contains("team company") && said.contains("lnk agent team move company --here"),
            "{said}"
        );
    }
    assert!(agent_here(&world.there, "main"));
    let changed = world.lnk_agent(&["team", "remove", "company", "--member", "cfo"]);
    assert!(!changed.status.success(), "{}", text(&changed));
    let said = text(&changed);
    assert!(
        said.contains("lnk box run b1") && said.contains("team remove company --member cfo"),
        "{said}"
    );
    let elsewhere = world.lnk_agent(&["team", "move", "company", "--on", "b2", "--no-start"]);
    assert!(!elsewhere.status.success(), "{}", text(&elsewhere));
    assert!(text(&elsewhere).contains("lnk agent team move company --here"));
    // The box dark: listed from the record, not answering.
    write(&world.root.join("dark-b1"), "");
    let listed = ok(&world.lnk_agent(&["team", "list", "--json"]));
    let line = listed
        .lines()
        .find(|l| l.contains("\"box\""))
        .unwrap_or_else(|| panic!("{listed}"));
    let line: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(line["answering"], false, "{line}");
    assert_eq!(line["members"].as_array().map(Vec::len), Some(3), "{line}");
    // The team's chat, refused while the box doesn't answer, nothing sent.
    let chat = world.lnk_agent(&["chat", "send", "--team", "company", "-m", "hello"]);
    assert!(!chat.status.success(), "{}", text(&chat));
    assert!(
        text(&chat).contains("couldn't reach your box b1: it runs"),
        "{}",
        text(&chat)
    );
}

/// A switch refused at each step, the team's own or a member's, or the
/// members switched but never answering on the box, leaves the whole team
/// answering here and nothing of it on the box.
#[test]
fn a_failure_at_each_step_leaves_the_team_here() {
    for marker in ["refuse-team-switch", "refuse-switch", "never-answers-b1"] {
        let world = World::new(&format!("team-box-{marker}"));
        company_here(&world);
        write(&world.root.join(marker), "");
        let failed = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
        assert!(!failed.status.success(), "{marker}: {}", text(&failed));
        assert!(
            text(&failed).contains("answers on this computer again"),
            "{marker}: {}",
            text(&failed)
        );
        assert!(
            !text(&failed).contains("being moved by another"),
            "{marker}: {}",
            text(&failed)
        );
        answers_here_alone(&world);
    }
}

/// A move killed as the team's switch starts, its members paused here,
/// is taken back for the whole team by the next move of it: every member
/// answers here and nothing of it is left on the box.
#[test]
fn a_team_move_cut_off_is_taken_back_whole() {
    let world = World::new("team-box-killed");
    company_here(&world);
    write(&world.root.join("kill-at-team-switch"), "");
    let killed = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    assert!(!killed.status.success(), "{}", text(&killed));
    assert!(journal(&world).exists());
    let again = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    let said = text(&again);
    assert!(said.contains("ended before it finished"), "{said}");
    answers_here_alone(&world);
    // And now it goes.
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    assert!(agent_here(&world.there, "main") && agent_here(&world.there, "cfo"));
}

/// A member on another team kept here refuses the move, naming that
/// team, before anything is made or paused; so does a team with a member
/// that isn't here.
#[test]
fn an_overlapping_team_is_refused_before_anything_moves() {
    let world = World::new("team-box-overlap");
    company_here(&world);
    let finance = link_files::layout::Home::TeamSpecs
        .at(&world.here.join("Link"))
        .join("board.toml");
    write(
        &finance,
        "schema = 1\nid = \"b0a1r2d3x4y5\"\nname = \"board\"\n[member.chair]\nid = \"a1b2c3d4e5f6\"\n",
    );
    let refused = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(
        text(&refused).contains("also on team board"),
        "{}",
        text(&refused)
    );
    std::fs::remove_file(&finance).unwrap();
    assert!(
        !world.root.join("ran-there").exists()
            || !std::fs::read_to_string(world.root.join("ran-there"))
                .unwrap()
                .contains("receive")
    );
    answers_here_alone(&world);
}

/// What changed of the team on its box comes back with it: its file as
/// the box holds it and its folder's new files, and a file removed there
/// is removed here.
#[test]
fn what_changed_on_the_box_comes_back() {
    let world = World::new("team-box-changed");
    company_here(&world);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    let changed = COMPANY.replace("lead = \"ceo\"", "lead = \"cfo\"");
    write(&team_file(&world.there), &changed);
    write(&shared(&world.there).join("finance/q1.md"), "revenue: 9\n");
    std::fs::remove_file(shared(&world.there).join("goals.md")).unwrap();
    ok(&world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]));
    let here = std::fs::read_to_string(team_file(&world.here)).unwrap();
    assert!(here.contains("lead = \"cfo\""), "{here}");
    assert_eq!(
        std::fs::read_to_string(shared(&world.here).join("finance/q1.md")).unwrap(),
        "revenue: 9\n"
    );
    assert!(!shared(&world.here).join("goals.md").exists());
    assert!(!record(&world).exists());
}

/// A move back that fails, its members never answering here, leaves the
/// whole team on its box, as this computer's record says, and the next
/// move back brings it.
#[test]
fn a_failed_move_back_leaves_the_team_on_its_box() {
    let world = World::new("team-box-back-fails");
    company_here(&world);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    write(&world.root.join("never-answers"), "");
    let failed = world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]);
    assert!(!failed.status.success(), "{}", text(&failed));
    assert!(agent_here(&world.there, "main") && agent_here(&world.there, "cfo"));
    assert!(team_file(&world.there).exists());
    assert!(!agent_here(&world.here, "main") && !agent_here(&world.here, "cfo"));
    assert!(!team_file(&world.here).exists());
    assert!(record(&world).exists());
    assert!(!journal(&world).exists());
    std::fs::remove_file(world.root.join("never-answers")).unwrap();
    ok(&world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]));
    answers_here_alone(&world);
}

/// Ctrl-C ends a team's move as a failure does: as a box made for it is
/// readied, the box is deleted; as the team's copy reaches the box, every
/// member answers here again. The team stays here whole either way.
#[test]
fn ctrl_c_ends_a_team_move_with_the_team_here() {
    let world = World::new("team-box-ctrl-c-ready");
    company_here(&world);
    write(&world.root.join("stop-at-ready"), "");
    let stopped = world.lnk_agent(&["team", "move", "company", "--cloud", "azure", "--no-start"]);
    let said = text(&stopped);
    assert!(!stopped.status.success(), "{said}");
    assert!(
        said.contains("Ctrl-C: stopping the move of company"),
        "{said}"
    );
    assert_eq!(
        std::fs::read_to_string(world.root.join("deleted")).unwrap_or_default(),
        "box delete azure-1 --yes\n",
        "{said}"
    );
    answers_here_alone(&world);

    let world = World::new("team-box-ctrl-c-copy");
    company_here(&world);
    write(&world.root.join("stop-at-team-copy"), "");
    let stopped = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    let said = text(&stopped);
    assert!(!stopped.status.success(), "{said}");
    assert!(
        said.contains("Ctrl-C: stopping the move of company"),
        "{said}"
    );
    assert!(said.contains("answers on this computer again"), "{said}");
    answers_here_alone(&world);
}

/// A folder a deleted team left on the box under the team's name is never
/// lost to a move that doesn't finish: untouched when the team's switch
/// never came, put back when it did.
#[test]
fn a_failed_move_never_removes_a_folder_it_did_not_put_there() {
    for marker in ["refuse-team-switch", "refuse-switch"] {
        let world = World::new(&format!("team-box-kept-{marker}"));
        company_here(&world);
        write(
            &world.there.join("Link/Teams/company/old.txt"),
            "kept already\n",
        );
        write(&world.root.join(marker), "");
        let failed = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
        assert!(!failed.status.success(), "{marker}: {}", text(&failed));
        assert_eq!(
            std::fs::read_to_string(world.there.join("Link/Teams/company/old.txt"))
                .unwrap_or_default(),
            "kept already\n",
            "{marker}: {}",
            text(&failed)
        );
        assert!(!team_file(&world.there).exists());
    }
}

/// A shared folder outside the team's own refuses the move before
/// anything is made or paused; and while a team is on its box, no new team
/// here takes its name.
#[test]
fn an_outside_folder_and_a_taken_name_are_refused() {
    let world = World::new("team-box-outside");
    company_here(&world);
    let outside = COMPANY.replace("~/Link/Teams/company/shared", "~/Documents/company");
    write(&team_file(&world.here), &outside);
    let refused = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(
        text(&refused).contains("outside ~/Link/Teams/company"),
        "{}",
        text(&refused)
    );
    assert!(!agent_here(&world.there, "main"));
    write(&team_file(&world.here), COMPANY);
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    let taken = world.lnk_agent(&["team", "create", "company", "--with", "main"]);
    assert!(!taken.status.success(), "{}", text(&taken));
    assert!(text(&taken).contains("is on b1"), "{}", text(&taken));
}

/// One move of a team at a time: while another holds the team's lock, a
/// move of it, either way, is refused, and nothing of it moves or is
/// taken back.
#[test]
fn a_second_move_of_a_team_waits_for_the_first() {
    let world = World::new("team-box-held");
    company_here(&world);
    let lock = link_files::layout::Hidden::Moving
        .at(&world.here.join(".lnk"))
        .join(format!("teams/{TEAM}.lock"));
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let held = std::fs::File::create(&lock).unwrap();
    held.try_lock().unwrap();
    let refused = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(
        text(&refused).contains("being moved already"),
        "{}",
        text(&refused)
    );
    held.unlock().unwrap();
    answers_here_alone(&world);
}

/// `lnk agent team move company --here` for a team kept here once
/// answered "no team of that name here or in a cloud" (the Executive
/// Suite chain's transcript): the move asked only the clouds that host
/// teams. A team here already is a usage refusal, saying so, that ends
/// on a Next, and nothing of it changes.
#[test]
fn a_team_here_already_is_refused_moving_here() {
    let world = World::new("team-here-already");
    company_here(&world);
    let refused = world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]);
    let said = text(&refused);
    assert_eq!(refused.status.code(), Some(2), "{said}");
    assert!(said.contains("Team company is here already."), "{said}");
    assert!(!said.contains("no team of that name"), "{said}");
    assert!(
        said.contains("lnk agent team move company --on <box>"),
        "{said}"
    );
    assert!(!said.contains("lnk issue create"), "{said}");
    answers_here_alone(&world);
}

/// A team's move reads as one: a counted step for the box, one for the
/// team's copy and one for each member, then one result naming where
/// the team is and every member, and its Nexts; back here, the same,
/// ending on a Next too. No member's own lines, copies or Nexts show.
#[test]
fn a_team_move_reads_as_one() {
    let world = World::new("team-box-reads");
    company_here(&world);
    let went = world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]);
    let said = ok(&went);
    for (at, step) in [
        "Getting box b1 ready for team company",
        "Copying team company to your box b1",
        "Moving main",
        "Moving cfo",
        "Moving cmo",
    ]
    .iter()
    .enumerate()
    {
        assert!(
            said.contains(&format!("[{}/5] {step}", at + 1)),
            "{step}: {said}"
        );
    }
    let stdout = String::from_utf8_lossy(&went.stdout);
    assert!(
        stdout.contains("Moved team company to box b1, every member answering there."),
        "{stdout}"
    );
    assert!(stdout.contains("Members"), "{stdout}");
    assert!(!said.contains("Copied "), "{said}");
    assert!(!said.contains("Copying main's files"), "{said}");
    assert!(
        said.contains("lnk agent team move company --here"),
        "{said}"
    );
    assert_eq!(said.matches("Next").count(), 1, "{said}");
    let back = world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]);
    let said = ok(&back);
    assert!(
        said.contains("[1/4] Copying team company to this computer"),
        "{said}"
    );
    assert!(said.contains("[4/4] Moving cmo"), "{said}");
    assert!(
        said.contains("Moved team company back to this computer"),
        "{said}"
    );
    assert!(
        said.contains("lnk agent team move company --on b1"),
        "{said}"
    );
    assert_eq!(said.matches("Next").count(), 1, "{said}");
}

/// A team's file that the box writes again (its folder named by a path
/// only this computer reads) keeps its members in the order the team
/// gave them, the lead first, never sorted, there and back.
#[test]
fn a_moved_team_keeps_its_members_in_order() {
    let world = World::new("team-box-order");
    company_here(&world);
    let ordered = format!(
        "schema = 1\nid = \"{TEAM}\"\nname = \"company\"\nlead = \"ceo\"\n\
         [files]\nshared = \"{}\"\n\
         [member.ceo]\nid = \"{ID}\"\n\
         [member.cmo]\nid = \"{CMO}\"\n\
         [member.cfo]\nid = \"{CFO}\"\n",
        shared(&world.here).display()
    );
    write(&team_file(&world.here), &ordered);
    let in_order = |text: &str| {
        let at = |member: &str| text.find(&format!("[member.{member}]")).unwrap();
        at("ceo") < at("cmo") && at("cmo") < at("cfo")
    };
    ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    let there = std::fs::read_to_string(team_file(&world.there)).unwrap();
    assert!(in_order(&there), "{there}");
    ok(&world.lnk_agent(&["team", "move", "company", "--here", "--no-start"]));
    let back = std::fs::read_to_string(team_file(&world.here)).unwrap();
    assert!(in_order(&back), "{back}");
}
