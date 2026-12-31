//! What the bridge's room is taken by, and whose calls it refuses.

use super::*;

/// One agent's calls fill its own part and are refused more; another
/// agent's go on, and so do its own once one is answered.
#[test]
fn an_agent_over_its_part_is_refused_and_no_other_is() {
    let room = Arc::new(Room::default());
    let (one, other) = (room.part("one"), room.part("other"));
    let large = PER_AGENT / 2;
    let first = one.take(large).unwrap();
    let _second = one.take(large).unwrap();
    assert_eq!(one.take(1).err(), Some(Full::Agent));
    assert!(other.take(large).is_ok());
    drop(first);
    assert!(one.take(large).is_ok());
}

/// Agents that together hold all there is stop only what would add to it:
/// an ordinary call of another's always goes on.
#[test]
fn agents_that_fill_the_room_stop_no_ordinary_call() {
    let room = Arc::new(Room::default());
    let mut held = Vec::new();
    for agent in 0..SHARED / PER_AGENT + 1 {
        let part = room.part(&agent.to_string());
        while let Ok(taken) = part.take(1 << 20) {
            held.push(taken);
        }
    }
    let quiet = room.part("quiet");
    let ordinary = quiet.take(OWN).unwrap();
    assert_eq!(quiet.take(1).err(), Some(Full::Shared));
    let most: usize = room.held.lock().unwrap().values().sum();
    assert!(most <= SHARED + room.held.lock().unwrap().len() * OWN);
    drop((held, ordinary));
    assert!(room.held.lock().unwrap().is_empty(), "nothing's left held");
}

/// One message that could never be held is told so, not to try again.
#[test]
fn a_message_no_agent_may_hold_is_said_to_be_too_large() {
    let part = Arc::new(Room::default()).part("one");
    assert_eq!(part.take(PER_AGENT + 1).err(), Some(Full::TooLarge));
    let mut taken = part.take(PER_AGENT).unwrap();
    assert_eq!(taken.more(1).err(), Some(Full::TooLarge));
}

/// What JSON is counted at covers what its values take at least, for text
/// whose values are far larger than it, and for one long string is about
/// its text.
#[test]
fn json_is_counted_at_what_it_takes_once_parsed() {
    fn least(value: &Value) -> usize {
        match value {
            Value::String(text) => text.capacity(),
            Value::Array(items) => {
                items.capacity() * VALUE + items.iter().map(least).sum::<usize>()
            }
            Value::Object(entries) => entries
                .iter()
                .map(|(name, value)| VALUE + size_of::<String>() + name.capacity() + least(value))
                .sum(),
            _ => 0,
        }
    }
    let repeated = |item: &str| format!("[{}]", vec![item; 1000].join(","));
    let nested = |open: &str, close: &str| format!("{}1{}", open.repeat(100), close.repeat(100));
    for json in [
        repeated("[]"),
        repeated("[1]"),
        repeated("{}"),
        repeated("{\"\":0}"),
        repeated("\"\""),
        repeated("\"a\\\"b\\\\\""),
        nested("[", "]"),
        nested("{\"a\":", "}"),
        "\"x\"".into(),
        "7".into(),
    ] {
        let value: Value = serde_json::from_str(&json).unwrap();
        let counted = parsed(json.as_bytes());
        // An array grown one by one holds up to twice its items, the
        // rest never touched.
        assert!(
            2 * counted >= least(&value),
            "{}: counted {counted}, takes {}",
            &json[..json.len().min(30)],
            least(&value)
        );
    }
    let long = format!("{{\"image\":\"{}\"}}", "A".repeat(1 << 20));
    let counted = parsed(long.as_bytes());
    assert!(
        ((1 << 20)..(1 << 20) + 4096).contains(&counted),
        "{counted}"
    );
}
