//! A member that loses a team's folder never runs on with it, whatever
//! else fails; a team's folder leaves with the team; and a folder a
//! member replaced with a link is left out of its teammates' reach.

use super::*;

/// A fake systemd where every service asked for runs: each call kept in
/// `systemctl.log` beside it.
const SYSTEMCTL: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/systemctl.log"
case "$*" in
  *is-active*) shift 2; for unit in "$@"; do echo active; done ;;
esac
exit 0
"#;

/// Runs `lnk agent <args>` where agents run as services of the fake
/// systemd.
fn with_services(world: &World, args: &[&str]) -> Output {
    link_test_kit::write_program(&world.bin.join("systemctl"), SYSTEMCTL).unwrap();
    link_test_kit::write_program(&world.bin.join("loginctl"), "#!/bin/sh\necho yes\n").unwrap();
    world
        .command(args)
        .env_remove("LNK_SERVICES")
        .output()
        .unwrap()
}

/// What the fake systemd was asked to start and stop, in order: each
/// agent by its name.
fn changed(world: &World, agents: &[&str]) -> Vec<String> {
    let units: Vec<(String, &str)> = agents
        .iter()
        .map(|agent| {
            let id = id_of(world, agent);
            (format!("lnk-agent-{id}.service"), *agent)
        })
        .collect();
    read(&world.bin.join("systemctl.log"))
        .lines()
        .filter_map(|line| {
            let what = match line {
                _ if line.contains(" restart ") => "start",
                _ if line.contains(" disable ") => "stop",
                _ => return None,
            };
            let (_, agent) = units.iter().find(|(unit, _)| line.contains(unit))?;
            Some(format!("{what} {agent}"))
        })
        .collect()
}

/// A team of `ada`, on a harness of its own (without it here, no start of
/// ada's gets as far as stopping the service that ran before), and `bea` and `zed`, each
/// granted all of the team's folder.
fn three(world: &World) {
    link_test_kit::write_program(&world.bin.join("lnk-other"), TOLD).unwrap();
    world.add_on("ada", "other");
    world.add("bea");
    world.add("zed");
    ok(&world.lnk(&[
        "team", "create", "research", "--with", "ada", "--with", "bea", "--with", "zed", "--write",
        ".",
    ]));
}

/// A member taken off restarts first, before any teammate, and one
/// teammate that can't restart stops neither its restart nor the rest's:
/// the command fails naming the one that failed.
#[test]
fn a_member_taken_off_restarts_first_whatever_a_teammate_does() {
    let world = World::new("off");
    three(&world);
    std::fs::remove_file(world.bin.join("lnk-other")).unwrap();
    let removed = with_services(&world, &["team", "remove", "research", "--member", "zed"]);
    let removed = failed(&removed);
    let changed = changed(&world, &["ada", "bea", "zed"]);
    let starts: Vec<&String> = changed.iter().filter(|c| c.starts_with("start")).collect();
    assert_eq!(starts, ["start zed", "start bea"], "{removed}");
    assert!(removed.contains("ada didn't restart"), "{removed}");
    assert!(!removed.contains("zed didn't restart"), "{removed}");
    // Ada lost nothing, so it runs on as it was.
    assert!(!changed.contains(&"stop ada".to_string()), "{changed:?}");
}

/// A member taken off that can't start again is stopped, and named; its
/// teammates restart all the same.
#[test]
fn a_member_taken_off_that_cannot_restart_is_stopped() {
    let world = World::new("offbad");
    three(&world);
    std::fs::remove_file(world.bin.join("lnk-other")).unwrap();
    let removed = with_services(&world, &["team", "remove", "research", "--member", "ada"]);
    let removed = failed(&removed);
    let changed = changed(&world, &["ada", "bea", "zed"]);
    assert_eq!(changed[0], "stop ada", "{changed:?}\n{removed}");
    let starts: Vec<&String> = changed.iter().filter(|c| c.starts_with("start")).collect();
    assert_eq!(starts, ["start bea", "start zed"], "{removed}");
    assert!(
        removed.contains("ada is stopped") && removed.contains("lnk agent start --agent ada"),
        "{removed}"
    );
}

