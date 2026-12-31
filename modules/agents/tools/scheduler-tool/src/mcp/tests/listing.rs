//! What `list` and `schedules` say of a schedule, and whom.

use super::*;
use link_agent_state_protocol::schedules::{
    Destination, DestinationOwner, DestinationThread, Schedule, ScheduleId, When, WhenAt, WhenCron,
    WhenEvery,
};

fn at(text: &str) -> u64 {
    text.parse::<jiff::Timestamp>().unwrap().as_second() as u64
}

/// A schedule of the agent's specification, as one brought from another
/// harness becomes, to `thread` or to the owner.
fn planned(name: &str, when: When, thread: Option<&str>) -> Schedule {
    Schedule {
        id: ScheduleId(format!("hermes:{name}")),
        name: name.into(),
        when,
        message: format!("Do {name}."),
        to: match thread {
            Some(thread) => Destination::Thread(DestinationThread {
                thread: thread.into(),
            }),
            None => Destination::Owner(DestinationOwner { connection: None }),
        },
        enabled: true,
        revision: 1,
        origin: None,
    }
}

fn brief() -> Schedule {
    planned(
        "brief",
        When::Cron(WhenCron {
            cron: "30 7 * * *".into(),
            zone: "Europe/Lisbon".into(),
        }),
        Some("telegram:42"),
    )
}

/// The listed jobs, by the message each sends.
fn job<'a>(listed: &'a Value, text: &str) -> &'a Value {
    listed["structuredContent"]["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|job| job["text"] == text)
        .unwrap_or_else(|| panic!("no {text:?} in {listed}"))
}

/// Every kind of schedule says when it fires and in which zone, and its
/// next time is read on that zone's clock.
#[test]
fn every_kind_of_schedule_says_when_it_fires_and_where() {
    let (_dir, tool) = tool("when", CAPS);
    let now = at("2027-06-01T12:00:00Z");
    let definitions = [
        brief(),
        planned(
            "pulse",
            When::Every(WhenEvery {
                seconds: 5400,
                anchor: now + 60,
            }),
            None,
        ),
        planned("call", When::At(WhenAt { at: now + 3600 }), None),
    ];
    crate::portable::install(&tool.store, &definitions, now).unwrap();
    ask(
        &tool,
        "schedule",
        json!({"prompt": "Stretch.", "cron": "0 0 1 1 *", "recurring": false}),
        0,
    );
    let listed = ask(&tool, "schedules", json!({}), 0);
    let brief = job(&listed, "Do brief.");
    assert_eq!(brief["cron"], "30 7 * * *", "{brief}");
    assert_eq!(brief["zone"], "Europe/Lisbon", "{brief}");
    // Lisbon is an hour ahead of UTC in June.
    assert_eq!(brief["next"], "2027-06-02T07:30:00+01:00", "{brief}");
    for (text, cron) in [
        ("Do pulse.", "@every 90m"),
        ("Do call.", "once"),
        ("Stretch.", "once"),
    ] {
        let listed = job(&listed, text);
        assert_eq!(listed["cron"], cron, "{listed}");
        assert!(
            listed["zone"].as_str().is_some_and(|zone| !zone.is_empty()),
            "{listed}"
        );
    }
}

/// The owner, asking in any chat, finds the specification's schedules as
/// their command line does, and is told of another person's chat this one
/// doesn't list. Anyone else sees their own chat's alone, and is told
/// only that others weren't looked in.
#[test]
fn the_owner_asking_finds_every_schedule_and_others_only_theirs() {
    let (_dir, tool) = tool("asked", CAPS);
    let inbox = planned(
        "inbox",
        When::Cron(WhenCron {
            cron: "0 9 * * *".into(),
            zone: "Europe/Lisbon".into(),
        }),
        None,
    );
    crate::portable::install(&tool.store, &[brief(), inbox], now()).unwrap();
    let own = ask_in(&tool, "link:a", "schedules", json!({}), 0);
    job(&own, "Do brief.");
    job(&own, "Do inbox.");
    assert_eq!(own["structuredContent"]["elsewhere"], Value::Null, "{own}");

    let later = json!({"prompt": "Team sync.", "cron": "0 0 1 1 *", "recurring": false});
    ask_as(&tool, "member", "slack:C0TEAM", "schedule", later, 0);
    for name in ["schedules", "list"] {
        let own = ask_in(&tool, "link:a", name, json!({}), 0);
        let note = own["structuredContent"]["elsewhere"].as_str().unwrap();
        assert!(note.contains("slack:C0TEAM"), "{note}");
        assert!(note.contains("lnk agent cron list"), "{note}");
        assert!(!own.to_string().contains("Team sync."), "{own}");

        for standing in ["member", "stranger"] {
            let theirs = ask_as(&tool, standing, "slack:C0TEAM", name, json!({}), 0);
            job(&theirs, "Team sync.");
            let said = theirs.to_string();
            for hidden in ["Do brief.", "Do inbox.", "telegram:42"] {
                assert!(!said.contains(hidden), "{said}");
            }
            let note = theirs["structuredContent"]["elsewhere"].as_str().unwrap();
            assert!(note.contains("lnk agent cron list"), "{note}");
            // The same words where there's nothing elsewhere to see.
            let empty = ask_as(&tool, standing, "slack:C0NONE", name, json!({}), 0);
            assert_eq!(empty["structuredContent"]["elsewhere"], note, "{empty}");
        }
    }
}

/// The owner is told the first chats it doesn't list, and how many more,
/// never that they're other people's: one of the owner's own can stand as
/// a member's.
#[test]
fn the_chats_not_listed_are_named_up_to_a_most() {
    let (_dir, tool) = tool("chats", CAPS);
    let later = json!({"prompt": "Sync.", "cron": "0 0 1 1 *", "recurring": false});
    for n in 10..23 {
        let chat = format!("slack:C{n}");
        ask_as(&tool, "member", &chat, "schedule", later.clone(), 0);
    }
    let own = ask_in(&tool, "link:a", "schedules", json!({}), 0);
    let note = own["structuredContent"]["elsewhere"].as_str().unwrap();
    assert!(note.contains("other chats (slack:C10, "), "{note}");
    assert!(note.contains("slack:C19 and 3 more)"), "{note}");
    assert!(!note.contains("slack:C20"), "{note}");
}
