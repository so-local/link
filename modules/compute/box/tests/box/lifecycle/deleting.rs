//! A box deleted: from the cloud account that made it, never forgotten
//! while its machine may still be there.

use super::*;

/// What a command said, on both streams.
pub(super) fn said(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

impl World {
    pub(super) fn set(&self, name: &str, contents: &str) {
        std::fs::write(self.dir.join(name), contents).unwrap();
    }

    /// Box b1, made in `acct`.
    pub(super) fn b1(&self) {
        self.lnk_box(&[
            "box",
            "create",
            "--cloud",
            "acct",
            "--name",
            "b1",
            "--yes",
            "--lnk.login=false",
        ]);
    }

    /// Whether b1 is still kept here.
    pub(super) fn keeps_b1(&self) -> bool {
        self.saved().contains("name = \"b1\"")
    }

    pub(super) fn saved(&self) -> String {
        std::fs::read_to_string(self.home.join(".lnk/safe/boxes/boxes.toml")).unwrap_or_default()
    }

    /// A record `lnk box create` kept for b1 before its cloud said the
    /// machine it made.
    fn cut_off(&self) {
        let boxes = self.home.join(".lnk/safe/boxes/boxes.toml");
        std::fs::create_dir_all(boxes.parent().unwrap()).unwrap();
        std::fs::write(
            &boxes,
            "schema = 1\n[[box]]\nname = \"b1\"\naccount = \"acct\"\nkind = \"fake\"\nplace = \"moon-1\"\n\
             id = \"\"\nmachine_id = \"k3v9q2x7m1ab\"\nsize = \"tiny\"\nstate = \"starting\"\ncreated = 1\n",
        )
        .unwrap();
    }

    pub(super) fn asked(&self, command: &str) -> bool {
        self.read("adapter.log")
            .lines()
            .any(|l| l.split(' ').next() == Some(command))
    }
}

pub(super) const MADE: &str = r#"{"boxes": [{"id": "m-9", "name": "b1", "machine_id": "k3v9q2x7m1ab",
    "place": "moon-1", "state": "running", "size": "tiny"}]}"#;

/// An account connected again as another of its cloud's accounts doesn't
/// have the boxes the first one made: its "gone" is no answer about them.
/// The box is kept, by every command that asks, and the refusal says
/// which account to connect to delete it.
#[test]
fn a_box_is_gone_only_when_the_account_that_made_it_says_so() {
    let Some(world) = World::new("other-account", true) else {
        return;
    };
    world.set(
        "defaults.json",
        r#"{"place": "moon-1", "size": "tiny", "cloud_account": "first-1"}"#,
    );
    world.b1();
    world.set(
        "state.json",
        r#"{"state": "gone", "cloud_account": "second-2"}"#,
    );
    world.set("dark", "");

    let run = said(&world.lnk_box_fails(&["box", "run", "b1", "--", "--version"]));
    assert!(!run.contains("no longer has it"), "{run}");
    world.lnk_box(&["box", "list", "--refresh"]);
    assert!(
        !world.saved().contains("state = \"gone\""),
        "{}",
        world.saved()
    );

    let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
    assert!(world.keeps_b1(), "{refused}");
    for part in ["first-1", "second-2", "lnk cloud connect fake --name acct"] {
        assert!(refused.contains(part), "{part} in {refused}");
    }
    let by_id = [
        "box", "delete", "--id", "m-1", "--cloud", "acct", "--zone", "moon-1", "--yes",
    ];
    let refused = said(&world.lnk_box_fails(&by_id));
    assert!(world.keeps_b1(), "{refused}");
    assert!(!world.asked("remove"), "{}", world.read("adapter.log"));

    // The first account, connected again, has it.
    world.set(
        "state.json",
        r#"{"state": "running", "cloud_account": "first-1"}"#,
    );
    world.lnk_box(&["box", "delete", "b1", "--yes"]);
    assert!(world.asked("remove"));
    assert!(!world.keeps_b1());
}

/// A box create cut off after its cloud made the machine keeps a record
/// with no ID of it: deleting it finds the machine by the box's own ID and
/// deletes that too, never only the record.
#[test]
fn a_box_cut_off_while_made_is_deleted_from_its_cloud() {
    let Some(world) = World::new("cut-off-deleted", true) else {
        return;
    };
    world.cut_off();
    // Its cloud can't be asked: nothing says there's no machine.
    world.set("list-fails", "");
    let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
    assert!(world.keeps_b1(), "{refused}");
    std::fs::remove_file(world.dir.join("list-fails")).unwrap();

    world.set("cloud.json", MADE);
    world.lnk_box(&["box", "delete", "b1", "--yes"]);
    let adapter = world.read("adapter.log");
    let removed = adapter
        .lines()
        .find_map(|l| l.strip_prefix("remove "))
        .unwrap_or_else(|| panic!("nothing removed: {adapter}"));
    let removed: serde_json::Value = serde_json::from_str(removed).unwrap();
    assert_eq!(removed["id"], "m-9");
    assert!(!world.keeps_b1());

    // One its cloud never made is only forgotten.
    world.cut_off();
    std::fs::remove_file(world.dir.join("cloud.json")).unwrap();
    let forgot = said(&world.lnk_box(&["box", "delete", "b1", "--yes"]));
    assert!(forgot.contains("never made"), "{forgot}");
    assert!(!world.keeps_b1());
}