/// A team made again where its file can't be read takes its folder off a
/// member the new one leaves out, which starts again without it: its
/// teammates keep theirs.
#[test]
fn a_team_made_again_over_an_unreadable_one_restarts_who_it_leaves_out() {
    let world = World::new("torn");
    three(&world);
    let kept = |agent: &str| {
        let grants = world.home.join("Link/Safe/Agents").join(agent);
        read(&grants.join("sandbox.toml")).contains("[teams.research]")
    };
    assert!(kept("bea") && kept("zed"));
    std::fs::write(world.home.join("Link/Safe/Teams/research.toml"), "{").unwrap();
    let definition = world.home.join("again.toml");
    let text = format!(
        "schema = 1\nname = \"research\"\n[member.bea]\nid = \"{}\"\n",
        id_of(&world, "bea")
    );
    link_files::write_private(&definition, text.as_bytes()).unwrap();
    let again = ["team", "create", "research", "--spec"];
    let again: Vec<&str> = again
        .into_iter()
        .chain([definition.to_str().unwrap()])
        .collect();
    let said = with_services(&world, &again);
    let said = String::from_utf8_lossy(&said.stderr).to_string();
    assert!(!kept("zed"), "{said}");
    let changed = changed(&world, &["ada", "bea", "zed"]);
    assert!(
        changed.contains(&"start zed".to_string()),
        "{changed:?}\n{said}"
    );
}

/// A member asleep wakes as its service was last made, so a team's
/// change restarts it as it does one that runs.
#[test]
fn a_member_asleep_takes_the_teams_change() {
    let world = World::new("sleep");
    three(&world);
    let asleep = world.home.join(".lnk/safe/agents/bridges/asleep");
    std::fs::create_dir_all(&asleep).unwrap();
    std::fs::write(asleep.join(id_of(&world, "zed")), "").unwrap();
    let idle = SYSTEMCTL.replace("echo active", "echo inactive");
    link_test_kit::write_program(&world.bin.join("systemctl"), &idle).unwrap();
    link_test_kit::write_program(&world.bin.join("loginctl"), "#!/bin/sh\necho yes\n").unwrap();
    ok(&world
        .command(&["team", "remove", "research", "--member", "zed"])
        .env_remove("LNK_SERVICES")
        .output()
        .unwrap());
    let changed = changed(&world, &["ada", "bea", "zed"]);
    assert!(changed.contains(&"start zed".to_string()), "{changed:?}");
    assert!(!changed.contains(&"start ada".to_string()), "{changed:?}");
}

/// The folders kept aside of team `team`'s in `world`.
fn aside(world: &World, team: &str) -> Vec<PathBuf> {
    let kept = world.home.join(".lnk/data/agents/move");
    let Ok(entries) = std::fs::read_dir(kept) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with(&format!("team-{team}-"))
        })
        .collect()
}

/// A deleted team's folder is put aside whether or not its members start
/// again, so a new team of its name shares nothing of it.
#[test]
fn a_deleted_teams_folder_is_aside_though_a_member_cannot_restart() {
    let world = World::new("gone");
    three(&world);
    let shared = world.teams().join("research/shared");
    std::fs::write(shared.join("plan.md"), "ours").unwrap();
    std::fs::remove_file(world.bin.join("lnk-other")).unwrap();
    let deleted = failed(&with_services(
        &world,
        &["team", "delete", "research", "--yes"],
    ));
    assert!(!world.teams().join("research").exists(), "{deleted}");
    let kept = aside(&world, "research");
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(read(&kept[0].join("shared/plan.md")), "ours");
    assert!(deleted.contains("ada is stopped"), "{deleted}");
    let changed = changed(&world, &["ada", "bea", "zed"]);
    assert!(
        changed.contains(&"start bea".to_string()) && changed.contains(&"start zed".to_string()),
        "{changed:?}"
    );
}

/// A deleted team's members lose its folder and restart even where the
/// folder can't be put aside; the team stays, so the same command
/// finishes once it can.
#[test]
fn a_deleted_teams_members_lose_its_folder_though_it_cannot_move() {
    let world = World::new("stuck");
    three(&world);
    let shared = world.teams().join("research/shared");
    std::fs::write(shared.join("plan.md"), "ours").unwrap();
    let kept = world.home.join(".lnk/data/agents/move");
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, "in the way").unwrap();
    let delete = ["team", "delete", "research", "--yes"];
    let deleted = failed(&with_services(&world, &delete));
    for agent in ["ada", "bea", "zed"] {
        assert!(
            !read(&sandbox(&world, agent)).contains("teams.research"),
            "{deleted}"
        );
        assert!(
            changed(&world, &[agent]).contains(&format!("start {agent}")),
            "{agent}: {deleted}"
        );
    }
    assert_eq!(read(&shared.join("plan.md")), "ours");
    std::fs::remove_file(&kept).unwrap();
    ok(&with_services(&world, &delete));
    assert!(!world.teams().join("research").exists());
    assert_eq!(aside(&world, "research").len(), 1);
}

