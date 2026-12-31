//! A box with a deadline saved as an image: the timer that ends it stays
//! out of the image, and comes back to the box.

use super::*;

/// A box made with a deadline keeps it through a save: its timer stays
/// out of the image and is put back, at the same time, once it runs again.
#[test]
fn a_saved_box_keeps_its_deadline() {
    let Some(world) = World::new("deadline") else {
        return;
    };
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--link_tags",
        "lnk-image-build=app-image-3f2a9c",
        "--yes",
        "--lnk.login=false",
    ]);
    let listed: serde_json::Value =
        serde_json::from_str(&world.ok(&["box", "list", "--here", "--json"])).unwrap();
    // The tags it was made with say here what it's for.
    assert_eq!(
        listed[0]["tags"],
        serde_json::json!({"lnk-image-build": "app-image-3f2a9c"})
    );
    let until = listed[0]["deadline"].as_u64().unwrap();
    std::fs::write(world.dir.join("timed"), "").unwrap();
    std::fs::remove_file(world.dir.join("ssh.log")).unwrap();
    world.ok(&["box", "image", "create", "web-1", "web-ready", "--yes"]);
    let ssh = world.read("ssh.log");
    let removed = ssh
        .find("rm -f /etc/systemd/system/lnk-deadline.service")
        .unwrap_or_else(|| panic!("{ssh}"));
    let back = ssh
        .find(&format!("'OnCalendar=@{until}'"))
        .unwrap_or_else(|| panic!("{ssh}"));
    assert!(removed < back, "{ssh}");
    assert!(
        ssh[back..].contains("systemctl enable --now lnk-deadline.timer"),
        "{ssh}"
    );
}

/// A save that doesn't get as far as starting the box again leaves its
/// deadline to be put back: at once when the box still runs, else by the
/// next start, whatever stopped the save.
#[test]
fn a_save_cut_short_never_loses_the_deadline() {
    let Some(world) = World::new("deadline-cut") else {
        return;
    };
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--yes",
        "--lnk.login=false",
    ]);
    let set = |name: &str| std::fs::write(world.dir.join(name), "").unwrap();
    let unset = |name: &str| std::fs::remove_file(world.dir.join(name)).unwrap();
    let save = ["box", "image", "create", "web-1", "web-ready", "--yes"];
    let back = "systemctl enable --now lnk-deadline.timer";
    set("timed");
    set("keeper");

    // It never stopped: its timer and its keeper are back at once.
    set("stop-fails");
    unset("ssh.log");
    world.fails(&save);
    let ssh = world.read("ssh.log");
    let removed = ssh
        .find("rm -f /etc/systemd/system/lnk-deadline.service")
        .unwrap_or_else(|| panic!("{ssh}"));
    assert!(ssh[removed..].contains(back), "{ssh}");
    assert!(world.dir.join("keeper").exists(), "{ssh}");
    unset("stop-fails");

    // It didn't start again: the next start puts it back, once.
    set("start-fails");
    unset("ssh.log");
    world.fails(&save);
    assert!(!world.read("ssh.log").contains(back));
    unset("start-fails");
    world.ok(&["box", "start", "web-1"]);
    assert!(
        world.read("ssh.log").contains(back),
        "{}",
        world.read("ssh.log")
    );
    unset("ssh.log");
    world.ok(&["box", "start", "web-1"]);
    assert!(!world.read("ssh.log").contains(back));
}

/// A box made from a timed box's image, with no deadline of its own, is
/// given none: its first boot sets up no timer, and the saved box's was
/// left out of the image.
#[test]
fn a_box_from_a_timed_boxs_image_gets_no_deadline() {
    let Some(world) = World::new("deadline-copy") else {
        return;
    };
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--yes",
        "--lnk.login=false",
    ]);
    std::fs::write(world.dir.join("timed"), "").unwrap();
    world.ok(&["box", "image", "create", "web-1", "web-ready", "--yes"]);
    let ssh = world.read("ssh.log");
    assert!(
        ssh.contains("rm -f /etc/systemd/system/lnk-deadline.service"),
        "{ssh}"
    );
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--image",
        "web-ready",
        "--name",
        "web-2",
        "--yes",
        "--lnk.login=false",
    ]);
    let launch = world.request("launch");
    let init = launch["spec"]["user_data"].as_str().unwrap();
    assert!(!init.contains("lnk-deadline"), "{init}");
}