/// A launch that failed on the way back (its answer lost) may have made
/// the machine: its record stays while its cloud can't say, and is
/// forgotten only once it says there's none.
#[test]
fn a_failed_launch_keeps_the_box_its_cloud_may_have_made() {
    let Some(world) = World::new("launch-lost", true) else {
        return;
    };
    let create = [
        "box",
        "create",
        "--cloud",
        "acct",
        "--name",
        "b1",
        "--yes",
        "--lnk.login=false",
    ];
    world.set("launch-fails", "1");
    world.lnk_box_fails(&create);
    assert!(!world.keeps_b1(), "nothing was made");

    world.set("list-fails", "");
    let kept = said(&world.lnk_box_fails(&create));
    assert!(world.keeps_b1(), "{kept}");
    assert!(kept.contains("lnk box delete b1"), "{kept}");
}

/// A module that couldn't say what lives on the box may be the one that
/// keeps an agent there: the box isn't deleted, and what couldn't be read
/// is said, with a way to delete it all the same.
#[test]
fn a_box_is_kept_while_what_lives_on_it_cant_be_read() {
    let Some(world) = World::new("held-unread", true) else {
        return;
    };
    world.b1();
    world.set("holder-fails", "");
    let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
    assert!(refused.contains("holder"), "{refused}");
    assert!(refused.contains("its notes are unreadable"), "{refused}");
    assert!(!world.asked("remove"), "{refused}");
    assert!(world.keeps_b1());
    // The way it names works while the module still can't say.
    let anyway = "lnk box delete --id m-1 --cloud acct --zone moon-1";
    assert!(refused.contains(anyway), "{refused}");
    let mut args: Vec<_> = anyway.split(' ').skip(1).collect();
    args.push("--yes");
    world.lnk_box(&args);
    assert!(world.asked("remove"));
    assert!(!world.keeps_b1());

    // Nothing is left to keep of one its cloud deleted: it's forgotten,
    // saying what couldn't be read.
    world.b1();
    world.set("state.json", r#"{"state": "gone"}"#);
    let gone = said(&world.lnk_box(&["box", "delete", "b1", "--yes"]));
    assert!(gone.contains("its notes are unreadable"), "{gone}");
    assert!(!world.keeps_b1());
}

/// A box kept as gone may have come back: its cloud is asked, never the
/// record.
#[test]
fn a_box_kept_as_gone_is_asked_after_before_it_is_forgotten() {
    let Some(world) = World::new("kept-gone", true) else {
        return;
    };
    world.b1();
    let boxes = world.home.join(".lnk/safe/boxes/boxes.toml");
    let kept = world
        .saved()
        .replace("state = \"running\"", "state = \"gone\"");
    assert!(kept.contains("state = \"gone\""), "{kept}");
    std::fs::write(boxes, kept).unwrap();
    // A yes to forgetting it is none to losing its disk.
    let delete = ["box", "delete", "b1", "--yes"];
    let back = said(&world.lnk_box_fails(&delete));
    assert!(back.contains("has it again"), "{back}");
    assert!(!world.asked("remove"));
    let deleted = said(&world.lnk_box(&delete));
    assert!(deleted.contains("with its disk"), "{deleted}");
    assert!(world.asked("remove"));
}

/// A box cut off while it was made, kept with no account of its cloud's:
/// another account's list never had it, so an empty one doesn't say it
/// was never made.
#[test]
fn an_empty_list_from_an_unknown_account_forgets_nothing() {
    let Some(world) = World::new("cut-off-unknown", true) else {
        return;
    };
    world.cut_off();
    world.set(
        "cloud.json",
        r#"{"boxes": [], "cloud_account": "second-2"}"#,
    );
    let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
    assert!(world.keeps_b1(), "{refused}");
    assert!(!refused.contains("never made"), "{refused}");
    assert!(refused.contains("lnk cloud connect"), "{refused}");
}

/// A cloud that couldn't answer for every place hasn't said that a box
/// it doesn't list was never made.
#[test]
fn a_list_that_missed_a_place_forgets_nothing() {
    let Some(world) = World::new("cut-off-partial", true) else {
        return;
    };
    world.cut_off();
    world.set("cloud.json", r#"{"boxes": [], "partial": true}"#);
    let refused = said(&world.lnk_box_fails(&["box", "delete", "b1", "--yes"]));
    assert!(world.keeps_b1(), "{refused}");
    assert!(refused.contains("every place"), "{refused}");
    // An account that never answers can be disconnected, and the box
    // forgotten then.
    assert!(refused.contains("lnk cloud disconnect acct"), "{refused}");
}
