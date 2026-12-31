use super::*;
use link_model_contract::chat::refusal::{Limit, Limited};

const TURN: Duration = Duration::from_secs(60);

fn week(again_at: u64) -> Came {
    let limited = Limited {
        kind: Some(Limit::Week),
        again_at: Some(again_at),
        more: true,
    };
    let kind = Failure::NoCredit;
    Came::Refused(Refusal::new(kind, limited))
}

/// What `calls` (seconds in, chat, how it came out) say of the minute.
fn ended(calls: &[(u64, &str, Came)]) -> Refused {
    let (kept, start) = (Refusals::default(), Instant::now());
    for (at, chat, came) in calls {
        let at = start + Duration::from_secs(*at);
        kept.keep("helper", chat, came.clone(), at);
    }
    // Another agent's calls say nothing of this one's.
    kept.keep("other", "a", Came::Answered, start + TURN);
    assert!(kept.ended("nobody", TURN, start + TURN).refusal.is_none());
    kept.ended("helper", TURN, start + TURN)
}

fn told(came: Came, alone: bool, answered: bool) -> Refused {
    let Came::Refused(refusal) = came else {
        return Refused::default();
    };
    let refusal = Some(refusal);
    Refused {
        refusal,
        alone,
        answered,
        known_by: Vec::new(),
    }
}

/// A turn's own refusal is told, its title's beside it too, and one that
/// a later call of its chat got past isn't.
#[test]
fn a_refusal_is_told_only_when_it_ended_the_work() {
    let answered = || Came::Answered;
    assert_eq!(
        ended(&[(1, "a", answered()), (2, "a", week(9))]),
        told(week(9), true, true)
    );
    assert_eq!(
        ended(&[(2, "a", week(9)), (3, "title", week(10))]),
        told(week(10), true, false)
    );
    assert_eq!(
        ended(&[(1, "title", answered()), (2, "a", week(9))]),
        told(week(9), false, true)
    );
    for past in [
        vec![(1, "a", week(9)), (2, "a", answered())],
        vec![(1, "a", week(9)), (2, "a", Came::Failed)],
        vec![],
    ] {
        assert_eq!(ended(&past), Refused::default(), "{past:?}");
    }
}

/// Two chats at once whose ends differ can't be told apart, so neither's
/// refusal is told for the other.
#[test]
fn chats_that_cant_be_told_apart_have_no_refusal() {
    for calls in [
        vec![(1, "a", week(9)), (2, "b", Came::Answered)],
        vec![(1, "a", week(9)), (2, "b", Came::Failed)],
        vec![(1, "a", week(9)), (2, "b", Came::of(Failure::RateLimited))],
    ] {
        assert_eq!(ended(&calls), Refused::default(), "{calls:?}");
    }
}

/// Whose it was can't be told, but its words can be known all the same.
#[test]
fn a_refusals_words_are_known_whosever_it_was() {
    let body = serde_json::json!({"error": {"message": "No plan. Pay at https://pay.example"}});
    let refused = super::came("openai", 402, |_| None, body.to_string().as_bytes());
    let told = ended(&[(1, "a", refused), (2, "b", Came::Answered)]);
    assert_eq!(told.refusal, None);
    assert!(told.is_in("HTTP 402: No plan. Pay at https://pay.example"));
    assert!(!told.is_in("The tide turns at six."));
}

/// Only what came in the time asked about counts.
#[test]
fn an_earlier_refusal_isnt_this_turns() {
    let (kept, start) = (Refusals::default(), Instant::now());
    kept.keep("helper", "a", week(9), start);
    let later = start + TURN + Duration::from_secs(1);
    assert_eq!(kept.ended("helper", TURN, later), Refused::default());
    // Nor is an answer before it this turn's.
    kept.keep("helper", "b", Came::Answered, start);
    kept.keep("helper", "b", week(9), later);
    assert_eq!(
        kept.ended("helper", TURN, later),
        told(week(9), true, false)
    );
}

/// Past the most kept, what asked longest ago goes.
#[test]
fn only_so_many_chats_and_agents_are_kept() {
    let (kept, start) = (Refusals::default(), Instant::now());
    for n in 0..=CHATS.max(AGENTS) as u64 {
        let at = start + Duration::from_millis(n);
        kept.keep("busy", &format!("chat-{n}"), Came::Answered, at);
        kept.keep(&format!("agent-{n}"), "a", Came::Answered, at);
    }
    let agents = kept.0.lock().unwrap();
    assert_eq!(agents.len(), AGENTS);
    assert_eq!(agents["busy"].len(), CHATS);
    assert!(!agents.contains_key("agent-0"));
}

/// A refusal is known by its words where they aren't shown: ones that hold
/// a link, and a refused key's. A page says nothing to know it by.
#[test]
fn a_refusal_is_known_by_words_that_arent_shown() {
    let link = serde_json::json!({"error": {"message": "No plan. Pay at https://pay.example"}});
    for (status, body, known) in [
        (402, link.to_string(), true),
        (401, link.to_string(), true),
        (
            402,
            "<p>No plan. Pay at https://pay.example</p>".into(),
            false,
        ),
    ] {
        let Came::Refused(refusal) = super::came("openai", status, |_| None, body.as_bytes())
        else {
            panic!("{status} is a refusal");
        };
        assert_eq!(refusal.said, None);
        let told = r#"HTTP error: "No plan. Pay at https:\/\/pay.example""#;
        assert_eq!(refusal.is_in(told), known, "{status} {body}");
    }
}

/// A request with more than the model takes at once is told as that, for a
/// harness that speaks its provider's own API too, and one with too many
/// tokens as too long.
#[test]
fn a_request_too_large_is_its_own_refusal() {
    for (said, kind) in [
        ("Request exceeds the maximum size", Failure::TooLarge),
        ("prompt is too long", Failure::TooLong),
    ] {
        let body = serde_json::json!({"error": {"message": said}}).to_string();
        let mut refusal = Refusal::new(kind, Limited::default());
        refusal.said = Some(said.into());
        refusal.known_by = link_model_contract::chat::refusal::known_text(said)
            .into_iter()
            .collect();
        assert_eq!(
            super::came("anthropic", 413, |_| None, body.as_bytes()),
            Came::Refused(refusal)
        );
    }
}
