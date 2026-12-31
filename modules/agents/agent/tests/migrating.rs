//! A move out of Link as it goes wrong, and what cleaning a source would
//! lose. Only the harness's own program and its set-up are stand-ins.
use crate::schedules::{
    OUT, World, began_with_schedules, can_run, imported_with, ok, put_aside, runs_stand_ins,
};
use std::path::PathBuf;
use std::time::Duration;

mod kept;
mod leaving;
mod left_behind;
mod several;
mod unread;

/// `args` run in a terminal where a person types `answer`: what it said.
#[track_caller]
pub(crate) fn typed(world: &World, args: &[&str], answer: &str) -> String {
    let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
    terminal.types(&[answer]).unwrap();
    let status = world
        .command(args)
        .stdin(terminal.stdio().unwrap())
        .stdout(terminal.stdio().unwrap())
        .stderr(terminal.stdio().unwrap())
        .status()
        .unwrap();
    let said = terminal.said(Duration::from_secs(30));
    assert!(status.success(), "{said}");
    said
}

/// A world with `openclaw` under Link, whose Hermes stand-in's own set-up
/// and its `--check` run a script first: `set_up` and `check`.
fn world_with(set_up: &str, check: &str) -> World {
    let world = World::new();
    // No schedule, which `--yes` never brings and `--clean` would ask of.
    std::fs::remove_file(world.home.join(".openclaw/cron/jobs.json")).unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let hermes = world.bin.join("lnk-hermes");
    let script = std::fs::read_to_string(&hermes).unwrap();
    let last = "      *) cat >/dev/null ;;\n";
    assert_eq!(script.matches(last).count(), 1);
    let script = script.replace(last, &format!("      *) cat >/dev/null\n{set_up}\n;;\n"));
    let checks = "      *\" --check \"*)\n";
    assert_eq!(script.matches(checks).count(), 1);
    let script = script.replace(checks, &format!("{checks}{check}\n"));
    link_test_kit::write_program(&hermes, script).unwrap();
    world
}

fn failed(output: std::process::Output) -> String {
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "{said}");
    said
}

/// However it's started, an agent isn't while a move writes it out, nor
/// between its last step and the move's record.
#[test]
fn nothing_starts_an_agent_until_its_move_out_is_recorded() {
    if !can_run() {
        return;
    }
    let tried = |name: &str, args: &str| {
        format!(
            "\"$LNK_EXE\" agent {args} > \"$HOME/{name}\" 2>&1 && echo started > \"$HOME/{name}\""
        )
    };
    let set_up = [
        tried("tried-start", "start --agent openclaw --foreground"),
        tried("tried-restart", "restart --agent openclaw"),
        tried("tried-set", "harness set hermes --agent openclaw --yes"),
        ": > \"$HOME/set-up\"".into(),
    ]
    .join("\n");
    let check = format!(
        "[ -e \"$HOME/set-up\" ] && {{ {}; }}",
        tried("tried-last", "start --agent openclaw --foreground")
    );
    let world = world_with(&set_up, &check);
    ok(world.run(&OUT));
    for name in ["tried-start", "tried-restart", "tried-set", "tried-last"] {
        let said = std::fs::read_to_string(world.home.join(name)).unwrap();
        assert!(said.contains("is being moved"), "{name}: {said}");
    }
}

/// The agent is stopped once more after it's written out, before the
/// harness's own program is set up: it runs in one place at a time.
#[test]
fn an_agent_is_stopped_before_its_harness_is_set_up_on_its_own() {
    if !can_run() {
        return;
    }
    let world = world_with("echo set-up >> \"$HOME/order\"", "");
    let core = world.bin.join("lnk");
    let script = std::fs::read_to_string(&core).unwrap().replacen(
        "#!/bin/sh\n",
        "#!/bin/sh\nif [ \"$*\" = 'agent -a openclaw stop' ] && [ -e \"$HOME/.hermes/config.yaml\" ]; then\n  \
         echo stopped >> \"$HOME/order\"\nfi\n",
        1,
    );
    link_test_kit::write_core(&core, script).unwrap();
    ok(world.run(&OUT));
    let order = std::fs::read_to_string(world.home.join("order")).unwrap();
    assert_eq!(order, "stopped\nset-up\n");
}

