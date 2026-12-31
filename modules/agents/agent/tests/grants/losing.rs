//! What's taken from an agent leaves it at once: however its service
//! stands, before anything slow, and on a second try after one cut short.

use super::agents_grants::{BROKEN, agent_units, running_with_a_grant};
use super::*;
use std::collections::BTreeSet;

/// The lines of the fake systemd's log that name an agent's service.
fn calls(world: &World) -> Vec<String> {
    read(&world.bin.join("systemctl.log"))
        .lines()
        .filter(|line| line.contains("lnk-agent-") || line.starts_with("harness "))
        .map(str::to_string)
        .collect()
}

/// Whether the fake systemd was told to start an agent's service again.
fn restarted(world: &World) -> bool {
    calls(world)
        .iter()
        .any(|call| call.starts_with("--user restart lnk-agent-"))
}

/// Agent `main`'s ID, by its service's name.
fn id(world: &World) -> String {
    let unit = agent_units(world).remove(0);
    let unit = unit.file_stem().unwrap().to_str().unwrap();
    unit.strip_prefix("lnk-agent-").unwrap().to_string()
}

/// A service that crashed and waits to start again runs no process, and
/// comes back as it was last made: a removal gives it a new one.
#[test]
fn an_agent_between_restarts_loses_a_grant_too() {
    let world = World::new("lose-between");
    running_with_a_grant(&world);
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let taken = ok(&world.lnk(&["permission", "remove", "--files.read", "~"]));
    assert!(restarted(&world), "it comes back as it was: {taken}");
}

/// As a grant of its own does, one of its harness's leaves an agent
/// between restarts.
#[test]
fn an_agent_between_restarts_loses_a_harness_grant_too() {
    let world = World::new("lose-harness");
    running_with_a_grant(&world);
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let grants = world.grants("plain");
    std::fs::create_dir_all(grants.parent().unwrap()).unwrap();
    std::fs::write(
        &grants,
        "schema = 1\nrisks = [\"bridge\"]\nanswered = [\"bridge\"]\n",
    )
    .unwrap();
    let args = [
        "harness-permission",
        "remove",
        "bridge",
        "--harness",
        "plain",
    ];
    let taken = ok(&world.lnk(&args));
    assert!(restarted(&world), "it comes back as it was: {taken}");
}

/// A harness that notes each of its steps in the fake systemd's log.
const NOTED: &str = r#"#!/bin/sh
echo "harness $1" >> "$(dirname "$0")/systemctl.log"
case "$1" in
  contract) printf '{"version":1,"proxy":false,"state":{"export":["sessions"],"import":["sessions"]},"notes":true}' ;;
  command) printf '{"argv":["/bin/true"],"ports":[]}' ;;
  *) exit 0 ;;
esac
"#;

/// What a start asks of its harness can take minutes or hang, so an
/// agent that lost something stops before any of it.
#[test]
fn an_agent_that_lost_a_grant_stops_before_its_restart_sets_up() {
    let world = World::new("lose-first");
    running_with_a_grant(&world);
    link_test_kit::write_program(&world.bin.join("lnk-plain"), NOTED).unwrap();
    ok(&world.lnk(&["permission", "remove", "--files.read", "~"]));
    let calls = calls(&world);
    let at = |what: &str| calls.iter().position(|call| call.contains(what));
    let (stop, setup) = (at("--now lnk-agent-"), at("harness install"));
    assert!(setup.is_some() && stop < setup, "{calls:#?}");
}

/// A removal cut short once its grant was saved leaves the agent running
/// with more than it's granted: the same command again puts it right.
#[test]
fn a_removal_cut_short_is_finished_by_the_next() {
    let world = World::new("lose-again");
    running_with_a_grant(&world);
    let dies = SYSTEMCTL.replace(
        "  *) exit 0 ;;",
        "  *disable*) kill -9 $PPID ;;\n  *) exit 0 ;;",
    );
    assert_ne!(dies, SYSTEMCTL);
    link_test_kit::write_program(&world.bin.join("systemctl"), dies).unwrap();
    let args = ["permission", "remove", "--files.read", "~"];
    failed(&world.lnk(&args));
    assert!(!read(&world.sandbox("main")).contains("\"~\""));
    assert!(!restarted(&world));
    link_test_kit::write_program(&world.bin.join("systemctl"), SYSTEMCTL).unwrap();
    let again = ok(&world.lnk(&args));
    assert!(restarted(&world), "it runs on with the grant: {again}");
    // Put right, a third changes nothing.
    std::fs::write(world.bin.join("systemctl.log"), "").unwrap();
    let third = ok(&world.lnk(&args));
    assert!(!restarted(&world), "{third}");
}

