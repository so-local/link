//! An agent's services in the service manager: none left behind.

use super::*;

/// A delete stops an agent's services, removes their files, and has
/// systemd forget them, so a service that failed before isn't left on
/// its list as "not-found failed".
#[test]
fn a_deleted_agents_services_leave_the_failed_list() {
    let world = World::new("forget");
    // It says whether what carries its connections was paused first, so
    // whoever waits is told nothing is kept for them.
    let paused = "case \"$*\" in *disable*) \
                  [ -e \"$HOME/.lnk/safe/agents/work/paused\" ] && echo paused >> \
                  \"$(dirname \"$0\")/systemctl.log\" ;; esac\n";
    let systemctl = SYSTEMCTL.replace("case \"$*\" in\n", &format!("{paused}case \"$*\" in\n"));
    link_test_kit::write_program(&world.bin.join("systemctl"), systemctl).unwrap();
    let files = world.agent("work").join("home").display().to_string();
    ok(&world.lnk(&[
        "create",
        "work",
        "--harness",
        "fake",
        "--model.service",
        "anthropic",
        "--no-sandbox",
        "--run.files",
        &files,
    ]));
    let id = id_of(&world, "work");
    let log = world.bin.join("systemctl.log");
    std::fs::write(&log, "").unwrap();
    ok(&world.lnk(&["delete", "work", "--yes"]));
    let calls = read(&log);
    assert!(calls.lines().any(|line| line == "paused"), "{calls}");
    for unit in [
        format!("lnk-agent-{id}.service"),
        format!("lnk-bridge-{id}.service"),
    ] {
        let forgot = format!("--user reset-failed {unit}");
        assert!(calls.lines().any(|l| l == forgot), "{calls}");
    }
}

/// A start in the background has the agent started again each time its
/// user's systemd starts, by `lnk agent start` of its ID: a boot clears
/// the runtime folder, and with it the sockets and files its start made
/// beside its service, so its service alone never answers again. A stop
/// takes that away, so a stopped agent stays stopped.
#[test]
fn a_started_agent_starts_again_after_a_boot_and_a_stopped_one_doesnt() {
    let world = World::new("boot");
    link_test_kit::write_program(&world.bin.join("systemctl"), SYSTEMCTL).unwrap();
    let files = world.agent("work").join("home").display().to_string();
    ok(&world.lnk(&[
        "create",
        "work",
        "--harness",
        "fake",
        "--model.service",
        "anthropic",
        "--no-sandbox",
        "--run.files",
        &files,
    ]));
    let id = id_of(&world, "work");
    let units = world.home.join(".config/systemd/user");
    assert!(units.join(format!("lnk-agent-{id}.service")).exists());
    let boot = units.join(format!("lnk-boot-{id}.service"));
    let unit = read(&boot);
    assert!(unit.contains("Type=oneshot"), "{unit}");
    assert!(unit.contains("WantedBy=default.target"), "{unit}");
    assert!(
        unit.contains(&format!("\"agent\" \"start\" \"--agent\" \"agent:{id}\"\n")),
        "{unit}"
    );
    let log = world.bin.join("systemctl.log");
    let calls = read(&log);
    let enabled = format!("--user enable --no-reload {}", boot.display());
    assert!(calls.lines().any(|l| l == enabled), "{calls}");
    ok(&world.lnk(&["stop", "--agent", "work"]));
    assert!(!boot.exists(), "{}", read(&boot));
    let calls = read(&log);
    let disabled = format!("--user disable --no-reload lnk-boot-{id}.service");
    assert!(calls.lines().any(|l| l == disabled), "{calls}");
}
