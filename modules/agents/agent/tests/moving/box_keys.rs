//! A box's key to an agent's buckets that an earlier move home couldn't
//! revoke: the delete or uninstall that takes the agent revokes it, and
//! says one it can't rather than leave it reading your buckets unseen.

use super::teams_on_boxes::agent_here;
use super::*;

/// The count of `storage revoke` calls the fake has recorded.
fn revokes(world: &World) -> usize {
    std::fs::read_to_string(world.root.join("buckets"))
        .unwrap_or_default()
        .matches("storage revoke")
        .count()
}

/// The boxes whose key the journal says is owed, in its order.
fn owed(world: &World) -> Vec<String> {
    let journal = match std::fs::read_to_string(world.journal()) {
        Ok(journal) => journal,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => panic!("reading the journal: {err}"),
    };
    let Some((_, listed)) = journal.split_once("unrevoked = [") else {
        return Vec::new();
    };
    let listed = listed.split_once(']').expect("a whole list").0;
    let names = listed.split('"').skip(1).step_by(2);
    names.map(str::to_string).collect()
}

/// A come-home that couldn't revoke the box's key to the agent's buckets
/// leaves it to try again. Deleting the agent then revokes it, while the
/// move that remembers it is still here: else the box would keep a working
/// key to the buckets the delete leaves in the cloud, with nothing left to
/// try again.
#[test]
fn a_delete_revokes_a_box_key_an_earlier_move_home_could_not() {
    let world = World::new("delete-revokes-key");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    // The box's key can't be revoked as the agent comes home.
    write(&world.root.join("no-revoke"), "");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert_eq!(revokes(&world), 1, "tried once as it came home");
    assert!(
        std::fs::read_to_string(world.journal())
            .unwrap()
            .contains("unrevoked"),
        "the move remembers the key still to revoke"
    );
    // Deleting it revokes the key the box still holds.
    std::fs::remove_file(world.root.join("no-revoke")).unwrap();
    ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert_eq!(
        revokes(&world),
        2,
        "the delete revoked it before forgetting the move"
    );
    assert!(
        !world.journal().exists(),
        "the move is forgotten once nothing is owed"
    );
}

/// A delete that still can't revoke the box's key refuses with the agent
/// whole, before anything of it goes: a cloud that always denies the
/// revoke leaves it refusing alike each time, never a half-deleted agent
/// that can't be finished because the key can never be taken back.
#[test]
fn a_delete_that_cannot_revoke_a_box_key_refuses_with_the_agent_whole() {
    let world = World::new("delete-cannot-revoke");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    // The cloud denies the revoke from the come-home on, and keeps doing so.
    write(&world.root.join("no-revoke"), "");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert_eq!(revokes(&world), 1, "tried once as it came home");
    // Three deletes in a row fail alike, each making the same revoke call,
    // and the agent stays whole: its settings here and `lnk agent list`
    // still show it, not an emptied husk.
    for attempt in 1..=3 {
        let deleted = world.lnk_agent(&["delete", "main", "--yes"]);
        let said = text(&deleted);
        assert!(!deleted.status.success(), "attempt {attempt}: {said}");
        assert!(said.contains("revoke"), "attempt {attempt}: {said}");
        assert!(
            said.contains("--leave-cloud-key"),
            "names the way to delete anyway, attempt {attempt}: {said}"
        );
        assert_eq!(
            revokes(&world),
            1 + attempt,
            "the delete made the same storage revoke call, attempt {attempt}"
        );
        assert!(
            agent_here(&world.here, "main"),
            "the agent stays whole, attempt {attempt}: {said}"
        );
        let listed = text(&world.lnk_agent(&["list"]));
        assert!(
            listed.contains("main"),
            "list shows it, attempt {attempt}: {listed}"
        );
        assert!(
            world.journal().exists(),
            "the move it remembers stays, attempt {attempt}"
        );
    }
}

/// `--leave-cloud-key` deletes the agent anyway when its box key can't be
/// revoked, saying the key stays, for which buckets, and how to revoke it.
#[test]
fn a_delete_with_leave_cloud_key_goes_on_and_says_the_key_stays() {
    let world = World::new("delete-leave-key");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    write(&world.root.join("no-revoke"), "");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    let deleted = world.lnk_agent(&["delete", "main", "--yes", "--leave-cloud-key"]);
    let said = text(&deleted);
    ok(&deleted);
    assert!(said.contains("key"), "says the key stays: {said}");
    assert!(
        said.contains("buckets"),
        "names the buckets it reads: {said}"
    );
    assert!(
        said.contains("lnk storage revoke"),
        "names how to revoke it: {said}"
    );
    assert!(
        !agent_here(&world.here, "main"),
        "the agent is gone: {said}"
    );
}

