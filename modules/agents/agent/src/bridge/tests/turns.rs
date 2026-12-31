//! Each message is recorded as a turn, whose it is and until when.

use super::*;

/// Each message is recorded before its harness has a word of it, with whose
/// it is and whether others write where it's from, and over once it's
/// answered. One that isn't the owner's alone is remembered until the agent
/// starts again.
#[test]
fn a_turn_is_recorded_as_whose_it_is_while_its_answered() {
    use link_connection_contract::access::Standing;
    use link_connection_contract::{AnswerTo, Firing};
    use link_interactions::turns::{Start, Turns};
    if !crate::settings::tests::own_config() {
        return;
    }
    const AGENT: &str = "f0e1d2c3b4a5";
    let owners = Firing {
        thread: "chat:mainmainmain".into(),
        from: "run:abcdef123456".into(),
        text: "It ended.".into(),
        answer: AnswerTo::Nowhere,
        standing: Standing::Owner,
        ..Default::default()
    };
    let schedules = |chat: &str| Firing {
        thread: "schedule-a1b2c3d4e5f6-60".into(),
        from: "schedule:a1b2c3d4e5f6".into(),
        answer: AnswerTo::OwnerThread(chat.into()),
        ..owners.clone()
    };
    for (what, firing, shared, others) in [
        ("the owner's own", owners.clone(), false, false),
        (
            "a member's",
            Firing {
                standing: Standing::Member,
                ..owners.clone()
            },
            false,
            true,
        ),
        (
            "the owner's where others write",
            Firing {
                thread: "telegram:-7".into(),
                ..owners.clone()
            },
            true,
            true,
        ),
        ("a schedule's", schedules("telegram:42"), false, false),
        (
            "a schedule's made where others write",
            schedules("telegram:-7"),
            true,
            true,
        ),
    ] {
        let mut fake = Fake::new("turns-recorded", serde_json::json!([]));
        let key = link_files::random_token().unwrap();
        let thread = firing.thread.clone();
        let begun = link_secretive::Secret::from(key.clone());
        let during = Arc::new(Mutex::new(None));
        let seen = during.clone();
        let harness = fake
            .runtime
            .block_on(link_connection_contract::acp::fake::serve_seen(
                |text| format!("On {text}"),
                Vec::new(),
                move |said| {
                    if let link_connection_contract::acp::fake::Seen::Prompted(asked) = said {
                        let start = Start {
                            agent: AGENT,
                            key: &begun,
                        };
                        let running = Turns::machine()
                            .unwrap()
                            .running(start, &asked.thread)
                            .unwrap();
                        *seen.lock().unwrap() = Some(running);
                    }
                },
            ));
        fake.way_in.endpoint.endpoint = harness.endpoint;
        fake.way_in.endpoint.identity.agent = AGENT.into();
        fake.way_in.endpoint.key = key.clone().into();
        for (_, bridge) in fake.way_in.connections.values_mut() {
            bridge.shared = vec!["-7".into()];
        }
        let standing = firing.standing;
        fake.runtime.block_on(fake.way_in.fire(firing)).unwrap();
        let running = during.lock().unwrap().take().expect("it was prompted");
        let [link_interactions::turns::Open { turn, .. }] = running.as_slice() else {
            panic!("{what}: {running:?}");
        };
        assert_eq!(
            (turn.standing, turn.shared),
            (standing, shared),
            "{what}: {turn:?}"
        );
        let turns = Turns::machine().unwrap();
        let start = Start {
            agent: AGENT,
            key: &key.into(),
        };
        assert!(turns.running(start, &thread).unwrap().is_empty(), "{what}");
        assert_eq!(turns.others(start).unwrap(), others, "{what}");
    }
}

/// A held message is recorded as any its connection takes is: as from a
/// chat others write in where they do, and as its owner's alone where not.
#[test]
fn a_held_messages_turn_is_recorded_with_who_writes_there() {
    use link_interactions::turns::{Start, Turns};
    if !crate::settings::tests::own_config() {
        return;
    }
    const AGENT: &str = "f0e1d2c3b4a7";
    for (chat, shared) in [("-7", true), ("42", false)] {
        let mut fake = Fake::new("turns-held", serde_json::json!([]));
        let key = link_files::random_token().unwrap();
        for (_, bridge) in fake.way_in.connections.values_mut() {
            bridge.endpoint = fake.endpoint.clone();
            bridge.identity.agent = AGENT.into();
            bridge.key = key.clone().into();
            bridge.shared = vec!["-7".into()];
        }
        let held = link_agent_place::Held {
            id: "a-1".into(),
            connection: "telegram".into(),
            chat: chat.into(),
            from: "42".into(),
            text: "hi".into(),
            generation: None,
        };
        let agent = format!("turns-held-{shared}");
        keep_held(&agent, &[held]).unwrap();
        let given = super::super::holding::give_by(&fake.way_in, &agent, &|_| None, true);
        assert_eq!(fake.runtime.block_on(given).unwrap().given, 1);
        assert_eq!(fake.asked.lock().unwrap().len(), 1, "{chat}");
        let start = Start {
            agent: AGENT,
            key: &key.into(),
        };
        let others = Turns::machine().unwrap().others(start).unwrap();
        assert_eq!(others, shared, "{chat}");
    }
}

/// A message the harness answers with an error is over as one it answered,
/// with no other to come. One whose connection was lost stays open, and
/// nobody waits for it.
#[test]
fn a_refused_turn_is_over_and_a_lost_one_isnt() {
    use link_connection_contract::acp::fake::{Turn, serve_script};
    use link_connection_contract::{AnswerTo, Firing};
    use link_interactions::turns::{Start, Turns};
    if !crate::settings::tests::own_config() {
        return;
    }
    const AGENT: &str = "f0e1d2c3b4a6";
    for (refused, left) in [(true, 0), (false, 1)] {
        let mut fake = Fake::new("turns-refused", serde_json::json!([]));
        let harness = fake.runtime.block_on(serve_script(
            move |_| match refused {
                true => Turn::Declined("its model has no such name".into()),
                false => Turn::Lost,
            },
            |_| Vec::new(),
            |_| {},
        ));
        let key = link_secretive::Secret::from(link_files::random_token().unwrap());
        fake.way_in.endpoint.endpoint = harness.endpoint;
        fake.way_in.endpoint.identity.agent = AGENT.into();
        fake.way_in.endpoint.key = key.duplicate();
        let firing = Firing {
            thread: "chat:mainmainmain".into(),
            from: "run:abcdef123456".into(),
            text: "It ended.".into(),
            answer: AnswerTo::Nowhere,
            hops: 3,
            ..Default::default()
        };
        fake.runtime
            .block_on(fake.way_in.fire(firing))
            .expect_err("it wasn't answered");
        let start = Start {
            agent: AGENT,
            key: &key,
        };
        let open = Turns::machine()
            .unwrap()
            .running(start, "chat:mainmainmain")
            .unwrap();
        assert_eq!(open.len(), left, "{open:?}");
        assert!(open.iter().all(|open| !open.waited && open.turn.hops == 3));
    }
}