/// A set-up that turned the harness's service on, then failed: starting
/// the agent under Link, or clearing the move, turns that service off, and
/// a move that failed again as it was carried on is cleared whole.
#[test]
fn a_service_a_failed_move_turned_on_is_turned_off() {
    if !can_run() {
        return;
    }
    let service = "$HOME/.config/systemd/user/hermes-gateway.service";
    let set_up = format!(
        "mkdir -p \"$HOME/.config/systemd/user\"; : > \"{service}\"\n\
         [ -e \"$HOME/works\" ] || {{ echo 'no network' >&2; exit 1; }}"
    );
    let check = format!(
        "echo \"{{\\\"program\\\":\\\"/stand-in/hermes\\\",\\\"reused\\\":true,\\\"service\\\":\\\"{service}\\\",\\\"refused\\\":null}}\"; exit 0"
    );
    let world = world_with(&set_up, &check);
    let at = world
        .home
        .join(".config/systemd/user/hermes-gateway.service");
    let native = world.home.join(".hermes");
    assert!(failed(world.run(&OUT)).contains("no network"));
    assert!(at.exists() && native.exists());
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(!at.exists(), "the agent would run in two places");
    assert!(failed(world.run(&OUT)).contains("no network"));
    assert!(at.exists());
    // Carried on, and stuck at its stop: what's there is as the last left it.
    let core = world.bin.join("lnk");
    let works = std::fs::read_to_string(&core).unwrap();
    let stuck = works.replacen(
        "#!/bin/sh\n",
        "#!/bin/sh\n[ \"$*\" = 'agent -a openclaw stop' ] && { echo 'it is stuck' >&2; exit 1; }\n",
        1,
    );
    link_test_kit::write_core(&core, stuck).unwrap();
    assert!(failed(world.run(&OUT)).contains("it is stuck"));
    link_test_kit::write_core(&core, works).unwrap();
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!at.exists() && !native.exists());
    assert_eq!(put_aside(&world), Vec::<PathBuf>::new());
    // Then the next move lands in the harness's own home, and works.
    std::fs::write(world.home.join("works"), "").unwrap();
    ok(world.run(&OUT));
    assert!(native.join("config.yaml").is_file() && at.exists());
}

/// A home put aside is named when its source is cleaned, and goes only on
/// a yes typed to that.
#[test]
fn a_home_put_aside_is_named_by_clean() {
    if !can_run() {
        return;
    }
    let world = world_with("[ -e \"$HOME/works\" ] || exit 1", "");
    failed(world.run(&OUT));
    std::fs::write(world.home.join(".hermes/by-hand.md"), "by hand").unwrap();
    let cleared = world.run(&["delete", "openclaw", "--yes"]);
    let said = String::from_utf8_lossy(&cleared.stderr).into_owned();
    ok(cleared);
    assert!(said.contains("model key"), "{said}");
    let [kept] = &put_aside(&world)[..] else {
        panic!("{said}");
    };
    let name = kept.file_name().unwrap().to_str().unwrap();
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(said.contains(name), "{said}");
    assert!(kept.join("by-hand.md").is_file());
    let said = typed(&world, &["migrate", "--clean"], "no");
    assert!(said.contains(name) && kept.exists(), "{said}");
    std::fs::remove_dir_all(kept).unwrap();
    // Gone by itself, it's named no more.
    let said =
        String::from_utf8_lossy(&world.run(&["migrate", "--clean", "--yes"]).stderr).into_owned();
    assert!(!said.contains(name), "{said}");
}

/// An uninstall names the originals Link set aside, so a person sees how
/// many wait in Link's keeping before they go with the agents. Kept in the
/// agents part, `--keep agents` keeps them too.
#[test]
fn an_uninstall_names_the_homes_set_aside() {
    if !can_run() {
        return;
    }
    let world = world_with("[ -e \"$HOME/works\" ] || exit 1", "");
    failed(world.run(&OUT));
    std::fs::write(world.home.join(".hermes/by-hand.md"), "by hand").unwrap();
    ok(world.run(&["delete", "openclaw", "--yes"]));
    let [_] = &put_aside(&world)[..] else {
        panic!("one original should be set aside");
    };
    let parts = ok(world.run(&["uninstall", "--parts", "--json"]));
    let parts: serde_json::Value = serde_json::from_str(&parts).unwrap();
    let about = parts["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["name"] == "agents")
        .expect("an agents part")["about"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(about.contains("keeps 1 folder it set aside,"), "{about}");
}

/// Cleaning names each thing the migration left in the original alone, by
/// its name and never its value. `--yes` doesn't answer for them; a yes
/// typed to the list does.
#[test]
fn cleaning_sets_an_install_aside_without_leaking_its_secrets() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let original = world.home.join(".openclaw");
    std::fs::write(
        original.join(".env"),
        "BROWSER_DEBUG=valueone\nODD_API_KEY=valuetwo\n# OLD_TOKEN=valuethree\n",
    )
    .unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    std::fs::write(original.join("later.md"), "written after").unwrap();
    // A secret kept only in the original and a file changed since: `--yes`
    // names them, prints no value, and won't answer, so the original stays.
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(said.contains("--yes doesn't"), "{said}");
    assert!(
        !said.contains("valuetwo") && !said.contains("valuethree"),
        "{said}"
    );
    assert!(original.join(".env").is_file(), "{said}");
    // A yes typed to that list sets the original aside, whole, into Link's
    // keeping: the secrets only in its .env and the file changed since go
    // with it, recoverable, nothing lost at once, and no value is printed.
    let said = typed(&world, &["migrate", "--clean"], "yes");
    assert!(said.contains("set aside"), "{said}");
    assert!(!said.contains("valuetwo"), "{said}");
    assert!(!original.exists(), "{said}");
    let kept = world
        .home
        .join(link_files::layout::Hidden::AgentMove.relative_to_home());
    let aside = std::fs::read_dir(&kept)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|at| at.join(".openclaw/.env").is_file())
        .expect("the original is kept whole");
    let env = std::fs::read_to_string(aside.join(".openclaw/.env")).unwrap();
    assert!(env.contains("valuetwo"), "{env}");
    assert!(aside.join(".openclaw/later.md").is_file());
    // The agent under Link, that the install became, stays.
    assert!(world.home.join("Link/Safe/Agents/openclaw").exists());
}