/// A member is taken off only where the agents here can be listed: which
/// of them it is, and whom else it changes, is never guessed.
#[test]
fn a_member_stays_on_where_the_agents_cannot_be_listed() {
    let world = World::new("unlisted");
    three(&world);
    let before = world.config("research.toml");
    let notes = world.home.join(".lnk/safe/agents/transfers/moved");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(notes.join("torn.toml"), "schema = [\n").unwrap();
    let args = ["team", "remove", "research", "--member", "zed"];
    let removed = failed(&with_services(&world, &args));
    assert!(removed.contains("torn.toml"), "{removed}");
    assert_eq!(world.config("research.toml"), before, "{removed}");
}

/// Agent `agent`'s sandbox file.
fn sandbox(world: &World, agent: &str) -> PathBuf {
    let agents = world.home.join("Link/Safe/Agents");
    agents.join(agent).join("sandbox.toml")
}

/// A folder left under a team's name with no team is never the new
/// team's: it's put aside, and said.
#[test]
fn a_new_team_shares_nothing_left_under_its_name() {
    let world = World::new("left");
    let old = world.teams().join("finance");
    std::fs::create_dir_all(old.join("shared")).unwrap();
    std::fs::create_dir_all(old.join("memory")).unwrap();
    std::fs::write(old.join("shared/ledger.csv"), "old").unwrap();
    let made = ok(&world.lnk(&["team", "create", "finance"]));
    assert_eq!(
        std::fs::read_dir(old.join("shared")).unwrap().count(),
        0,
        "{made}"
    );
    assert!(!old.join("memory").exists());
    let kept = aside(&world, "finance");
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(read(&kept[0].join("shared/ledger.csv")), "old");
    assert!(made.contains("team-finance-"), "{made}");
}

/// An agent deleted while one team's file can't be read is off every
/// team that can be, and the one that can't is named. Once that file is
/// put right, `team remove` takes the agent off it by its name there.
#[test]
fn a_deleted_agent_leaves_the_teams_that_read_and_the_rest_are_named() {
    let world = World::new("torn");
    world.add("scout");
    for team in ["finance", "research"] {
        ok(&world.lnk(&["team", "create", team, "--with", "scout"]));
    }
    let finance = link_files::layout::Home::TeamSpecs
        .at(&world.home.join("Link"))
        .join("finance.toml");
    let kept = read(&finance);
    std::fs::write(&finance, "schema = 1\nname = [\n").unwrap();
    let deleted = said(&world.lnk(&["delete", "scout", "--yes"]));
    let research: toml::Table = toml::from_str(&world.config("research.toml")).unwrap();
    assert!(
        research
            .get("member")
            .is_none_or(|members| members.get("scout").is_none()),
        "{deleted}\n{research}"
    );
    assert!(
        deleted.contains("Team finance") && deleted.contains("lnk agent team remove finance"),
        "{deleted}"
    );
    std::fs::write(&finance, kept).unwrap();
    ok(&world.lnk(&["team", "remove", "finance", "--member", "scout"]));
    assert!(!world.config("finance.toml").contains("[member.scout]"));
}

/// A member that writes the whole of a team's folder replaced one of its
/// folders with a link: a teammate granted that folder starts without
/// it, told which, and the link is never followed.
#[test]
fn a_folder_replaced_with_a_link_is_left_out_and_said() {
    let world = World::new("linked");
    if !world.sandboxed {
        return;
    }
    world.add("scout");
    world.add("writer");
    ok(&world.lnk(&[
        "team", "create", "research", "--with", "scout", "--write", ".",
    ]));
    ok(&world.lnk(&[
        "team", "add", "research", "--member", "writer", "--write", "drafts", "--write", "notes",
    ]));
    let shared = world.teams().join("research/shared");
    let elsewhere = world.home.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::remove_dir(shared.join("drafts")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, shared.join("drafts")).unwrap();
    let started = world.start(&["start", "--agent", "writer"]);
    assert!(
        started.contains("drafts") && started.contains("research") && started.contains("link"),
        "{started}"
    );
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
}

