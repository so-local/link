//! A box whose cloud account can't be asked any more: its record can be
//! forgotten, knowingly, and is never forgotten on another's word.

use std::time::Duration;

use super::deleting::said;
use super::*;

const DEADLINE: Duration = Duration::from_secs(30);

impl World {
    /// `args`, run in front of a person who types `answer`: whether it
    /// succeeded, and what it said.
    fn typed(&self, args: &[&str], answer: &str) -> (bool, String) {
        let mut terminal = link_test_kit::terminal::Terminal::open().unwrap();
        let mut command = self.command(args, &[]);
        command
            .stdin(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap())
            .stdout(terminal.stdio().unwrap());
        terminal.types(&[answer]).unwrap();
        let mut child = command.spawn().unwrap();
        drop(command);
        let said = terminal.said(DEADLINE);
        (child.wait().unwrap().success(), said)
    }
}

/// Someone who can't connect the account again can still be rid of the
/// record, once they're told what may be left: never by `--yes`, and
/// never by Enter.
#[test]
fn a_box_in_an_account_no_longer_connected_can_be_forgotten() {
    let Some(world) = World::new("forget-record", true) else {
        return;
    };
    world.set(
        "defaults.json",
        r#"{"place": "moon-1", "size": "tiny", "cloud_account": "first-1"}"#,
    );
    let delete = ["box", "delete", "b1"];
    let missing = |world: &World| std::fs::write(world.home.join("no-acct"), "").unwrap();
    let another = |world: &World| {
        world.set(
            "state.json",
            r#"{"state": "gone", "cloud_account": "second-2"}"#,
        )
    };
    for unasked in [&missing as &dyn Fn(&World), &another] {
        world.b1();
        unasked(&world);
        let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
        assert!(refused.contains("lnk box delete b1"), "{refused}");
        assert!(world.keeps_b1(), "{refused}");
        for no in ["", "n"] {
            let (done, said) = world.typed(&delete, no);
            assert!(!done, "{said}");
            assert!(world.keeps_b1(), "{said}");
        }
        let (done, said) = world.typed(&delete, "y");
        assert!(done, "{said}");
        assert!(said.contains("first-1"), "{said}");
        assert!(said.contains("may still run"), "{said}");
        assert!(said.contains("copy of a secret"), "{said}");
        assert!(!world.keeps_b1(), "{said}");
        assert!(!world.asked("remove"));
        for file in [world.home.join("no-acct"), world.dir.join("state.json")] {
            if file.exists() {
                std::fs::remove_file(file).unwrap();
            }
        }
    }
}

/// A box kept with no account of its cloud's: whichever account is
/// connected now may never have had it, so its "gone" forgets nothing.
#[test]
fn a_box_of_no_known_account_is_not_gone_on_anyones_word() {
    let Some(world) = World::new("no-account-kept", true) else {
        return;
    };
    world.b1();
    world.set(
        "state.json",
        r#"{"state": "gone", "cloud_account": "second-2"}"#,
    );
    world.set("dark", "");
    world.lnk_box_fails(&["box", "run", "b1", "--", "--version"]);
    world.lnk_box(&["box", "list", "--refresh"]);
    assert!(
        !world.saved().contains("state = \"gone\""),
        "{}",
        world.saved()
    );
    let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
    assert!(world.keeps_b1(), "{refused}");
    let (done, said) = world.typed(&["box", "delete", "b1"], "y");
    assert!(done, "{said}");
    assert!(!world.keeps_b1());
}

/// A box this computer has no record of, as after an uninstall that kept
/// only your secrets: once a person says it's gone, each module that gave
/// it something lets go of it, by its name. Never by `--yes`, and never by
/// Enter.
#[test]
fn a_box_with_no_record_is_said_to_be_gone() {
    let Some(world) = World::new("no-record", true) else {
        return;
    };
    let delete = ["box", "delete", "lost-1"];
    let refused = said(&world.lnk_box_fails(&["box", "delete", "lost-1", "--yes"]));
    assert!(
        refused.contains("Couldn't find a box named lost-1"),
        "{refused}"
    );
    for no in ["", "n"] {
        let (done, said) = world.typed(&delete, no);
        assert!(!done, "{said}");
        assert_eq!(world.read("removed.log"), "", "{said}");
    }
    let (done, said) = world.typed(&delete, "y");
    assert!(done, "{said}");
    assert!(said.contains("may still run"), "{said}");
    let asked = world.read("removed.log");
    assert!(
        asked.contains(r#"{"name":"lost-1","machine_id":""}"#),
        "{asked}"
    );
    assert!(!world.asked("remove"));
}

/// A box with no record that another has the name of now is said to be
/// gone by its installation ID, and the one that has the name is left.
#[test]
fn a_box_whose_name_another_has_is_said_to_be_gone_by_its_id() {
    let Some(world) = World::new("no-record-id", true) else {
        return;
    };
    world.b1();
    let (done, said) = world.typed(&["box", "delete", "b1@o1dm2c3h4i5d"], "y");
    assert!(done, "{said}");
    let asked = world.read("removed.log");
    assert!(
        asked.contains(r#"{"name":"b1","machine_id":"o1dm2c3h4i5d"}"#),
        "{asked}"
    );
    assert!(world.keeps_b1() && !world.asked("remove"), "{said}");
}

/// A box kept with no installation ID isn't the one an ID left out names,
/// or any ID that isn't one: nothing is looked up, asked or deleted.
#[test]
fn a_name_with_no_id_after_its_at_deletes_no_box() {
    let Some(world) = World::new("empty-id", true) else {
        return;
    };
    world.b1();
    let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
    let kept: String = world
        .saved()
        .lines()
        .filter(|line| !line.starts_with("machine_id"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(boxes, kept).unwrap();
    for named in ["other@", "b1@", "@", "b1@nope"] {
        let refused = said(&world.lnk_box_fails(&["box", "delete", named, "--yes"]));
        assert!(!world.asked("remove"), "{named}: {refused}");
        assert!(world.keeps_b1(), "{named}: {refused}");
        assert!(refused.contains("lnk box list"), "{named}: {refused}");
    }
}