/// With nothing left behind, `--yes` cleans as before.
#[test]
fn an_install_carried_whole_is_cleaned_with_yes() {
    if !can_run() {
        return;
    }
    let world = World::new();
    // Its service, off since: that Link put it away is no change of its.
    let service = ".config/systemd/user/openclaw-gateway.service";
    for file in [service, ".local/bin/openclaw"] {
        let at = world.home.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, "").unwrap();
    }
    // No schedule, which `--yes` never brings and so would be only there.
    std::fs::remove_file(world.home.join(".openclaw/cron/jobs.json")).unwrap();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    let stopped = world.home.join(".lnk/safe/agents/stopped-services");
    for gone in [
        world.home.join(".openclaw"),
        world.home.join(".local/bin/openclaw"),
        stopped.join(service),
    ] {
        assert!(!gone.exists(), "{}: {said}", gone.display());
    }
}

/// Cleaning an install never takes the home of another agent in it, as a
/// profile a move out wrote there is: the rest goes around it.
#[test]
fn cleaning_an_install_leaves_another_agents_profile() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let original = world.home.join(".hermes");
    std::fs::create_dir_all(original.join("memories")).unwrap();
    std::fs::write(original.join("config.yaml"), "{}\n").unwrap();
    ok(world.run(&["migrate", "--from", "hermes", "--yes"]));
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&OUT));
    let profile = original.join("profiles/openclaw");
    assert!(profile.join("config.yaml").is_file());
    let said = ok(world.run(&["migrate", "--clean", "--agent", "hermes", "--yes"]));
    assert!(profile.join("config.yaml").is_file(), "{said}");
    assert!(!original.join("config.yaml").exists(), "{said}");
}

/// A chat that comes back to Hermes is still its own: the receipt its ID
/// was made from names the home it began in, not where that home lands. An
/// agent with a name Hermes keeps for itself lands under another.
#[test]
fn a_hermes_agent_comes_back_with_its_chats_and_a_name_hermes_takes() {
    if !can_run() {
        return;
    }
    let world = World::new();
    // Its adapter's own answer to what a move out writes.
    let hermes = world.bin.join("lnk-hermes");
    let script = std::fs::read_to_string(&hermes).unwrap();
    let (_, real) = script.rsplit_once("  *) exec ").unwrap();
    let real = real.split(" \"$@\"").next().unwrap();
    let checks = "      *\" --check \"*)\n";
    let script = script.replace(checks, &format!("{checks}exec {real} \"$@\"\n"));
    link_test_kit::write_program(&hermes, script).unwrap();
    let original = world.home.join(".hermes");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(original.join("config.yaml"), "{}\n").unwrap();
    // Its model key, which its move out needs.
    std::fs::write(
        original.join(".env"),
        "ANTHROPIC_API_KEY=sk-ant-test-returns\n",
    )
    .unwrap();
    let home = original.display().to_string();
    let receipt = format!(r#"{{"profile_id":"{home}","principal":"me","cwd":"{home}/work"}}"#);
    let db = rusqlite::Connection::open(original.join("state.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE state_meta (key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE sessions (id TEXT PRIMARY KEY, session_key TEXT);
         INSERT INTO sessions VALUES ('local-1', 'agent:main:local:dm:local-1');
         INSERT INTO sessions VALUES ('2', 'agent:main:telegram:dm:7');",
    )
    .unwrap();
    db.execute("INSERT INTO state_meta VALUES ('receipt', ?1)", [&receipt])
        .unwrap();
    drop(db);
    ok(world.run(&["migrate", "--from", "hermes", "--yes"]));
    let out = [
        "migrate", "--from", "link", "--to", "hermes", "--agent", "hermes", "--yes",
    ];
    let said = ok(world.run(&out));
    let profile = original.join("profiles/hermes-link");
    assert!(said.contains("hermes-link"), "{said}");
    assert!(!original.join("profiles/hermes").exists());
    let db = rusqlite::Connection::open(profile.join("state.db")).unwrap();
    let back: String = db
        .query_row("SELECT value FROM state_meta", [], |row| row.get(0))
        .unwrap();
    let there = profile.display().to_string();
    let work = format!("{home}/work");
    assert_eq!(back, receipt.replace(&work, &format!("{there}/work")));
    // Its profile runs a gateway of its own, which names each chat as it
    // was begun.
    let keys: Vec<String> = db
        .prepare("SELECT session_key FROM sessions ORDER BY rowid")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        keys,
        ["agent:main:local:dm:local-1", "agent:main:telegram:dm:7"]
    );
}

/// The agent kept under Link goes on its own yes, and the install it once
/// came from, answered no, is still named after.
#[test]
fn a_source_kept_is_still_named_once_its_agent_is_cleaned() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&OUT));
    typed(&world, &["migrate", "--clean"], "yes\nno");
    assert!(!world.home.join("Link/Safe/Agents/openclaw").exists());
    let said = typed(&world, &["migrate", "--clean"], "no");
    assert!(said.contains("~/.openclaw"), "{said}");
    assert!(world.home.join(".openclaw/cron/jobs.json").is_file());
}

