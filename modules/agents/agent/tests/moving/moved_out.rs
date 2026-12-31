//! An agent that moved out of Link, whose own install runs here, and then
//! moves to another machine: it never runs in two places.

use link_agent::{
    journal::{Journal, Step},
    migrated::{Kept, Record, Written},
};

use super::teams_on_boxes::{agent_here, company_here};
use super::*;

const SERVICE: &str = ".config/systemd/user/own-fake.service";

/// Agent main moved out to an install of its harness's own, which runs from
/// a service. The service's file.
fn main_moved_out(world: &World, home: &Path) -> std::path::PathBuf {
    let rel = |at: &str| link_files::Relative::new(at).unwrap();
    let record = Record {
        agent: "main".into(),
        from: "link".into(),
        to: "fake".into(),
        kept: Kept::Agent,
        written: Some(Written {
            harness: "fake".into(),
            home: rel(".own-fake"),
            service: Some(rel(SERVICE)),
            wrote: Vec::new(),
        }),
        copied: None,
        deleted: false,
    };
    let at = home.join(".lnk/safe/agents/migrations/main-from-link.toml");
    link_files::saved::write(&at, &record).unwrap();
    std::fs::create_dir_all(home.join(".own-fake")).unwrap();
    let service = home.join(SERVICE);
    // Its adapter says where the install's service is.
    let program = world.bin.join("lnk-fake");
    let script = std::fs::read_to_string(&program).unwrap();
    let native = serde_json::json!({
        "program": "/own/fake",
        "reused": true,
        "service": service,
    });
    let answers = format!("[ \"$1\" = native ] && {{ echo '{native}'; exit 0; }}\n");
    let (first, rest) = script.split_once('\n').unwrap();
    executable(&program, &format!("{first}\n{answers}{rest}"));
    write(&service, "[Service]\n");
    service
}

/// The install's service is off and kept, and its record is of an install.
fn turned_off(home: &Path, said: &str) {
    assert!(!home.join(SERVICE).exists(), "{said}");
    let safe = home.join(".lnk/safe/agents");
    let kept = safe.join("stopped-services").join(SERVICE);
    assert!(kept.is_file(), "{said}");
    let migrations = safe.join("migrations");
    assert!(!migrations.join("main-from-link.toml").exists(), "{said}");
    assert!(migrations.join("main-from-fake.toml").is_file(), "{said}");
}

#[test]
fn an_agent_that_moved_out_runs_on_its_box_alone() {
    let world = World::new("out-then-box");
    world.mark("starts-there");
    an_agent_here(&world);
    main_moved_out(&world, &world.here);
    let said = ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    assert!(said.contains("comes back under Link to move"), "{said}");
    assert!(world.there_has_it() && !world.here_has_it(), "{said}");
    turned_off(&world.here, &said);
}

#[test]
fn a_team_whose_member_moved_out_runs_on_its_box_alone() {
    let world = World::new("out-then-team");
    company_here(&world);
    main_moved_out(&world, &world.here);
    let said = ok(&world.lnk_agent(&["team", "move", "company", "--on", "b1", "--no-start"]));
    turned_off(&world.here, &said);
}

/// A migration into Link that stopped holds a copy nobody checked: neither a
/// move nor a backup takes it, and nothing changes.
#[test]
fn an_agent_half_brought_in_stays_until_its_migration_ends() {
    let world = World::new("half-in-then-box");
    an_agent_here(&world);
    let steps = vec![Step::Agent, Step::Switch { to: "fake".into() }];
    let journal = Journal::plan("main", "fake", steps);
    let at = world.here.join(".lnk/safe/agents/journal/main.toml");
    link_files::saved::write(&at, &journal).unwrap();
    for args in [
        &["move", "b1", "--yes", "--no-start"][..],
        &["backup", "--yes"],
    ] {
        let refused = world.lnk_agent(args);
        let said = crate::moving::text(&refused);
        assert!(!refused.status.success(), "{args:?}: {said}");
        assert!(said.contains("isn't finished"), "{args:?}: {said}");
        assert!(said.contains("lnk agent migrate"), "{args:?}: {said}");
        assert!(world.here_has_it() && !world.there_has_it(), "{said}");
    }
}

/// An uninstall leaves an install's service off while its agent runs on a
/// box, and says so.
#[test]
fn an_uninstall_leaves_off_what_an_agent_elsewhere_came_from() {
    let world = World::new("uninstalled-while-away");
    an_agent_here(&world);
    main_moved_out(&world, &world.here);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    let parts = ok(&world.lnk_agent(&["uninstall", "--parts", "--json"]));
    let kept = format!("~/.lnk/safe/agents/stopped-services/{SERVICE}");
    assert!(
        parts.contains("services-off") && parts.contains(&kept),
        "{parts}"
    );
    let said = ok(&world.lnk_agent(&["uninstall", "--delete", "agents"]));
    assert!(!world.here.join(SERVICE).exists(), "{said}");
    let kept = world.here.join(".lnk/safe/agents/stopped-services");
    assert!(kept.join(SERVICE).is_file(), "{said}");
}

