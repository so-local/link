//! An install of several agents, each brought in once: wherever the
//! migration is cut, and whichever of them is named.
use super::failed;
use crate::schedules::{World, can_run, imported_with, ok, runs_stand_ins};

mod cut;
mod linked;
mod service;

const SERVICE: &str = ".config/systemd/user/openclaw-gateway.service";

/// A world whose OpenClaw holds `main`, its own agent, and `ops`, each with
/// a file of its own, run by one service.
fn world() -> World {
    let world = World::new();
    for (file, holds) in [
        (".openclaw/agents/main/agent/whose.md", "main's"),
        (".openclaw/agents/ops/agent/whose.md", "ops's"),
        (SERVICE, ""),
    ] {
        let at = world.home.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, holds).unwrap();
    }
    world
}

/// The agents under Link, each with whose files its copy holds.
fn here(world: &World) -> Vec<(String, String)> {
    let agents = std::fs::read_dir(world.home.join("Link/Safe/Agents")).unwrap();
    let mut here: Vec<_> = agents
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().join("agent.toml").exists())
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            let copy = world.home.join(format!(
                ".lnk/data/agents/{name}/harnesses/openclaw/.openclaw/agents/main/agent/whose.md"
            ));
            let whose = std::fs::read_to_string(&copy);
            (name, whose.unwrap_or_else(|err| err.to_string()))
        })
        .collect();
    here.sort();
    here
}

fn both(own: &str) -> Vec<(String, String)> {
    let mut both = vec![
        (own.to_string(), "main's".to_string()),
        ("ops".into(), "ops's".into()),
    ];
    both.sort();
    both
}

/// `args` run, stopped before step `stop` of all: what it said.
#[track_caller]
fn cut(world: &World, args: &[&str], stop: usize) -> String {
    let output = world
        .command(args)
        .env("LNK_TEST_MIGRATE_STOP", stop.to_string())
        .output()
        .unwrap();
    failed(output)
}

/// How many steps `said` counts, each named once as it starts.
fn steps_of(said: &str) -> usize {
    assert!(!said.contains("Done: "), "a step is said twice: {said}");
    said.lines()
        .filter(|line| {
            line.strip_prefix('[')
                .and_then(|line| line.split_once(']'))
                .is_some_and(|(count, _)| count.contains('/'))
        })
        .count()
}

/// Cut anywhere, the same command brings in what's left: an agent that's in
/// is left as it is, whatever harness runs it since, and never comes in
/// again under another name.
#[test]
fn a_migration_of_several_carries_on_wherever_it_was_cut() {
    if !can_run() {
        return;
    }
    let plain = ["migrate", "--from", "openclaw", "--yes"];
    // Every step of both: making each, the service, and their copies.
    let whole = world();
    let said = ok(whole.run(&plain));
    let steps = steps_of(&said);
    assert!(steps >= 5, "{said}");
    for stop in 0..steps {
        let world = world();
        cut(&world, &plain, stop);
        ok(world.run(&plain));
        assert_eq!(here(&world), both("openclaw"), "cut before step {stop}");
        let again = ok(world.run(&["migrate", "--from", "openclaw", "--agent", "spare", "--yes"]));
        let left = "openclaw is under Link already: left as it is.";
        assert!(again.contains(left), "{again}");
        assert_eq!(here(&world), both("openclaw"));
    }
    // Under a name of its owner's, and by another harness since.
    let world = world();
    let named = ["migrate", "--from", "openclaw", "--agent", "spare", "--yes"];
    let steps = steps_of(&ok(self::world().run(&named)));
    cut(&world, &named, steps - 1);
    let toml = world.home.join("Link/Safe/Agents/spare/agent.toml");
    let spec = std::fs::read_to_string(&toml).unwrap();
    assert!(spec.contains("harness = \"openclaw\""), "{spec}");
    let link = spec.replace("harness = \"openclaw\"", "harness = \"link\"");
    std::fs::write(&toml, link).unwrap();
    ok(world.run(&plain));
    assert_eq!(here(&world), both("spare"));
}

