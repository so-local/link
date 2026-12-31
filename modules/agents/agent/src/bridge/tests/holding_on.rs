//! Held messages whose chat may take none yet.

use link_interactions::stops::Change;

use super::super::holding::give_by;
use super::work::change;
use super::*;

const CHAT: &str = "telegram:42";
const PAUSED: &str = "This is paused, so your message waits: /work resume goes on.";

fn held(id: &str, text: &str) -> link_agent_place::Held {
    link_agent_place::Held {
        id: id.into(),
        connection: "telegram".into(),
        chat: "42".into(),
        from: "42".into(),
        text: text.into(),
        generation: None,
    }
}

/// A fake whose connection knows whose stops hold its messages, as a
/// bridge's does.
fn fake(name: &str) -> Fake {
    let mut fake = Fake::new(name, serde_json::json!([]));
    let (identity, approvals) = {
        let endpoint = &fake.way_in.endpoint;
        (endpoint.identity.clone(), endpoint.approvals.clone())
    };
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.identity = identity.clone();
        bridge.approvals = approvals.clone();
        bridge.endpoint = fake.endpoint.clone();
    }
    fake
}

fn give(fake: &Fake, agent: &str) -> (usize, usize) {
    let given = give_by(&fake.way_in, agent, &|_| None, true);
    let given = fake.runtime.block_on(given).unwrap();
    (given.given, given.waiting)
}

fn asked_of(fake: &Fake) -> Vec<String> {
    let asked = fake.asked.lock().unwrap();
    asked.iter().map(|(.., text)| text.clone()).collect()
}

/// A message held for a chat that's paused by the time it's given isn't
/// given, wherever its bridge ends: it waits in its file, its sender told
/// so once, and goes on once the chat does.
#[test]
fn a_held_message_waits_in_its_file_for_its_paused_chat() {
    let fake = fake("held-paused");
    let agent = "held-paused";
    keep_held(agent, &[held("a-1", "the invoice")]).unwrap();
    change(&fake, CHAT, Change::Pause);
    for _ in 0..2 {
        assert_eq!(give(&fake, agent), (0, 1));
    }
    assert_eq!(asked_of(&fake), [""; 0]);
    assert_eq!(fake.sent(), [("42".to_string(), PAUSED.to_string())]);
    change(&fake, CHAT, Change::Resume);
    assert_eq!(give(&fake, agent), (1, 0));
    assert_eq!(asked_of(&fake), ["the invoice"]);
    let answer = ("42".to_string(), "On the invoice".to_string());
    assert_eq!(fake.sent()[1..], [answer]);
    // Never again.
    assert_eq!(give(&fake, agent), (0, 0));
}

/// The owner's command isn't held by the pause it ends.
#[test]
fn a_held_resume_goes_through_a_pause() {
    let fake = fake("held-resume");
    let agent = "held-resume";
    let messages = [held("a-1", "/work resume"), held("a-2", "the invoice")];
    keep_held(agent, &messages).unwrap();
    change(&fake, CHAT, Change::Pause);
    assert_eq!(give(&fake, agent), (2, 0));
    assert_eq!(asked_of(&fake), ["the invoice"]);
}

/// A harness that finds the chat held as it begins gives it back: it waits
/// in its file, and one that a stop ended for good doesn't.
#[test]
fn a_held_message_its_harness_didnt_begin_waits() {
    use link_connection_contract::acp::NotStarted;
    use link_connection_contract::acp::fake::{self as harness, Turn};
    use link_interactions::stops::Holds;
    for (holds, gave) in [(Holds::Archived, (0, 1)), (Holds::Stopped, (1, 0))] {
        let mut fake = fake("held-begun");
        let agent = format!("held-begun-{}", gave.0);
        keep_held(&agent, &[held("a-1", "the invoice")]).unwrap();
        let why = NotStarted::Held(holds.clone());
        let served = fake.runtime.block_on(harness::serve_script(
            move |_| Turn::NotStarted(why.clone()),
            |_| Vec::new(),
            |_| {},
        ));
        for (_, bridge) in fake.way_in.connections.values_mut() {
            bridge.endpoint = served.endpoint.clone();
        }
        assert_eq!(give(&fake, &agent), gave, "{holds:?}");
        assert_eq!(fake.sent().len(), 1, "{holds:?}");
    }
}