/// Agents main and cfo came from one install, whose service main's settings
/// name. The service's file, off.
fn came_from_one_install(world: &World) -> std::path::PathBuf {
    let safe = world.here.join(".lnk/safe/agents");
    for name in ["main", "cfo"] {
        let record = Record {
            agent: name.into(),
            from: "fake".into(),
            to: "link".into(),
            kept: Kept::Install {
                harness: "fake".into(),
                places: Vec::new(),
                services: vec![link_files::Relative::new(SERVICE).unwrap()],
            },
            written: None,
            copied: None,
            deleted: false,
        };
        let at = safe.join(format!("migrations/{name}-from-fake.toml"));
        link_files::saved::write(&at, &record).unwrap();
    }
    let here = safe.join("main/here.toml");
    let was = std::fs::read_to_string(&here).unwrap_or_else(|_| "schema = 1\n".into());
    let mut was: toml::Table = was.parse().unwrap();
    was.insert("stopped_services".into(), vec![SERVICE].into());
    write(&here, &toml::to_string(&was).unwrap());
    let off = safe.join("stopped-services").join(SERVICE);
    write(&off, "[Service]\n");
    let on = world.here.join(SERVICE);
    std::fs::create_dir_all(on.parent().unwrap()).unwrap();
    off
}

/// The service of an install that several agents came from stays off until
/// the last of them here is deleted.
#[test]
fn an_installs_service_waits_for_its_last_agent() {
    let world = World::new("one-install");
    company_here(&world);
    let off = came_from_one_install(&world);
    let on = world.here.join(SERVICE);
    let said = text(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert!(!agent_here(&world.here, "main"), "{said}");
    assert!(off.is_file() && !on.exists(), "{said}");
    assert!(said.contains("cfo came from that install too"), "{said}");
    let said = text(&world.lnk_agent(&["delete", "cfo", "--yes"]));
    assert!(on.is_file() && !off.exists(), "{said}");
}

/// Nor does it turn on as one of them is on a box, by a delete or an
/// uninstall.
#[test]
fn an_installs_service_stays_off_while_one_of_its_agents_is_away() {
    for way in [
        &["delete", "main", "--yes"][..],
        &["uninstall", "--delete", "agents"],
    ] {
        let world = World::new("one-install-away");
        company_here(&world);
        let off = came_from_one_install(&world);
        std::fs::remove_file(world.here.join("Link/Safe/Teams/company.toml")).unwrap();
        ok(&world.lnk_agent(&["move", "b1", "--agent", "cfo", "--yes", "--no-start"]));
        let said = text(&world.lnk_agent(way));
        assert!(!agent_here(&world.here, "main"), "{way:?}: {said}");
        assert!(off.is_file(), "{way:?}: {said}");
        assert!(!world.here.join(SERVICE).exists(), "{way:?}: {said}");
    }
}

/// An agent on a box isn't moved out of Link from here: nothing is asked of
/// it there, and bringing it home is what's named.
#[test]
fn an_agent_on_its_box_isnt_moved_out_from_here() {
    let world = World::new("box-then-out");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    let before = asked_there(&world);
    let out = [
        "migrate", "--from", "link", "--to", "openclaw", "--agent", "main", "--yes",
    ];
    let refused = world.lnk_agent(&out);
    let said = text(&refused);
    assert!(!refused.status.success(), "{said}");
    assert!(said.contains("lnk agent move here --agent main"), "{said}");
    assert_eq!(asked_there(&world), before, "{said}");
    assert!(
        !world
            .here
            .join(".lnk/safe/agents/journal/main.toml")
            .exists(),
        "{said}"
    );
}

/// An install that can't be turned off keeps the agent here, and nothing
/// says it answers under Link.
#[test]
fn a_move_that_cant_turn_an_install_off_leaves_it_as_it_was() {
    let world = World::new("out-and-stuck");
    an_agent_here(&world);
    let service = main_moved_out(&world, &world.here);
    write(
        &world.here.join(".lnk/safe/agents/stopped-services"),
        "in its way",
    );
    let moved = world.lnk_agent(&["move", "b1", "--yes", "--no-start"]);
    let said = text(&moved);
    assert!(!moved.status.success(), "{said}");
    assert!(
        service.is_file() && world.here_has_it() && !world.there_has_it(),
        "{said}"
    );
    assert!(said.contains("is on this computer as it was"), "{said}");
}

/// Moved out on the box, it comes home, and the box's install goes off.
#[test]
fn an_agent_that_moved_out_on_its_box_runs_here_alone() {
    let world = World::new("out-there-then-home");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    main_moved_out(&world, &world.there);
    let said = ok(&world.lnk_agent(&["move", "here", "--yes", "--no-start"]));
    assert!(world.here_has_it() && !world.there_has_it(), "{said}");
    turned_off(&world.there, &said);
}

/// Its start at the end of a move turns this computer's install off, as any
/// start does.
#[test]
fn an_agent_that_arrives_turns_its_install_here_off() {
    let world = World::new("home-to-its-install");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    main_moved_out(&world, &world.here);
    let said = text(&world.lnk_agent(&["move", "here", "--yes"]));
    turned_off(&world.here, &said);
}

/// The delete that clears what a migration left here never reaches the
/// agent on its box.
#[test]
fn clearing_a_migration_here_keeps_the_agent_on_its_box() {
    let world = World::new("cleared-while-away");
    an_agent_here(&world);
    ok(&world.lnk_agent(&["move", "b1", "--yes", "--no-start"]));
    let at = world.here.join(".lnk/safe/agents/journal/main.toml");
    link_files::saved::write(&at, &Journal::plan("main", "fake", vec![Step::Stop])).unwrap();
    let said = ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert!(agent_here(&world.there, "main"), "{said}");
    assert!(!at.exists(), "{said}");
}
