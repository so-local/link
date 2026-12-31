//! A conversation always goes on: however long it is, whatever its agent
//! remembers now, and with nothing said before it was cleared.

use super::*;
use link_harness_contract::asp::forms::{By, Message, Note, Session};
use link_harness_contract::harness::{Settings, continuation::Context};

const THREAD: &str = "chat:mainmainmain";

/// The harness runs, its agent remembering `memory`, while `during` talks
/// to it, and then stops.
fn runs<T>(
    dir: &std::path::Path,
    asked: &Asked,
    memory: &str,
    during: impl AsyncFnOnce(Arc<Hub>, String) -> T,
) -> T {
    runs_offering(dir, asked, memory, &["clear", "compact"], during)
}

/// [`runs`], the harness offering the commands `offers`.
fn runs_offering<T>(
    dir: &std::path::Path,
    asked: &Asked,
    memory: &str,
    offers: &'static [&'static str],
    during: impl AsyncFnOnce(Arc<Hub>, String) -> T,
) -> T {
    runs_remembering(dir, asked, vec![note("link", memory)], offers, during)
}

fn note(source: &str, text: &str) -> Note {
    Note {
        source: Some(source.into()),
        path: "memory/notes.md".into(),
        text: text.into(),
        deleted: false,
    }
}

/// [`runs_offering`], its agent remembering all of `notes`.
fn runs_remembering<T>(
    dir: &std::path::Path,
    asked: &Asked,
    notes: Vec<Note>,
    offers: &'static [&'static str],
    during: impl AsyncFnOnce(Arc<Hub>, String) -> T,
) -> T {
    let settings = Settings {
        remembered: Some(notes),
        ..Settings::default()
    };
    Context::configure(dir, "example", &settings).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let ended = runtime.block_on(async {
        let first = 1 + asked.lock().unwrap().len();
        let kept = asked.clone();
        let start = move || fake_options(kept.clone(), first, true, None, false, false, offers);
        let hub = hub_on(dir, Tools::default(), start).0;
        let hub = hub.with_controls(&["help"]);
        // As OpenClaw, the one that offers it here.
        let hub = match offers.contains(&"new") {
            true => hub.with_words_after_a_reset(),
            false => hub,
        };
        let hub = hub.with_continuity(dir).unwrap();
        let at = served(hub.clone()).await;
        during(hub, at).await
    });
    runtime.shutdown_timeout(Duration::from_secs(5));
    ended
}

/// Says `text`, which is answered: what the person read, and what the
/// harness was sent.
async fn told(at: &str, asked: &Asked, text: &str) -> (Heard, String) {
    let (heard, answered) = say(at, THREAD, text, Said::default()).await;
    answered.unwrap();
    let sent = asked.lock().unwrap().last().unwrap().clone();
    let (_, sent) = sent.split_once(": ").unwrap();
    (heard, sent.to_string())
}

/// More than is ever given of a conversation, each message numbered.
fn long() -> Vec<String> {
    (0..40)
        .map(|n| format!("n{n} {}", "x".repeat(1000)))
        .collect()
}

fn session(said: &[String]) -> Session {
    let messages: Vec<_> = said
        .iter()
        .map(|text| Message {
            by: By::User,
            text: text.clone(),
        })
        .collect();
    Session::of_messages(THREAD.into(), None, &messages)
}

async fn brought(hub: &Hub, session: Session) {
    let state = asp::State {
        sessions: Some(vec![session]),
        ..Default::default()
    };
    hub.import(state).await.unwrap();
}

/// A harness that has the conversation is told only what's remembered now,
/// once.
#[test]
fn a_long_conversation_goes_on_when_what_is_remembered_changes() {
    let (dir, asked) = (temp("hub-goes-on-memory"), Asked::default());
    runs(&dir, &asked, "likes tea", async |_, at| {
        for text in long() {
            told(&at, &asked, &text).await;
        }
    });
    runs(&dir, &asked, "likes coffee", async |_, at| {
        let (heard, sent) = told(&at, &asked, "go on").await;
        assert!(sent.contains("likes coffee") && sent.ends_with("go on"));
        assert!(!sent.contains("likes tea") && !sent.contains("n39 "));
        assert_eq!(heard.pieces.len(), 1, "nothing was left out to say");
        assert_eq!(told(&at, &asked, "and on").await.1, "and on");
    });
}