/// A name one of its agents has means that agent alone, and the command that
/// a start of one cut off names carries that one on.
#[test]
fn a_name_of_one_of_its_agents_brings_in_that_one_alone() {
    if !can_run() {
        return;
    }
    let named = ["migrate", "--from", "openclaw", "--agent", "ops", "--yes"];
    let ops = vec![("ops".to_string(), "ops's".to_string())];
    let whole = world();
    let said = ok(whole.run(&named));
    assert_eq!(here(&whole), ops, "{said}");
    assert!(said.contains("1 agent is under Link"), "{said}");
    // Its service, which ran the other too, is said to stop with it.
    assert!(said.contains("the agents left in it stop too"), "{said}");
    let steps = steps_of(&said);
    for stop in 1..steps {
        let world = world();
        cut(&world, &named, stop);
        let refused = failed(world.run(&["start", "--agent", "ops", "--foreground"]));
        let next = "lnk agent migrate --from openclaw --agent ops";
        assert!(refused.contains(next), "{refused}");
        let said = ok(world.run(&named));
        assert_eq!(said.matches("Making the agent ops, run by").count(), 1);
        assert_eq!(here(&world), ops, "cut before step {stop}: {said}");
        // The rest comes in when it's asked for.
        ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
        assert_eq!(here(&world), both("openclaw"));
    }
}

