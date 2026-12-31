//! A turn that a provider's refusal ended, by what the model bridge says.

use super::*;
use crate::refused::Turns;
use link_connection_contract::acp::Failed;
use serde_json::{Value, json};

/// An agent's models that say `refused` of its last turn, and how often
/// they were asked.
async fn models(refused: Value) -> (String, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let answer = move || async move {
        counted.fetch_add(1, Ordering::SeqCst);
        Json(refused)
    };
    let app = Router::new().route("/model-refusal/last", axum::routing::get(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{at}/model-refusal"), asked)
}

/// How `text`'s turn ended, its agent's models saying `refused` of it.
async fn turn(text: &str, refused: Value) -> sdk::Result<()> {
    shown(text, refused).await.1
}

/// [`turn`], and what the chat and its kept history hold of its answer.
async fn shown(text: &str, refused: Value) -> (String, sdk::Result<()>) {
    shown_by(text, refused, None).await
}

/// [`shown`], of a harness whose own words open with `own`.
async fn shown_by(
    text: &str,
    refused: Value,
    own: Option<&'static str>,
) -> (String, sdk::Result<()>) {
    let dir = temp("hub-refused");
    let (models, _) = models(refused).await;
    let mut hub = continuity::personal(&dir, &Asked::default(), "example").with_models(models);
    if let Some(own) = own {
        hub = hub.with_own_words(own);
    }
    let at = served(hub.clone()).await;
    let (heard, ended) = say(&at, "telegram:42", text, Said::default()).await;
    let archive = hub.continuity.as_ref().expect("its history");
    let kept: String = (archive.session("telegram:42").unwrap())
        .into_iter()
        .flat_map(|session| session.updates)
        .filter_map(|update| match update {
            SessionUpdate::AgentMessageChunk(chunk) => Some(text_of(&[chunk.content])),
            _ => None,
        })
        .collect();
    let said = heard.pieces.concat();
    assert_eq!(said, kept, "shown, and kept");
    (said, ended)
}

fn week() -> Value {
    json!({"kind": "no_credit", "limited": {"kind": "week", "again_at": 1_800_000_000, "more": true}})
}

/// The harness relays its provider's words, which name a page to visit:
/// the turn's failure carries the refusal itself beside them.
#[tokio::test]
async fn a_refused_turn_says_which_refusal() {
    let err = turn("fail", json!({"refusal": week()})).await.unwrap_err();
    let failed = Failed::of(&err).expect("the refusal");
    assert_eq!(serde_json::to_value(failed.refusal).unwrap(), week());
    assert!(failed.why.contains("402"), "{}", failed.why);
}

/// Some harnesses end a refused turn as if it was answered. It's a
/// failure too, unless another of the agent's chats was answered then.
#[tokio::test]
async fn a_refusal_told_as_an_answer_is_a_failure() {
    let alone = json!({"refusal": week(), "alone": true});
    let err = turn("hi", alone).await.unwrap_err();
    assert!(Failed::of(&err).is_some(), "{err:?}");
    turn("hi", json!({"refusal": week()})).await.unwrap();
}

/// What a harness told as its answer was its provider's words: they go
/// beside the refusal, for the log, and never to the chat or its history.
#[tokio::test]
async fn a_refusal_told_as_an_answer_is_never_shown() {
    let alone = json!({"refusal": week(), "alone": true});
    let (said, ended) = shown("hi", alone).await;
    assert_eq!(said, "");
    let failed = Failed::of(&ended.unwrap_err()).expect("the refusal");
    assert_eq!(failed.why, "echo: hi");
}

/// What a refusal saying `text` is known by.
fn known(text: &str) -> Value {
    json!(link_model_contract::chat::refusal::known_by(
        &json!({"error": {"message": text}})
    ))
}

/// A model that answered, then refused a later request of the turn, such
/// as its compaction: its answer is shown and kept, then the turn fails.
/// The provider's own words aren't, nor words that may be, after a call
/// too, whatever was answered before them.
#[tokio::test]
async fn an_answer_before_a_refusal_is_shown() {
    let of = |text: &str| {
        let mut refusal = week();
        refusal["known_by"] = known(text);
        refusal
    };
    let calling = r#"calling {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Look"}"#;
    for (refusal, text, answer) in [
        (of("No plan: pay.example"), "hi", "echo: hi"),
        (of("Quota used: hi"), "Quota used: hi", ""),
        (week(), "hi", ""),
        (of("No plan: pay.example"), "fail", ""),
        (of("Told after a call"), calling, "Before. "),
        (week(), calling, "Before. "),
        (
            of("No plan: pay.example"),
            calling,
            "Before. Told after a call",
        ),
    ] {
        let refused = json!({"alone": true, "answered": true, "refusal": refusal});
        let (said, ended) = shown(text, refused.clone()).await;
        assert_eq!(said, answer, "{refused}");
        let failed = Failed::of(&ended.unwrap_err()).expect("the refusal");
        assert!(failed.answered, "{refused}");
    }
    // Told as an answer while another chat was answered: a failure when the
    // words are known, whoever else was.
    let refusal = json!({"answered": true, "refusal": of("Quota used: hi")});
    let (said, ended) = shown("Quota used: hi", refusal).await;
    assert_eq!(said, "");
    assert!(Failed::of(&ended.unwrap_err()).is_some());
}

/// What a harness says in its own words, told as its answer, is never shown,
/// whatever came before it and whoever else was refused: the turn fails
/// with it, and with the refusal when that's known to be its own.
#[tokio::test]
async fn a_harnesss_own_words_are_never_an_answer() {
    const OWN: &str = "[OpenClaw interruption]";
    let own = "[OpenClaw interruption] link (m1) returned a billing error - check your account's \
               balance and usage limits before trying again.";
    let mut refusal = week();
    refusal["known_by"] = known("No plan: pay.example");
    let after = json!({"alone": true, "answered": true, "refusal": refusal});
    let call = r#"{"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Look"}"#;
    for (refused, known) in [(after, true), (json!({}), false)] {
        for (text, answer) in [
            (format!("saying [{own:?}]"), ""),
            (format!("saying [{call}, {own:?}]"), ""),
            (format!("saying [\"One. \", {own:?}]"), "One. "),
            (
                format!("saying [\"One. \", \"Two.\", {own:?}]"),
                "One. Two.",
            ),
        ] {
            let (said, ended) = shown_by(&text, refused.clone(), Some(OWN)).await;
            assert_eq!(said, answer, "{text}");
            let err = ended.unwrap_err();
            let failed = Failed::of(&err);
            assert_eq!(failed.is_some(), known, "{text}");
            let why = failed.map_or_else(|| Failed::said(&err), |failed| failed.why);
            assert_eq!(why, own, "{text}");
        }
    }
}

/// Words after a harness asked for a tool wait, as those after its call do.
#[test]
fn words_after_an_ask_wait() {
    let holding = crate::holding::Holding::default();
    let said: SessionNotification = serde_json::from_value(json!({"sessionId": "s1", "update":
        {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "one"}}}))
    .unwrap();
    holding.begin("s1", true);
    assert_eq!(holding.next(said.clone()), []);
    let mut on = Vec::new();
    holding.asks("s1", |said| on.push(said));
    assert_eq!(on, slice(&said));
    assert_eq!(holding.next(said.clone()), []);
}

/// An answer is shown whole, in order: one that's a single piece as its
/// turn ends, and any other as it comes.
#[tokio::test]
async fn an_answer_is_shown_whole() {
    for refused in [json!({}), json!({"refusal": week()})] {
        for (text, answer) in [("hi", "echo: hi"), ("stream 3", "0 1 2 ")] {
            let (said, ended) = shown(text, refused.clone()).await;
            ended.unwrap();
            assert_eq!(said, answer, "{refused}");
        }
    }
    // Its models are asked nothing, so nothing waits.
    let dir = temp("hub-unasked");
    let at = served(hub(&dir, &Asked::default(), 1).0).await;
    let (heard, _) = say(&at, "telegram:42", "hi", Said::default()).await;
    assert_eq!(heard.pieces, ["echo: hi"]);
}

/// Only a turn's first words wait, and those after a call, and only until
/// the harness goes on:
/// what it used, said after them, doesn't tell whose they were.
#[test]
fn first_words_wait_for_what_follows_them() {
    let said = |update: Value| {
        let said = json!({"sessionId": "s1", "update": update});
        serde_json::from_value::<SessionNotification>(said).unwrap()
    };
    let text = |kind: &str, text: &str| {
        said(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}))
    };
    let first = text("agent_message_chunk", "one");
    let used = said(json!({"sessionUpdate": "available_commands_update", "availableCommands": []}));
    let call = said(json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Look"}));
    let thought = text("agent_thought_chunk", "hm");
    for next in [
        text("agent_message_chunk", "two"),
        thought.clone(),
        call.clone(),
    ] {
        let holding = crate::holding::Holding::default();
        holding.begin("s1", true);
        assert_eq!(holding.next(thought.clone()), slice(&thought));
        assert_eq!(holding.next(first.clone()), []);
        assert_eq!(holding.next(used.clone()), slice(&used));
        assert_eq!(holding.words("s1").as_deref(), Some("one"));
        assert_eq!(holding.next(next.clone()), [first.clone(), next.clone()]);
        // What follows flows, but the words after a call wait again.
        if next != call {
            assert_eq!(holding.next(first.clone()), slice(&first));
            assert_eq!(holding.next(call.clone()), slice(&call));
        }
        assert_eq!(holding.next(first.clone()), []);
        assert_eq!(holding.words("s1").as_deref(), Some("one"));
        holding.end("s1", |said| assert_eq!(said, first));
    }
}