/// One brought back from another harness goes on with what fits of it, and
/// the person is told what was left out, once.
#[test]
fn a_long_conversation_brought_back_goes_on_with_what_fits() {
    let (dir, asked) = (temp("hub-goes-on-switch"), Asked::default());
    runs(&dir, &asked, "likes tea", async |hub, at| {
        brought(&hub, session(&long())).await;
        let (heard, sent) = told(&at, &asked, "go on").await;
        assert!(sent.contains("likes tea") && sent.contains("n39 "));
        assert!(!sent.contains("n0 "), "the oldest is left out");
        let left = (0..40)
            .filter(|n| !sent.contains(&format!("n{n} ")))
            .count();
        let said = format!("your {left} oldest messages");
        assert!(heard.pieces[0].contains(&said), "{:?}", heard.pieces[0]);
        let (heard, sent) = told(&at, &asked, "and on").await;
        assert_eq!((heard.pieces.len(), sent.as_str()), (1, "and on"));
    });
}

/// One long message doesn't take the rest of what the person said with it.
#[test]
fn a_long_last_message_leaves_room_for_the_others() {
    let (dir, asked) = (temp("hub-goes-on-pasted"), Asked::default());
    let pasted = format!("a LOG: {} what BROKE?", "z".repeat(60_000));
    let said = ["ship the INVOICE".to_string(), "in green".into(), pasted];
    runs(&dir, &asked, "likes tea", async |hub, at| {
        brought(&hub, session(&said)).await;
        let (heard, sent) = told(&at, &asked, "go on").await;
        for kept in ["ship the INVOICE", "in green", "a LOG: ", " what BROKE?"] {
            assert!(sent.contains(kept), "without {kept:?}");
        }
        assert!(sent.len() < 33_000, "{} bytes", sent.len());
        let told = "only the beginning and end of 1 long message";
        assert!(heard.pieces[0].contains(told), "{:?}", heard.pieces);
    });
}

/// A command reaches a harness as one, and leaves what the harness is owed
/// to the next message.
#[test]
fn a_command_goes_through_before_the_history_is_given() {
    let (dir, asked) = (temp("hub-goes-on-command"), Asked::default());
    runs(&dir, &asked, "likes tea", async |hub, at| {
        brought(&hub, session(&long())).await;
        let (heard, sent) = told(&at, &asked, "/compact").await;
        assert_eq!((heard.pieces.len(), sent.as_str()), (1, "/compact"));
        let (_, sent) = told(&at, &asked, "go on").await;
        assert!(sent.contains("n39 ") && sent.contains("likes tea"));
        assert!(!sent.contains("/compact"), "typed to the harness alone");
    });
}

/// What was said before a conversation was cleared is never given again:
/// not once it's remembered otherwise, nor to another harness.
#[test]
fn a_cleared_conversation_stays_cleared() {
    let (dir, asked) = (temp("hub-goes-on-cleared"), Asked::default());
    let kept = runs(&dir, &asked, "likes tea", async |hub, at| {
        told(&at, &asked, "my SECRET is 42").await;
        assert_eq!(told(&at, &asked, "/new").await.1, "/clear");
        let (_, sent) = told(&at, &asked, "fresh start").await;
        assert!(sent.contains("likes tea"), "it was cleared with the rest");
        let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
            .await
            .unwrap();
        exported.state.sessions.unwrap().remove(0)
    });
    runs(&dir, &asked, "likes coffee", async |_, at| {
        let (_, sent) = told(&at, &asked, "go on").await;
        assert!(!sent.contains("SECRET"), "{sent}");
    });
    // The chat's own record is whole.
    assert!(format!("{kept:?}").contains("SECRET"));
    let (dir, asked) = (temp("hub-goes-on-cleared-there"), Asked::default());
    runs(&dir, &asked, "likes tea", async |hub, at| {
        brought(&hub, kept).await;
        let (_, sent) = told(&at, &asked, "go on").await;
        assert!(sent.contains("fresh start"), "{sent}");
        assert!(!sent.contains("SECRET"), "{sent}");
    });
}