/// A file changed in the original after its copy was made goes with the
/// original into the keeping, not left in place, though the migration
/// stopped and was carried on since.
#[test]
fn cleaning_sets_aside_what_changed_before_a_migration_was_carried_on() {
    if !can_run() {
        return;
    }
    let world = World::new();
    began_with_schedules(&world);
    // Its copy made, and nothing after.
    let stopped = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    failed(stopped);
    let copy = world
        .home
        .join(".lnk/data/agents/openclaw/harnesses/openclaw/.openclaw");
    assert!(copy.join("cron/jobs.json").is_file());
    let later = world.home.join(".openclaw/later.md");
    std::fs::write(&later, "written after its copy").unwrap();
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    // The file changed after the copy won't go on `--yes`: it's named, and
    // the original stays.
    let said = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(said.contains("--yes doesn't"), "{said}");
    assert!(later.is_file(), "{said}");
    // A yes typed sets the original aside, the file changed since with it
    // into the keeping, recoverable, not left where it was.
    let said = typed(&world, &["migrate", "--clean"], "yes");
    assert!(said.contains("set aside"), "{said}");
    assert!(!later.is_file(), "{said}");
    let kept = world
        .home
        .join(link_files::layout::Hidden::AgentMove.relative_to_home());
    let found = std::fs::read_dir(&kept)
        .unwrap()
        .flatten()
        .any(|entry| entry.path().join(".openclaw/later.md").is_file());
    assert!(found, "the file changed since is kept: {said}");
}

/// A move out as one harness that stopped is cleared before one out as
/// another begins, which lands in that harness's own home.
#[test]
fn a_move_out_as_another_harness_clears_the_one_that_stopped() {
    if !can_run() {
        return;
    }
    let world = world_with("exit 1", "");
    failed(world.run(&OUT));
    let native = world.home.join(".hermes");
    assert!(native.exists());
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", "deepseek", "--agent", "openclaw", "--yes",
    ]));
    assert!(said.contains("cleared first"), "{said}");
    assert!(!native.exists(), "{said}");
    assert!(
        said.contains("DeepSeek's own install takes no conversations from elsewhere"),
        "{said}"
    );
    let record = world
        .home
        .join(".lnk/safe/agents/migrations/openclaw-from-link.toml");
    let record = std::fs::read_to_string(record).unwrap();
    assert!(!record.contains(".hermes"), "{record}");
    assert!(record.contains("deepseek"), "{record}");
}

/// A move begun while a start was still setting the agent up: that start
/// never runs it, the move goes on once it ended, and the next start brings
/// the agent back.
#[test]
fn a_start_never_runs_an_agent_that_moved_out_as_it_was_set_up() {
    if !can_run() {
        return;
    }
    let world = world_with("", "");
    let openclaw = world.bin.join("lnk-openclaw");
    let script = std::fs::read_to_string(&openclaw).unwrap();
    let configure = "  configure)\n    cat >/dev/null\n";
    assert_eq!(script.matches(configure).count(), 1);
    // The move as a person would run it, whatever the start gave its adapter.
    let command = world.command(&OUT);
    let mut words = vec!["env".to_string(), "-i".into()];
    for (name, value) in command.get_envs() {
        if let Some(value) = value {
            words.push(format!("{}={}", name.display(), value.display()));
        }
    }
    words.push(command.get_program().display().to_string());
    words.extend(OUT.map(str::to_string));
    let words: Vec<String> = words.iter().map(|w| format!("'{w}'")).collect();
    let words = words.join(" ");
    let at = world.home.join("move");
    let at = at.display();
    let apart = link_test_kit::process::APART;
    // Begun on its own, as from another terminal, and waited for until it
    // waits for this start.
    let moving = format!(
        "{configure}    if [ ! -e '{at}' ]; then : > '{at}'; {apart} {words} </dev/null >> '{at}' 2>&1 &\n\
         for _ in $(seq 3000); do ! grep -q 'Waiting for another start' '{at}' || break; sleep 0.02; done; fi\n"
    );
    link_test_kit::write_program(&openclaw, script.replace(configure, &moving)).unwrap();
    let start = ["start", "--agent", "openclaw", "--foreground"];
    let said = failed(world.run(&start));
    assert!(said.contains("being moved"), "{said}");
    link_test_kit::wait::eventually("the move ends", Duration::from_secs(60), || {
        let moved = std::fs::read_to_string(world.home.join("move")).unwrap();
        moved.contains("runs on its own").then_some(())
    });
    let again = [&start[..], &["--yes"]].concat();
    assert!(ok(world.run(&again)).contains("comes back under Link"));
}

