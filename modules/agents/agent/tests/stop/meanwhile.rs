//! A stop or a delete while a start of the agent is under way: the start
//! ends with it, and nothing of the agent runs after.

use super::*;

/// [`OWN`], whose `configure` says it's there and waits to be let go on,
/// for as long as a file `hold` is beside it.
fn holding() -> String {
    OWN.replace(
        "  *) exit 0",
        r#"  configure)
    here="$(dirname "$0")"
    [ -e "$here/hold" ] || exit 0
    touch "$here/configuring"
    for _ in $(seq 600); do [ -e "$here/hold" ] || exit 0; sleep 0.1; done
    exit 1 ;;
  *) exit 0"#,
    )
}

/// Starts agent `main` again, has it stopped by `args` while its harness
/// configures itself, then lets the start go on: what the start says.
fn started_then(world: &World, args: &[&str]) -> Output {
    let hold = world.bin.join("hold");
    std::fs::write(&hold, "").unwrap();
    let mut start = world.command(&["start", "--agent", "main"]);
    start
        .env_remove("LNK_SERVICES")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let start = start.spawn().unwrap();
    let configuring = world.bin.join("configuring");
    link_test_kit::wait::appears(
        "its start to configure",
        &configuring,
        Duration::from_secs(60),
    );
    std::fs::remove_file(world.bin.join("harness.pid")).unwrap();
    let stopped = background(world, args);
    std::fs::remove_file(&hold).unwrap();
    let start = start.wait_with_output().unwrap();
    assert!(stopped.status.success(), "{}", said(&stopped));
    start
}

/// `start` ended saying `why`, and nothing of agent `main` runs.
fn ended(world: &World, start: &Output, why: &str) {
    let told = said(start);
    assert_eq!(detached(world, "agent"), None, "it runs: {told}");
    assert_eq!(detached(world, "bridge"), None, "its bridge runs: {told}");
    assert!(!world.bin.join("harness.pid").exists(), "it ran: {told}");
    assert!(!start.status.success(), "{told}");
    assert!(told.contains(why), "{told}");
}

/// A stop ends a start under way, which says so, and a start after it
/// starts the agent as ever.
#[test]
fn a_stop_ends_a_start_under_way() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("stop-meanwhile");
    let _reap = Reap(&world);
    own_harness(&world, "signal.SIG_DFL");
    let _reaper = made_in_background(&world, &holding());
    harness(&world);
    let start = started_then(&world, &["stop", "--agent", "main"]);
    ended(&world, &start, "main was stopped while it started");
    let again = background(&world, &["start", "--agent", "main"]);
    assert!(again.status.success(), "{}", said(&again));
    assert!(alive(harness(&world)));
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
}

/// So does a delete, and its name makes another agent after.
#[test]
fn a_delete_ends_a_start_under_way() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("delete-meanwhile");
    let _reap = Reap(&world);
    own_harness(&world, "signal.SIG_DFL");
    let _reaper = made_in_background(&world, &holding());
    harness(&world);
    let start = started_then(&world, &["delete", "main", "--yes", "--delete-files"]);
    ended(&world, &start, "main was deleted while it started");
    let listed = background(&world, &["list"]);
    let listed = said(&listed);
    assert!(listed.contains("No agent here yet"), "{listed}");
    let mut left = Vec::new();
    for folder in [
        ".lnk/safe/agents/main",
        ".lnk/data/agents/main",
        "Link/Agents/main",
    ] {
        let folder = world.home.join(folder);
        left.extend(folder.exists().then_some(folder));
    }
    assert!(left.is_empty(), "{left:?}: {}", said(&start));
}

/// A restart's own stop is none of its owner's: it doesn't end the start
/// the restart makes, nor one under way, which it waits for.
#[test]
fn a_restart_ends_no_start_under_way() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("restart-meanwhile");
    let _reap = Reap(&world);
    own_harness(&world, "signal.SIG_DFL");
    let _reaper = made_in_background(&world, &holding());
    harness(&world);
    let hold = world.bin.join("hold");
    std::fs::write(&hold, "").unwrap();
    let words = |verb: &str| world.bin.join(format!("{verb}.said"));
    let spawned = |verb: &str| {
        let mut command = world.command(&[verb, "--agent", "main"]);
        command
            .env_remove("LNK_SERVICES")
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(words(verb)).unwrap());
        command.spawn().unwrap()
    };
    let said_by = |verb: &str| std::fs::read_to_string(words(verb)).unwrap();
    let start = spawned("start");
    let configuring = world.bin.join("configuring");
    link_test_kit::wait::appears("a configure", &configuring, Duration::from_secs(60));
    std::fs::remove_file(&configuring).unwrap();
    let restart = spawned("restart");
    link_test_kit::eventually("the restart waits", Duration::from_secs(60), || {
        said_by("restart")
            .contains("Waiting for another start")
            .then_some(())
    });
    assert!(!configuring.exists(), "both set it up at once");
    std::fs::remove_file(&hold).unwrap();
    for (verb, mut ended) in [("start", start), ("restart", restart)] {
        ended.wait().unwrap();
        let ended = said_by(verb);
        assert!(!ended.contains("was stopped while"), "{ended}");
    }
    let restarted = said_by("restart");
    assert!(restarted.contains("Setting up lasting"), "{restarted}");
    assert!(alive(detached(&world, "agent").expect("it runs")));
    let stopped = background(&world, &["stop", "--agent", "main"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
}