/// An answer its chat can't take waits alone: what was asked is done once.
#[test]
fn an_answer_that_cant_go_never_asks_again() {
    let fake = fake("held-unsent");
    let agent = "held-unsent";
    let mut message = held("a-1", "pay the invoice");
    message.chat = "99".into();
    keep_held(agent, &[message]).unwrap();
    assert_eq!(give(&fake, agent), (1, 0));
    assert_eq!(give(&fake, agent), (0, 0));
    assert_eq!(asked_of(&fake), ["pay the invoice"]);
    let kept = std::fs::read_dir(fake.dir.join("owed/pending")).unwrap();
    let kept = kept.filter(|kept| {
        let kept = kept.as_ref().unwrap().path();
        kept.extension().is_some_and(|kind| kind == "json")
    });
    assert_eq!(kept.count(), 1, "its answer waits to go");
}

/// What waits in a chat keeps its order past the command that lets it go on.
#[test]
fn a_chats_held_messages_keep_their_order() {
    let fake = fake("held-order");
    let agent = "held-order";
    let texts = ["the invoice", "one more", "/work resume", "and pay it"];
    let messages: Vec<_> = (texts.iter().enumerate())
        .map(|(n, text)| held(&format!("a-{n}"), text))
        .collect();
    keep_held(agent, &messages).unwrap();
    change(&fake, CHAT, Change::Pause);
    assert_eq!(give(&fake, agent), (4, 0));
    assert_eq!(asked_of(&fake), ["the invoice", "one more", "and pay it"]);
    let paused = fake
        .sent()
        .iter()
        .filter(|(_, text)| text == PAUSED)
        .count();
    assert_eq!(paused, 1, "told once for them all");
}

/// One that fails holds back the later ones of its chat, and no other's.
#[test]
fn a_held_message_that_fails_keeps_its_place() {
    let mut fake = fake("held-fails");
    let agent = "held-fails";
    keep_held(
        agent,
        &[held("a-1", "the invoice"), held("a-2", "and pay it")],
    )
    .unwrap();
    let there = fake.way_in.connections["telegram"].1.endpoint.clone();
    let at = |fake: &mut Fake, endpoint: &str| {
        for (_, bridge) in fake.way_in.connections.values_mut() {
            bridge.endpoint = endpoint.into();
        }
    };
    at(&mut fake, "ws://nowhere.invalid");
    assert_eq!(give(&fake, agent), (0, 2));
    at(&mut fake, &there);
    assert_eq!(give(&fake, agent), (2, 0));
    assert_eq!(asked_of(&fake), ["the invoice", "and pay it"]);
}

/// A stop ends what waited before it, and a deletion does too.
#[test]
fn a_stop_ends_a_held_message() {
    for (name, ends) in [("held-stop", Change::Stop), ("held-delete", Change::Delete)] {
        let fake = fake(name);
        keep_held(name, &[held("a-1", "delete the backups")]).unwrap();
        change(&fake, CHAT, Change::Pause);
        assert_eq!(give(&fake, name), (0, 1));
        change(&fake, CHAT, ends);
        give(&fake, name);
        change(&fake, CHAT, Change::Resume);
        give(&fake, name);
        assert_eq!(asked_of(&fake), [""; 0], "{name}");
    }
}

/// One its bridge ended in the middle of isn't asked again: whoever sent it
/// hears so, unless its harness said it took it and brings the answer itself.
#[test]
fn a_held_message_begun_is_never_asked_again() {
    use link_connection_contract::Begun;
    for (begun, recovers, silent) in [
        (Begun::NobodyKeeps, false, false),
        (Begun::NobodyKeeps, true, false),
        (Begun::HarnessKeeps, false, false),
        (Begun::HarnessKeeps, true, true),
    ] {
        let mut fake = fake("held-midway");
        fake.way_in.recovers = recovers;
        let agent = &format!("held-midway-{begun:?}-{recovers}");
        keep_held(agent, &[held("a-1", "pay the invoice")]).unwrap();
        holding::left_begun(agent, "a-1", begun);
        assert_eq!(give(&fake, agent), (1, 0));
        assert_eq!(asked_of(&fake), [""; 0]);
        let told: Vec<_> = fake.sent().into_iter().map(|(_, text)| text).collect();
        let lost = link_connection_contract::constants::LOST_MIDWAY;
        let expected: &[&str] = if silent { &[] } else { &[lost] };
        assert_eq!(told, expected, "{begun:?}, recovers: {recovers}");
    }
}