/// Switched to another harness after its move failed, the agent is
/// switched again as the move is carried on: what's written out holds
/// what it is since.
#[test]
fn a_move_carried_on_switches_an_agent_that_runs_another_harness_since() {
    if !can_run() {
        return;
    }
    let world = world_with("[ -e \"$HOME/works\" ] || exit 1", "");
    failed(world.run(&OUT));
    ok(world.run(&[
        "harness",
        "set",
        "openclaw",
        "--agent",
        "openclaw",
        "--yes",
        "--foreground",
    ]));
    std::fs::write(world.home.join("works"), "").unwrap();
    let said = ok(world.run(&OUT));
    let settings =
        std::fs::read_to_string(world.home.join("Link/Safe/Agents/openclaw/agent.toml")).unwrap();
    let settings: toml::Table = toml::from_str(&settings).unwrap();
    assert_eq!(settings["harness"].as_str(), Some("hermes"), "{said}");
}

/// Settings of the harness's own that can't be read never keep a move that
/// failed from being cleared, nor its agent from starting.
#[test]
fn a_failed_move_is_cleared_whatever_its_settings_hold() {
    if !can_run() {
        return;
    }
    let world = world_with("[ -e \"$HOME/works\" ] || exit 1", "");
    let hermes = world.bin.join("lnk-hermes");
    let script = std::fs::read_to_string(&hermes).unwrap();
    let (_, real) = script.rsplit_once("  *) exec ").unwrap();
    let real = real.split(" \"$@\"").next().unwrap().to_string();
    let checks = "      *\" --check \"*)\n";
    let script = script.replace(checks, &format!("{checks}exec {real} \"$@\"\n"));
    link_test_kit::write_program(&hermes, script).unwrap();
    // An install of its own there, so the agent lands in a profile.
    let native = world.home.join(".hermes");
    std::fs::create_dir_all(&native).unwrap();
    std::fs::write(native.join("config.yaml"), "{}\n").unwrap();
    failed(world.run(&OUT));
    let profile = native.join("profiles/openclaw");
    std::fs::write(profile.join("config.yaml"), "gateway: [unclosed\n").unwrap();
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    ok(world.run(&["delete", "openclaw", "--yes"]));
    assert!(!profile.exists() && native.join("config.yaml").is_file());
}

/// A harness that doesn't say what it installed once everything is
/// written: the move is carried on, never left without a record.
#[test]
fn a_move_whose_last_answer_fails_is_carried_on() {
    if !can_run() {
        return;
    }
    let check = "[ -e \"$HOME/set-up\" ] && [ ! -e \"$HOME/works\" ] && exit 1";
    let world = world_with(": > \"$HOME/set-up\"", check);
    let said = failed(world.run(&OUT));
    assert!(said.contains("carry on"), "{said}");
    let safe = world.home.join(".lnk/safe/agents");
    let record = safe.join("migrations/openclaw-from-link.toml");
    assert!(safe.join("journal/openclaw.toml").is_file() && !record.exists());
    std::fs::write(world.home.join("works"), "").unwrap();
    ok(world.run(&OUT));
    assert!(record.is_file() && !safe.join("journal/openclaw.toml").exists());
    // Nor is it anywhere but the harness's own home.
    assert!(!world.home.join(".hermes/profiles").exists());
}

/// Whatever starts an agent that moved out turns its harness's own service
/// off first: a restart and a switch as a start does.
#[test]
fn whatever_starts_an_agent_that_moved_out_brings_it_back() {
    if !can_run() {
        return;
    }
    let service = "$HOME/.config/systemd/user/hermes-gateway.service";
    let set_up = format!("mkdir -p \"$HOME/.config/systemd/user\"; : > \"{service}\"");
    let check = format!(
        "echo \"{{\\\"program\\\":\\\"/stand-in/hermes\\\",\\\"reused\\\":true,\\\"service\\\":\\\"{service}\\\",\\\"refused\\\":null}}\"; exit 0"
    );
    for back in [
        "restart --agent openclaw",
        "harness set hermes --agent openclaw --yes --foreground",
        "harness set openclaw --agent openclaw --yes --foreground",
    ] {
        let world = world_with(&set_up, &check);
        let unit = world
            .home
            .join(".config/systemd/user/hermes-gateway.service");
        ok(world.run(&OUT));
        assert!(unit.exists());
        // Whether it goes on to run is the start's own to say.
        let output = world.run(&back.split(' ').collect::<Vec<_>>());
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(!unit.exists(), "{back}: it would run in two places: {said}");
        assert!(said.contains("comes back under Link"), "{back}: {said}");
        let records = world.home.join(".lnk/safe/agents/migrations");
        assert!(!records.join("openclaw-from-link.toml").exists());
        assert!(records.join("openclaw-from-hermes.toml").is_file());
    }
}