/// A box started again after its save, whose timer couldn't be put back,
/// is running with nothing to end it: said as that, never as a box that
/// didn't start, and by the list too until its next start puts it back.
#[test]
fn a_box_running_with_no_deadline_is_said_to_be() {
    let Some(world) = World::new("deadline-lost") else {
        return;
    };
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--yes",
        "--lnk.login=false",
    ]);
    let set = |name: &str| std::fs::write(world.dir.join(name), "").unwrap();
    let unset = |name: &str| std::fs::remove_file(world.dir.join(name)).unwrap();
    set("timed");
    set("timer-fails");
    let failed = world.fails(&["box", "image", "create", "web-1", "web-ready", "--yes"]);
    assert!(!failed.contains("didn't start"), "{failed}");
    assert!(failed.contains("with no deadline"), "{failed}");
    assert!(failed.contains("lnk box start web-1"), "{failed}");
    let listed = world.said(&["box", "list", "--here"]);
    assert!(listed.contains("with no deadline"), "{listed}");
    let failed = world.fails(&["box", "start", "web-1"]);
    assert!(failed.contains("with no deadline"), "{failed}");

    unset("timer-fails");
    world.ok(&["box", "start", "web-1"]);
    let listed = world.said(&["box", "list", "--here"]);
    assert!(!listed.contains("with no deadline"), "{listed}");
}

/// A box its cloud can only end is never stopped to be saved: refused
/// before anything on it changes.
#[test]
fn a_box_its_cloud_never_stops_is_not_saved() {
    let Some(world) = World::new("never-stops") else {
        return;
    };
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--machine.spot",
        "--yes",
        "--lnk.login=false",
    ]);
    std::fs::write(
        world.dir.join("state.json"),
        r#"{"state": "running", "stops": false}"#,
    )
    .unwrap();
    std::fs::remove_file(world.dir.join("ssh.log")).unwrap();
    let refused = world.fails(&["box", "image", "create", "web-1", "web-ready", "--yes"]);
    assert!(refused.contains("can't be stopped"), "{refused}");
    assert!(refused.contains("lnk box delete web-1"), "{refused}");
    assert_eq!(world.read("ssh.log"), "");
}

/// A box whose making is cut off before its deadline is known to be set
/// is kept as one that may have none, and its start puts it back.
#[test]
fn a_box_not_set_up_gets_its_deadline_at_its_next_start() {
    let Some(world) = World::new("deadline-unset") else {
        return;
    };
    let create = [
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--yes",
        "--lnk.login=false",
    ];
    let back = "systemctl enable --now lnk-deadline.timer";
    std::fs::write(world.dir.join("timer-fails"), "").unwrap();
    let said = world.fails(&create);
    assert!(
        said.contains("web-1 may be running with no deadline"),
        "{said}"
    );
    std::fs::remove_file(world.dir.join("timer-fails")).unwrap();
    std::fs::remove_file(world.dir.join("ssh.log")).unwrap();
    world.ok(&["box", "start", "web-1"]);
    assert!(world.read("ssh.log").contains(back));
}

/// Another computer may have taken the timer out for an image, which only
/// it knows: a start asks the box itself. A start whose answer was lost
/// says what may run with no deadline.
#[test]
fn a_start_asks_the_box_for_its_deadline() {
    let Some(world) = World::new("deadline-asked") else {
        return;
    };
    world.ok(&[
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "web-1",
        "--deadline",
        "4h",
        "--yes",
        "--lnk.login=false",
    ]);
    let back = "systemctl enable --now lnk-deadline.timer";
    std::fs::remove_file(world.dir.join("ssh.log")).unwrap();
    // The box says nothing of a timer.
    std::fs::write(world.dir.join("timer-fails"), "").unwrap();
    world.fails(&["box", "start", "web-1"]);
    std::fs::write(world.dir.join("start-fails"), "").unwrap();
    let said = world.fails(&["box", "start", "web-1"]);
    assert!(
        said.contains("web-1 may be running with no deadline"),
        "{said}"
    );
    for fixed in ["timer-fails", "start-fails"] {
        std::fs::remove_file(world.dir.join(fixed)).unwrap();
    }
    world.ok(&["box", "start", "web-1"]);
    assert!(world.read("ssh.log").contains(back));
}