/// Writes team `research`'s definition as it's kept, changed by `change`.
fn definition(world: &World, change: impl FnOnce(&mut toml::Table)) -> String {
    let mut table: toml::Table = toml::from_str(&world.config("research.toml")).unwrap();
    change(&mut table);
    let path = world.home.join("research.toml");
    link_files::write_private(&path, table.to_string().as_bytes()).unwrap();
    path.display().to_string()
}

/// A team applied again from its definition, cut short once its file was
/// written, is finished by the same command: who the file no longer
/// names never runs on with the team's folder.
#[test]
fn an_apply_cut_short_is_finished_by_the_next() {
    let world = World::new("applycut");
    three(&world);
    let spec = definition(&world, |table| {
        table["member"].as_table_mut().unwrap().remove("zed");
    });
    let dies = SYSTEMCTL.replace(
        "  *is-active*)",
        "  *disable*) kill -9 $PPID ;;\n  *is-active*)",
    );
    let args = ["team", "create", "--spec", &spec];
    with_services(&world, &["list"]);
    link_test_kit::write_program(&world.bin.join("systemctl"), &dies).unwrap();
    let cut = world.command(&args).env_remove("LNK_SERVICES").output();
    failed(&cut.unwrap());
    assert!(!world.config("research.toml").contains("[member.zed]"));
    let again = ok(&with_services(&world, &args));
    let changed = changed(&world, &["ada", "bea", "zed"]);
    assert!(
        changed.contains(&"stop zed".to_string()) && changed.contains(&"start zed".to_string()),
        "{changed:?}\n{again}"
    );
}

/// A tool the team shared, turned off for all by its definition, is lost
/// to each member: one that can't restart without it is stopped.
#[test]
fn a_tool_the_team_no_longer_shares_never_stays_with_a_member() {
    let world = World::new("applytool");
    link_test_kit::write_program(&world.bin.join("lnk-file-tool"), "#!/bin/sh\nexit 0\n").unwrap();
    three(&world);
    let shares = |on: bool| {
        definition(&world, |table| {
            let shared = format!("agent.tool.file.enabled = {on}");
            table.insert(
                "settings".into(),
                toml::from_str::<toml::Value>(&shared).unwrap(),
            );
        })
    };
    for agent in ["ada", "bea", "zed"] {
        let own = world
            .home
            .join(format!("Link/Safe/Agents/{agent}/agent.toml"));
        let mut table: toml::Table = toml::from_str(&read(&own)).unwrap();
        if let Some(file) = table
            .get_mut("behavior")
            .and_then(|b| b.get_mut("tool"))
            .and_then(toml::Value::as_table_mut)
        {
            file.remove("file");
        }
        std::fs::write(&own, table.to_string()).unwrap();
    }
    ok(&with_services(
        &world,
        &["team", "create", "--spec", &shares(true)],
    ));
    std::fs::remove_file(world.bin.join("lnk-other")).unwrap();
    std::fs::write(world.bin.join("systemctl.log"), "").unwrap();
    let applied = said(&with_services(
        &world,
        &["team", "create", "--spec", &shares(false)],
    ));
    assert!(applied.contains("ada is stopped"), "{applied}");
}

/// A team's memory turned off is lost to each member it was handed to:
/// one that can't restart without it is stopped.
#[test]
fn a_teams_memory_turned_off_never_stays_with_a_member() {
    let world = World::new("memoryoff");
    three(&world);
    let on = definition(&world, |table| {
        table.insert(
            "settings".into(),
            toml::from_str::<toml::Value>("memory.enabled = true").unwrap(),
        );
    });
    std::fs::copy(
        &on,
        link_files::layout::Home::TeamSpecs
            .at(&world.home.join("Link"))
            .join("research.toml"),
    )
    .unwrap();
    std::fs::remove_file(world.bin.join("lnk-other")).unwrap();
    let off = failed(&with_services(&world, &["team-memory", "stop", "research"]));
    assert!(off.contains("ada is stopped"), "{off}");
}