/// One cleared before its history was given is owed none of it.
#[test]
fn a_conversation_cleared_as_it_comes_begins_anew() {
    let (dir, asked) = (temp("hub-goes-on-cleared-first"), Asked::default());
    runs(&dir, &asked, "likes tea", async |hub, at| {
        brought(&hub, session(&long())).await;
        assert_eq!(told(&at, &asked, "/clear").await.1, "/clear");
        let (heard, sent) = told(&at, &asked, "hello").await;
        assert!(!sent.contains("n39 ") && sent.contains("likes tea"));
        assert_eq!(heard.pieces.len(), 1);
    });
}

/// However much its agent remembers, a chat goes on with what fits of it,
/// and says once that there's more, and where.
#[test]
fn an_agent_that_remembers_more_than_fits_goes_on() {
    let (dir, asked) = (temp("hub-goes-on-much"), Asked::default());
    let remembering = |own: &str| {
        let days = (0..330).map(|day| Note {
            path: format!("memory/{day}.md"),
            ..note("openclaw", &format!("d{day} {}", "y".repeat(2000)))
        });
        std::iter::once(note("link", own)).chain(days).collect()
    };
    let said = "lnk agent notepad show";
    runs_remembering(
        &dir,
        &asked,
        remembering("likes tea"),
        &[],
        async |hub, at| {
            brought(&hub, session(&["ship the INVOICE".into()])).await;
            let (heard, sent) = told(&at, &asked, "go on").await;
            assert!(sent.len() < 33_000, "{} bytes", sent.len());
            assert!(sent.contains("likes tea") && sent.contains("d0 "), "{sent}");
            assert!(sent.contains("ship the INVOICE") && sent.contains(said));
            assert!(heard.pieces[0].contains(said), "{:?}", heard.pieces);
            let (heard, sent) = told(&at, &asked, "and on").await;
            assert_eq!((heard.pieces.len(), sent.as_str()), (1, "and on"));
        },
    );
    // Changed, it's given again, and nothing more is said of it.
    runs_remembering(
        &dir,
        &asked,
        remembering("likes coffee"),
        &[],
        async |_, at| {
            let (heard, sent) = told(&at, &asked, "go on").await;
            assert!(sent.len() < 33_000 && sent.contains("likes coffee"));
            assert_eq!(heard.pieces.len(), 1);
        },
    );
}

/// Whichever of its names a harness has for it: Hermes offers `/reset` alone.
#[test]
fn every_name_clears_a_harness_that_knows_only_reset() {
    for typed in ["/reset", "/new", "/clear", "/chat:reset"] {
        let (dir, asked) = (temp("hub-goes-on-reset"), Asked::default());
        let kept = runs_offering(&dir, &asked, "", &["reset"], async |hub, at| {
            told(&at, &asked, "my SECRET is 42").await;
            assert_eq!(told(&at, &asked, typed).await.1, "/reset");
            told(&at, &asked, "fresh start").await;
            let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
                .await
                .unwrap();
            exported.state.sessions.unwrap().remove(0)
        });
        let (dir, asked) = (temp("hub-goes-on-reset-there"), Asked::default());
        runs(&dir, &asked, "", async |hub, at| {
            brought(&hub, kept).await;
            let (_, sent) = told(&at, &asked, "go on").await;
            assert!(sent.contains("fresh start"), "{sent}");
            assert!(!sent.contains("SECRET"), "{typed}: {sent}");
        });
    }
}

/// A skill's command asks the model something, so it's a message like any
/// other, and so is one of Link's that carries one. Only what controls the
/// harness is left out of what the next one is given.
#[test]
fn a_command_that_asks_the_model_something_is_a_message() {
    let (dir, asked) = (temp("hub-goes-on-skill"), Asked::default());
    let offers = &["review", "help", "steer", "status"];
    let kept = runs_offering(&dir, &asked, "", offers, async |hub, at| {
        brought(&hub, session(&["ship it by FRIDAY".into()])).await;
        let (_, sent) = told(&at, &asked, "/review the INVOICE").await;
        assert_eq!(sent, "/review the INVOICE", "it's a command to the harness");
        told(&at, &asked, "/chat:steer use GREEN").await;
        told(&at, &asked, "/help me").await;
        told(&at, &asked, "/status now").await;
        // What waited for a message that can hold it.
        assert!(told(&at, &asked, "go on").await.1.contains("FRIDAY"));
        let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
            .await
            .unwrap();
        exported.state.sessions.unwrap().remove(0)
    });
    let (dir, asked) = (temp("hub-goes-on-skill-there"), Asked::default());
    runs(&dir, &asked, "", async |hub, at| {
        brought(&hub, kept).await;
        let (_, sent) = told(&at, &asked, "and on").await;
        for said in [
            "FRIDAY",
            "/review the INVOICE",
            "echo: /review",
            "use GREEN",
        ] {
            assert!(sent.contains(said), "without {said:?}: {sent}");
        }
        for control in ["/help me", "/status now"] {
            assert!(!sent.contains(control), "{sent}");
        }
    });
}

