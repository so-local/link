//! An agent whose ID here is gone or can't be read is ended all the same
//! by whatever says it is: its services are named by that ID.

use super::*;

/// Agent `main` running in the background with its ID missing, or torn,
/// ended by `args`: nothing of it runs on, and nothing of it is kept.
fn ended_by(test: &str, args: &[&str]) {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    for torn in [false, true] {
        let world = World::new(&format!("{test}-{torn}"));
        let _reap = Reap(&world);
        own_harness(&world, "signal.SIG_DFL");
        let _reaper = made_in_background(&world, OWN);
        let harness = harness(&world);
        let _end = End(harness);
        let bridge = detached(&world, "bridge").expect("its bridge's process");
        let _bridge = End(bridge);
        let identity = world.home.join(".lnk/safe/agents/main/identity.toml");
        match torn {
            true => std::fs::write(&identity, "schema = 1\n[[[torn").unwrap(),
            false => std::fs::remove_file(&identity).unwrap(),
        }
        let told = background(&world, args);
        let said = said(&told);
        assert!(!alive(harness), "torn {torn}: its harness runs on: {said}");
        assert!(!alive(bridge), "torn {torn}: its bridge runs on: {said}");
        assert!(told.status.success(), "torn {torn}: {said}");
        let units = world.home.join(".config/systemd/user");
        let left = std::fs::read_dir(units).into_iter().flatten();
        let left: Vec<_> = left
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().starts_with("lnk-"))
            .collect();
        assert!(left.is_empty(), "torn {torn}: {left:?} stay: {said}");
    }
}

#[test]
fn a_stop_ends_an_agent_without_its_id() {
    ended_by("unnamed-stop", &["stop", "--agent", "main"]);
}

#[test]
fn a_delete_ends_an_agent_without_its_id() {
    ended_by("unnamed-delete", &["delete", "main", "--yes"]);
}

#[test]
fn an_uninstall_ends_an_agent_without_its_id() {
    ended_by("unnamed-uninstall", &["uninstall"]);
}

/// An uninstall ends each agent's service here, though nothing else of its
/// agent is left to say it's there.
#[test]
fn an_uninstall_ends_the_services_of_no_agent() {
    if !link_test_kit::gate::program("/usr/bin/python3", &["-Ic", "import http.server"]) {
        return;
    }
    let world = World::new("uninstall-nobodys");
    let _reap = Reap(&world);
    own_harness(&world, "signal.SIG_DFL");
    let _reaper = made_in_background(&world, OWN);
    let harness = harness(&world);
    let _end = End(harness);
    for folder in [
        "Link/Agents/main",
        "Link/Safe/Agents/main",
        ".lnk/safe/agents/main",
    ] {
        std::fs::remove_dir_all(world.home.join(folder)).unwrap();
    }
    let told = background(&world, &["uninstall"]);
    assert!(!alive(harness), "it runs on: {}", said(&told));
    assert!(told.status.success(), "{}", said(&told));
    assert_eq!(detached(&world, "agent"), None);
    assert_eq!(detached(&world, "bridge"), None);
}