/// A held one is begun until its harness says it took it, then the harness's.
#[test]
fn a_held_message_says_who_has_its_answer() {
    use link_connection_contract::acp::fake::{self as harness, Turn};
    let mut fake = fake("held-kept");
    let agent = "held-kept";
    keep_held(agent, &[held("a-1", "the invoice")]).unwrap();
    let (seen, at_work) = (Arc::new(std::sync::Mutex::new(Vec::new())), agent);
    let sees = {
        let seen = seen.clone();
        move || {
            let held = std::fs::read_to_string(held_file(at_work)).unwrap();
            let held: serde_json::Value = serde_json::from_str(held.trim()).unwrap();
            seen.lock().unwrap().push(held["waits"]["begun"].clone());
        }
    };
    let served = fake.runtime.block_on(harness::serve_script(
        move |_| {
            sees();
            let sees = sees.clone();
            Turn::once(async move {
                // Its answer comes once it's known to be the harness's.
                while !std::fs::read_to_string(held_file(at_work))
                    .unwrap()
                    .contains("harness_keeps")
                {
                    tokio::task::yield_now().await;
                }
                sees();
                "Paid.".to_string()
            })
        },
        |_| Vec::new(),
        |_| {},
    ));
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.endpoint = served.endpoint.clone();
        bridge.recover = true;
    }
    assert_eq!(give(&fake, agent), (1, 0));
    assert_eq!(*seen.lock().unwrap(), ["nobody_keeps", "harness_keeps"]);
}

/// A chat's held ones wait for none of another's.
#[test]
fn a_long_turn_holds_up_no_other_chats_held_message() {
    use link_connection_contract::acp::fake::{self as harness, Turn};
    let mut fake = fake("held-long");
    let agent = "held-long";
    let mut long = held("a-1", "a long job");
    long.chat = "77".into();
    keep_held(agent, &[long, held("a-2", "the invoice")]).unwrap();
    let (came, _) = tokio::sync::watch::channel(false);
    let served = fake.runtime.block_on(harness::serve_script(
        move |asked| {
            let mut comes = came.subscribe();
            if asked.text == "the invoice" {
                came.send_replace(true);
            }
            Turn::once(async move {
                comes.wait_for(|came| *came).await.unwrap();
                "Done.".to_string()
            })
        },
        |_| Vec::new(),
        |_| {},
    ));
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.endpoint = served.endpoint.clone();
    }
    let given = fake.runtime.block_on(async {
        let gives = give_by(&fake.way_in, agent, &|_| None, true);
        tokio::time::timeout(Duration::from_secs(20), gives).await
    });
    assert_eq!(given.expect("one waits for the other").unwrap().given, 2);
}

/// What's held is given as many chats at once as the connection answers.
#[test]
fn whats_held_is_given_as_many_at_once_as_its_setting_says() {
    use link_connection_contract::acp::fake::{self as harness, Turn};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut fake = fake("held-few");
    let agent = "held-few";
    let many: Vec<_> = (0..4)
        .map(|n| {
            let mut message = held(&format!("a-{n}"), "42");
            message.chat = (71 + n).to_string();
            message
        })
        .collect();
    keep_held(agent, &many).unwrap();
    let running = std::sync::Arc::new(AtomicUsize::new(0));
    let most = std::sync::Arc::new(AtomicUsize::new(0));
    let served = {
        let (running, most) = (running.clone(), most.clone());
        fake.runtime.block_on(harness::serve_script(
            move |_| {
                most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                let running = running.clone();
                Turn::once(async move {
                    // Long enough for one given past the setting to show.
                    #[allow(
                        clippy::disallowed_methods,
                        reason = "nothing says a chat past the setting was not given"
                    )]
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    running.fetch_sub(1, Ordering::SeqCst);
                    "Done.".to_string()
                })
            },
            |_| Vec::new(),
            |_| {},
        ))
    };
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.endpoint = served.endpoint.clone();
    }
    fake.way_in.endpoint.spec.get_or_insert_default().at_once = Some(2);
    assert_eq!(give(&fake, agent), (4, 0));
    assert_eq!(most.load(Ordering::SeqCst), 2);
}

