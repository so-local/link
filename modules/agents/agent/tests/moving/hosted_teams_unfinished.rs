//! A team of three's move to or from a cloud that hosts teams, cut off
//! partway: ended for every member together.

use super::teams_on_boxes::{COMPANY, MEMBERS, agent_here, company_here, shared, team_file};
use super::*;

const TO_HOST: [&str; 6] = ["team", "move", "company", "--cloud", "host", "--yes"];
const HERE: [&str; 5] = ["team", "move", "company@host", "--here", "--yes"];

/// The mark that agent `name` takes no messages here: any start of it
/// takes it away. No harness runs in this world, so it's written by hand
/// for one that was paused, as pausing one that runs leaves it.
fn paused(world: &World, name: &str) -> PathBuf {
    world.here.join(format!(".lnk/safe/agents/{name}/paused"))
}

/// The moves of teams this computer keeps unfinished.
pub(super) fn moves(world: &World) -> Vec<PathBuf> {
    std::fs::read_dir(world.here.join(".lnk/safe/agents/transfers/teams"))
        .map(|moves| {
            moves
                .map(|entry| entry.unwrap().path().join("finish.json"))
                .collect()
        })
        .unwrap_or_default()
}

fn told(world: &World, control: &str) {
    write(&world.root.join("host").join(control), "not now\n");
}

fn untold(world: &World, control: &str) {
    std::fs::remove_file(world.root.join("host").join(control)).unwrap();
}

/// Team company here, able to go to the account.
fn company(world: &World) {
    company_here(world);
    write(&world.root.join("host/teams.json"), "[]");
}

fn all_there(world: &World) {
    for name in MEMBERS {
        assert!(!agent_here(&world.here, name), "{name} is still here");
    }
    assert!(!team_file(&world.here).exists());
    assert!(!shared(&world.here).exists());
    assert_eq!(moves(world), Vec::<PathBuf>::new());
    assert_eq!(hosted(world).len(), 3);
}

fn all_here(world: &World) {
    for name in MEMBERS {
        assert!(agent_here(&world.here, name), "{name} isn't here");
        assert!(!paused(world, name).exists(), "{name} stays paused");
    }
    assert!(team_file(&world.here).exists());
    assert_eq!(moves(world), Vec::<PathBuf>::new());
}

/// The agents the account has.
pub(super) fn hosted(world: &World) -> Vec<PathBuf> {
    std::fs::read_dir(world.root.join("host/agents"))
        .map(|agents| agents.map(|entry| entry.unwrap().path()).collect())
        .unwrap_or_default()
}

/// Two members paused and one not yet as the move was cut: a start of any
/// one of them takes the whole team back, once the account says so.
#[test]
fn a_team_half_paused_is_taken_back_whole_by_any_members_start() {
    for starts in MEMBERS {
        let world = World::new("team-half-paused");
        company(&world);
        write(&paused(&world, "main"), "");
        write(&paused(&world, "cfo"), "");
        told(&world, "fail-agent-receive-switch");
        told(&world, "fail-agent-abort");
        assert!(!world.lnk_agent(&TO_HOST).status.success());
        let said = text(&world.lnk_agent(&["start", "--agent", starts]));
        assert!(said.contains("not now"), "{starts}: {said}");
        assert!(paused(&world, "main").exists() && paused(&world, "cfo").exists());
        assert_eq!(moves(&world).len(), 1);
        untold(&world, "fail-agent-abort");
        let said = text(&world.lnk_agent(&["start", "--agent", starts]));
        assert!(said.contains("nothing of it is left"), "{starts}: {said}");
        all_here(&world);
    }
}

/// One member's copy here gone already and the others' not, as the move's
/// end was cut: a start of one still here ends it for the rest.
#[test]
fn a_team_half_gone_is_finished_whole_by_a_members_start() {
    let world = World::new("team-half-gone");
    company(&world);
    told(&world, "lose-agent-receive-switch");
    told(&world, "fail-agent-abort");
    assert!(!world.lnk_agent(&TO_HOST).status.success());
    untold(&world, "fail-agent-abort");
    let noted = moves(&world).remove(0);
    let finish = std::fs::read_to_string(&noted).unwrap();
    link_files::write_private(
        &noted,
        finish.replace("\"paused\"", "\"switched\"").as_bytes(),
    )
    .unwrap();
    std::fs::remove_dir_all(world.here.join("Link/Safe/Agents/main")).unwrap();
    let said = text(&world.lnk_agent(&["start", "--agent", "cmo"]));
    assert!(
        said.contains("answers on your cloud account host"),
        "{said}"
    );
    all_there(&world);
}

