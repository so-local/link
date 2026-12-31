//! An agent's environment runs while its agent does: a start that fails,
//! or a run in a terminal that ends, stops it, and one of an agent that
//! runs already leaves it.

use super::*;

/// Link env standing in: each action it's asked for is a line of
/// `env.log` beside it, and a setup or a start waits while a file
/// `hold` is.
fn env(bin: &Path) {
    let mut announced = Vec::new();
    link_secretive::Recipient::new()
        .announce(&mut announced)
        .unwrap();
    let announced = String::from_utf8(announced).unwrap();
    link_test_kit::write_program(
        &bin.join("lnk-env"),
        format!(
            "#!/bin/sh\n[ \"$1\" = here ] || exit 1\necho '{}'\nread -r asked\n\
             printf '%s\\n' \"$asked\" | sed 's/.*\"do\":\"\\([a-z]*\\)\".*/\\1/' \
             >> \"$(dirname \"$0\")/env.log\"\n\
             case \"$asked\" in *'\"do\":\"s'[et][ta]*)\n\
             for _ in $(seq 600); do [ -e \"$(dirname \"$0\")/hold\" ] || break; sleep 0.1; done ;;\n\
             esac\n",
            announced.trim()
        ),
    )
    .unwrap();
}

/// What Link env was asked for, in order.
fn asked(world: &World) -> Vec<String> {
    let log = std::fs::read_to_string(world.bin.join("env.log")).unwrap_or_default();
    log.lines().map(str::to_string).collect()
}

/// Where agent `main`'s environment is kept.
fn kept(world: &World) -> PathBuf {
    link_files::layout::Hidden::AgentEnvironments
        .in_home(&world.home)
        .join("main.json")
}

/// A world whose agent `main` has an environment, `set_up` already or
/// not, and whose `lnk` runs the modules beside it.
fn world(test: &str, set_up: bool) -> World {
    let world = World::new(test);
    env(&world.bin);
    let core = world.bin.join("lnk-core");
    std::fs::rename(&world.core, &core).unwrap();
    link_test_kit::write_core(
        &world.core,
        format!(
            "#!/bin/sh\nif [ \"$1\" = env ]; then shift; exec '{}' \"$@\"; fi\nexec '{}' \"$@\"\n",
            world.bin.join("lnk-env").display(),
            core.display()
        ),
    )
    .unwrap();
    let files = std::collections::BTreeMap::from([
        (
            "env.toml".to_string(),
            "kind = \"env\"\nschema = 1\nname = \"tick\"\nversion = 1\n[[service]]\n\
             name = \"beat\"\nrun = \"sleep 300\"\nsandbox = \"s.toml\"\n\
             ready = { run = \"true\" }\n"
                .to_string(),
        ),
        (
            "s.toml".to_string(),
            "kind = \"sandbox\"\nschema = 1\n".to_string(),
        ),
    ]);
    let path = kept(&world);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let digest = link_digest::content_digest(&files).unwrap();
    let kept = serde_json::json!({
        "schema": 1,
        "environment": {
            "provenance": { "source": "caller", "reference": "env.toml", "digest": digest },
            "file": "env.toml",
            "files": files,
        },
        "set_up": set_up,
    });
    std::fs::write(&path, kept.to_string()).unwrap();
    world
}

/// Agent `main` running in a terminal, once its harness does.
fn running(world: &World) -> Child {
    let mut started = world.start("main");
    link_test_kit::eventually("its runner to start", Duration::from_secs(60), || {
        assert!(matches!(started.try_wait(), Ok(None)), "its start ended");
        runner(&world.bin)
    });
    harness_running(&started);
    started
}

/// Its run in a terminal over, whatever ended it, so is its environment;
/// a start refused meanwhile leaves the environment to the one that runs.
#[test]
fn a_run_in_a_terminal_stops_its_environment_as_it_ends() {
    let world = world("env-terminal", true);
    let mut started = running(&world);
    assert_eq!(asked(&world), ["start"]);
    let second = world.lnk(&["-a", "main", "start"]);
    assert!(!second.status.success(), "{}", said(&second));
    assert!(!asked(&world).contains(&"stop".to_string()));
    let before = asked(&world).len();
    // SAFETY: a signal to the start this test made, as Ctrl-C there is.
    unsafe { libc::kill(started.id() as i32, libc::SIGINT) };
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(30),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    assert_eq!(asked(&world)[before..], ["stop"]);
}

