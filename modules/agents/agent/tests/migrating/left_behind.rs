//! What a migration must take out of the copy, and what it leaves behind
//! and offers again.

use super::*;

/// OpenClaw keeps two keys for one provider, as a work and a personal
/// sign-in do: the copy keeps neither, whatever file holds one, and one
/// Link can't take out stops the move.
#[test]
fn every_key_of_one_provider_leaves_the_copy() {
    if !can_run() {
        return;
    }
    let keys = [
        "sk-ant-api03-work-0123456789abcdef",
        "sk-ant-api03-home-0123456789abcdef",
    ];
    for binary in [false, true] {
        let world = World::new();
        let agent = world.home.join(".openclaw/agents/main/agent");
        std::fs::create_dir_all(&agent).unwrap();
        let profile =
            |key: &str| serde_json::json!({"type": "api_key", "provider": "anthropic", "key": key});
        let store = serde_json::json!({"version": 1, "profiles": {
            "anthropic:work": profile(keys[0]), "anthropic:home": profile(keys[1])}});
        std::fs::write(agent.join("auth-profiles.json"), store.to_string()).unwrap();
        let log = format!("signed in with {} then {}\n", keys[0], keys[1]);
        std::fs::write(world.home.join(".openclaw/onboard.log"), log).unwrap();
        if binary {
            let held = [b"\0\x9f\x92", keys[1].as_bytes()].concat();
            std::fs::write(world.home.join(".openclaw/cache.bin"), held).unwrap();
        }
        let moved = world
            .command(&["migrate", "--from", "openclaw", "--yes"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&moved.stderr).into_owned();
        assert_eq!(moved.status.success(), !binary, "{said}");
        let mut folders = vec![world.home.join(".lnk/data/agents/openclaw/harnesses")];
        let mut held = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() && !path.is_symlink() {
                    folders.push(path);
                } else if let Ok(bytes) = std::fs::read(&path)
                    && keys
                        .iter()
                        .any(|key| bytes.windows(key.len()).any(|w| w == key.as_bytes()))
                {
                    held.push(path.file_name().unwrap().to_owned());
                }
            }
        }
        match binary {
            true => assert_eq!(held, ["cache.bin"], "{said}"),
            false => assert!(held.is_empty(), "{held:?}\n{said}"),
        }
        if binary {
            assert!(said.contains("cache.bin"), "{said}");
        }
    }
}

/// One key the `.env` holds under a name Link doesn't know and OpenClaw's
/// own store holds too: the store's copy is a secret by any name.
#[test]
fn a_key_the_store_and_the_env_hold_leaves_the_copy() {
    if !can_run() {
        return;
    }
    let key = "sk-ant-api03-both-0123456789abcdef";
    let world = World::new();
    let home = world.home.join(".openclaw");
    let agent = home.join("agents/main/agent");
    std::fs::create_dir_all(&agent).unwrap();
    std::fs::write(home.join(".env"), format!("MY_OWN_NAME={key}\n")).unwrap();
    let store = serde_json::json!({"version": 1, "profiles": {
        "anthropic:default": {"type": "api_key", "provider": "anthropic", "key": key}}});
    std::fs::write(agent.join("auth-profiles.json"), store.to_string()).unwrap();
    let moved = world
        .command(&["migrate", "--from", "openclaw", "--yes"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&moved.stderr).into_owned();
    assert!(moved.status.success(), "{said}");
    let mut folders = vec![world.home.join(".lnk/data/agents/openclaw/harnesses")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() && !path.is_symlink() {
                folders.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                let held = bytes.windows(key.len()).any(|w| w == key.as_bytes());
                assert!(!held, "{}\n{said}", path.display());
            }
        }
    }
}

/// Schedules left behind for want of a yes are offered by the command said
/// to bring them: migrating again in a terminal, each once and only on the
/// owner's yes.
#[test]
fn schedules_left_behind_are_offered_by_migrating_again() {
    if !can_run() {
        return;
    }
    let world = World::new();
    let said = ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("Next lnk agent migrate --from openclaw"),
        "{said}"
    );
    runs_stand_ins(&world, "openclaw");
    let settings = world.home.join("Link/Safe/Agents/openclaw/agent.toml");
    let held = || std::fs::read_to_string(&settings).unwrap();
    assert!(!held().contains("Draft invoices"), "{}", held());
    let again = ["migrate", "--from", "openclaw"];
    let said = typed(&world, &again, "no");
    assert!(said.contains("Bring these schedules in?"), "{said}");
    assert!(!held().contains("Draft invoices"), "{}", held());
    let said = typed(&world, &again, "yes");
    assert!(held().contains("Draft invoices"), "{said}\n{}", held());
    assert!(held().contains("Morning inbox"), "{}", held());
    // Its expression and zone come with it.
    for kept in ["0 9 1 * *", "Europe/Lisbon"] {
        assert!(held().contains(kept), "{}", held());
    }
    let said = typed(&world, &again, "yes");
    assert!(!said.contains("Bring these schedules in?"), "{said}");
    assert_eq!(
        held().matches("name = \"Draft invoices\"").count(),
        1,
        "{}",
        held()
    );
}

/// Cleaning removes the original the offer is read from: it names each
/// schedule the agent doesn't have, and what brings it first.
#[test]
fn a_clean_names_the_schedules_left_behind_and_how_to_bring_them() {
    if !can_run() {
        return;
    }
    let world = World::new();
    ok(world.run(&["migrate", "--from", "openclaw", "--yes"]));
    runs_stand_ins(&world, "openclaw");
    let said = typed(&world, &["migrate", "--clean"], "no");
    let flat = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("Never brought in"), "{said}");
    assert!(flat.contains("Draft invoices"), "{said}");
    assert!(flat.contains("lnk agent migrate --from openclaw"), "{said}");
}