fn slice(said: &SessionNotification) -> &[SessionNotification] {
    std::slice::from_ref(said)
}

/// With no refusal known, a turn ends as the harness says.
#[tokio::test]
async fn a_turn_that_wasnt_refused_ends_as_the_harness_says() {
    turn("hi", json!({})).await.unwrap();
    let err = turn("fail", json!({})).await.unwrap_err();
    assert!(Failed::of(&err).is_none(), "{err:?}");
    assert!(Failed::said(&err).contains("402"), "{err:?}");
}

/// Of two turns at once, neither is told a refusal that may be the
/// other's, and the next one alone is.
#[tokio::test]
async fn turns_at_once_are_told_no_refusal() {
    let (models, asked) = models(json!({"refusal": week()})).await;
    let turns = Turns::at(Some(models));
    let failed = || Err(sdk::Error::internal_error().data("turn failed"));
    let (first, second) = (turns.begin(), turns.begin());
    for turn in [second, first] {
        let err = turns.ended(turn, failed(), &mut None).await.unwrap_err();
        assert!(Failed::of(&err).is_none(), "{err:?}");
    }
    assert_eq!(asked.load(Ordering::SeqCst), 2);
    let err = turns
        .ended(turns.begin(), failed(), &mut None)
        .await
        .unwrap_err();
    assert!(Failed::of(&err).is_some(), "{err:?}");
}

