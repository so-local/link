use super::*;
use crate::forms::{By, Message};

fn said(name: &str, texts: usize, each: usize) -> Session {
    let messages: Vec<_> = (0..texts)
        .map(|n| Message {
            by: [By::User, By::Agent][n % 2],
            text: format!("{n:09} ").repeat(each / 10),
        })
        .collect();
    let named = name.to_string();
    Session {
        tools: Some(vec!["read".into()]),
        ..Session::of_messages(named.clone().into(), Some(named), &messages)
    }
}

/// Many short conversations, one longer than any message, and one with an
/// update that alone is longer than a part.
fn state() -> State {
    let mut sessions: Vec<_> = (0..20)
        .map(|n| said(&format!("chat:{n:02}"), 2, 1 << 9))
        .collect();
    sessions.push(said("chat:long", 60, 1 << 10));
    sessions.push(said("chat:wide", 3, 10 << 10));
    sessions.push(said("chat:x", 0, 10));
    State {
        sessions: Some(sessions),
        instructions: Some("Be kind.".into()),
        ..State::default()
    }
}

fn fits(state: &State) -> bool {
    let sessions = state.sessions.as_deref().unwrap_or_default();
    bytes(state) <= PART_MOST || matches!(sessions, [one] if one.updates.len() == 1)
}

#[test]
fn an_import_in_parts_is_the_state_it_was() {
    let state = state();
    let (mut arriving, mut whole) = (Arriving::default(), State::default());
    let mut parts_seen = 0;
    for part in parts(&state, |_| false) {
        assert!(fits(&part.state), "{} bytes", bytes(&part.state));
        parts_seen += 1;
        let took = arriving.take(part);
        whole.instructions = whole.instructions.or(took.instructions);
        let sessions = whole.sessions.get_or_insert_default();
        sessions.extend(took.sessions.unwrap_or_default());
    }
    assert!((13..20).contains(&parts_seen), "{parts_seen}");
    assert!(whole == state);
    let nothing = State::default();
    assert_eq!(parts(&nothing, |_| false).count(), 1);
    let left: Vec<_> = parts(&state, |one| &*one.session_id.0 != "chat:x").collect();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].state.sessions.as_ref().unwrap().len(), 1);
}

/// A conversation whose rest never comes is no conversation, and the next
/// one isn't taken for its rest.
#[test]
fn a_part_of_a_conversation_alone_is_not_taken() {
    let state = state();
    let long = |one: &Session| &*one.session_id.0 != "chat:long";
    let mut arriving = Arriving::default();
    let first = parts(&state, long).next().unwrap();
    assert!(first.more);
    assert_eq!(arriving.take(first).sessions, None);
    let other = parts(&state, |one| &*one.session_id.0 != "chat:00");
    let took = other.map(|part| arriving.take(part)).next().unwrap();
    assert!(took.sessions.unwrap()[..] == state.sessions.unwrap()[..1]);
}

/// A conversation with evidence of what each update came of.
fn with_evidence(mut session: Session, each: usize) -> Session {
    let count = session.updates.len();
    let events: Vec<_> = (0..count)
        .map(|n| {
            serde_json::json!({"seq": n + 1, "role": "assistant", "at": "x".repeat(each),
                "updates": {"start": n, "len": 1}})
        })
        .collect();
    let evidence = serde_json::json!({"version": 1, "events": events, "imported": [],
        "conversation": {"agent": {"owner": "owner", "id": "a1"}, "thread": session.session_id},
        "read": {"kind": "complete"}});
    session.evidence = Some(serde_json::from_value(evidence).unwrap());
    session
}

/// Every page of `names`, as `read` reads each, put together.
fn paged(names: &[&str], mut read: impl FnMut(&str) -> Option<Session>) -> Vec<Session> {
    let names = names.iter().map(|name| name.to_string()).collect();
    let (mut whole, mut held) = (State::default(), Some(Pages::new(names)));
    let mut cursor = "0".to_string();
    while held.is_some() {
        let pages = Pages::go_on(held, &cursor).unwrap();
        let (sessions, next) = pages
            .next(&State::default(), |name| Ok(read(name)))
            .unwrap();
        let part = State {
            sessions: Some(sessions),
            ..State::default()
        };
        assert!(bytes(&part) <= PART_MOST || part.sessions.as_ref().unwrap().len() == 1);
        whole.go_on(part);
        cursor = next.as_ref().map(Pages::cursor).unwrap_or_default();
        held = next;
    }
    whole.sessions.unwrap()
}

#[test]
fn an_export_in_pages_is_the_state_it_was() {
    let mut sessions = state().sessions.unwrap();
    // Its evidence is as long as it is.
    sessions[20] = with_evidence(sessions[20].clone(), 1 << 10);
    let names: Vec<_> = sessions.iter().map(|s| &*s.session_id.0).collect();
    let mut reads = 0;
    let whole = paged(&names, |name| {
        reads += 1;
        sessions.iter().find(|s| &*s.session_id.0 == name).cloned()
    });
    assert!(whole == sessions);
    assert!(whole[20].native_evidence().unwrap().is_some());
    assert_eq!(reads, names.len(), "each is read once");
}

/// What a conversation gained once its first page went is for the next
/// export: nothing comes twice, and its evidence still says what came of what.
#[test]
fn a_conversation_that_grows_between_two_pages_is_as_it_was() {
    let mut one = with_evidence(said("chat:one", 20, 1 << 10), 100);
    let was = one.clone();
    let whole = paged(&["chat:one"], |_| {
        let read = one.clone();
        let more = said("chat:one", 24, 1 << 10);
        one = with_evidence(more, 100);
        Some(read)
    });
    assert!(whole == [was]);
    assert!(whole[0].native_evidence().unwrap().is_some());
}

/// One erased before its turn is left out; one whose first page went is
/// whole.
#[test]
fn a_conversation_erased_between_two_pages_is_whole_or_not_there() {
    let mut left = vec![said("chat:a", 20, 1 << 10), said("chat:b", 2, 10)];
    let first = left[0].clone();
    let whole = paged(&["chat:a", "chat:b"], |name| {
        let at = left.iter().position(|one| &*one.session_id.0 == name)?;
        let read = left[at].clone();
        left.clear();
        Some(read)
    });
    assert!(whole == [first]);
}

#[test]
fn a_page_that_is_not_the_next_is_refused() {
    let pages = || Pages::new(vec!["chat:a".into()]);
    assert!(Pages::go_on(Some(pages()), "1").is_err());
    assert!(Pages::go_on(None, "0").is_err());
    assert!(Pages::go_on(Some(pages()), "0").is_ok());
}