/// A start that fails once its environment runs stops it again.
#[test]
fn a_start_that_fails_stops_its_environment() {
    let world = world("env-failed", true);
    link_test_kit::write_program(
        &world.bin.join("lnk-lasting"),
        LASTING.replace("  command) ", "  command) exit 7 ;;\n  never) "),
    )
    .unwrap();
    let failed = world.start("main").wait_with_output().unwrap();
    assert!(!failed.status.success());
    assert_eq!(asked(&world), ["start", "stop"], "{}", said(&failed));
}

/// With Link env removed, which stopped what it ran, a stop and a delete
/// need nothing of it, and the delete leaves nothing it kept.
#[test]
fn an_agent_stops_and_goes_without_link_env() {
    let world = world("env-gone", true);
    let mut started = running(&world);
    std::fs::remove_file(world.bin.join("lnk-env")).unwrap();
    let envs = link_files::layout::Hidden::Envs.in_home(&world.home);
    let files = envs.join("envs").join("agent-main.tick");
    let log = link_files::layout::Hidden::EnvLogs
        .in_home(&world.home)
        .join("agent-main.tick.beat.log");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, "tick\n").unwrap();
    let stopped = world.lnk(&["-a", "main", "stop"]);
    assert!(stopped.status.success(), "{}", said(&stopped));
    link_test_kit::eventually(
        "its terminal's process to end",
        Duration::from_secs(30),
        || matches!(started.try_wait(), Ok(Some(_))),
    );
    let deleted = world.lnk(&["delete", "main", "--yes"]);
    assert!(deleted.status.success(), "{}", said(&deleted));
    for gone in [&kept(&world), &files, &log] {
        assert!(!gone.exists(), "{} is left", gone.display());
    }
}

/// An agent deleted while a start sets its environment up leaves nothing
/// of the environment, whatever the start went on to do.
#[test]
fn a_delete_while_its_environment_starts_leaves_none_of_it() {
    for set_up in [false, true] {
        let world = world("env-deleted", set_up);
        let hold = world.bin.join("hold");
        std::fs::write(&hold, "").unwrap();
        let start = world.start("main");
        let first = if set_up { "start" } else { "setup" };
        link_test_kit::eventually("its environment", Duration::from_secs(60), || {
            asked(&world).first().is_some_and(|asked| asked == first)
        });
        let deleted = world.lnk(&["delete", "main", "--yes"]);
        std::fs::remove_file(&hold).unwrap();
        assert!(deleted.status.success(), "{}", said(&deleted));
        let start = start.wait_with_output().unwrap();
        assert!(!start.status.success(), "{}", said(&start));
        let asked = asked(&world);
        assert_eq!(asked.last().unwrap(), "remove", "{asked:?}");
        assert!(!kept(&world).exists(), "it's kept again: {asked:?}");
    }
}

/// Of two starts of a stopped agent at once, one that fails leaves the
/// environment to the other, still under way, and the last to end with
/// nothing running stops it.
#[test]
fn a_start_that_fails_leaves_the_environment_to_another_under_way() {
    let world = world("env-shared", true);
    let configures = |how: &str| {
        let harness = LASTING.replace(
            "  *) exit 0",
            &format!("  configure) {how} ;;\n  *) exit 0"),
        );
        link_test_kit::write_program(&world.bin.join("lnk-lasting"), harness).unwrap();
    };
    configures("exec /bin/sleep 301");
    let first = world.start("main");
    let id = i32::try_from(first.id()).unwrap();
    let configuring = link_test_kit::eventually("a configure", Duration::from_secs(60), || {
        let found = descendants(id).into_iter();
        // Bubblewrap's own line names it too.
        found
            .filter(|(_, line)| line.starts_with("/bin/sleep\x00301"))
            .map(|(pid, _)| pid)
            .next()
    });
    configures("exit 7");
    let words = world.bin.join("second.said");
    let mut second = world
        .command(&["-a", "main", "start"])
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&words).unwrap())
        .spawn()
        .unwrap();
    let second_said = || std::fs::read_to_string(&words).unwrap();
    link_test_kit::eventually("the second waits", Duration::from_secs(60), || {
        second_said()
            .contains("Waiting for another start")
            .then_some(())
    });
    assert_eq!(asked(&world), ["start", "start"], "{}", second_said());
    // SAFETY: a signal to the configure of the start this test made.
    unsafe { libc::kill(configuring, libc::SIGKILL) };
    let first = first.wait_with_output().unwrap();
    assert!(!first.status.success(), "{}", said(&first));
    assert!(!second.wait().unwrap().success(), "{}", second_said());
    // Stopped once, by the last: the first left it to the second.
    let asked = asked(&world);
    assert_eq!(asked, ["start", "start", "stop"], "{}", second_said());
}