/// Of two turns at once, one told its provider's words as its answer
/// fails, and never shows them; the other's answer is its own. Whose refusal
/// it was needn't be known.
#[tokio::test]
async fn a_providers_words_are_no_answer_beside_another_turn() {
    let mut refusal = week();
    refusal["known_by"] = known("No plan: pay.example");
    let one = json!({"refusal": refusal, "answered": true,
        "known_by": known("No plan: pay.example")});
    let unsure = json!({"known_by": known("No plan: pay.example")});
    for (refused, whose) in [(one, true), (unsure, false)] {
        let (models, _) = models(refused).await;
        let turns = Turns::at(Some(models));
        let answered = || Ok(PromptResponse::new(StopReason::EndTurn));
        let (first, second) = (turns.begin(), turns.begin());
        let mut words = Some("402 No plan: pay.example".to_string());
        let err = turns
            .ended(first, answered(), &mut words)
            .await
            .unwrap_err();
        assert_eq!(words, None, "withheld");
        assert_eq!(Failed::of(&err).is_some(), whose);
        let mut words = Some("The tide turns at six.".to_string());
        turns.ended(second, answered(), &mut words).await.unwrap();
        assert!(words.is_some());
    }
}

/// A bridge that can't be asked leaves the harness's own words.
#[tokio::test]
async fn models_that_dont_answer_leave_the_harness_s_words() {
    let turns = Turns::at(Some("http://127.0.0.1:1/model".into()));
    let failed = Err(sdk::Error::internal_error().data("turn failed"));
    let err = turns
        .ended(turns.begin(), failed, &mut None)
        .await
        .unwrap_err();
    assert_eq!(Failed::said(&err), "turn failed");
}