/// `lnk` killed once the account took the team, before it noted so: the
/// next start of a member asks, and the team is there alone.
#[test]
fn lnk_killed_between_a_teams_switch_and_its_record_is_finished() {
    let world = World::new("team-killed");
    company(&world);
    told(&world, "hold-agent-receive-switch");
    let mut command = world.lnk_agent_command(&TO_HOST);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut moving = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    link_test_kit::wait::appears(
        "the account to take the team",
        &world.root.join("host/held"),
        std::time::Duration::from_secs(30),
    );
    moving.stop();
    let finish = std::fs::read_to_string(&moves(&world)[0]).unwrap();
    assert!(finish.contains("\"paused\""), "{finish}");
    assert!(MEMBERS.iter().all(|name| agent_here(&world.here, name)));
    let said = text(&world.lnk_agent(&["start", "--agent", "cfo"]));
    assert!(
        said.contains("answers on your cloud account host"),
        "{said}"
    );
    all_there(&world);
}

/// Team company's three agents on the account, which keeps the team, and
/// nothing of it here.
pub(super) fn company_there(world: &World) {
    company_here(world);
    std::fs::remove_file(team_file(&world.here)).unwrap();
    for name in MEMBERS {
        std::fs::remove_file(
            world
                .here
                .join(format!("Link/Safe/Agents/{name}/sandbox.toml")),
        )
        .unwrap();
        ok(&world.lnk_agent(&["move", "--cloud", "host", "--agent", name, "--yes"]));
    }
    std::fs::remove_dir_all(world.here.join("Link/Teams/company")).unwrap();
    let team: toml::Table = COMPANY.parse().unwrap();
    let members: Vec<(String, String)> = team["member"]
        .as_table()
        .unwrap()
        .iter()
        .map(|(_, member)| member["id"].as_str().unwrap().to_owned())
        .map(|id| {
            let there = world.root.join(format!("host/agents/{id}/agent.json"));
            let there: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(there).unwrap()).unwrap();
            (id, there["name"].as_str().unwrap().to_owned())
        })
        .collect();
    let ids: Vec<&String> = members.iter().map(|(id, _)| id).collect();
    write(
        &world.root.join("host/teams.json"),
        &serde_json::json!([{"id": team["id"].as_str(), "name": "company", "members": ids}])
            .to_string(),
    );
    write(
        &world
            .root
            .join(format!("host/teams/{}.toml", team["id"].as_str().unwrap())),
        COMPANY,
    );
}

/// A whole team's move to an account says how many images and documents
/// of its members' chats stayed behind.
#[test]
fn a_team_moved_to_an_account_says_what_stayed_behind() {
    let world = World::new("hosted-team-attachments");
    company(&world);
    write(&world.root.join("host/attachments-left.json"), "1\n");
    let said = ok(&world.lnk_agent(&["team", "move", "company", "--cloud", "host", "--yes"]));
    let told = "1 image or document sent in company's chats stayed behind.";
    assert_eq!(said.matches(told).count(), 1, "{said}");
    all_there(&world);
}

/// A team that comes home is here whole before its account lets it go.
#[test]
fn a_team_comes_home_from_an_account_whole() {
    let world = World::new("team-home");
    company_there(&world);
    let said = text(&world.lnk_agent(&HERE));
    all_came(&world, &said);
}

/// Every member and the team's file here. No harness runs in this world, so
/// none starts, and the account keeps its copies, stopped, until one does.
fn all_came(world: &World, said: &str) {
    for name in MEMBERS {
        assert!(agent_here(&world.here, name), "{name} isn't here: {said}");
    }
    assert!(team_file(&world.here).exists(), "{said}");
    let finish = std::fs::read_to_string(&moves(world)[0]).unwrap();
    assert!(finish.contains("\"switched\""), "{finish}");
    assert_eq!(hosted(world).len(), 3, "{said}");
}

