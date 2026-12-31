//! `lnk box stop --id` and `delete --id`: a machine named by its cloud's
//! own ID, asked for where it was said to be before anything is done.

use super::deleting::said;
use super::*;

const TAGGED: &str = r#"{"boxes": [{"id": "m-7", "name": "theirs", "place": "moon-1",
    "state": "running", "owner": "github-9"}]}"#;

fn by_id<'a>(verb: &'a str, id: &'a str, place: &'a str) -> Vec<&'a str> {
    let mut args = vec!["box", verb, "--id", id, "--cloud", "acct", "--zone", place];
    if verb == "delete" {
        args.push("--yes");
    }
    args
}

/// The place typed isn't where the box is: neither command says it did
/// what it didn't, and the box is kept.
#[test]
fn a_box_named_by_its_id_is_refused_in_another_place() {
    let Some(world) = World::new("id-elsewhere", true) else {
        return;
    };
    world.b1();
    for (verb, command) in [("delete", "remove"), ("stop", "stop")] {
        let refused = said(&world.lnk_box_fails(&by_id(verb, "m-1", "moon-2")));
        assert!(refused.contains("moon-1"), "{refused}");
        assert!(refused.contains(&format!("lnk box {verb} b1")), "{refused}");
        assert!(!world.asked(command), "{}", world.read("adapter.log"));
        assert!(world.keeps_b1());
        assert!(world.saved().contains("state = \"running\""));
    }
}

/// A machine this computer doesn't know is asked for there first: none
/// there is said, never "Deleted", and the command can be run again. What
/// would make it again there ends, once that's agreed to.
#[test]
fn a_machine_that_is_not_there_is_never_said_to_be_deleted() {
    let Some(world) = World::new("id-missing", true) else {
        return;
    };
    world.set("cloud.json", TAGGED);
    let args = by_id("delete", "m-7", "moon-2");
    let unasked = said(&world.lnk_box_fails(&args[..args.len() - 1]));
    assert!(unasked.contains("--yes"), "{unasked}");
    assert!(!world.asked("remove"));
    let none = said(&world.lnk_box(&args));
    assert!(none.contains("no machine m-7"), "{none}");
    assert!(!none.contains("Deleted"), "{none}");
    assert!(world.asked("remove"), "{}", world.read("adapter.log"));
    world.set("adapter.log", "");
    let none = said(&world.lnk_box_fails(&by_id("stop", "m-7", "moon-2")));
    assert!(none.contains("no machine m-7"), "{none}");
    assert!(!world.asked("stop"));

    // Another installation's box, where it is.
    world.lnk_box(&by_id("stop", "m-7", "moon-1"));
    assert!(world.asked("stop"));
    let deleted = said(&world.lnk_box(&by_id("delete", "m-7", "moon-1")));
    assert!(deleted.contains("Deleted"), "{deleted}");
    assert!(world.asked("remove"));
}

/// A machine with no tag of Link's is someone's own: neither stopped nor
/// deleted.
#[test]
fn a_machine_link_never_made_is_left_alone() {
    let Some(world) = World::new("id-untagged", true) else {
        return;
    };
    for verb in ["stop", "delete"] {
        let refused = said(&world.lnk_box_fails(&by_id(verb, "m-5", "moon-1")));
        assert!(refused.contains("Link didn't make"), "{refused}");
    }
    assert!(!world.asked("stop") && !world.asked("remove"));
}

