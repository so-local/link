//! What reads agents' settings while the map of Link's folders can't be
//! read: an error naming the map, for a program that keeps running to go
//! on past.

use super::*;

/// Every way to read an agent answers the error, and what an agent's
/// access is made from is another, so it never passes for the same.
#[test]
fn a_damaged_map_is_every_readers_error() {
    let mut agent = Settings::new("coder");
    agent.id = Some(ids::workload(&ids::reserve().unwrap()).unwrap());
    agent.save().unwrap();
    let access = crate::idle::access("coder");
    let map = link_files::layout::Hidden::Map.path();
    let good = std::fs::read(&map).ok();
    link_files::write_private(&map, b"{{{").unwrap();
    let errors = [
        Settings::load("coder").map(drop).unwrap_err(),
        Settings::load_without_keys("coder").map(drop).unwrap_err(),
        Settings::load_to_answer("coder").map(drop).unwrap_err(),
        Settings::resolve(Some("coder")).map(drop).unwrap_err(),
        Settings::half_deleted("coder").map(drop).unwrap_err(),
        Settings::name_of("agent:a1b2c3d4e5f6")
            .map(drop)
            .unwrap_err(),
        Defaults::load().map(drop).unwrap_err(),
        names().map(drop).unwrap_err(),
        names_and_unreadable().map(drop).unwrap_err(),
        away().map(drop).unwrap_err(),
        crate::moved::notes().map(drop).unwrap_err(),
        crate::bridge::Plan::load("coder").map(drop).unwrap_err(),
    ];
    for err in errors {
        assert!(format!("{err:#}").contains("map.toml"), "{err:#}");
    }
    assert_ne!(crate::idle::access("coder"), access);
    match good {
        Some(good) => link_files::write_private(&map, &good).unwrap(),
        None => std::fs::remove_file(&map).unwrap(),
    }
    assert_eq!(crate::idle::access("coder"), access);
    assert_eq!(Settings::load("coder").unwrap().name, "coder");
}

/// A program keeps an agent's ID, and what it knows it by, through a
/// damaged map, and never takes its name for one it couldn't read.
#[test]
fn an_agent_first_asked_for_while_the_map_is_damaged_keeps_its_id() {
    link_format::daemon::keeps_running();
    let mut agent = Settings::new("coder");
    agent.id = Some(ids::workload(&ids::reserve().unwrap()).unwrap());
    link_files::layout::map::pin(
        &link_files::try_home_dir().unwrap(),
        &link_files::try_installation_dir().unwrap(),
    )
    .unwrap();
    agent.save().unwrap();
    let map = link_files::layout::Hidden::Map.path();
    let good = std::fs::read(&map).unwrap();
    link_files::layout::Home::Agents.path();
    link_files::write_private(&map, b"{{{").unwrap();
    assert_eq!(key_of("coder"), agent.key());
    link_files::write_private(&map, &good).unwrap();
    assert_eq!(key_of("coder"), agent.key());
}

/// A damaged map moved away says nothing of the folders that were moved,
/// so an agent whose settings are at one is never made again with the
/// defaults at the usual place, by a program that keeps running or a
/// command: not until the person has set each and deleted the damaged copy.
#[test]
fn a_map_moved_away_makes_no_agents_settings_again() {
    use link_files::layout::{Hidden, Home, map};
    let home = link_files::try_home_dir().unwrap();
    let hidden = link_files::try_installation_dir().unwrap();
    let mut agent = Settings::new("coder");
    agent.id = Some(ids::workload(&ids::reserve().unwrap()).unwrap());
    agent.save().unwrap();
    let usual = Home::AgentSettings.path();
    let elsewhere = usual.with_file_name("Elsewhere");
    let entry = map::Entry::Home(Home::AgentSettings);
    map::set(&home, &hidden, entry, &elsewhere).unwrap();
    let access = crate::idle::access("coder");
    let path = Hidden::Map.path();
    let good = std::fs::read(&path).unwrap();
    link_files::write_private(&path, b"{{{").unwrap();
    std::fs::rename(&path, map::aside(&path)).unwrap();
    let refused = |what: &str| {
        assert_ne!(crate::idle::access("coder"), access, "{what}");
        assert!(crate::settings::untold().is_some(), "{what}");
        Settings::load("coder").map(drop).unwrap_err();
        assert!(!usual.join("coder").exists(), "{what}");
    };
    refused("moved away");
    // One entry set pins the others at their usual places.
    link_files::write_private(&path, b"schema = 1\n").unwrap();
    refused("another folder set");
    link_files::write_private(&path, &good).unwrap();
    refused("set, the damaged copy still there");
    std::fs::remove_file(map::aside(&path)).unwrap();
    assert_eq!(crate::idle::access("coder"), access);
    assert_eq!(Settings::load("coder").unwrap().name, "coder");
}