/// An install's own agent never takes the name of another in it, though
/// that's the harness's own.
#[test]
fn an_installs_own_agent_never_shares_a_name() {
    if !can_run() {
        return;
    }
    let world = world();
    let agents = world.home.join(".openclaw/agents");
    std::fs::rename(agents.join("ops"), agents.join("openclaw")).unwrap();
    let refused = failed(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert!(
        refused.contains("lnk agent migrate --from openclaw --agent <name>"),
        "{refused}"
    );
    ok(world.run(&["migrate", "--from", "openclaw", "--agent", "spare", "--yes"]));
    assert_eq!(here(&world), [("spare".to_string(), "main's".to_string())]);
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    let brought = [("openclaw", "ops's"), ("spare", "main's")];
    assert_eq!(
        here(&world),
        brought.map(|(name, whose)| (name.to_string(), whose.to_string()))
    );
}

/// The command `said` names to carry a move in on, as words to run.
#[track_caller]
fn carry_on(said: &str) -> Vec<String> {
    let line = said
        .lines()
        .find_map(|line| line.trim().strip_prefix("lnk agent migrate "))
        .unwrap_or_else(|| panic!("no command carries it on: {said}"));
    let command = line.split("  ").next().unwrap();
    let mut words = vec!["migrate".to_string()];
    words.extend(command.split_whitespace().map(String::from));
    words.push("--yes".into());
    words
}

/// A move between two installs, cut on its way in, is carried on to where it
/// was going by the command it names, and by the one a start names.
#[test]
fn a_move_between_installs_cut_on_its_way_in_still_goes_out() {
    if !can_run() {
        return;
    }
    let moved = ["migrate", "--from", "openclaw", "--to", "hermes", "--yes"];
    let only = [&moved[..5], &["--agent", "ops", "--yes"]].concat();
    for (args, agent) in [(&moved[..], "openclaw"), (&only[..], "ops")] {
        for started in [false, true] {
            let world = world();
            let mut said = cut(&world, args, 1);
            if started {
                said = failed(world.run(&["start", "--agent", agent, "--foreground"]));
            }
            runs_stand_ins(&world, agent);
            let next = carry_on(&said);
            assert!(next.join(" ").contains("--to hermes"), "{said}");
            let next: Vec<&str> = next.iter().map(String::as_str).collect();
            let said = ok(world.run(&next));
            assert!(world.home.join(".hermes/config.yaml").is_file(), "{said}");
            assert_eq!(here(&world), [], "{said}");
        }
    }
}

/// Where an agent here has the name of one of an install's, that one comes
/// in under a name of its own, said first, however it's cut or named.
#[test]
fn an_agent_whose_name_is_taken_here_comes_in_under_another() {
    if !can_run() {
        return;
    }
    let taken = || {
        let world = world();
        let toml = world.home.join("Link/Safe/Agents/ops/agent.toml");
        // A whole one, made as the install's was, whose record then goes: it's
        // another's, no longer known as the install's.
        ok(world.run(&["migrate", "--from", "openclaw", "--agent", "ops", "--yes"]));
        let records = world.home.join(".lnk/safe/agents/migrations");
        std::fs::remove_file(records.join("ops-from-openclaw.toml")).unwrap();
        let service = world.home.join(SERVICE);
        std::fs::write(service, "").unwrap();
        let spec = std::fs::read_to_string(&toml).unwrap();
        (world, toml, spec)
    };
    let names = |world: &World| -> Vec<(String, String)> {
        let mut here = here(world);
        here.retain(|(name, _)| name != "ops");
        here
    };
    let owned = |name: &str, whose: &str| (name.to_string(), whose.to_string());
    let ops = owned("openclaw-ops", "ops's");
    let all = [owned("openclaw", "main's"), ops.clone()];
    let plain = ["migrate", "--from", "openclaw", "--yes"];
    let (whole, toml, spec) = taken();
    let said = ok(whole.run(&plain));
    assert!(said.contains("comes in as openclaw-ops"), "{said}");
    assert_eq!(names(&whole), all, "{said}");
    assert_eq!(std::fs::read_to_string(toml).unwrap(), spec);
    let steps = steps_of(&said);
    for stop in 0..steps {
        let (world, toml, spec) = taken();
        cut(&world, &plain, stop);
        ok(world.run(&plain));
        assert_eq!(names(&world), all, "cut before step {stop}");
        let again = ok(world.run(&plain));
        assert!(
            again.contains("openclaw-ops is under Link already"),
            "{again}"
        );
        assert_eq!(names(&world), all);
        assert_eq!(std::fs::read_to_string(toml).unwrap(), spec);
    }
    // Alone, by the name it has there, and carried on by the one it has here.
    let (world, ..) = taken();
    let named = ["migrate", "--from", "openclaw", "--agent", "ops", "--yes"];
    cut(&world, &named, 1);
    let refused = failed(world.run(&["start", "--agent", "openclaw-ops", "--foreground"]));
    let next = carry_on(&refused);
    assert!(next.contains(&"openclaw-ops".to_string()), "{refused}");
    let next: Vec<&str> = next.iter().map(String::as_str).collect();
    ok(world.run(&next));
    assert_eq!(names(&world), [ops]);
}

/// With no one to ask, as when an agent runs it, the whole plan of an install
/// of several is shown up to the question that goes ahead, and nothing moves.
#[test]
fn a_plan_of_several_is_shown_whole_with_no_one_to_ask() {
    if !can_run() {
        return;
    }
    let world = world();
    let said = failed(world.run(&["migrate", "--from", "openclaw"]));
    assert!(said.contains("Go ahead"), "{said}");
    assert!(!said.contains("Bring in ops?"), "{said}");
    assert!(world.home.join(SERVICE).exists(), "{said}");
    assert!(!world.home.join(".openclaw/agents/ops").is_symlink());
    assert!(!world.home.join("Link/Safe/Agents/ops").exists(), "{said}");
}

/// Asked for by its harness's name for it, the install's own agent comes
/// alone, as any other of them does.
#[test]
fn the_installs_own_named_as_its_harness_does_comes_alone() {
    if !can_run() {
        return;
    }
    let world = world();
    let said = ok(world.run(&["migrate", "--from", "openclaw", "--agent", "main", "--yes"]));
    assert_eq!(
        here(&world),
        [("main".to_string(), "main's".to_string())],
        "{said}"
    );
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert_eq!(here(&world), both("main"));
}