/// A state that isn't one of the contract's says nothing of a machine:
/// it's never taken for one that ended, whose record goes.
#[test]
fn a_clouds_own_word_never_ends_a_box() {
    let Some(world) = World::new("id-own-word", true) else {
        return;
    };
    world.b1();
    world.set("state.json", r#"{"state": "terminated"}"#);
    let refused = said(&world.lnk_box_fails(&by_id("delete", "m-1", "moon-1")));
    assert!(world.keeps_b1(), "{refused}");
    assert!(refused.contains("terminated"), "{refused}");
    // Stopped, as the contract says it, it's deleted from its cloud.
    world.set("state.json", r#"{"state": "stopped"}"#);
    let deleted = said(&world.lnk_box(&by_id("delete", "m-1", "moon-1")));
    assert!(deleted.contains("Deleted"), "{deleted}");
    assert!(world.asked("remove"));
}

/// A machine its cloud ended is still deleted there: what would make it
/// again (a spot machine's request) goes with it.
#[test]
fn a_machine_that_ended_is_deleted_all_the_same() {
    let Some(world) = World::new("id-ended", true) else {
        return;
    };
    world.b1();
    world.set("state.json", r#"{"state": "gone"}"#);
    let forgot = said(&world.lnk_box(&by_id("delete", "m-1", "moon-1")));
    assert!(forgot.contains("Forgot"), "{forgot}");
    assert!(world.asked("remove"), "{}", world.read("adapter.log"));
    assert!(!world.keeps_b1());
}

/// A list by tag that isn't whole says so and fails, so a program never
/// takes a box missing from it for one that's gone; what came is shown.
#[test]
fn a_list_by_tag_with_a_place_missing_shows_what_came_and_fails() {
    let Some(world) = World::new("tag-partial", true) else {
        return;
    };
    let args = ["box", "list", "--tag", "team=a"];
    world.set("cloud.json", &format!("{{{THEIRS}}}"));
    assert!(said(&world.lnk_box(&args)).contains("m-7"));
    world.set("cloud.json", &format!("{{{THEIRS}, \"partial\": true}}"));
    let short = said(&world.lnk_box_fails(&args));
    assert!(short.contains("m-7") && short.contains("acct"), "{short}");
    let json = world.lnk_box_fails(&[&args[..], &["--json"]].concat());
    assert_eq!(first(&json), "m-7");
    let why = String::from_utf8_lossy(&json.stderr);
    assert!(why.contains("acct"), "{why}");
    world.set("list-fails", "");
    let none = said(&world.lnk_box_fails(&args));
    assert!(none.contains("acct"), "{none}");
}

const THEIRS: &str = r#""boxes": [{"id": "m-7", "name": "theirs", "place": "moon-1",
    "state": "running", "tags": {"team": "a"}}]"#;

/// The first ID a list printed as JSON.
fn first(output: &std::process::Output) -> String {
    let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    listed[0]["id"].as_str().unwrap().to_string()
}

/// A place the login's policy denies is named and left out, and the list is
/// whole without it: an account with one still gets an answer it can use.
#[test]
fn a_denied_place_is_named_and_leaves_the_list_whole() {
    let Some(world) = World::new("tag-denied", true) else {
        return;
    };
    world.set(
        "cloud.json",
        &format!("{{{THEIRS}, \"denied\": [\"moon-9\"]}}"),
    );
    let json = world.lnk_box(&["box", "list", "--tag", "team=a", "--json"]);
    assert_eq!(first(&json), "m-7");
    let why = String::from_utf8_lossy(&json.stderr);
    assert!(why.contains("moon-9"), "{why}");
}

/// Accounts that can't be read are no answer: a list by tag fails and
/// prints none, and a plain list says what it didn't ask.
#[test]
fn accounts_that_cant_be_read_are_never_no_boxes() {
    let Some(world) = World::new("tag-accounts", true) else {
        return;
    };
    world.b1();
    std::fs::write(world.home.join("no-accounts"), "").unwrap();
    let json = world.lnk_box_fails(&["box", "list", "--tag", "team=a", "--json"]);
    let why = String::from_utf8_lossy(&json.stderr);
    assert!(why.contains("accounts.toml is unreadable"), "{why}");
    assert!(json.stdout.is_empty(), "{}", said(&json));
    let kept = said(&world.lnk_box(&["box", "list"]));
    assert!(
        kept.contains("b1") && kept.contains("accounts.toml is unreadable"),
        "{kept}"
    );
}

/// Deleted by its cloud's ID whatever lives there, a box is said to take
/// each agent on it along, as one deleted by name would refuse to.
#[test]
fn a_box_deleted_by_its_id_names_what_is_lost() {
    let Some(world) = World::new("id-lost", true) else {
        return;
    };
    world.b1();
    world.set("holder-lives", "");
    let deleted = said(&world.lnk_box(&by_id("delete", "m-1", "moon-1")));
    assert!(
        deleted.contains("lnk agent move here --agent main"),
        "{deleted}"
    );
    assert!(world.asked("remove"));
    assert!(!world.keeps_b1());
}

/// A deletion is noted before its cloud is asked and stays noted while no
/// one knows how it went, by its name or by its ID: until it's finished,
/// the box starts, or its cloud refuses it and says it still runs.
#[test]
fn a_deletion_cut_off_stays_noted_until_its_known_to_be_over() {
    let Some(world) = World::new("deletion-noted", true) else {
        return;
    };
    let noted = || {
        std::fs::read_to_string(world.home.join(".lnk/safe/boxes/holds/b1.lock"))
            .unwrap_or_default()
    };
    let by_name = vec!["box", "delete", "b1", "--yes"];
    for delete in [by_name, by_id("delete", "m-1", "moon-1")] {
        world.set("remove-ends", "");
        world.b1();
        for cut in ["killed", "lost"] {
            world.set("remove-ends", cut);
            world.lnk_box_fails(&delete);
            assert!(world.keeps_b1());
            assert_eq!(noted(), "m-1", "{cut}");
        }
        world.lnk_box(&["box", "start", "b1"]);
        assert_eq!(noted(), "");
        // Refused after part of it was done, and before any was.
        world.set("remove-ends", "refused");
        world.set("state-after-remove", "stopping");
        world.lnk_box_fails(&delete);
        assert_eq!(noted(), "m-1");
        std::fs::remove_file(world.dir.join("state-after-remove")).unwrap();
        world.set("state.json", r#"{"state": "running"}"#);
        world.lnk_box_fails(&delete);
        assert_eq!(noted(), "");
        world.set("remove-ends", "killed");
        world.lnk_box_fails(&delete);
        assert_eq!(noted(), "m-1");
        world.set("remove-ends", "");
        world.lnk_box(&delete);
        assert!(!world.keeps_b1());
        assert_eq!(noted(), "");
    }
}
