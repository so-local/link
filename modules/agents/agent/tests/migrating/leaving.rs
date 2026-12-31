//! What an agent's harness home holds as the agent leaves Link: its own work
//! goes with it, and what the harness would run or trust by itself stays.

use crate::schedules::{OUT, World, can_run, imported_with, ok};

/// What the agent made and what its harness would run by itself, in
/// Hermes's home under Link.
const MADE: [&str; 3] = ["memories/notes.md", "workspace/x.rs", "memory_store.db"];
const RUNS: [&str; 3] = ["hooks/left/handler.py", "cron/jobs.json", "kanban.db"];

/// A world whose `openclaw` runs Hermes in its sandbox and made what
/// [`MADE`] and [`RUNS`] name there; and Hermes's home under Link.
fn in_its_sandbox() -> (World, std::path::PathBuf) {
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&["harness", "set", "hermes", "--agent", "openclaw", "--yes"]));
    let managed = worked_in_its_sandbox(&world);
    (world, managed)
}

/// Where a harness's plugin is in the agent's files, which Hermes loads.
const PLUGIN: &str = "Link/Agents/openclaw/home/.hermes/plugins";

/// The `openclaw` of `world` made what [`MADE`] and [`RUNS`] name in Hermes's
/// home, which is given back, and a plugin in its files, in its sandbox.
fn worked_in_its_sandbox(world: &World) -> std::path::PathBuf {
    let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    let text = std::fs::read_to_string(&settings).unwrap();
    assert!(text.contains("sandbox = false"), "{text}");
    let text = text.replace("sandbox = false", "sandbox = true");
    std::fs::write(&settings, text).unwrap();
    let managed = world
        .home
        .join(link_files::layout::Hidden::AgentData.relative_to_home())
        .join("openclaw/harnesses/hermes/.hermes");
    let record = world.home.join(".lnk/safe/agents/openclaw/sandboxed.toml");
    std::fs::write(&record, "schema = 1\nran = true\n").unwrap();
    for file in MADE.iter().chain(&RUNS) {
        write(&managed.join(file), file);
    }
    write(&world.home.join(PLUGIN).join("one.py"), "one.py");
    managed
}