/// Whether a running agent restarts is asked before its tool goes: a
/// question left unanswered changes nothing.
#[test]
fn a_tools_removal_asks_before_it_saves() {
    let world = World::new("lose-asked");
    running_with_a_grant(&world);
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let mut on: toml::Table = toml::from_str(&read(&settings)).unwrap();
    on["behavior"]["tool"]["file"]["enabled"] = true.into();
    std::fs::write(&settings, toml::to_string(&on).unwrap()).unwrap();
    let before = read(&settings);
    let asked = failed(&world.in_terminal(&["tool", "remove", "file"], ""));
    assert!(asked.contains("Restart main now"), "{asked}");
    assert_eq!(read(&settings), before, "{asked}");
}

/// An agent is said to be stopped only once systemd agrees: one it
/// can't stop is said to run on.
#[test]
fn an_agent_systemd_cannot_stop_is_never_said_to_be_stopped() {
    let world = World::new("lose-stuck");
    running_with_a_grant(&world);
    let stuck = SYSTEMCTL.replace(
        "  *) exit 0 ;;",
        "  *disable*|*stop*) exit 1 ;;\n  *) exit 0 ;;",
    );
    assert_ne!(stuck, SYSTEMCTL);
    link_test_kit::write_program(&world.bin.join("systemctl"), stuck).unwrap();
    link_test_kit::write_program(&world.bin.join("lnk-plain"), BROKEN).unwrap();
    let taken = failed(&world.lnk(&["permission", "remove", "--files.read", "~"]));
    assert!(
        taken.contains("may still run") && !taken.contains("main is stopped"),
        "{taken}"
    );
}

/// How each command that declares it takes something away is tried.
const TAKING: &[(&str, &[&str])] = &[
    ("agent.agent.disconnect", &["disconnect", "slack"]),
    (
        "agent.agent.restart",
        &["restart", "--agent", "main", "--tool.file.enabled", "false"],
    ),
    ("agent.agent.route", &["route", "--none"]),
    ("agent.agent.secret", &["secret", "wire"]),
    (
        "agent.agent.start",
        &["start", "--agent", "main", "--tool.file.enabled", "false"],
    ),
    (
        "agent.harness-permission.add",
        &["harness-permission", "add", "--harness", "plain", "bridge"],
    ),
    (
        "agent.harness-permission.remove",
        &[
            "harness-permission",
            "remove",
            "--harness",
            "plain",
            "bridge",
        ],
    ),
    (
        "agent.harness.delete",
        &["harness", "delete", "--harness", "plain", "--yes"],
    ),
    (
        "agent.harness.reset",
        &["harness", "reset", "--harness", "plain"],
    ),
    ("agent.memory.stop", &["memory", "stop"]),
    (
        "agent.model.set",
        &["model", "set", "anthropic/claude-haiku-5-5"],
    ),
    (
        "agent.permission.add",
        &["permission", "add", "--internet.per_minute", "5"],
    ),
    (
        "agent.permission.remove",
        &["permission", "remove", "--files.read", "~"],
    ),
    (
        "agent.share.remove",
        &["share", "remove", "C0TEAM", "--connection", "slack"],
    ),
    (
        "agent.team-memory.stop",
        &["team-memory", "stop", "research"],
    ),
    (
        "agent.team.add",
        &[
            "team", "add", "research", "--member", "main", "--read", "notes",
        ],
    ),
    (
        "agent.team.create",
        &["team", "create", "earlier", "--with", "main"],
    ),
    (
        "agent.team.delete",
        &["team", "delete", "research", "--yes"],
    ),
    (
        "agent.team.remove",
        &["team", "remove", "research", "--member", "main"],
    ),
    ("agent.tool.remove", &["tool", "remove", "file"]),
    ("agent.webhook.delete", &["webhook", "delete", "deploys"]),
];

