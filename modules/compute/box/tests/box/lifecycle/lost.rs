//! A machine its cloud made and is slow to list: never taken as gone,
//! which would forget it while it runs and is billed.

use super::deleting::said;
use super::*;

const CREATE: [&str; 8] = [
    "box",
    "create",
    "--cloud",
    "acct",
    "--name",
    "b1",
    "--yes",
    "--lnk.login=false",
];

/// Machine m-9, tagged with the ID of the box the last launch asked for.
fn made(world: &World) {
    let adapter = world.read("adapter.log");
    let launch = adapter
        .lines()
        .rfind(|l| l.starts_with("launch "))
        .unwrap_or_else(|| panic!("{adapter}"));
    let request: serde_json::Value = serde_json::from_str(&launch[7..]).unwrap();
    let id = request["spec"]["id"].as_str().unwrap();
    world.set(
        "cloud.json",
        &super::deleting::MADE.replace("k3v9q2x7m1ab", id),
    );
}

/// How often `command` was asked of the adapter.
fn asked(world: &World, command: &str) -> usize {
    world
        .read("adapter.log")
        .lines()
        .filter(|l| l.split(' ').next() == Some(command))
        .count()
}

/// A launch whose answer was lost is asked after until the cloud has had
/// time to list what it made, and only then taken as making nothing.
#[test]
fn a_lost_launch_is_asked_after_until_its_cloud_would_list_it() {
    let Some(world) = World::new("lost-launch", true) else {
        return;
    };
    world.set("listed", "300");
    world.set("launch-fails", "1");
    world.lnk_box_fails(&CREATE);
    assert!(!world.keeps_b1(), "nothing was made");
    assert!(asked(&world, "list") > 1, "{}", world.read("adapter.log"));
}

/// A launch its cloud refused made nothing: nothing is waited for.
#[test]
fn a_refused_launch_is_not_asked_after() {
    let Some(world) = World::new("refused-launch", true) else {
        return;
    };
    world.set("launch-fails", "3");
    world.lnk_box_fails(&CREATE);
    assert!(!world.keeps_b1());
    assert_eq!(asked(&world, "list"), 0, "{}", world.read("adapter.log"));
}

/// A box made moments ago that its cloud doesn't know yet isn't gone: it
/// is deleted once its cloud knows it, never only forgotten.
#[test]
fn a_box_just_made_is_not_gone_while_its_cloud_catches_up() {
    let Some(world) = World::new("late-state", true) else {
        return;
    };
    world.set("listed", "300");
    let young = || {
        world.b1();
        // Made at a time still to come, so it stays young however slowly
        // this runs.
        let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
        let saved = world.saved();
        let made = saved.lines().find(|l| l.starts_with("created = "));
        std::fs::write(boxes, saved.replace(made.unwrap(), "created = 4000000000")).unwrap();
    };
    young();
    let before = asked(&world, "state");
    world.set("late-state", &(before + 1).to_string());
    let deleted = said(&world.lnk_box(&["box", "delete", "b1", "--yes"]));
    assert!(world.asked("remove"), "{deleted}");
    assert!(!world.keeps_b1());

    // SSH that can't get in doesn't make it gone either.
    young();
    world.set("late-state", "1000");
    world.set("dark", "");
    world.lnk_box_fails(&["box", "run", "b1", "--", "--version"]);
    world.lnk_box(&["box", "list", "--refresh"]);
    assert!(
        !world.saved().contains("state = \"gone\""),
        "{}",
        world.saved()
    );
}

/// A box cut off while it was made is found once its cloud lists it.
#[test]
fn a_cut_off_box_is_waited_for() {
    let Some(world) = World::new("late-list", true) else {
        return;
    };
    world.set("listed", "300");
    world.set("launch-fails", "1");
    world.set("list-fails", "");
    world.lnk_box_fails(&CREATE);
    assert!(world.keeps_b1());
    std::fs::remove_file(world.dir.join("list-fails")).unwrap();
    made(&world);
    world.set("late-list", &(asked(&world, "list") + 1).to_string());
    let deleted = said(&world.lnk_box(&["box", "delete", "b1", "--yes"]));
    assert!(world.asked("remove"), "{deleted}");
}

/// A box whose launch still runs isn't forgotten, however long its cloud
/// takes and whatever became of what asked for it: a delete waits for the
/// launch, then deletes the machine it made.
#[test]
fn a_delete_waits_for_a_launch_under_way() {
    let Some(world) = World::new("launch-under-way", true) else {
        return;
    };
    let start = |args: &[&str], said: &str| {
        world
            .command(args, &[])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(world.dir.join(said)).unwrap())
            .spawn()
            .unwrap()
    };
    let within = std::time::Duration::from_secs(20);
    world.set("launch-holds", "");
    let mut create = start(&CREATE, "create-said");
    link_test_kit::wait::eventually("the launch", within, || world.asked("launch").then_some(()));
    let mut delete = start(&["box", "delete", "b1", "--yes"], "delete-said");
    link_test_kit::wait::eventually("the delete to wait, or end", within, || {
        let waits = world.read("delete-said").contains("so this waits");
        (waits || delete.try_wait().unwrap().is_some()).then_some(())
    });
    let kept = world.keeps_b1();
    std::fs::remove_file(world.dir.join("launch-holds")).unwrap();
    let deleted = delete.wait().unwrap();
    // Its box deleted under it, it may fail: nothing here is its.
    create.wait().unwrap();
    assert!(kept, "forgotten: {}", world.read("delete-said"));
    assert!(deleted.success(), "{}", world.read("delete-said"));
    assert!(world.asked("remove"), "{}", world.read("adapter.log"));
    assert!(!world.keeps_b1());
}
