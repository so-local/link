//! Taking in a harness's own record while its conversation goes on: what
//! was kept meanwhile stays, and so does how its last turn ended.

use super::chats::seeded;
use super::continuity::{archive, asking, history};
use super::*;
use crate::continuity::{Archive, Cut};
use link_harness_contract::asp::forms::{By, Message, Session};

const THREAD: &str = "chat:mainmainmain";

/// The conversation that says `texts`, each side in turn, a missing answer
/// being empty.
fn said(texts: &[&str]) -> Session {
    let by = [By::User, By::Agent].into_iter().cycle();
    let said: Vec<_> = (by.zip(texts))
        .filter(|(_, text)| !text.is_empty())
        .map(|(by, text)| Message {
            by,
            text: (*text).into(),
        })
        .collect();
    Session::of_messages(THREAD.into(), None, &said)
}

fn kept(archive: &Archive) -> Session {
    archive.session(THREAD).unwrap().unwrap()
}

fn texts(archive: &Archive) -> Vec<String> {
    let said = kept(archive).messages().into_iter();
    said.map(|message| message.text).collect()
}

/// What a harness says after its turn, as its own record is taken in, is
/// kept with it.
#[test]
fn what_is_said_as_a_record_is_taken_in_is_kept() {
    let seed = seeded("first");
    for round in 0..20 {
        let dir = temp("hub-backfill-late");
        let archive = archive(&dir);
        let mut before = vec!["first", "one", "second", ""];
        let mut native = vec![&*seed, "one", "second", "two"];
        for _ in 0..60 {
            before.extend(["third", "three"]);
            native.extend(["third", "three"]);
        }
        archive.backfill(said(&before), "native-1").unwrap();
        let late = |n: usize| -> SessionUpdate {
            let id = format!("late-{n}");
            let call = serde_json::json!({"sessionUpdate": "tool_call_update", "toolCallId": id});
            serde_json::from_value(call).unwrap()
        };
        std::thread::scope(|scope| {
            scope.spawn(|| (0..20).for_each(|n| archive.gather(THREAD, late(n)).unwrap()));
            archive.backfill(said(&native), "native-1").unwrap();
        });
        let updates = kept(&archive).updates;
        for n in 0..20 {
            let times = updates.iter().filter(|update| **update == late(n)).count();
            assert_eq!(times, 1, "late-{n} in round {round}");
        }
        assert_eq!(archive.threads().len(), 1);
        assert_eq!(texts(&archive)[..4], ["first", "one", "second", "two"]);
    }
}

/// An answer that goes in at its place leaves the last turn as cut off as it
/// was, for the next hub too.
#[test]
fn a_cut_off_turn_stays_so_as_an_older_answer_comes_in() {
    let dir = temp("hub-backfill-cut");
    {
        let archive = archive(&dir);
        let before = said(&["first", "one", "second", ""]);
        archive.backfill(before, "native-1").unwrap();
        archive
            .admit(THREAD, &asking("third", None), false)
            .unwrap();
        let call = serde_json::json!({"sessionUpdate": "tool_call", "toolCallId": "t1",
            "title": "Pay the invoice", "status": "in_progress"});
        let call = serde_json::from_value(call).unwrap();
        archive.gather(THREAD, call).unwrap();
    }
    let cut = |archive: &Archive| {
        kept(archive);
        match archive.cut_off(THREAD) {
            Some(Cut::During(calls)) => calls,
            cut => panic!("{cut:?}"),
        }
    };
    {
        let archive = archive(&dir);
        assert_eq!(cut(&archive), ["Pay the invoice"]);
        let native = said(&[&seeded("first"), "one", "second", "two", "third"]);
        archive.backfill(native, "native-1").unwrap();
        assert_eq!(cut(&archive), ["Pay the invoice"]);
    }
    let archive = archive(&dir);
    assert_eq!(cut(&archive), ["Pay the invoice"]);
    assert_eq!(texts(&archive), ["first", "one", "second", "two", "third"]);
}

/// A command stays one, and the last message stays the last, wherever an
/// answer goes in before it.
#[test]
fn a_command_after_a_missing_answer_stays_one() {
    let dir = temp("hub-backfill-command");
    let archive = archive(&dir);
    let before = said(&["first", "one", "second", ""]);
    archive.backfill(before, "native-1").unwrap();
    archive
        .admit(THREAD, &asking("third", None), false)
        .unwrap();
    archive.finish(THREAD).unwrap();
    let native = said(&[&seeded("first"), "one", "second", "two", "third"]);
    archive.backfill(native, "native-1").unwrap();
    archive.commanded(THREAD, true, false).unwrap();
    let marked: Vec<_> = (kept(&archive).updates.iter())
        .filter_map(|update| match update {
            SessionUpdate::UserMessageChunk(chunk) => {
                Some(link_harness_contract::asp::forms::is_command(chunk))
            }
            _ => None,
        })
        .collect();
    assert_eq!(marked, [false, false, true]);
}

/// However long a conversation is, only what it lacks is written.
#[test]
fn an_answer_missing_in_a_conversation_longer_than_a_line_comes_in() {
    let dir = temp("hub-backfill-long");
    let archive = archive(&dir);
    let mut long = said(&["first", "one", "second"]);
    archive.backfill(long.clone(), "native-1").unwrap();
    for n in 0..2 {
        let output = serde_json::json!({"sessionUpdate": "tool_call_update",
            "toolCallId": format!("t{n}"), "rawOutput": "x".repeat(crate::continuity::tests::LINE / 2 + 1024)});
        let at = long.updates.len() - 1;
        assert!(at > 0);
        long.updates.push(serde_json::from_value(output).unwrap());
        archive.backfill(long.clone(), "native-1").unwrap();
    }
    archive
        .admit(THREAD, &asking("third", None), false)
        .unwrap();
    archive.finish(THREAD).unwrap();
    let native = said(&[&seeded("first"), "one", "second", "two", "third", "three"]);
    archive.backfill(native, "native-1").unwrap();
    assert_eq!(
        texts(&archive),
        ["first", "one", "second", "two", "third", "three"]
    );
}

#[test]
fn an_invalid_import_group_preserves_every_retained_thread() {
    let dir = temp("hub-atomic-portable-import");
    let context = link_harness_contract::harness::continuation::Context {
        adapter: "example".into(),
        agent: None,
        max_bytes: 32768,
        rest_after_ms: None,
        memory: Vec::new(),
    };
    let archive = crate::continuity::Archive::at(&dir, context).unwrap();
    let initial = history("chat:mainmainmain");
    archive.import_all(std::slice::from_ref(&initial)).unwrap();
    let mut changed = initial.clone();
    changed.updates.extend(history("unused").updates);
    let invalid = history("");
    assert!(archive.import_all(&[changed, invalid]).is_err());
    let mut one = history("telegram:one");
    let original = link_harness_contract::harness::transcript::original(
        "example",
        "native-one",
        "r1",
        serde_json::json!({"value":"original"}),
    );
    one.updates.push(original);
    let mut two = history("telegram:two");
    two.updates
        .push(link_harness_contract::harness::transcript::original(
            "example",
            "native-one",
            "r1",
            serde_json::json!({"value":"changed"}),
        ));
    // One whose native record is another's, changed since, stays out alone.
    let left = archive.import_all(&[one.clone(), two]).unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].reason.starts_with("telegram:two"), "{left:?}");
    assert_eq!(archive.export().unwrap().0, [initial, one]);
}