/// A chat that waits for others' turns to end goes before what's sent there
/// since, and in the order its message came.
#[test]
fn a_chat_that_waits_for_its_turn_keeps_its_order() {
    use link_connection_contract::acp::fake::{self as harness, Turn};
    let mut fake = fake("held-many");
    let agent = "held-many";
    // One more chat than are given at once, the last the one that waits.
    let at_once = link_connection_contract::MAX_ANSWERING;
    let many: Vec<_> = (0..at_once)
        .map(|n| (71 + n).to_string())
        .chain(["42".to_string()])
        .enumerate()
        .map(|(n, chat)| {
            let mut message = held(&format!("a-{n}"), &chat);
            message.chat = chat.to_string();
            message
        })
        .collect();
    keep_held(agent, &many).unwrap();
    let mark = link_connection_contract::held_first(agent, CHAT);
    let (came, _) = tokio::sync::watch::channel(0);
    let marked = Arc::new(std::sync::Mutex::new(None));
    let served = {
        let marked = marked.clone();
        fake.runtime.block_on(harness::serve_script(
            move |_| {
                came.send_modify(|came| *came += 1);
                if *came.borrow() == at_once {
                    *marked.lock().unwrap() = Some(std::fs::read(&mark));
                }
                let mut comes = came.subscribe();
                Turn::once(async move {
                    comes.wait_for(|came| *came >= at_once).await.unwrap();
                    "Done.".to_string()
                })
            },
            |_| Vec::new(),
            |_| {},
        ))
    };
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.endpoint = served.endpoint.clone();
    }
    assert_eq!(give(&fake, agent), (at_once + 1, 0));
    let marked = marked.lock().unwrap().take().unwrap();
    let marked: serde_json::Value =
        serde_json::from_slice(&marked.expect("the fifth's still waits")).unwrap();
    assert_eq!(marked["at_work"], true);
}

/// A chat whose name is too long for its mark keeps no other's messages.
#[test]
fn a_long_chat_name_holds_up_no_held_message() {
    let fake = fake("held-long-name");
    let agent = "held-long-name";
    let mut long = held("a-1", "hello");
    long.chat = "7".repeat(200);
    keep_held(agent, &[long, held("a-2", "the invoice")]).unwrap();
    assert_eq!(give(&fake, agent), (2, 0));
}

/// One begun before its agent moved is over there: its chat is told, and
/// the later ones go on.
#[test]
fn a_held_message_begun_before_a_move_is_told() {
    use link_connection_contract::{Begun, access::Standing};
    for begun in [Begun::NobodyKeeps, Begun::HarnessKeeps] {
        let mut fake = fake("held-moved");
        fake.way_in.recovers = true;
        let (left, came) = (format!("left-{begun:?}"), format!("came-{begun:?}"));
        let messages = [held("a-1", "pay the invoice"), held("a-2", "hello")];
        keep_held(&left, &messages).unwrap();
        holding::left_begun(&left, "a-1", begun);
        let carried = held_carried(&left).unwrap();
        std::fs::write(fake.dir.join(owing::HELD_CARRIED), carried).unwrap();
        put_held(
            &fake.dir,
            &came,
            &"0123456789abcdef".repeat(2),
            Standing::Owner,
        )
        .unwrap();
        assert_eq!(give(&fake, &came), (2, 0));
        assert_eq!(asked_of(&fake), ["hello"]);
        let lost = link_connection_contract::constants::LOST_MIDWAY;
        assert_eq!(fake.sent()[0].1, lost);
    }
}