/// A background command outlives its agent's service where that doesn't
/// hold what it started: one that lost a folder has those ended too.
#[test]
fn a_member_taken_off_keeps_no_background_command() {
    let world = World::new("offrun");
    three(&world);
    link_test_kit::write_program(
        &world.bin.join("lnk-run-tool"),
        "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/run-tool.log\"\n",
    )
    .unwrap();
    for agent in ["bea", "zed"] {
        let state = world.home.join(format!(".lnk/data/agents/{agent}/run"));
        std::fs::create_dir_all(state).unwrap();
    }
    ok(&with_services(
        &world,
        &["team", "remove", "research", "--member", "zed"],
    ));
    let ended: Vec<String> = read(&world.bin.join("run-tool.log"))
        .lines()
        .filter(|line| line.starts_with("stop"))
        .map(str::to_string)
        .collect();
    assert!(
        ended.len() == 1 && ended[0].contains("agents/zed/run"),
        "{ended:?}"
    );
}

/// `team remove` given again after one cut short says what it did: the
/// agent is off already, and restarted without the team's folder.
#[test]
fn a_member_taken_off_twice_is_told_what_the_second_did() {
    let world = World::new("offcut");
    three(&world);
    let args = ["team", "remove", "research", "--member", "zed"];
    let dies = SYSTEMCTL.replace(
        "  *is-active*)",
        "  *disable*) kill -9 $PPID ;;\n  *is-active*)",
    );
    with_services(&world, &["list"]);
    link_test_kit::write_program(&world.bin.join("systemctl"), &dies).unwrap();
    failed(
        &world
            .command(&args)
            .env_remove("LNK_SERVICES")
            .output()
            .unwrap(),
    );
    let again = ok(&with_services(&world, &args));
    assert!(
        again.contains("zed is off team research") && again.contains("restarted"),
        "{again}"
    );
    let third = failed(&with_services(&world, &args));
    assert!(third.contains("isn't on team research"), "{third}");
}

/// A team deleted while an agent here can't be read says so: it may be
/// a member that runs on with the team's folder.
#[test]
fn a_deleted_team_names_an_agent_it_cannot_read() {
    let world = World::new("goneunread");
    three(&world);
    let identity = world.home.join(".lnk/safe/agents/zed/identity.toml");
    assert!(identity.exists());
    std::fs::write(&identity, "schema = [\n").unwrap();
    let deleted = said(&with_services(
        &world,
        &["team", "delete", "research", "--yes"],
    ));
    assert!(
        deleted.contains("zed can't be read") && deleted.contains("lnk agent stop --agent zed"),
        "{deleted}"
    );
}

/// A narrower grant cut short before its member restarted is finished by
/// the same command again.
#[test]
fn a_narrower_grant_cut_short_is_finished_by_the_next() {
    let world = World::new("narrowcut");
    three(&world);
    let narrower = [
        "team", "add", "research", "--member", "zed", "--read", "notes",
    ];
    let dies = SYSTEMCTL.replace("esac", "  *disable*) kill -9 $PPID ;;\nesac");
    link_test_kit::write_program(&world.bin.join("systemctl"), dies).unwrap();
    link_test_kit::write_program(&world.bin.join("loginctl"), "#!/bin/sh\necho yes\n").unwrap();
    let mut cut = world.command(&narrower);
    let cut = cut.env_remove("LNK_SERVICES").output().unwrap();
    assert!(!cut.status.success());
    std::fs::write(world.bin.join("systemctl.log"), "").unwrap();
    let again = said(&with_services(&world, &narrower));
    let changed = changed(&world, &["zed"]);
    assert!(
        changed.contains(&"start zed".to_string()),
        "it runs on with the wider grant: {changed:?} {again}"
    );
}

/// A member whose grants can't be read may hold the team's memory, so one
/// turned off stops it as it does any other.
#[test]
fn a_teams_memory_turned_off_stops_a_member_it_cannot_read() {
    let world = World::new("memoryunread");
    three(&world);
    let on = definition(&world, |table| {
        table.insert(
            "settings".into(),
            toml::from_str::<toml::Value>("memory.enabled = true").unwrap(),
        );
    });
    let link = world.home.join("Link");
    let kept = link_files::layout::Home::TeamSpecs.at(&link);
    std::fs::copy(&on, kept.join("research.toml")).unwrap();
    let grants = link.join("Safe/Agents/zed/sandbox.toml");
    assert!(grants.exists());
    std::fs::write(&grants, "schema = [\n").unwrap();
    let off = said(&with_services(&world, &["team-memory", "stop", "research"]));
    let changed = changed(&world, &["zed"]);
    assert!(
        changed.contains(&"stop zed".to_string()),
        "{changed:?} {off}"
    );
}