/// Agent `main` with something for each of [`TAKING`] to take, its
/// service between two starts and its harness broken.
fn with_much_to_lose(world: &World, action: &str) {
    running_with_a_grant(world);
    let team = [
        "team", "create", "research", "--with", "main", "--write", ".",
    ];
    ok(&world.lnk(&team));
    let safe = world.home.join("Link/Safe");
    let change = |file: PathBuf, change: &dyn Fn(String) -> String| {
        std::fs::write(&file, change(read(&file))).unwrap();
    };
    if action == "agent.team.create" {
        // Granted a folder by a team of that name, gone since.
        change(world.sandbox("main"), &|had| {
            format!("{had}\n[teams.earlier]\nwrite = [\".\"]\n")
        });
    }
    if action == "agent.team-memory.stop" {
        change(safe.join("Teams/research.toml"), &|had| {
            format!("{had}\n[settings.memory]\nenabled = true\n")
        });
    }
    let connected = link_agent_contract::testing::connection(
        "slack",
        &["bot_token", "app_token"],
        "allowed_users = [\"U0DANA\"]",
        "id = \"U0BOT\"\nname = \"link-main\"\nteam = \"Acme\"",
    );
    let more = match action {
        "agent.agent.disconnect" => connected,
        "agent.share.remove" => {
            format!("{connected}\n[behavior.access]\nmessage = [\"chat:slack:C0TEAM\"]\n")
        }
        "agent.webhook.delete" => {
            "[webhooks.deploys]\nid = \"0123456789abcdef0123456789abcdef\"\n".to_string()
        }
        _ => String::new(),
    };
    change(safe.join("Agents/main/agent.toml"), &|had| match action {
        "agent.memory.stop" => format!("memory = \"memory\"\n{had}"),
        _ => format!("{had}\n{more}"),
    });
    if [
        "agent.agent.start",
        "agent.agent.restart",
        "agent.tool.remove",
    ]
    .contains(&action)
    {
        tool_on(world, "file");
    }
    if action.starts_with("agent.harness") {
        let grants = world.grants("plain");
        std::fs::create_dir_all(grants.parent().unwrap()).unwrap();
        // What can't be read may have granted anything, and is written
        // anew.
        let kept = match action {
            "agent.harness-permission.remove" => {
                "schema = 1\nrisks = [\"bridge\"]\nanswered = [\"bridge\"]\n"
            }
            _ => "schema = 1\nrisks = 7\n",
        };
        std::fs::write(&grants, kept).unwrap();
    }
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let broken = match action {
        // It still says what it asks for.
        "agent.harness-permission.add" => NOTED.replace(
            "  *) exit 0 ;;",
            "  needs) printf '{\"risks\":[{\"name\":\"bridge\",\"why\":\"to answer\"}]}' ;;\n  *) exit 1 ;;",
        ),
        _ => BROKEN.to_string(),
    };
    link_test_kit::write_program(&world.bin.join("lnk-plain"), broken).unwrap();
}

/// What one of [`TAKING`] said, where its agent didn't stop.
fn ran_on_after((action, args): &(&str, &[&str])) -> Option<String> {
    let world = World::new(&format!("lose-{}", action.replace('.', "-")));
    with_much_to_lose(&world, action);
    let had = agent_units(&world).len();
    let taken = text(&match *action {
        // These ask first, in a terminal.
        "agent.memory.stop" | "agent.tool.remove" => world.in_terminal(args, "y\n"),
        _ => world.lnk(args),
    });
    // These two stop it before anything else, as they say.
    let told = ["agent.harness.delete", "agent.agent.restart"].contains(action)
        || taken.contains("main is stopped");
    let ran_on = had != 1 || !agent_units(&world).is_empty() || !told;
    ran_on.then(|| format!("{action} ({had}): {taken}"))
}

/// Every command that declares it may take something away stops an agent
/// that can't restart without it, one between restarts too. A new one
/// fails here until it's tried.
#[test]
fn whatever_is_taken_away_never_stays_with_an_agent_that_cannot_restart() {
    let declared: toml::Table = toml::from_str(include_str!("../../actions.toml")).unwrap();
    let takes: BTreeSet<&str> = declared["actions"]
        .as_table()
        .unwrap()
        .iter()
        .filter(|(_, action)| action.get("takes").and_then(toml::Value::as_bool) == Some(true))
        .map(|(name, _)| name.as_str())
        .collect();
    // Each in a world of its own, a few side by side.
    let ran_on: Vec<String> = std::thread::scope(|scope| {
        let some: Vec<_> = TAKING
            .chunks(3)
            .map(|some| scope.spawn(|| some.iter().filter_map(ran_on_after).collect::<Vec<_>>()))
            .collect();
        some.into_iter()
            .flat_map(|one| one.join().unwrap())
            .collect()
    });
    assert!(ran_on.is_empty(), "{}", ran_on.join("\n"));
    assert_eq!(
        takes,
        TAKING
            .iter()
            .map(|(action, _)| *action)
            .collect::<BTreeSet<_>>()
    );
}