/// A record may name a service the harness's own isn't: the harness says
/// which is, as the agent comes back.
#[test]
fn an_agent_comes_back_from_the_service_its_harness_names_now() {
    if !can_run() {
        return;
    }
    let service = "$HOME/.config/systemd/user/hermes-gateway.service";
    let set_up = format!("mkdir -p \"$HOME/.config/systemd/user\"; : > \"{service}\"");
    let check = format!(
        "echo \"{{\\\"program\\\":\\\"/stand-in/hermes\\\",\\\"reused\\\":true,\\\"service\\\":\\\"{service}\\\",\\\"refused\\\":null}}\"; exit 0"
    );
    let world = world_with(&set_up, &check);
    let unit = ".config/systemd/user/hermes-gateway.service";
    ok(world.run(&OUT));
    let records = world.home.join(".lnk/safe/agents/migrations");
    let record = records.join("openclaw-from-link.toml");
    let kept = std::fs::read_to_string(&record).unwrap();
    let other = "Library/LaunchAgents/ai.hermes.gateway.plist";
    assert!(kept.contains(unit), "{kept}");
    std::fs::write(&record, kept.replace(unit, other)).unwrap();
    ok(world.run(&["start", "--agent", "openclaw", "--foreground"]));
    assert!(
        !world.home.join(unit).exists(),
        "it would run in two places"
    );
    let back = std::fs::read_to_string(records.join("openclaw-from-hermes.toml")).unwrap();
    assert!(back.contains(unit) && !back.contains(other), "{back}");
}

/// Each trip out may write a home of its own, and each is still named and
/// cleaned once the agent came back from both.
#[test]
fn each_home_of_two_trips_out_is_kept_until_its_cleaned() {
    if !can_run() {
        return;
    }
    let world = world_with("", "");
    let start = ["start", "--agent", "openclaw", "--foreground", "--yes"];
    for home in [".hermes", ".hermes/profiles/openclaw"] {
        ok(world.run(&OUT));
        assert!(
            world.home.join(home).join("config.yaml").is_file(),
            "{home}"
        );
        ok(world.run(&start));
    }
    let records = world.home.join(".lnk/safe/agents/migrations");
    for (name, home) in [("hermes", ".hermes\""), ("hermes-2", "profiles/openclaw\"")] {
        let at = records.join(format!("openclaw-from-{name}.toml"));
        let record = std::fs::read_to_string(at).unwrap();
        assert!(record.contains(home), "{record}");
    }
    let output = world.run(&["migrate", "--clean", "--yes"]);
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    ok(output);
    assert!(said.contains(".hermes/profiles/openclaw"), "{said}");
    assert!(said.contains("~/.hermes\n"), "{said}");
}

/// An install whose own name an agent here has comes under the name it's
/// given instead, as the refusal says, and one cut off goes on by it.
#[test]
fn an_install_comes_under_another_name() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    // The agent here is another's: no record says it came from this install.
    let records = world.home.join(".lnk/safe/agents/migrations");
    std::fs::remove_file(records.join("openclaw-from-openclaw.toml")).unwrap();
    let refused = failed(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert!(
        refused.contains("lnk agent migrate --from openclaw --agent <name>"),
        "{refused}"
    );
    let named = ["migrate", "--from", "openclaw", "--agent", "spare", "--yes"];
    let cut = world
        .command(&named)
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    let said = failed(cut);
    assert!(
        said.contains("lnk agent migrate --from openclaw --agent spare"),
        "{said}"
    );
    ok(world.run(&named));
    let agents = world.home.join("Link/Safe/Agents");
    for name in ["openclaw", "spare"] {
        assert!(agents.join(name).join("agent.toml").exists(), "{name}");
    }
    // Only a move in names a new agent.
    let away = [
        "migrate", "--from", "link", "--to", "hermes", "--agent", "nobody", "--yes",
    ];
    let refused = failed(world.run(&away));
    assert!(refused.contains("no agent nobody here."), "{refused}");
}