/// A member given less of a team's folder as another grant of its is
/// taken holds neither: each command changes what the other left.
#[cfg(target_os = "linux")]
#[test]
fn a_member_changed_twice_at_once_keeps_neither() {
    let world = World::new("offtwo");
    three(&world);
    ok(&world.lnk(&[
        "permission",
        "add",
        "--agent",
        "zed",
        "--localhost.ports",
        "4101",
    ]));
    let losing = world.home.join(".lnk/safe/agents/zed/losing");
    let locks = [common::lock_of(&world.home, &losing)];
    std::fs::create_dir_all(locks[0].parent().unwrap()).unwrap();
    let held = link_files::lock_file(&locks[0]).unwrap();
    let commands = [
        &[
            "team", "add", "research", "--member", "zed", "--read", "notes",
        ][..],
        &[
            "permission",
            "remove",
            "--agent",
            "zed",
            "--localhost.ports",
            "4101",
        ],
    ]
    .map(|args| world.command(args));
    let said = common::at_once(commands, held, &locks).map(|output| ok(&output));
    let left = read(&world.home.join("Link/Safe/Agents/zed/sandbox.toml"));
    assert!(
        !left.contains("4101") && left.contains("[teams.research]\nread = [\"notes\"]\n"),
        "{left}\n{said:?}"
    );
}

/// A team that can't take each agent named isn't made: what was made of
/// it goes, the first agent taken in runs again without it, and the same
/// command then makes it.
#[test]
fn a_team_that_cannot_take_everyone_is_not_made() {
    let world = World::new("undone");
    world.add("ada");
    world.add("bea");
    let grants = world.home.join("Link/Safe/Agents/ada/sandbox.toml");
    let had = read(&grants);
    // Left by an earlier team of its name, so joining this one takes it.
    std::fs::write(
        &grants,
        format!("{had}\n[teams.research]\nwrite = [\".\"]\n"),
    )
    .unwrap();
    let noted = world.home.join(".lnk/safe/agents/bea/losses.toml");
    std::fs::create_dir_all(noted.join("in the way")).unwrap();
    let theirs = world.home.join("Link/Safe/Agents/bea/sandbox.toml");
    let kept = read(&theirs);
    std::fs::write(
        &theirs,
        format!("{kept}\n[teams.research]\nwrite = [\".\"]\n"),
    )
    .unwrap();
    let args = [
        "team", "create", "research", "--with", "ada", "--with", "bea", "--read", "notes",
    ];
    let refused = failed(&with_services(&world, &args));
    let team = world.home.join("Link/Safe/Teams/research.toml");
    assert!(!team.exists(), "{refused}");
    assert!(!read(&grants).contains("teams.research"), "{refused}");
    let changed = changed(&world, &["ada", "bea"]);
    assert_eq!(
        changed.last().unwrap(),
        "start ada",
        "{changed:?} {refused}"
    );
    std::fs::remove_dir_all(&noted).unwrap();
    let made = ok(&with_services(&world, &args));
    assert!(team.exists() && !made.contains("is put aside"), "{made}");
}

/// A member that couldn't be granted its folder isn't on the team.
#[test]
fn an_agent_that_cannot_be_granted_its_folder_does_not_join() {
    let world = World::new("unjoined");
    world.add("ada");
    ok(&world.lnk(&["team", "create", "research"]));
    let team = world.home.join("Link/Safe/Teams/research.toml");
    let before = read(&team);
    let grants = world.home.join("Link/Safe/Agents/ada/sandbox.toml");
    let had = read(&grants);
    std::fs::write(
        &grants,
        format!("{had}\n[teams.research]\nwrite = [\".\"]\n"),
    )
    .unwrap();
    let noted = world.home.join(".lnk/safe/agents/ada/losses.toml");
    std::fs::create_dir_all(noted.join("in the way")).unwrap();
    let args = [
        "team", "add", "research", "--member", "ada", "--read", "notes",
    ];
    let refused = failed(&with_services(&world, &args));
    assert_eq!(read(&team), before, "{refused}");
}