/// One that asks something goes to a harness that hasn't the history yet, so
/// the person hears that it's answered without it.
#[test]
fn a_skill_answered_without_the_history_says_so() {
    let (dir, asked) = (temp("hub-goes-on-skill-first"), Asked::default());
    let offers = &["review", "help"];
    runs_offering(&dir, &asked, "likes tea", offers, async |hub, at| {
        brought(&hub, session(&["the INVOICE is wrong".into()])).await;
        let without = "without what was said before";
        let (heard, _) = told(&at, &asked, "/review the INVOICE").await;
        assert!(heard.pieces[0].contains(without), "{:?}", heard.pieces);
        let (heard, _) = told(&at, &asked, "/help").await;
        assert_eq!(heard.pieces.len(), 1, "it asks nothing of the history");
        assert!(told(&at, &asked, "go on").await.1.contains("is wrong"));
        let (heard, _) = told(&at, &asked, "/review it again").await;
        assert_eq!(heard.pieces.len(), 1, "it has the history now");
    });
    // It has the conversation, and lacks only what's remembered now.
    runs_offering(&dir, &asked, "likes coffee", offers, async |_, at| {
        let (heard, _) = told(&at, &asked, "/review it").await;
        assert_eq!(heard.pieces.len(), 1);
    });
}

/// A command can't be told that a call before it was cut off, so the message
/// after it is, once, though the hub started again in between.
#[test]
fn a_cut_off_call_is_told_after_the_commands_that_could_not_be() {
    let (dir, asked) = (temp("hub-goes-on-cut"), Asked::default());
    let offers = &["compact", "review"];
    // Its folder made, and everything stopped during a call.
    runs(&dir, &asked, "", async |_, _| ());
    {
        let archive = super::continuity::archive(&dir);
        let asking = super::continuity::asking("one", None);
        archive.admit(THREAD, &asking, false).unwrap();
        let call = serde_json::json!({
            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Send the report",
            "status": "in_progress"
        });
        let call = serde_json::from_value(call).unwrap();
        archive.gather(THREAD, call).unwrap();
    }
    runs_offering(&dir, &asked, "", offers, async |_, at| {
        assert_eq!(told(&at, &asked, "/compact").await.1, "/compact");
        assert_eq!(told(&at, &asked, "/review it").await.1, "/review it");
    });
    runs_offering(&dir, &asked, "", offers, async |_, at| {
        let (_, sent) = told(&at, &asked, "go on").await;
        assert!(
            sent.contains("cut off during \"Send the report\""),
            "{sent}"
        );
        assert_eq!(told(&at, &asked, "and on").await.1, "and on");
    });
}

/// What's typed after a command that clears is a message where the harness
/// answers it as one, and the next harness is given both.
#[test]
fn words_after_a_reset_are_a_message_where_the_harness_takes_them() {
    for (offers, takes) in [(&["new", "reset"][..], true), (&["clear"], false)] {
        let (dir, asked) = (temp("hub-goes-on-new-words"), Asked::default());
        let kept = runs_offering(&dir, &asked, "", offers, async |hub, at| {
            told(&at, &asked, "my SECRET is 42").await;
            told(&at, &asked, "/new fix the INVOICE").await;
            let exported = exported_whole(&hub, vec![asp::Kind::Sessions])
                .await
                .unwrap();
            exported.state.sessions.unwrap().remove(0)
        });
        let (dir, asked) = (temp("hub-goes-on-new-words-there"), Asked::default());
        runs(&dir, &asked, "", async |hub, at| {
            brought(&hub, kept).await;
            let (_, sent) = told(&at, &asked, "go on").await;
            assert!(!sent.contains("SECRET"), "{sent}");
            assert_eq!(sent.contains("\"fix the INVOICE\""), takes, "{sent}");
            assert_eq!(sent.contains("echo: /new fix the INVOICE"), takes, "{sent}");
        });
    }
}