/// Every member and the team's file here, and nothing of it left on the
/// account.
fn here_alone(world: &World, said: &str) {
    for name in MEMBERS {
        assert!(agent_here(&world.here, name), "{name} isn't here: {said}");
    }
    assert!(team_file(&world.here).exists(), "{said}");
    assert_eq!(moves(world), Vec::<PathBuf>::new(), "{said}");
    assert_eq!(hosted(world), Vec::<PathBuf>::new(), "{said}");
}

/// The team's move home, starting no member.
pub(super) const HERE_STOPPED: [&str; 6] = [
    "team",
    "move",
    "company@host",
    "--here",
    "--yes",
    "--no-start",
];

/// A team brought home with `--no-start` is here whole, none of it started.
#[test]
fn a_team_comes_home_from_an_account_without_a_start() {
    let world = World::new("team-home-stopped");
    company_there(&world);
    let said = ok(&world.lnk_agent(&HERE_STOPPED));
    here_alone(&world, &said);
}

/// The account's answer that it let the team go is lost: the same command
/// asks again and finishes.
#[test]
fn a_team_whose_leaving_was_not_heard_is_finished_by_the_same_command() {
    let world = World::new("team-home-left-lost");
    company_there(&world);
    told(&world, "lose-agent-left");
    let failed = world.lnk_agent(&HERE_STOPPED);
    assert!(!failed.status.success(), "{}", text(&failed));
    assert_eq!(moves(&world).len(), 1);
    untold(&world, "lose-agent-left");
    let said = ok(&world.lnk_agent(&HERE_STOPPED));
    here_alone(&world, &said);
}

/// `lnk` run with `args`, killed once the account holds its switch as
/// `control` says.
fn killed_at(world: &World, control: &str, args: &[&str]) {
    told(world, control);
    let mut command = world.lnk_agent_command(args);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut moving = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let held = world.root.join("host/held");
    link_test_kit::wait::appears(
        "the account to be asked for the switch",
        &held,
        std::time::Duration::from_secs(30),
    );
    moving.stop();
    std::fs::remove_file(held).unwrap();
    untold(world, control);
}

/// `lnk` killed as it asks the account for the switch, or once the account
/// sent it: the move was noted before it asked, so the same command ends
/// that one by its ID and brings the team home at once.
#[test]
fn a_fetch_of_a_team_killed_at_its_switch_finishes_when_run_again() {
    for control in ["hold-agent-asked-switch", "hold-agent-send-switch"] {
        let world = World::new("team-fetch-killed");
        company_there(&world);
        killed_at(&world, control, &HERE);
        assert_eq!(moves(&world).len(), 1, "{control}: the move isn't noted");
        let said = text(&world.lnk_agent(&HERE));
        all_came(&world, &said);
    }
}

/// The same for one agent.
#[test]
fn a_fetch_of_an_agent_killed_at_its_switch_finishes_when_run_again() {
    for control in ["hold-agent-asked-switch", "hold-agent-send-switch"] {
        let world = World::new("fetch-killed");
        an_agent_with_files(&world);
        ok(&world.lnk_agent(&["move", "--cloud", "host", "--yes"]));
        let here = ["move", "--here", "--agent", "main", "--no-start"];
        killed_at(&world, control, &here);
        let journal = world
            .here
            .join(format!(".lnk/safe/agents/transfers/moving/{ID}.toml"));
        assert!(journal.exists(), "{control}: the move isn't noted");
        let said = ok(&world.lnk_agent(&here));
        assert!(said.contains("main runs on this computer now"), "{said}");
        assert!(!journal.exists(), "{control}: {said}");
    }
}

/// A team's move home that fails at its switch, the account unable to say
/// it's over: the move is kept, and the next one ends it and brings the
/// team home.
#[test]
fn a_teams_move_home_an_account_doesnt_end_is_kept_until_it_does() {
    let world = World::new("team-home-held");
    company_there(&world);
    told(&world, "fail-agent-send-switch");
    told(&world, "fail-agent-abort");
    let failed = world.lnk_agent(&HERE);
    let said = text(&failed);
    assert!(!failed.status.success(), "{said}");
    assert!(
        said.contains("may stay stopped on your cloud account host"),
        "{said}"
    );
    assert_eq!(moves(&world).len(), 1);
    let said = text(&world.lnk_agent(&HERE));
    assert!(said.contains("not now"), "{said}");
    assert_eq!(moves(&world).len(), 1);
    assert_eq!(hosted(&world).len(), 3);
    untold(&world, "fail-agent-send-switch");
    untold(&world, "fail-agent-abort");
    let said = text(&world.lnk_agent(&HERE));
    all_came(&world, &said);
}

