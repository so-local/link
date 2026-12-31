//! A box with a deadline: what its creation, a stop and a start say of
//! it.

use super::deleting::said;
use super::*;

const CREATE: &str = "box create --cloud acct --name b1 --yes --lnk.login=false --deadline 4h";

/// A spot box with a deadline is deleted with its disk when its cloud
/// takes it back, on every cloud: said before it's made. Without one, it's
/// only stopped, and nothing is said.
#[test]
fn a_spot_box_with_a_deadline_says_its_disk_goes_with_it() {
    let Some(world) = World::new("spot-deadline", true) else {
        return;
    };
    let mut args: Vec<_> = CREATE.split(' ').collect();
    args.push("--machine.spot");
    let made = said(&world.lnk_box(&args));
    assert!(made.contains("deletes it with its disk"), "{made}");
    let plain = said(&world.lnk_box(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "b2",
        "--yes",
        "--lnk.login=false",
        "--machine.spot",
    ]));
    assert!(!plain.contains("deletes it with its disk"), "{plain}");
}

/// A stopped box doesn't end at its deadline, so stopping one says its
/// disk is billed until it's deleted; and one whose deadline passed
/// meanwhile isn't started, only to be ended at once.
#[test]
fn a_stopped_box_with_a_deadline_is_deleted_not_ended() {
    let Some(world) = World::new("stopped-deadline", true) else {
        return;
    };
    world.lnk_box(&CREATE.split(' ').collect::<Vec<_>>());
    let stopped = said(&world.lnk_box(&["box", "stop", "b1"]));
    assert!(
        stopped.contains("won't be deleted at its deadline"),
        "{stopped}"
    );
    world.lnk_box(&["box", "start", "b1"]);

    world.lnk_box(&["box", "stop", "b1"]);
    let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
    let saved = std::fs::read_to_string(&boxes).unwrap();
    let past: String = saved
        .lines()
        .map(
            |line| match line.starts_with("deadline = ") && !line.contains('"') {
                true => "deadline = 100\n".to_string(),
                false => format!("{line}\n"),
            },
        )
        .collect();
    assert_ne!(saved, past);
    std::fs::write(&boxes, past).unwrap();
    let starts = |world: &World| {
        world
            .read("adapter.log")
            .lines()
            .filter(|l| l.starts_with("start "))
            .count()
    };
    let before = starts(&world);
    let refused = said(&world.lnk_box_fails(&["box", "start", "b1"]));
    assert!(refused.contains("whose deadline has passed"), "{refused}");
    assert!(refused.contains("lnk box delete b1"), "{refused}");
    assert_eq!(starts(&world), before);
}

/// The box b1, stopped, with a deadline, as this computer keeps it with
/// `until` for its deadline (none for one it doesn't know).
fn stopped(world: &World, until: Option<u64>) {
    world.lnk_box(&CREATE.split(' ').collect::<Vec<_>>());
    world.lnk_box(&["box", "stop", "b1"]);
    let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
    let kept: String = world
        .saved()
        .lines()
        .filter_map(
            |line| match line.starts_with("deadline = ") && !line.contains('"') {
                true => until.map(|until| format!("deadline = {until}\n")),
                false => Some(format!("{line}\n")),
            },
        )
        .collect();
    std::fs::write(boxes, kept).unwrap();
}

/// The deadline on the box itself is the one that ends it, whatever this
/// computer keeps; and what a box past it is doing is asked, never
/// supposed: one still running is still billed as that.
#[test]
fn a_start_goes_by_the_deadline_and_state_its_cloud_has() {
    let Some(world) = World::new("cloud-deadline", true) else {
        return;
    };
    stopped(&world, None);
    let there = |state: &str| {
        world.set(
            "cloud.json",
            &format!(
                r#"{{"boxes": [{{"id": "m-1", "name": "b1", "place": "moon-1",
                    "state": "{state}", "deadline": 100}}]}}"#
            ),
        );
    };
    let start = ["box", "start", "b1"];
    there("stopped");
    let refused = said(&world.lnk_box_fails(&start));
    assert!(refused.contains("whose deadline has passed"), "{refused}");
    assert!(refused.contains("only stopped"), "{refused}");
    there("running");
    let refused = said(&world.lnk_box_fails(&start));
    assert!(refused.contains("still runs"), "{refused}");
    assert!(!refused.contains("only stopped"), "{refused}");
    assert!(refused.contains("lnk box delete b1"), "{refused}");
    assert!(!world.asked("start"));

    // Its cloud has none: it isn't stopped, it's gone.
    std::fs::remove_file(world.dir.join("cloud.json")).unwrap();
    world.set("state.json", r#"{"state": "gone"}"#);
    let refused = said(&world.lnk_box_fails(&start));
    assert!(refused.contains("no longer has it"), "{refused}");
    assert!(world.saved().contains("state = \"gone\""));
    // Listed as gone, with the one command that lets go of what it had.
    let listed = said(&world.lnk_box(&["box", "list"]));
    assert!(listed.contains("lnk box delete b1"), "{listed}");

    // Back since: a yes to forgetting it never deletes it with its disk.
    world.set("state.json", r#"{"state": "running"}"#);
    let delete = ["box", "delete", "b1", "--yes"];
    let refused = said(&world.lnk_box_fails(&delete));
    assert!(refused.contains("has it again"), "{refused}");
    assert!(refused.contains("lnk box delete b1 --yes"), "{refused}");
    assert!(!world.asked("remove"));
    world.lnk_box(&delete);
    assert!(world.asked("remove"));
}

/// A box stopped past its deadline is only a disk that's billed: the list
/// marks it and says so.
#[test]
fn a_box_stopped_past_its_deadline_is_marked() {
    let Some(world) = World::new("past-listed", true) else {
        return;
    };
    stopped(&world, Some(4_000_000_000));
    let listed = said(&world.lnk_box(&["box", "list", "--here"]));
    assert!(!listed.contains("past its deadline"), "{listed}");
    world.lnk_box(&["box", "delete", "b1", "--yes"]);
    stopped(&world, Some(100));
    let listed = said(&world.lnk_box(&["box", "list", "--here"]));
    assert!(listed.contains("stopped past its deadline"), "{listed}");
    assert!(listed.contains("billed"), "{listed}");
}

/// A cloud that only ends such a box is said to before it's made, and its
/// stop is refused before the cloud is asked, with what can be done.
#[test]
fn a_box_its_cloud_never_stops_is_refused_up_front() {
    let Some(world) = World::new("never-stops", true) else {
        return;
    };
    world.set(
        "defaults.json",
        r#"{"place": "moon-1", "size": "tiny", "stops": false}"#,
    );
    let mut args: Vec<_> = CREATE.split(' ').collect();
    args.push("--machine.spot");
    let made = said(&world.lnk_box(&args));
    assert!(made.contains("can't be stopped"), "{made}");
    world.set("state.json", r#"{"state": "running", "stops": false}"#);
    for by_id in [false, true] {
        let stop: &[&str] = match by_id {
            false => &["box", "stop", "b1"],
            true => &[
                "box", "stop", "--id", "m-1", "--cloud", "acct", "--zone", "moon-1",
            ],
        };
        let refused = said(&world.lnk_box_fails(stop));
        assert!(refused.contains("can't be stopped"), "{refused}");
        assert!(refused.contains("lnk box delete"), "{refused}");
    }
    assert!(!world.asked("stop"));
    assert!(world.saved().contains("state = \"running\""));
}
