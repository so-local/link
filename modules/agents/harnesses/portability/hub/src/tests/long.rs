//! Conversations longer, together or alone, than one message or one line
//! of a log holds.

use super::continuity::{archive, history, personal};
use super::state::{Kept, REFUSED, Refusing};
use super::*;
use crate::continuity::tests::LINE;
use asp::forms::{By, Message as Text, Session};
use asp::methods::Imported;
use link_connection_contract::acp::{exported, imported};

const MIB: usize = 1 << 20;

/// A conversation of `turns`, each answered with `each` bytes.
fn long(name: &str, turns: usize, each: usize) -> Session {
    let said: Vec<_> = (0..turns)
        .flat_map(|turn| {
            let asked = Text {
                by: By::User,
                text: format!("question {turn}"),
            };
            let answered = Text {
                by: By::Agent,
                text: format!("answer {turn} ").repeat(each / 10),
            };
            [asked, answered]
        })
        .collect();
    Session::of_messages(name.to_string().into(), None, &said)
}

fn state(sessions: Vec<Session>) -> asp::State {
    asp::State {
        sessions: Some(sessions),
        ..asp::State::default()
    }
}

fn bridge(at: &str) -> link_connection_contract::Bridge {
    let bridge = json!({"agent": AGENT, "endpoint": format!("http://{at}"), "key": KEY,
        "settings": {}});
    serde_json::from_value(bridge).unwrap()
}

async fn held(at: &str) -> Vec<Session> {
    let kinds = vec![asp::Kind::Sessions];
    let (_, state) = exported(&bridge(at), kinds, |_| true).await.unwrap();
    state.sessions.unwrap()
}

/// A hub at an address of its own, whose harness takes in conversations
/// itself where `store` keeps them.
async fn hub_at(dir: &std::path::Path, store: Option<Arc<dyn Store>>) -> String {
    let mut hub = Arc::into_inner(personal(dir, &Asked::default(), "example")).unwrap();
    hub.state = store;
    served(Arc::new(hub)).await
}

/// Everything an agent said in years goes from one harness to the next: 20
/// conversations of 1 MiB, and one of 20, more than a message holds.
#[tokio::test(flavor = "multi_thread")]
async fn conversations_of_any_length_go_both_ways() {
    let many = || (0..20).map(|n| long(&format!("telegram:{n:02}"), 2, MIB / 2));
    let one = || [long("telegram:00", 20, MIB)];
    let all = [(false, many().collect()), (true, Vec::from(one()))];
    for (native, chats) in all {
        let dir = temp("hub-long");
        let store: Option<Arc<dyn Store>> = match native {
            true => Some(Arc::new(Kept::default())),
            false => None,
        };
        let at = hub_at(&dir, store).await;
        let mut taken = Imported::default();
        imported(&bridge(&at), &state(chats.clone()), &mut taken, |_| Ok(()))
            .await
            .unwrap();
        assert_eq!(taken.sessions.len(), chats.len(), "native: {native}");
        assert!(held(&at).await == chats, "native: {native}");
        // Nothing holds the harness once all of it is given.
        say(&at, "telegram:00", "and now", Said::default())
            .await
            .1
            .unwrap();
    }
}