/// One that waits for its owner's word, as the stops kept were lost, holds
/// up nothing typed since, which goes.
#[test]
fn a_held_message_that_cant_go_holds_up_nothing() {
    let mut fake = fake("held-lost");
    let agent = "held-lost";
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.agent = agent.into();
    }
    keep_held(agent, &[held("a-1", "the invoice")]).unwrap();
    change(&fake, CHAT, Change::Pause);
    assert_eq!(give(&fake, agent), (0, 1));
    change(&fake, CHAT, Change::Resume);
    super::work::lose_stops(&fake);
    assert_eq!(give(&fake, agent), (0, 1));
    let bridge = &fake.way_in.connections["telegram"].1;
    let (progress, _) = tokio::sync::watch::channel(Default::default());
    let typed = fake.runtime.block_on(async {
        let typed = link_connection_contract::ask_from(bridge, CHAT, "hello", None, &progress);
        tokio::time::timeout(Duration::from_secs(20), typed).await
    });
    typed.expect("it waits").unwrap();
    assert_eq!(asked_of(&fake), ["hello"]);
}

/// What's typed after a move goes after what was held before it, once the
/// chat goes on.
#[test]
fn what_is_typed_since_waits_for_the_held_ones() {
    let mut fake = fake("held-first");
    let agent = "held-first";
    for (_, bridge) in fake.way_in.connections.values_mut() {
        bridge.agent = agent.into();
    }
    keep_held(agent, &[held("a-1", "the invoice")]).unwrap();
    change(&fake, CHAT, Change::Pause);
    assert_eq!(give(&fake, agent), (0, 1));
    change(&fake, CHAT, Change::Resume);
    let bridge = &fake.way_in.connections["telegram"].1;
    let (progress, _) = tokio::sync::watch::channel(Default::default());
    let typed = link_connection_contract::ask_from(bridge, CHAT, "and pay it", None, &progress);
    let gives = async {
        // The one typed is handed over first, and waits.
        tokio::task::yield_now().await;
        give_by(&fake.way_in, agent, &|_| None, true).await.unwrap()
    };
    let (typed, given) = fake.runtime.block_on(async { tokio::join!(typed, gives) });
    typed.unwrap();
    assert_eq!(given.given, 1);
    assert_eq!(asked_of(&fake), ["the invoice", "and pay it"]);
}

/// The owner's reply to a question's code goes through a pause, as it isn't
/// the agent's to read.
#[test]
fn a_held_reply_to_a_question_goes_through_a_pause() {
    use link_interactions::{DomainId, approval::Effect, now, questions, sources};
    let fake = fake("held-reply");
    let agent = "held-reply";
    let wait = Duration::from_secs(600);
    let question = sources::question(
        sources::requester("agent", "service:m1a2i3n4s5v6", "work").unwrap(),
        sources::owner(),
        DomainId::new("question").unwrap(),
        sources::confirmation("send".into(), "Send it?".into(), "Send".into(), wait),
        Effect::ReplyOnly,
        None,
        now(),
    );
    let asked = questions::Asked::to_reply(question.unwrap(), Some(CHAT.into())).unwrap();
    let bridge = &fake.way_in.connections["telegram"].1;
    let approvals = bridge.approvals.as_deref().unwrap();
    let all = questions::Questions::of(approvals, &bridge.identity.agent).unwrap();
    let waits = all.ask(asked).unwrap();
    let place = questions::Place {
        sent: true,
        messages: vec!["m-1".into()],
        ..questions::Place::on(CHAT, "telegram")
    };
    let open = all.find(waits.code()).unwrap().unwrap();
    open.sent_to(vec![place]).unwrap();
    let reply = held("a-1", &format!("{} yes", waits.code()));
    keep_held(agent, &[reply]).unwrap();
    change(&fake, CHAT, Change::Pause);
    assert_eq!(give(&fake, agent), (1, 0));
    assert_eq!(asked_of(&fake), [""; 0]);
    assert_eq!(fake.sent(), [], "the asker says what comes of it");
    assert_eq!(waits.ending().unwrap().unwrap().confirmed(), Some(true));
}
