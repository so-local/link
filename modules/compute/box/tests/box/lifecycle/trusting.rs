//! What a box is trusted by, and told apart from another by: its host
//! keys before the first connection, what its specification gives it, and
//! its own name in the list.

use super::deleting::said;
use super::*;

/// A create cut off before the box's console said its keys leaves a
/// record with none: the next command reads and pins them before it
/// connects, never trusting whoever answers.
#[test]
fn a_box_with_no_keys_pins_them_before_the_first_connection() {
    let Some(world) = World::new("keys-late", true) else {
        return;
    };
    world.b1();
    // As the cut off create left it: an address, certified, no key kept.
    let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
    let kept: String = world
        .saved()
        .lines()
        .filter(|line| !line.starts_with("host_keys"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(kept, world.saved());
    std::fs::write(&boxes, kept).unwrap();
    let known = world.home.join(".lnk/safe/boxes/known_hosts");
    std::fs::remove_file(&known).unwrap();
    std::fs::remove_file(world.dir.join("adapter.log")).unwrap();

    world.lnk_box(&["box", "run", "b1", "--", "--version"]);
    assert!(world.asked("hostkeys"));
    let pinned = std::fs::read_to_string(&known).unwrap();
    assert!(pinned.contains("lnk-fake-m-1 ssh-ed25519"), "{pinned}");
    // Pinned once, asked once.
    std::fs::remove_file(world.dir.join("adapter.log")).unwrap();
    world.lnk_box(&["box", "run", "b1", "--", "--version"]);
    assert!(!world.asked("hostkeys"));
}

/// The question before a box is made says what its specification gives it
/// in the account, and when it ends: a specification may be someone
/// else's.
#[test]
fn what_a_box_is_given_is_said_before_its_made() {
    let Some(world) = World::new("given", true) else {
        return;
    };
    let spec = world.dir.join("box.toml");
    std::fs::write(
        &spec,
        "schema = 1\ndeadline = \"4h\"\nself_remove = true\n[attach]\nnetwork = \"control\"\n\
         identity = \"service\"\naddress = \"fixed\"\ndisks = [\"data\"]\n",
    )
    .unwrap();
    let made = said(&world.lnk_box(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "b1",
        "--yes",
        "--lnk.login=false",
        "--spec",
        &spec.display().to_string(),
    ]));
    for row in [
        "Acts as",
        "service",
        "Network",
        "control",
        "Address",
        "fixed",
        "Data disks",
        "data",
        "Deadline",
        "4h",
        "Removes itself",
    ] {
        assert!(made.contains(row), "{row} in {made}");
    }
}

/// A box found in the cloud under a name taken twice gets a free one: no
/// box of yours is dropped from the list for it.
#[test]
fn a_found_box_never_replaces_one_of_yours() {
    let Some(world) = World::new("found-taken", true) else {
        return;
    };
    world.b1();
    let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
    let second = "[[box]]\nname = \"b1-p8r2\"\naccount = \"acct\"\nkind = \"fake\"\nplace = \"moon-1\"\n\
         id = \"m-2\"\nmachine_id = \"n3wn3wn3wn3w\"\nsize = \"tiny\"\nstate = \"stopped\"\ncreated = 1\n\
         tagged = true\n";
    std::fs::write(&boxes, format!("{}\n{second}", world.saved())).unwrap();
    world.set(
        "cloud.json",
        r#"{"boxes": [{"id": "m-1", "name": "b1", "machine_id": "k3v9q2x7m1ab", "place": "moon-1", "state": "running", "size": "tiny", "ip": "192.0.2.10"},
            {"id": "m-2", "name": "b1-p8r2", "machine_id": "n3wn3wn3wn3w", "place": "moon-1", "state": "stopped", "size": "tiny"},
            {"id": "m-3", "name": "b1", "machine_id": "p8r2c4n6w0zt", "place": "moon-1", "state": "stopped", "size": "tiny"}]}"#,
    );
    world.lnk_box(&["box", "list", "--refresh"]);
    let saved = world.saved();
    for id in ["m-1", "m-2", "m-3"] {
        assert!(saved.contains(&format!("id = \"{id}\"")), "{id} in {saved}");
    }
}
