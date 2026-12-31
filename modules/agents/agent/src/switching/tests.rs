use super::*;

/// What a switch says it brings of a harness that doesn't run is what
/// the harness's contract says it can.
#[test]
fn a_switch_promises_only_what_the_contract_keeps() {
    assert!(without_it("a", true, true).contains("keeps in its files"));
    let identity = without_it("a", false, true);
    assert!(identity.contains("who the agent is") && identity.contains("stay with it"));
    assert!(without_it("a", false, false).contains("goes on without"));
    assert_eq!(exports(&[asp::Kind::Sessions]), "conversations");
    assert_eq!(
        exports(&[asp::Kind::Sessions, asp::Kind::Skills, asp::Kind::Memory]),
        "conversations, skills and memories"
    );
}

use std::time::{Duration, SystemTime};

/// A switch that fails takes the mark away while conversations are still
/// on their way: what's said of them then is that it was given up,
/// never the missing file's own error.
#[test]
fn a_switch_given_up_is_said_as_that() {
    let dir = link_test_kit::TempDir::new("arriving-gone");
    let gone = Window::default()
        .open(&dir.path().join("arriving"), false, Duration::ZERO)
        .unwrap_err();
    let said = format!("{gone:#}");
    assert!(said.contains("the switch was given up"), "{said}");
    assert!(!said.contains("os error"), "{said}");
}

/// A harness that installs for longer than the window isn't given up
/// on: its mark is kept fresh until it answers, and only then does
/// the window to take the conversations in start.
#[test]
fn the_window_opens_when_the_harness_first_answers() {
    let dir = link_test_kit::TempDir::new("arriving");
    let mark = dir.path().join("arriving");
    std::fs::write(&mark, b"").unwrap();
    // Made before an install as long as the window itself.
    let then = SystemTime::now() - link_connection_contract::constants::ARRIVING;
    std::fs::File::options()
        .write(true)
        .open(&mark)
        .unwrap()
        .set_modified(then)
        .unwrap();
    let window = Window::default();
    assert!(window.open(&mark, false, Duration::ZERO).unwrap());
    let age = std::fs::metadata(&mark)
        .unwrap()
        .modified()
        .unwrap()
        .elapsed()
        .unwrap_or_default();
    assert!(age < Duration::from_secs(60), "{age:?}");
    // Answering: the window starts now, so one of none is shut.
    assert!(window.open(&mark, true, Duration::ZERO).unwrap());
    assert!(!window.open(&mark, true, Duration::ZERO).unwrap());
    // Each part further begins the time anew, and the mark stays fresh.
    let long_ago = std::time::Instant::now()
        .checked_sub(Duration::from_secs(9))
        .unwrap();
    window.answered.set(Some(long_ago));
    assert!(!window.open(&mark, true, Duration::from_secs(5)).unwrap());
    std::fs::File::open(&mark)
        .unwrap()
        .set_modified(then)
        .unwrap();
    window.took(&mark, (0, 1)).unwrap();
    assert!(window.open(&mark, true, Duration::from_secs(5)).unwrap());
    // The same parts again, as of one that always fails, begin nothing.
    for (at, open) in [
        ((0, 1), false),
        ((0, 2), true),
        ((0, 1), false),
        ((1, 0), true),
    ] {
        window.answered.set(Some(long_ago));
        window.took(&mark, at).unwrap();
        let still = window.open(&mark, true, Duration::from_secs(5)).unwrap();
        assert_eq!(still, open, "{at:?}");
    }
    let modified = std::fs::metadata(&mark).unwrap().modified().unwrap();
    assert!(modified > then);
}

/// A harness that answers but whose import fails says why at each
/// failed try, while the handoff goes on, each reason once: a
/// handoff that never finishes explains itself before its window
/// closes.
#[test]
fn a_failed_import_says_its_reason_as_it_happens() {
    let (out, captured) = Out::capture(false, &[]);
    let notes = out.notes();
    let reason = "sessions.py exited 1: no module named hermes_state";
    let mut tries = 0;
    // A stand-in harness: starting, then answering with an import
    // that fails twice, then taking the conversations in.
    let attempt = || {
        tries += 1;
        match tries {
            1 => (false, Err(anyhow::anyhow!("hermes isn't answering yet"))),
            2 | 3 => (true, Err(anyhow::anyhow!(reason))),
            _ => (true, Ok(())),
        }
    };
    let said = retried(&notes, "hermes", attempt, |_| Ok(true), Duration::ZERO);
    assert!(said.is_ok());
    let stderr = captured.stderr();
    assert_eq!(stderr.matches(reason).count(), 1, "{stderr}");
    assert!(!stderr.contains("isn't answering yet"), "{stderr}");
}

/// A switch to a harness that can't limit a conversation to some tools
/// names the conversation and changes nothing unless it's agreed; one
/// to a harness that can asks nothing.
#[test]
fn a_limit_on_tools_the_next_harness_cannot_keep_is_asked_about() {
    let mut session = asp::forms::Session::of_messages("task:one".into(), None, &[]);
    session.tools = Some(vec!["memory__search".to_string()]);
    let state = asp::State {
        sessions: Some(vec![session]),
        ..asp::State::default()
    };
    let agent = Settings::new("main");
    let mut destination = link_harness_contract::harness::Contract::new(true);
    destination.state.import = vec![asp::Kind::Sessions];
    let (mut out, captured) = Out::capture(false, &[]);
    assert!(confirm_content(&mut out, &agent, "codex", &destination, &state).is_err());
    let said = captured.stderr();
    assert!(said.contains("task:one"), "{said}");
    destination.tools = true;
    let (mut out, captured) = Out::capture(false, &[]);
    assert!(confirm_content(&mut out, &agent, "link", &destination, &state).is_ok());
    assert_eq!(captured.stderr(), "");
}

/// A switch that failed took the mark away: nothing waits, so
/// nothing is carried in.
#[test]
fn a_mark_taken_away_ends_the_window() {
    let dir = link_test_kit::TempDir::new("arriving-gone");
    let window = Window::default();
    assert!(
        window
            .open(&dir.path().join("arriving"), false, Duration::ZERO)
            .is_err()
    );
}