/// What the account sends first of cfo.
fn cfo_there(world: &World) -> PathBuf {
    world.root.join(format!(
        "host/agents/{}/manifest.json",
        super::teams_on_boxes::CFO
    ))
}

/// Cfo refused as its switch arrives here, after main's: what the account
/// sent of it before.
fn cfo_cant_come(world: &World) -> String {
    let whole = std::fs::read_to_string(cfo_there(world)).unwrap();
    let mut broken: serde_json::Value = serde_json::from_str(&whole).unwrap();
    broken["harness"] = serde_json::json!("no-such-harness");
    write(&cfo_there(world), &broken.to_string());
    whole
}

/// One member arrived and the next didn't, the account unable to say the
/// move is over: what arrived is kept, and deleted only once the account
/// says it has the team.
#[test]
fn what_arrived_of_a_team_is_kept_until_the_account_has_it() {
    let world = World::new("team-home-half");
    company_there(&world);
    let whole = cfo_cant_come(&world);
    told(&world, "fail-agent-abort");
    let failed = world.lnk_agent(&HERE);
    let said = text(&failed);
    assert!(!failed.status.success(), "{said}");
    let arrived = MEMBERS
        .iter()
        .filter(|name| agent_here(&world.here, name))
        .count();
    assert!((1..3).contains(&arrived), "{arrived} arrived: {said}");
    assert_eq!(moves(&world).len(), 1);
    write(&cfo_there(&world), &whole);
    untold(&world, "fail-agent-abort");
    let said = text(&world.lnk_agent(&HERE));
    all_came(&world, &said);
}

/// The account can never say how a team's move there ended: a refused
/// start names the way on, which starts the whole team here and says it
/// could run twice.
#[test]
fn a_team_an_account_forgot_starts_here_anyway() {
    let world = World::new("team-anyway");
    company(&world);
    write(&paused(&world, "main"), "");
    told(&world, "fail-agent-receive-switch");
    told(&world, "fail-agent-abort");
    assert!(!world.lnk_agent(&TO_HOST).status.success());
    let said = text(&world.lnk_agent(&["start", "--agent", "cmo"]));
    assert!(
        said.contains("lnk agent start --anyway --agent main"),
        "{said}"
    );
    let said = text(&world.lnk_agent(&["start", "--anyway", "--agent", "cmo"]));
    assert!(said.contains("could run in both places"), "{said}");
    all_here(&world);
}

/// An account that lost the team midway through its move home: what
/// arrived is the last copy, and starts anyway.
#[test]
fn what_arrived_of_a_lost_team_starts_anyway() {
    let world = World::new("team-home-lost");
    company_there(&world);
    cfo_cant_come(&world);
    told(&world, "fail-agent-abort");
    assert!(!world.lnk_agent(&HERE).status.success());
    std::fs::remove_dir_all(world.root.join("host/agents")).unwrap();
    let said = text(&world.lnk_agent(&["start", "--agent", "main"]));
    assert!(
        said.contains("lnk agent start --anyway --agent main"),
        "{said}"
    );
    assert_eq!(moves(&world).len(), 1);
    let said = text(&world.lnk_agent(&["start", "--anyway", "--agent", "main"]));
    assert!(said.contains("could run in both places"), "{said}");
    assert!(agent_here(&world.here, "main") && team_file(&world.here).exists());
    assert_eq!(moves(&world), Vec::<PathBuf>::new());
}

/// A fetch of a team killed as it was copying, before it said whose it is,
/// holds no agent here, and what it copied goes.
#[test]
fn a_team_fetch_cut_as_it_copied_holds_nobody() {
    let world = World::new("team-copy-cut");
    an_agent_with_files(&world);
    let cut = world
        .here
        .join(".lnk/safe/agents/transfers/teams/0123456789abcdef0123456789abcdef");
    write(&cut.join("files/members/part"), "copied");
    ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert!(!cut.exists());
}