/// Each agent's bridge key in `world`.
fn bound(world: &World) -> Vec<PathBuf> {
    let keys = world.home.join(".lnk/safe/agents/credentials");
    if !keys.exists() {
        return Vec::new();
    }
    let hidden = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().starts_with('.');
    std::fs::read_dir(keys)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| !hidden(path))
        .collect()
}

/// Has the first install in `world` say it's there ([`set_up`]) and wait
/// to be let go, by the file `go`.
fn pause_install(world: &World) {
    let waits = NOTED.replace(
        "  contract)",
        "  install)
    here=$(dirname \"$0\")
    if mkdir \"$here/setting-up\" 2>/dev/null; then
      while [ ! -e \"$here/go\" ]; do sleep 0.05; done
    fi ;;
  contract)",
    );
    link_test_kit::write_program(&world.bin.join("lnk-plain"), waits).unwrap();
}

/// Waits until a start in `world` is in its paused install.
fn set_up(world: &World) {
    link_test_kit::wait::eventually(
        "the start sets its harness up",
        std::time::Duration::from_secs(20),
        || world.bin.join("setting-up").exists().then_some(()),
    );
}

/// A start that has its bridge key and waits its turn as the key is taken
/// back, for something its agent lost, takes a new one: it never runs
/// with its bridge refused.
#[test]
fn a_start_whose_key_was_taken_back_sets_up_again() {
    let world = World::new("lose-key-start");
    running_with_a_grant(&world);
    ok(&world.lnk(&["stop", "--agent", "main"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    assert_eq!(bound(&world), Vec::<PathBuf>::new());
    let losing = world.home.join(".lnk/safe/agents/main/losing");
    pause_install(&world);
    let said = world.root.join("said");
    let starting = world
        .command(&["start", "--agent", "main"], &[])
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&said).unwrap())
        .spawn()
        .unwrap();
    // Held once its settings are saved, which waits for the lock too.
    set_up(&world);
    let held = link_files::lock_file(&common::lock_of(&world.home, &losing)).unwrap();
    std::fs::write(world.bin.join("go"), "").unwrap();
    link_test_kit::wait::eventually(
        "the start waits its turn",
        std::time::Duration::from_secs(20),
        || {
            read(&said)
                .contains("Waiting for another command")
                .then_some(())
        },
    );
    let was = bound(&world);
    assert_eq!(was.len(), 1, "{was:?}");
    std::fs::remove_file(&was[0]).unwrap();
    drop(held);
    let started = starting.wait_with_output().unwrap();
    assert!(started.status.success(), "{}", read(&said));
    assert!(restarted(&world));
    assert_eq!(
        bound(&world).len(),
        1,
        "it runs with no key: {}",
        read(&said)
    );
}

/// An agent started while a removal stops another of its harness keeps
/// what it started with.
#[test]
fn an_agent_started_as_another_is_stopped_keeps_its_key() {
    let world = World::new("lose-meanwhile");
    running_with_a_grant(&world);
    let files = world.home.join("Link/Agents/work/home");
    let files = files.display().to_string();
    ok(&world.lnk(&[
        "create",
        "work",
        "--harness",
        "plain",
        "--model.service",
        "anthropic",
        "--no-sandbox",
        "--run.files",
        &files,
    ]));
    ok(&world.lnk(&["stop", "--agent", "work"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let grants = world.grants("plain");
    std::fs::create_dir_all(grants.parent().unwrap()).unwrap();
    let kept = "schema = 1\nrisks = [\"bridge\"]\nanswered = [\"bridge\"]\n";
    std::fs::write(&grants, kept).unwrap();
    // The first stop says it's there and waits to be let go.
    let waits = SYSTEMCTL.replace(
        "  *) exit 0 ;;",
        "  *disable*)
    if mkdir \"$here/stopping\" 2>/dev/null; then
      while [ ! -e \"$here/go\" ]; do sleep 0.05; done
    fi ;;
  *) exit 0 ;;",
    );
    link_test_kit::write_program(&world.bin.join("systemctl"), waits).unwrap();
    let args = [
        "harness-permission",
        "remove",
        "bridge",
        "--harness",
        "plain",
    ];
    let removing = world
        .command(&args, &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    link_test_kit::wait::eventually(
        "the removal stops the first",
        std::time::Duration::from_secs(20),
        || world.bin.join("stopping").exists().then_some(()),
    );
    ok(&world.lnk(&["start", "--agent", "work"]));
    std::fs::write(world.bin.join("go"), "").unwrap();
    ok(&removing.wait_with_output().unwrap());
    let bound = bound(&world);
    assert_eq!(bound.len(), 2, "one runs with no key: {bound:?}");
}

/// A removal cut short once its grant was saved, from an agent already
/// stopped, is finished by the same command: what it left running ends.
#[test]
fn a_removal_given_again_ends_what_a_stopped_agent_left() {
    let mut kept = Vec::new();
    for args in [
        &["permission", "remove", "--files.write", "~/gone"][..],
        &["tool", "remove", "file"],
        &[
            "harness-permission",
            "remove",
            "bridge",
            "--harness",
            "plain",
        ],
    ] {
        let world = World::new(&format!("lose-left-{}", args[0]));
        running_with_a_grant(&world);
        let grants = world.grants("plain");
        std::fs::create_dir_all(grants.parent().unwrap()).unwrap();
        std::fs::write(&grants, "schema = 1\nanswered = [\"bridge\"]\n").unwrap();
        ok(&world.lnk(&["stop", "--agent", "main"]));
        std::fs::remove_file(world.bin.join("active")).unwrap();
        with_a_background_command(&world);
        let said = text(&world.lnk(args));
        if !ended_in_the_background(&world) {
            kept.push(format!("{args:?}: {said}"));
        }
    }
    assert!(kept.is_empty(), "{}", kept.join("\n"));
}

/// An agent's own tool is refused by the ID it holds here, whichever
/// letters its ID has; a tool of the owner's that only looks alike isn't.
#[test]
fn an_agents_own_tool_is_known_by_the_ids_here() {
    let world = World::new("lose-ledger");
    running_with_a_grant(&world);
    assert_eq!(id(&world).len(), 12);
    let ledger = world.home.join(".lnk/safe/agents/ids.toml");
    let kept = read(&ledger);
    let mut table: toml::Table = toml::from_str(&kept).unwrap();
    let retired = table
        .entry("retired")
        .or_insert_with(|| toml::Value::Array(Vec::new()));
    retired.as_array_mut().unwrap().push("abcdefghijkl".into());
    std::fs::write(&ledger, table.to_string()).unwrap();
    for command in [
        &["permission", "add", "--tools.names"][..],
        &["tool", "add"],
    ] {
        let granted = |tool: &str| failed(&world.lnk(&[command, &[tool]].concat()));
        let own = granted("browser-abcdefghijkl");
        assert!(own.contains("a tool of an agent's own"), "{own}");
        let owners = granted("browser-productivity");
        assert!(!owners.contains("a tool of an agent's own"), "{owners}");
    }
}

/// A tool of Link's turned on in agent `main`'s spec, by hand.
fn tool_on(world: &World, tool: &str) {
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let mut on: toml::Table = toml::from_str(&read(&settings)).unwrap();
    on["behavior"]["tool"][tool]["enabled"] = true.into();
    std::fs::write(&settings, toml::to_string(&on).unwrap()).unwrap();
}

/// A start sets up for minutes from grants it read as it began: one
/// removed meanwhile is never missed, so it's set up again without it.
#[test]
fn a_grant_removed_as_the_agent_starts_is_not_missed() {
    let world = World::new("lose-race");
    running_with_a_grant(&world);
    ok(&world.lnk(&["stop", "--agent", "main"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    pause_install(&world);
    let starting = world
        .command(&["start", "--agent", "main"], &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    set_up(&world);
    ok(&world.lnk(&["permission", "remove", "--files.read", "~"]));
    let removed = calls(&world).len();
    std::fs::write(world.bin.join("go"), "").unwrap();
    let started = ok(&starting.wait_with_output().unwrap());
    let after = calls(&world).split_off(removed);
    let at = |what: &str| after.iter().position(|call| call.contains(what));
    let (setup, start) = (at("harness install"), at("--user restart lnk-agent-"));
    assert!(
        setup.is_some() && setup < start,
        "it started with what it had read before: {after:#?}\n{started}"
    );
}

/// A start that gives a running agent less stops it before anything that
/// can fail: one that can't start with it doesn't run on with more.
#[test]
fn a_start_with_less_never_leaves_the_agent_with_more() {
    let mut ran_on = Vec::new();
    for case in ["tool", "file", "restart"] {
        let world = World::new(&format!("lose-start-{case}"));
        if case == "file" && !world.sandboxed {
            continue;
        }
        running_with_a_grant(&world);
        tool_on(&world, "file");
        let narrower = world.root.join("narrower.toml");
        let text = link_agent_contract::agent_sandbox::AgentSandbox::link();
        std::fs::write(&narrower, text.text("main").unwrap()).unwrap();
        let narrower = narrower.display().to_string();
        let args: &[&str] = match case {
            "tool" => &["start", "--agent", "main", "--tool.file.enabled", "false"],
            "restart" => &["restart", "--agent", "main", "--tool.file.enabled", "false"],
            _ => &["start", "--agent", "main", "--sandbox", &narrower],
        };
        link_test_kit::write_program(&world.bin.join("lnk-plain"), BROKEN).unwrap();
        let started = failed(&world.lnk(args));
        // A restart stops it before anything, as it says it does.
        let told = case == "restart" || started.contains("main is stopped");
        if !agent_units(&world).is_empty() || !told {
            ran_on.push(format!("{case}: {started}"));
        }
    }
    assert!(ran_on.is_empty(), "{}", ran_on.join("\n"));
}

/// A removal cut short between its stop and its start left the agent
/// stopped, with nobody told: the same command again starts it.
#[test]
fn a_removal_cut_short_before_its_start_is_finished_by_the_next() {
    let world = World::new("lose-between-cut");
    running_with_a_grant(&world);
    let dies = NOTED.replace("  contract)", "  install) kill -9 $PPID ;;\n  contract)");
    link_test_kit::write_program(&world.bin.join("lnk-plain"), dies).unwrap();
    let args = ["permission", "remove", "--files.read", "~"];
    failed(&world.lnk(&args));
    assert!(agent_units(&world).is_empty() && !restarted(&world));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    link_test_kit::write_program(&world.bin.join("lnk-plain"), PLAIN).unwrap();
    let again = ok(&world.lnk(&args));
    assert!(restarted(&world), "it stays stopped: {again}");
    std::fs::write(world.bin.join("systemctl.log"), "").unwrap();
    // Stopped by its owner, it stays so.
    ok(&world.lnk(&["stop", "--agent", "main"]));
    ok(&world.lnk(&args));
    assert!(!restarted(&world));
}

/// A tool taken with no terminal to ask in and no `--yes` is gone from
/// its settings, but the agent runs on: the command fails, and says what
/// the agent still has and what finishes it.
#[test]
fn a_tool_taken_with_nobody_to_ask_says_it_is_not_finished() {
    let world = World::new("lose-unasked");
    running_with_a_grant(&world);
    tool_on(&world, "file");
    let taken = failed(&world.lnk(&["tool", "remove", "file"]));
    assert!(
        taken.contains("keeps some of what you took away until it restarts")
            && taken.contains("A tool you took away is refused at its next call")
            && taken.contains("lnk agent restart --agent main"),
        "{taken}"
    );
    assert!(!restarted(&world), "{taken}");
    ok(&world.lnk(&["restart", "--agent", "main"]));
    assert!(restarted(&world));
}

/// A key moved out of the harness is one the agent loses.
#[test]
fn an_agent_that_cannot_restart_without_its_key_is_stopped() {
    let world = World::new("lose-key");
    running_with_a_grant(&world);
    link_test_kit::write_program(&world.bin.join("lnk-plain"), BROKEN).unwrap();
    let wired = failed(&world.lnk(&["secret", "wire"]));
    assert!(
        agent_units(&world).is_empty() && wired.contains("main is stopped"),
        "{wired}"
    );
}

/// Where what an agent loses can't be noted, nothing is taken from it,
/// and the command says what makes it work.
#[test]
fn a_loss_that_cannot_be_noted_takes_nothing_and_says_what_to_do() {
    let world = World::new("lose-unnoted");
    running_with_a_grant(&world);
    let noted = world.home.join(".lnk/safe/agents/main/losses.toml");
    match std::fs::remove_file(&noted) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => panic!("{err}"),
        _ => std::fs::create_dir_all(noted.join("in the way")).unwrap(),
    }
    let args = ["permission", "remove", "--files.read", "~"];
    let refused = failed(&world.lnk(&args));
    assert!(read(&world.sandbox("main")).contains("\"~\""), "{refused}");
    assert!(refused.contains("lnk agent stop --agent main"), "{refused}");
    ok(&world.lnk(&["stop", "--agent", "main"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    ok(&world.lnk(&args));
    assert!(!read(&world.sandbox("main")).contains("\"~\""));
}

/// Runs each of `commands` at once, each let go only once both wait for
/// what agent `main` loses to be saved, or are done: what each said.
#[cfg(target_os = "linux")]
fn at_once(world: &World, commands: [&[&str]; 2]) -> String {
    let safe = world.home.join(".lnk/safe/agents/main/losing");
    let locks = [safe, world.grants("plain")].map(|file| common::lock_of(&world.home, &file));
    std::fs::create_dir_all(locks[0].parent().unwrap()).unwrap();
    let held = link_files::lock_file(&locks[0]).unwrap();
    let commands = commands.map(|args| world.command(args, &[]));
    common::at_once(commands, held, &locks)
        .map(|output| ok(&output))
        .join("\n")
}

/// Two commands that change one agent's grants at once each change what
/// the other left: what one took never comes back with the other's copy,
/// and what one gave stays.
#[cfg(target_os = "linux")]
#[test]
fn two_changes_at_once_both_hold() {
    let world = World::new("lose-two");
    running_with_a_grant(&world);
    ok(&world.lnk(&["stop", "--agent", "main"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let grant =
        |what: &'static str, port: &'static str| ["permission", what, "--localhost.ports", port];
    ok(&world.lnk(&grant("add", "4101")));
    ok(&world.lnk(&grant("add", "4102")));
    let said = at_once(&world, [&grant("remove", "4101"), &grant("remove", "4102")]);
    let left = read(&world.sandbox("main"));
    assert!(
        !left.contains("4101") && !left.contains("4102"),
        "{left}\n{said}"
    );
    ok(&world.lnk(&grant("add", "4101")));
    let said = at_once(&world, [&grant("remove", "4101"), &grant("add", "4102")]);
    let left = read(&world.sandbox("main"));
    assert!(
        !left.contains("4101") && left.contains("4102"),
        "{left}\n{said}"
    );
    // What its harness asked for, as what it was granted.
    let grants = world.grants("plain");
    std::fs::create_dir_all(grants.parent().unwrap()).unwrap();
    let risks =
        "schema = 1\nrisks = [\"bridge\", \"camera\"]\nanswered = [\"bridge\", \"camera\"]\n";
    std::fs::write(&grants, risks).unwrap();
    let remove = |risk: &'static str| ["harness-permission", "remove", risk, "--harness", "plain"];
    let said = at_once(&world, [&remove("bridge"), &remove("camera")]);
    let left = read(&grants);
    assert!(!left.contains("\nrisks"), "{left}\n{said}");
}

/// A tool turned on waits for another command that's saving what the agent
/// has, and changes what that one left: a tool turned off meanwhile stays
/// off.
#[cfg(target_os = "linux")]
#[test]
fn a_tool_turned_on_brings_no_other_back() {
    let world = World::new("lose-tool-on");
    running_with_a_grant(&world);
    ok(&world.lnk(&["stop", "--agent", "main"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let losing = world.home.join(".lnk/safe/agents/main/losing");
    let lock = common::lock_of(&world.home, &losing);
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    let held = link_files::lock_file(&lock).unwrap();
    let said = world.root.join("said");
    let mut adding = world
        .command(&["tool", "add", "mcp", "--agent", "main", "--yes"], &[])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&said).unwrap())
        .spawn()
        .unwrap();
    let mut ended = None;
    link_test_kit::wait::eventually(
        "the add waits, or ends",
        std::time::Duration::from_secs(30),
        || {
            ended = adding.try_wait().unwrap();
            (ended.is_some() || read(&said).contains("Waiting for another command")).then_some(())
        },
    );
    assert!(ended.is_none(), "it didn't wait: {}", read(&said));
    // As the command that holds it turns another off.
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let mut off: toml::Table = toml::from_str(&read(&settings)).unwrap();
    off["behavior"]["tool"]["notepad"]["enabled"] = false.into();
    std::fs::write(&settings, toml::to_string(&off).unwrap()).unwrap();
    drop(held);
    assert!(adding.wait().unwrap().success(), "{}", read(&said));
    let left: toml::Table = toml::from_str(&read(&settings)).unwrap();
    let tools = &left["behavior"]["tool"];
    assert_eq!(tools["mcp"]["enabled"].as_bool(), Some(true), "{left}");
    assert_eq!(tools["notepad"]["enabled"].as_bool(), Some(false), "{left}");
}

/// Two chats unshared at once are both unshared.
#[cfg(target_os = "linux")]
#[test]
fn two_chats_unshared_at_once_are_both_gone() {
    let world = World::new("lose-chats");
    running_with_a_grant(&world);
    ok(&world.lnk(&["stop", "--agent", "main"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let connected = link_agent_contract::testing::connection(
        "slack",
        &["bot_token", "app_token"],
        "allowed_users = [\"U0DANA\"]",
        "id = \"U0BOT\"\nname = \"link-main\"\nteam = \"Acme\"",
    );
    let settings = world.home.join("Link/Safe/Agents/main/agent.toml");
    let shared = "[behavior.access]\nmessage = [\"chat:slack:C0ONE\", \"chat:slack:C0TWO\"]\n";
    let had = read(&settings);
    std::fs::write(&settings, format!("{had}\n{connected}\n{shared}")).unwrap();
    let remove = |chat: &'static str| ["share", "remove", chat, "--connection", "slack"];
    let said = at_once(&world, [&remove("C0ONE"), &remove("C0TWO")]);
    let left = read(&settings);
    assert!(
        !left.contains("C0ONE") && !left.contains("C0TWO"),
        "{left}\n{said}"
    );
}

/// Link run, noting what it's asked beside it, with a background command
/// of agent `main`'s to end.
fn with_a_background_command(world: &World) {
    let notes = "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/run-tool.log\"\n";
    link_test_kit::write_program(&world.bin.join("lnk-run-tool"), notes).unwrap();
    common::harness(&world.bin);
    std::fs::create_dir_all(world.home.join(".lnk/data/agents/main/run")).unwrap();
}

/// Whether Link run was told to end agent `main`'s background commands.
fn ended_in_the_background(world: &World) -> bool {
    let log = std::fs::read_to_string(world.bin.join("run-tool.log")).unwrap_or_default();
    log.lines()
        .any(|line| line.starts_with("stop") && line.contains("agents/main/run"))
}

/// A background command outlives what started it, and holds what it
/// started with: it ends with its agent, however that ended, and with
/// what an agent already stopped loses.
#[test]
fn no_background_command_keeps_what_its_agent_lost() {
    let mut kept = Vec::new();
    for case in ["harness deleted", "terminal ended", "stopped, then taken"] {
        let world = World::new(&format!("lose-run-{}", &case[..4]));
        running_with_a_grant(&world);
        match case {
            "harness deleted" => {
                with_a_background_command(&world);
                ok(&world.lnk(&["harness", "delete", "--harness", "plain", "--yes"]));
            }
            _ => {
                ok(&world.lnk(&["stop", "--agent", "main"]));
                std::fs::remove_file(world.bin.join("active")).unwrap();
                with_a_background_command(&world);
                match case {
                    "terminal ended" => ok(&world.start("main", &["start", "--agent", "main"])),
                    _ => ok(&world.lnk(&["permission", "remove", "--files.read", "~"])),
                };
            }
        }
        if !ended_in_the_background(&world) {
            kept.push(case);
        }
    }
    assert!(kept.is_empty(), "{kept:?}");
}

/// An agent whose harness was deleted stays stopped: a removal cut short
/// before that has nothing left to finish.
#[test]
fn an_agent_whose_harness_was_deleted_is_not_started_by_a_removal() {
    let world = World::new("lose-deleted");
    running_with_a_grant(&world);
    let dies = SYSTEMCTL.replace(
        "  *) exit 0 ;;",
        "  *disable*) kill -9 $PPID ;;\n  *) exit 0 ;;",
    );
    link_test_kit::write_program(&world.bin.join("systemctl"), dies).unwrap();
    let args = ["permission", "remove", "--files.read", "~"];
    failed(&world.lnk(&args));
    link_test_kit::write_program(&world.bin.join("systemctl"), SYSTEMCTL).unwrap();
    ok(&world.lnk(&["harness", "delete", "--harness", "plain", "--yes"]));
    std::fs::remove_file(world.bin.join("active")).unwrap();
    let again = ok(&world.lnk(&args));
    assert!(!restarted(&world), "it was started again: {again}");
}

/// A disconnect cut short once it was saved leaves what linked the
/// connection, a device's keys: the same command again removes it.
#[test]
fn a_disconnect_cut_short_is_finished_by_the_next() {
    let world = World::new("lose-link");
    running_with_a_grant(&world);
    let linked = world
        .home
        .join(".lnk/safe/agents/main/connections/slack/keys");
    std::fs::create_dir_all(linked.parent().unwrap()).unwrap();
    std::fs::write(&linked, "a device's keys").unwrap();
    let again = ok(&world.lnk(&["disconnect", "slack"]));
    assert!(!linked.exists(), "its keys stay: {again}");
    assert!(again.contains("what linked it is gone now"), "{again}");
    let third = ok(&world.lnk(&["disconnect", "slack"]));
    assert!(third.contains("isn't connected"), "{third}");
}