/// An agent with no buckets comes home: the storage module, which knows of
/// no key of its, says so, and nothing of a key is owed or said. It
/// deletes with no revoke to try again.
#[test]
fn an_agent_with_no_buckets_owes_no_key_coming_home() {
    let world = World::new("home-no-buckets");
    an_agent_with_files(&world);
    // It has no buckets: storage exports none and makes no key.
    write(&world.root.join("no-buckets"), "");
    write(&world.root.join("no-keys"), "");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    let home = world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]);
    let said = text(&home);
    ok(&home);
    assert!(
        !said.contains("may still work"),
        "nothing of a key is said to stay: {said}"
    );
    assert_eq!(owed(&world), [""; 0], "nothing is owed");
    let asked = revokes(&world);
    // And it deletes cleanly, with a cloud that can't be reached now.
    write(&world.root.join("no-revoke"), "");
    let deleted = world.lnk_agent(&["delete", "main", "--yes"]);
    ok(&deleted);
    assert_eq!(
        revokes(&world),
        asked,
        "the delete owed no key either: {}",
        text(&deleted)
    );
    assert!(!agent_here(&world.here, "main"), "the agent is gone");
}

/// A cloud disconnected while the agent was on a box, its key left there:
/// no bucket is recorded here any more, and the come-home asks the storage
/// module all the same, and says and owes the key it can't revoke.
#[test]
fn a_key_whose_bucket_is_recorded_no_more_is_owed_coming_home() {
    let world = World::new("home-record-gone");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    write(&world.root.join("no-buckets"), "");
    write(&world.root.join("no-revoke"), "");
    let home = world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]);
    let said = text(&home).split_whitespace().collect::<Vec<_>>().join(" ");
    ok(&home);
    assert!(said.contains("may still work"), "{said}");
    assert_eq!(owed(&world), ["b1"]);
}

/// A key owed for one box stays owed through a move to another and home,
/// whatever becomes of that one's: only a revoke for the first ends its
/// note. No revoke runs while the agent is on a box, whose own key it
/// would take.
#[test]
fn a_key_owed_for_one_box_is_owed_through_another_and_home() {
    let world = World::new("two-boxes-owed");
    an_agent_with_files(&world);
    write(&world.journal(), "schema = 1\nunrevoked = [\"b0\"]\n");
    let refusing = world.root.join("no-revoke");
    write(&refusing, "");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    assert_eq!(revokes(&world), 1, "b0's, before b1's key is made");
    assert_eq!(
        owed(&world),
        ["b0"],
        "a new key took its place in some clouds, maybe not in all"
    );
    let home = world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]);
    ok(&home);
    assert_eq!(revokes(&world), 2, "b1's alone: {}", text(&home));
    assert_eq!(owed(&world), ["b0", "b1"], "{}", text(&home));

    // b1's goes as it comes home again; b0's waits for its own.
    write(&world.journal(), "schema = 1\nunrevoked = [\"b0\"]\n");
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    std::fs::remove_file(&refusing).unwrap();
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert_eq!(owed(&world), ["b0"]);
    ok(&world.lnk_agent(&["delete", "main", "--yes"]));
    assert_eq!(owed(&world), [""; 0]);
}

/// A `lnk storage export` that fails isn't read as "no bucket, don't revoke".
/// An agent on a box with an owed key whose bucket record can't be read: the
/// delete revokes the key through the cloud all the same — the revoke asks each
/// cloud by the bucket's label, not the record it couldn't read — and goes on,
/// rather than keep owing a key the cloud has already taken back.
#[test]
fn a_failed_export_doesnt_stop_revoking_an_owed_key() {
    let world = World::new("delete-export-fails");
    an_agent_with_files(&world);
    // A key is owed for box b1: a move couldn't revoke it and left the note.
    write(&world.journal(), "schema = 1\nunrevoked = [\"b1\"]\n");
    // Its bucket record can't be read as the delete tries to revoke, but a
    // connected cloud still holds the bucket.
    write(&world.root.join("export-fails"), "");
    let deleted = world.lnk_agent(&["delete", "main", "--yes"]);
    let said = text(&deleted);
    ok(&deleted);
    assert_eq!(
        revokes(&world),
        1,
        "the revoke was tried, not skipped over the failed read: {said}"
    );
    assert!(
        !std::fs::read_to_string(world.journal())
            .unwrap_or_default()
            .contains("unrevoked"),
        "the owed note is cleared once the key is revoked: {said}"
    );
    assert!(
        !agent_here(&world.here, "main"),
        "the agent is gone: {said}"
    );
}