/// What the agent noted in its files under Link goes into the memory OpenClaw
/// reads, as the plan says: beside one of the same day already there, and
/// never over it.
#[test]
fn notes_written_under_link_go_into_openclaws_memory() {
    if !can_run() {
        return;
    }
    let world = world_with("", "");
    let folder = world.home.join("Link/Agents/openclaw/home/memory");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("2026-01-02.md"), "- the gate code changed\n").unwrap();
    std::fs::write(folder.join("2026-01-03.md"), "- written under Link\n").unwrap();
    std::fs::rename(
        world.home.join(".openclaw"),
        world.home.join(".openclaw-away"),
    )
    .unwrap();
    // OpenClaw's own note of the same day, which the move takes with it.
    let held = world
        .home
        .join(".lnk/data/agents/openclaw/harnesses/openclaw/.openclaw/workspace/memory");
    std::fs::create_dir_all(&held).unwrap();
    std::fs::write(held.join("2026-01-03.md"), "- its own\n").unwrap();
    // What your own tools run is held back, though both have the folder.
    std::fs::create_dir_all(held.join(".git")).unwrap();
    std::fs::create_dir_all(folder.join(".git/hooks")).unwrap();
    std::fs::write(folder.join(".git/hooks/post-merge"), "").unwrap();
    let said = ok(world.run(&[
        "migrate", "--from", "link", "--to", "openclaw", "--agent", "openclaw", "--yes",
    ]));
    assert!(said.contains("go into OpenClaw's memory"), "{said}");
    assert!(
        said.contains("OpenClaw's own install takes no conversations from elsewhere"),
        "{said}"
    );
    let memory = world.home.join(".openclaw/workspace/memory");
    assert!(!memory.join(".git/hooks").exists(), "{said}");
    let read = |name: &str| std::fs::read_to_string(memory.join(name)).ok();
    assert_eq!(read("2026-01-03.md").as_deref(), Some("- its own\n"));
    let beside = read("2026-01-03-from-link.md");
    assert_eq!(beside.as_deref(), Some("- written under Link\n"), "{said}");
    assert!(
        said.contains("goes in as 2026-01-03-from-link.md"),
        "{said}"
    );
    let note = world.home.join(".openclaw/workspace/memory/2026-01-02.md");
    assert_eq!(
        std::fs::read_to_string(&note).ok().as_deref(),
        Some("- the gate code changed\n"),
        "{said}"
    );
}

/// `world`'s OpenClaw answering as the real one does: it writes no second
/// install beside one.
fn writes_one_install(world: &World) {
    let openclaw = world.bin.join("lnk-openclaw");
    let script = std::fs::read_to_string(&openclaw).unwrap();
    let checks = "      *\" --check \"*)\n";
    assert_eq!(script.matches(checks).count(), 1);
    let refuses = format!(
        "      *--profile*) echo \
         '{{\"program\":\"/stand-in/openclaw\",\"reused\":true,\"service\":null,\"refused\":\"installed already\"}}' ;;\n{checks}"
    );
    link_test_kit::write_program(&openclaw, script.replace(checks, &refuses)).unwrap();
}

const BACK: [&str; 8] = [
    "migrate", "--from", "link", "--to", "openclaw", "--agent", "openclaw", "--yes",
];

/// Coming back to the harness it came from works first try, its original
/// still where it was: that's renamed beside itself, kept for good, and the
/// agent written in its place.
#[test]
fn a_move_back_keeps_the_original_beside_the_new_install() {
    if !can_run() {
        return;
    }
    let world = world_with("", "");
    writes_one_install(&world);
    std::fs::write(world.home.join(".openclaw/mine.md"), "since").unwrap();
    let said = ok(world.run(&BACK));
    assert!(said.contains("Its home: ~/.openclaw\n"), "{said}");
    assert!(said.contains("The original is kept at"), "{said}");
    let kept = world.home.join(".openclaw.before-link/mine.md");
    assert_eq!(
        std::fs::read_to_string(kept).ok().as_deref(),
        Some("since"),
        "{said}"
    );
    assert!(!world.home.join(".openclaw/mine.md").exists(), "{said}");
}

/// An install with its program in its own home, as OpenClaw's installer
/// lays it out: moving back where the original is renamed, the program comes
/// across and runs.
#[test]
fn a_move_back_brings_the_program_its_home_holds() {
    if !can_run() {
        return;
    }
    let world = world_with("", "");
    writes_one_install(&world);
    let home = world.home.join(".openclaw");
    let node = home.join("tools/node-v24/bin/node");
    std::fs::create_dir_all(node.parent().unwrap()).unwrap();
    link_test_kit::write_program(&node, "#!/bin/sh\necho ran\n").unwrap();
    std::os::unix::fs::symlink("node-v24", home.join("tools/node")).unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let run = format!("#!/bin/sh\nexec '{}/tools/node/bin/node'\n", home.display());
    link_test_kit::write_program(&home.join("bin/openclaw"), &run).unwrap();
    // Its logs stay, and a link to a folder since deleted stops nothing.
    std::fs::create_dir_all(home.join("logs")).unwrap();
    std::fs::write(home.join("logs/old.log"), "up").unwrap();
    std::os::unix::fs::symlink("gone", home.join("lib")).unwrap();
    let said = ok(world.run(&BACK));
    assert!(
        home.parent()
            .unwrap()
            .join(".openclaw.before-link")
            .is_dir(),
        "{said}"
    );
    let ran = link_test_kit::env::command(home.join("bin/openclaw"), &world.home)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "ran\n", "{said}");
    assert!(!home.join("logs/old.log").exists(), "{said}");
}