fn write(file: &std::path::Path, text: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// Each of `files` in `home` is as the agent left it.
fn all_there(home: &std::path::Path, files: &[&str], said: &str) {
    for file in files {
        let text = std::fs::read_to_string(home.join(file)).unwrap_or_default();
        assert_eq!(&text, file, "{said}");
    }
}

/// [`OUT`], cut off once the agent is stopped.
fn cut(world: &World) {
    let stopped = world
        .command(&OUT)
        .env("LNK_TEST_MIGRATE_STOP", "1")
        .output()
        .unwrap();
    assert!(!stopped.status.success());
}

/// Outside Link a harness runs with no sandbox of Link's, so what it would
/// run or trust of what its agent left stays with the agent under Link, and
/// the plan names it. What the agent made goes. Carried on after a stop,
/// again: it may have run in its sandbox meanwhile.
#[test]
fn an_agent_moved_out_leaves_with_what_it_made_alone() {
    if !can_run() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let (world, managed) = in_its_sandbox();
    let planned = world.run(&OUT[..OUT.len() - 1]);
    assert!(!planned.status.success());
    let plan = String::from_utf8_lossy(&planned.stderr).into_owned();
    let plan = plan.split_whitespace().collect::<Vec<_>>().join(" ");
    for left in ["hooks", "cron", "kanban.db"] {
        assert!(plan.contains(&format!(" .hermes/{left}")), "{left}: {plan}");
    }
    for made in ["workspace", "memory_store"] {
        assert!(!plan.contains(made), "{made}: {plan}");
    }
    cut(&world);
    write(&managed.join("home/.bash_profile"), "home/.bash_profile");
    let said = ok(world.run(&OUT));
    let native = world.home.join(".hermes");
    all_there(&native, &MADE, &said);
    assert!(native.join("config.yaml").is_file(), "{said}");
    let runs = [&RUNS[..], &["home/.bash_profile"]].concat();
    for left in &runs {
        assert!(!native.join(left).exists(), "{left}: {said}");
    }
    // Hermes works in the agent's files, so the plugin there is set aside.
    assert!(plan.contains(" .hermes/plugins (Plugins"), "{plan}");
    assert!(!world.home.join(PLUGIN).exists(), "{said}");
    let aside = world.home.join(".lnk/safe/agents/openclaw/set-aside");
    let aside: Vec<_> = std::fs::read_dir(aside).unwrap().collect();
    let [aside] = &aside[..] else {
        panic!("{aside:?}: {said}")
    };
    let aside = aside.as_ref().unwrap().path();
    all_there(&aside.join("files/.hermes/plugins"), &["one.py"], &said);
    let note = std::fs::read_to_string(aside.join("README.txt")).unwrap();
    let kept = aside.join("files/.hermes/plugins");
    assert!(note.contains(kept.to_str().unwrap()), "{note}");
    // Cleaning it, or deleting it, says first what only it still has.
    for args in [&["migrate", "--clean"][..], &["delete", "openclaw"]] {
        let asked = super::typed(&world, args, "no\nno\nno");
        assert!(asked.contains("hooks"), "{asked}");
        assert!(asked.contains("set-aside"), "{asked}");
        assert!(managed.join(RUNS[0]).is_file(), "{asked}");
    }
    // The agent under Link is kept as it was.
    all_there(&managed, &MADE, &said);
    all_there(&managed, &runs, &said);
}

/// A move cut off once the agent is stopped, then cleared or followed by a
/// start under Link: the agent has all of its home again.
#[test]
fn a_move_out_given_up_leaves_the_agent_all_it_had() {
    if !can_run() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    for then in [
        &["delete", "openclaw", "--yes"][..],
        &["start", "--agent", "openclaw", "--foreground"],
    ] {
        let (world, managed) = in_its_sandbox();
        cut(&world);
        assert!(!managed.join(RUNS[0]).exists());
        assert!(!world.home.join(PLUGIN).exists());
        let ran = world.run(then);
        let said = String::from_utf8_lossy(&ran.stderr).into_owned();
        all_there(&managed, &MADE, &said);
        all_there(&managed, &RUNS, &said);
        all_there(&world.home.join(PLUGIN), &["one.py"], &said);
    }
}

/// An agent that only passes through Link goes from there once it's out. One
/// that ran in its sandbox there meanwhile leaves what the harness would run,
/// which is kept aside and named, its sandbox still on or not.
#[test]
fn an_agent_that_passed_through_loses_nothing_it_left() {
    if !can_run() || !link_test_kit::gate::sandbox_with_landlock() {
        return;
    }
    let through = ["migrate", "--from", "openclaw", "--to", "hermes", "--yes"];
    for sandbox in [true, false] {
        let world = World::new();
        crate::schedules::begun(&world);
        let fails = world.bin.join("lnk-hermes.fails");
        std::fs::write(&fails, "").unwrap();
        assert!(!world.run(&through).status.success());
        std::fs::remove_file(&fails).unwrap();
        worked_in_its_sandbox(&world);
        if !sandbox {
            let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
            let text = std::fs::read_to_string(&settings).unwrap();
            let text = text.replace("sandbox = true", "sandbox = false");
            std::fs::write(&settings, text).unwrap();
        }
        let said = ok(world.run(&through));
        all_there(&world.home.join(".hermes"), &MADE, &said);
        let [kept] = &crate::schedules::put_aside(&world)[..] else {
            panic!("{sandbox}: {said}")
        };
        let name = kept.file_name().unwrap().to_str().unwrap();
        assert!(said.contains(name), "{said}");
        let parts: Vec<_> = std::fs::read_dir(kept).unwrap().collect();
        let [part] = &parts[..] else {
            panic!("{parts:?}: {said}")
        };
        let part = part.as_ref().unwrap().path();
        all_there(&part.join("home/.hermes"), &RUNS, &said);
        all_there(&part.join("files/.hermes/plugins"), &["one.py"], &said);
        // Its note says where each is now.
        let note = std::fs::read_to_string(part.join("README.txt")).unwrap();
        for at in ["home/.hermes/kanban.db", "files/.hermes/plugins"] {
            let at = part.join(at);
            assert!(note.contains(at.to_str().unwrap()), "{note}");
        }
    }
}

/// An agent with no model can't be written out, which is found before it's
/// stopped or anything else is done.
#[test]
fn an_agent_with_no_model_is_refused_before_it_is_stopped() {
    if !can_run() {
        return;
    }
    let world = World::new();
    imported_with(&world, &["migrate", "--from", "openclaw", "--yes"]);
    ok(world.run(&["harness", "set", "hermes", "--agent", "openclaw", "--yes"]));
    let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    let text = std::fs::read_to_string(&settings).unwrap();
    let mut setup: toml::Table = toml::from_str(&text).unwrap();
    assert!(setup.remove("model").is_some(), "{text}");
    std::fs::write(&settings, toml::to_string(&setup).unwrap()).unwrap();
    let refused = world.run(&OUT);
    let said = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("has no model"), "{said}");
    assert!(!said.contains("Stopping"), "{said}");
    let journal = world
        .home
        .join(link_files::layout::Hidden::MigrationJournal.relative_to_home())
        .join("openclaw.toml");
    assert!(!journal.exists(), "{said}");
}