/// A connection that ends in the middle leaves whole conversations, each of
/// them answered for, and the next try sends only the rest.
#[tokio::test(flavor = "multi_thread")]
async fn an_import_cut_off_goes_on_with_the_rest() {
    let dir = temp("hub-long-cut");
    let store = Arc::new(Kept::default());
    let at = hub_at(&dir, Some(store.clone())).await;
    let chats: Vec<_> = (0..3)
        .map(|n| long(&format!("telegram:{n}"), 6, MIB))
        .collect();
    let all = state(chats.clone());
    let mut taken = Imported::default();
    let parts: Vec<_> = asp::parts::parts(&all, |_| false).take(2).collect();
    asking(&at, async |cx| {
        for part in parts {
            taken.go_on(cx.send_request(part).block_task().await?);
        }
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(taken.sessions.len(), 2);
    imported(&bridge(&at), &all, &mut taken, |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(taken.sessions.len(), 3);
    assert_eq!(store.0.lock().unwrap().len(), 3, "each once");
    assert!(held(&at).await == chats);
}

/// A caller that leaves in the middle of an export leaves the harness free.
#[tokio::test(flavor = "multi_thread")]
async fn an_export_left_in_its_middle_holds_nothing_up() {
    let dir = temp("hub-long-left");
    let at = hub_at(&dir, None).await;
    let all = state(vec![long("telegram:1", 20, MIB)]);
    imported(&bridge(&at), &all, &mut Imported::default(), |_| Ok(()))
        .await
        .unwrap();
    let first = asking(&at, async |cx| {
        let asked = asp::methods::Export {
            kinds: vec![asp::Kind::Sessions],
            cursor: None,
        };
        cx.send_request(asked).block_task().await
    });
    assert!(first.await.unwrap().next_cursor.is_some());
    say(&at, "telegram:1", "go on", Said::default())
        .await
        .1
        .unwrap();
}

/// One longer than a line of a log is kept over several, each way it comes,
/// and reads as it did. It's no turn that was cut off.
#[test]
fn a_conversation_longer_than_a_line_is_kept_whole() {
    let mut chat = long("chat:mainmainmain", 40, LINE / 30);
    chat.updates.pop();
    let thread = "chat:mainmainmain";
    for brought in [true, false] {
        let dir = temp("hub-long-line");
        {
            let archive = archive(&dir);
            match brought {
                true => assert!(
                    archive
                        .import_all(std::slice::from_ref(&chat))
                        .unwrap()
                        .is_empty()
                ),
                false => archive.backfill(chat.clone(), "native-1").unwrap(),
            }
        }
        let archive = archive(&dir);
        assert!(archive.session(thread).unwrap().unwrap() == chat);
        assert!(archive.cut_off(thread).is_none());
    }
    // More than a line said since, and one that parted, which goes beside.
    let dir = temp("hub-long-since");
    let archive = archive(&dir);
    let mut start = chat.clone();
    start.updates.truncate(4);
    archive.backfill(start, "native-1").unwrap();
    archive.backfill(chat.clone(), "native-1").unwrap();
    assert!(archive.session(thread).unwrap().unwrap() == chat);
    let mut parted = chat.clone();
    parted.updates.remove(0);
    archive.backfill(parted.clone(), "native-2").unwrap();
    let kept = archive.export().unwrap().0;
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().any(|one| one.updates == parted.updates));
}

/// Answers missing in the middle, longer together than a line, each go in at
/// their places.
#[test]
fn missing_answers_longer_than_a_line_go_in_at_their_places() {
    let dir = temp("hub-long-missing");
    let archive = archive(&dir);
    let whole = long("chat:mainmainmain", 6, LINE / 4 * 3);
    let mut lacking = whole.clone();
    // The first is answered, so both begin the same.
    let mut at = 0;
    lacking.updates.retain(|_| {
        at += 1;
        at % 2 == 1 || at == 2
    });
    archive.backfill(lacking, "native-1").unwrap();
    archive.backfill(whole.clone(), "native-1").unwrap();
    assert!(archive.export().unwrap().0 == [whole]);
}

/// A hub that stopped between two lines of one conversation has it as it was
/// before, never a part of it, and the next try brings it all.
#[test]
fn a_conversation_cut_between_its_lines_is_as_it_was() {
    let chat = long("chat:mainmainmain", 40, LINE / 30);
    let mut start = chat.clone();
    start.updates.truncate(chat.updates.len() - 2);
    let mut few = chat.clone();
    few.updates.truncate(4);
    for before in [None, Some(few), Some(start)] {
        let dir = temp("hub-long-stopped");
        if let Some(before) = &before {
            archive(&dir)
                .import_all(std::slice::from_ref(before))
                .unwrap();
        }
        for brought in [true, false] {
            let mut archive = archive(&dir);
            // The first line goes in, after what was there.
            archive.append = |file, line| match line.windows(8).any(|w| w == b"\"import\"") {
                true => std::io::Write::write_all(file, line),
                false => Err(std::io::Error::other("stopped")),
            };
            let cut = match brought {
                true => archive.import_all(std::slice::from_ref(&chat)).map(drop),
                false => archive.backfill(chat.clone(), "native-1"),
            };
            assert!(cut.is_err());
            let kept = archive.session("chat:mainmainmain").unwrap();
            assert!(kept == before, "brought: {brought}");
            let names = std::fs::read_dir(super::continuity::logs(&dir))
                .unwrap()
                .count();
            assert_eq!(names, before.iter().len(), "no part of a copy stays");
        }
        let archive = archive(&dir);
        archive.import_all(std::slice::from_ref(&chat)).unwrap();
        assert!(archive.export().unwrap().0 == [chat.clone()]);
    }
}

/// The records other conversations hold are read once for all the parts of
/// a move, and let go of at the next message.
#[test]
fn records_kept_are_read_once_for_every_part() {
    let dir = temp("hub-records-once");
    let archive = archive(&dir);
    for n in 0..3 {
        let mut one = history(&format!("telegram:{n}"));
        let raw = json!({"value": n});
        let record = link_harness_contract::harness::transcript::original(
            "example",
            "s1",
            &format!("r{n}"),
            raw,
        );
        one.updates.push(record);
        archive.import_all(&[one]).unwrap();
        assert!(archive.holds_records());
    }
    archive
        .admit("telegram:1", &super::continuity::asking("hi", None), false)
        .unwrap();
    assert!(!archive.holds_records());
}

/// What can't be kept stays out alone, by name: the others go.
#[tokio::test]
async fn one_that_cannot_be_kept_stops_no_other() {
    let record = |value: &str| {
        let raw = json!({"value": value});
        link_harness_contract::harness::transcript::original("example", "s1", "r1", raw)
    };
    let mut first = history("cli-1");
    first.updates.push(record("first"));
    let mut wide = history("cli-2");
    wide.updates.push(long("x", 1, 2 * LINE).updates.remove(1));
    let (well, dir) = (history("cli-3"), temp("hub-left-out"));
    let mut hub = Arc::into_inner(personal(&dir, &Asked::default(), "example")).unwrap();
    let store = Arc::new(Kept::default());
    hub.state = Some(store.clone());
    store.0.lock().unwrap().push(first.clone());
    let out = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    assert_eq!(out.omissions, []);
    *first.updates.last_mut().unwrap() = record("changed");
    *store.0.lock().unwrap() = vec![first, wide, well.clone()];
    let out = exported_whole(&hub, vec![asp::Kind::Sessions])
        .await
        .unwrap()
        .state;
    let sessions = out.sessions.unwrap();
    assert_eq!(
        sessions.len(),
        2,
        "what was kept of the first, and the third"
    );
    assert!(sessions.iter().any(|one| one.updates == well.updates));
    let why: Vec<_> = out.omissions.iter().map(|one| &one.reason).collect();
    assert_eq!(why.len(), 2, "{why:?}");
    assert!(why[0].contains("changed a record"), "{why:?}");
    assert!(why[1].contains("MiB a line holds"), "{why:?}");
}

/// The records of one left out are none that's kept: another that holds one
/// of them otherwise isn't left out for it.
#[test]
fn the_records_of_one_left_out_hold_up_no_other() {
    let dir = temp("hub-records-left-out");
    let archive = archive(&dir);
    let holding = |thread: &str, value: &str| {
        let mut one = history(thread);
        let raw = json!({"value": value});
        one.updates
            .push(link_harness_contract::harness::transcript::original(
                "example", "s1", "r1", raw,
            ));
        one
    };
    let mut wide = holding("cli-1", "left out");
    wide.updates.push(long("x", 1, 2 * LINE).updates.remove(1));
    archive.backfill(wide, "native-1").unwrap_err();
    let kept = holding("cli-2", "kept");
    archive.backfill(kept.clone(), "native-2").unwrap();
    assert_eq!(archive.export().unwrap().0, [kept]);
}

/// The same as one comes from another harness: it has a thread, so messages
/// go on, and what of it isn't there is said.
#[tokio::test]
async fn one_that_cannot_be_kept_as_it_comes_stops_no_other() {
    let mut wide = history("telegram:2");
    wide.updates.push(long("x", 1, 2 * LINE).updates.remove(1));
    let stores: [Option<Arc<dyn Store>>; 3] = [
        None,
        Some(Arc::new(Kept::default())),
        Some(Arc::new(Refusing(Kept::default(), REFUSED))),
    ];
    for store in stores {
        let dir = temp("hub-comes-left-out");
        let mut hub = Arc::into_inner(personal(&dir, &Asked::default(), "example")).unwrap();
        hub.state = store;
        let coming = vec![history("telegram:1"), wide.clone(), history("telegram:3")];
        let took = hub.import(state(coming)).await.unwrap();
        assert_eq!(took.sessions.len(), 3);
        let left = took.not_taken.iter().filter(|not| {
            not.reason.starts_with("telegram:2") && not.reason.contains("MiB a line holds")
        });
        assert_eq!(left.count(), 1, "{:?}", took.not_taken);
    }
}

/// One that went on here since it left, as with an update that came late,
/// comes back beside it into a harness that takes none in itself.
#[tokio::test]
async fn one_that_parted_comes_back_beside_it() {
    let dir = temp("hub-back-parted");
    let thread = "chat:mainmainmain";
    let hub = personal(&dir, &Asked::default(), "example");
    hub.import(state(vec![history(thread)])).await.unwrap();
    let archive = hub.continuity.clone().unwrap();
    archive
        .admit(thread, &super::continuity::asking("late", None), false)
        .unwrap();
    archive.finish(thread).unwrap();
    let mut back = history(thread);
    back.updates.extend(history("x").updates);
    for _ in 0..2 {
        let coming = vec![back.clone(), history("telegram:2")];
        let took = hub.import(state(coming)).await.unwrap();
        assert_eq!(took.sessions.len(), 2);
        assert_ne!(&*took.sessions[&SessionId::new(thread)].0, thread);
    }
    let kept = archive.export().unwrap().0;
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().any(|one| one.updates == back.updates));
}