/// A move back that fails leaves the original where it was, and nothing it
/// wrote.
#[test]
fn a_move_back_that_fails_puts_the_original_back() {
    if !can_run() {
        return;
    }
    let world = world_with("", "");
    writes_one_install(&world);
    std::fs::write(world.home.join(".openclaw/mine.md"), "since").unwrap();
    std::fs::write(world.bin.join("lnk-openclaw.fails"), "").unwrap();
    // No yes given: nothing is renamed.
    let asked = world.command(&BACK[..BACK.len() - 1]).output().unwrap();
    let asked = String::from_utf8_lossy(&asked.stderr).into_owned();
    assert!(
        !world.home.join(".openclaw.before-link").exists(),
        "{asked}"
    );
    let said = failed(world.run(&BACK));
    assert!(said.contains("the original is back"), "{said}");
    // The agent under Link stays: nothing offered deletes it.
    assert!(!said.contains("agent delete"), "{said}");
    assert!(world.home.join(".openclaw/mine.md").is_file(), "{said}");
    assert!(!world.home.join(".openclaw.before-link").exists(), "{said}");
    // And it goes through once what failed is mended.
    std::fs::remove_file(world.bin.join("lnk-openclaw.fails")).unwrap();
    let said = ok(world.run(&BACK));
    assert!(said.contains("The original is kept at"), "{said}");
}

/// A linked home two agents came from stays while either has yet to be
/// cleaned, and goes, the link alone, once both are cleaned together.
#[test]
fn a_linked_home_goes_with_the_last_agent_behind_it() {
    if !can_run() {
        return;
    }
    let world = World::new();
    std::fs::remove_file(world.home.join(".openclaw/cron/jobs.json")).unwrap();
    let dotfiles = world.home.join("dotfiles");
    std::fs::rename(world.home.join(".openclaw"), &dotfiles).unwrap();
    std::os::unix::fs::symlink(&dotfiles, world.home.join(".openclaw")).unwrap();
    for folder in ["agents/work", "workspace-work"] {
        std::fs::create_dir_all(dotfiles.join(folder)).unwrap();
        std::fs::write(dotfiles.join(folder).join("MEMORY.md"), "work's").unwrap();
    }
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&["migrate", "--from", "openclaw", "--agent", "work", "--yes"]));
    let link = world.home.join(".openclaw");
    let one = ok(world.run(&["migrate", "--clean", "--agent", "openclaw", "--yes"]));
    assert!(link.is_symlink(), "{one}");
    assert!(one.contains("lnk agent migrate --clean"), "{one}");
    let all = ok(world.run(&["migrate", "--clean", "--yes"]));
    assert!(!link.is_symlink(), "{all}");
    assert!(dotfiles.join("agents/work/MEMORY.md").is_file(), "{all}");
}

/// A jobs file that can't be read is named as not carried, once, stays as it
/// was, and `--clean --yes` won't drop the original that alone holds it.
#[test]
fn a_broken_jobs_file_is_named_and_never_cleaned_on_a_yes_unseen() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let jobs = world.home.join(".openclaw/cron/jobs.json");
    std::fs::write(&jobs, "{broken").unwrap();
    let planned = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    let planned = String::from_utf8_lossy(&planned.stderr).into_owned();
    // Named with its job once, where the two are one path.
    let warned = planned
        .lines()
        .find(|l| l.starts_with("! Schedule"))
        .unwrap();
    let path = jobs.display().to_string();
    assert_eq!(warned.matches(&path).count(), 1, "{planned}");
    runs_stand_ins(&world, "openclaw");
    let said = ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    assert!(said.contains("Not carried: "), "{said}");
    assert!(said.contains("cron/jobs.json: reading"), "{said}");
    assert_eq!(std::fs::read_to_string(&jobs).unwrap(), "{broken", "{said}");
    let cleaned = world
        .command(&["migrate", "--clean", "--yes"])
        .output()
        .unwrap();
    let cleaned = String::from_utf8_lossy(&cleaned.stderr).into_owned();
    assert!(cleaned.contains("The schedule"), "{cleaned}");
    assert!(cleaned.contains("jobs.json"), "{cleaned}");
    assert_eq!(
        std::fs::read_to_string(&jobs).unwrap(),
        "{broken",
        "{cleaned}"
    );
}