/// A storage record a cloud disconnect dropped isn't read as "no bucket, no
/// key". An agent on a box with an owed key whose bucket record is gone, but
/// whose bucket a connected cloud still holds: the delete revokes the key
/// through that cloud — `lnk storage revoke` asks by the bucket's label, not
/// the dropped record — clears the owed note and goes on, rather than take the
/// missing record for no key and keep owing one for good.
#[test]
fn a_vanished_record_still_revokes_an_owed_key_through_the_cloud() {
    let world = World::new("delete-record-gone");
    an_agent_with_files(&world);
    // A key is owed for box b1: a move couldn't revoke it and left the note.
    write(&world.journal(), "schema = 1\nunrevoked = [\"b1\"]\n");
    // The record of its bucket is gone (a cloud was disconnected): the export
    // reads, and holds no bucket. A connected cloud still holds the bucket.
    write(&world.root.join("no-buckets"), "");
    let deleted = world.lnk_agent(&["delete", "main", "--yes"]);
    let said = text(&deleted);
    ok(&deleted);
    assert_eq!(
        revokes(&world),
        1,
        "the revoke was tried, not skipped over the missing record: {said}"
    );
    assert!(
        !std::fs::read_to_string(world.journal())
            .unwrap_or_default()
            .contains("unrevoked"),
        "the owed note is cleared once the key is revoked: {said}"
    );
    assert!(
        !agent_here(&world.here, "main"),
        "the agent is gone: {said}"
    );
}

/// A key owed for buckets that are gone, and their record with them: once
/// the storage module says no key is left, the delete goes on, though no
/// cloud holds a bucket of the agent's any more.
#[test]
fn an_owed_key_of_buckets_gone_everywhere_doesnt_hold_the_delete() {
    let world = World::new("delete-buckets-gone");
    an_agent_with_files(&world);
    write(&world.journal(), "schema = 1\nunrevoked = [\"b1\"]\n");
    write(&world.root.join("no-buckets"), "");
    let deleted = world.lnk_agent(&["delete", "main", "--yes"]);
    let said = text(&deleted);
    ok(&deleted);
    assert_eq!(revokes(&world), 1, "{said}");
    assert_eq!(owed(&world), [""; 0]);
    assert!(!agent_here(&world.here, "main"), "{said}");
}

/// `lnk-agent uninstall` revokes each agent's leftover box key as it goes,
/// and names any it can't revoke rather than leaving it in your clouds
/// without a word.
#[test]
fn uninstall_revokes_a_leftover_box_key_or_says_it_stays() {
    let world = World::new("uninstall-key");
    an_agent_with_files(&world);
    ok(&world.lnk_agent(&["move", "--on", "b1", "--no-start"]));
    write(&world.root.join("no-revoke"), "");
    ok(&world.lnk_agent(&["move", "--here", "--agent", "main", "--no-start"]));
    assert_eq!(revokes(&world), 1, "tried once as it came home");
    // The cloud still denies: uninstall tries the revoke and, unable, says
    // which key stays, while taking the agent all the same.
    let done = world.lnk_agent(&["uninstall", "--delete", "agents"]);
    let said = text(&done);
    ok(&done);
    assert_eq!(
        revokes(&world),
        2,
        "uninstall made the same revoke call: {said}"
    );
    assert!(said.contains("stays"), "names the key that stays: {said}");
    assert!(
        said.contains("Remove it where"),
        "says where to remove it: {said}"
    );
    assert!(
        !said.contains("lnk storage revoke"),
        "an uninstall takes lnk, so it doesn't send them to lnk: {said}"
    );
    // The key that stays goes to stdout, where `lnk uninstall` reads what a
    // module leaves to show under What Stays — not to stderr, which carries
    // progress and which `lnk uninstall` doesn't read as a leftover.
    assert!(
        String::from_utf8_lossy(&done.stdout).contains("stays"),
        "the key that stays is on stdout, not only stderr: {said}"
    );
    assert!(
        !agent_here(&world.here, "main"),
        "the agent is gone: {said}"
    );
}
