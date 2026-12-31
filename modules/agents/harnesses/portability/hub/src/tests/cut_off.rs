//! What the next message says of a turn that everything stopped in.

use super::continuity::{archive, asking, history, personal};
use super::*;
use link_harness_contract::harness::{Settings, continuation::Context};

#[tokio::test]
async fn a_message_after_a_cut_off_call_says_its_outcome_is_unknown() {
    let thread = "chat:mainmainmain";
    let call = |status: &str| -> SessionUpdate {
        let kind = match status {
            "pending" => "tool_call",
            _ => "tool_call_update",
        };
        serde_json::from_value(serde_json::json!({
            "sessionUpdate": kind, "toolCallId": "t1", "title": "Send the report", "status": status
        }))
        .unwrap()
    };
    const CUT: &str = "cut off during \"Send the report\"";
    // What the harness said of the call before everything stopped.
    for (said, words) in [
        (&["pending"][..], Some(CUT)),
        (&["pending", "in_progress"], Some(CUT)),
        (&["pending", "completed"], None),
        (&[], Some("got no answer")),
    ] {
        let dir = temp("hub-cut-call");
        let asked = Asked::default();
        Context::configure(&dir, "example", &Settings::default()).unwrap();
        {
            let archive = archive(&dir);
            archive.admit(thread, &asking("one", None), false).unwrap();
            for status in said {
                archive.gather(thread, call(status)).unwrap();
            }
        }
        let at = served(personal(&dir, &asked, "example")).await;
        for (text, words) in [("two", words), ("three", None)] {
            say(&at, thread, text, Said::default()).await.1.unwrap();
            let sent = asked.lock().unwrap().last().unwrap().clone();
            assert!(sent.ends_with(text), "{sent}");
            assert_eq!(
                sent.contains("unknown"),
                words.is_some(),
                "{said:?}: {sent}"
            );
            assert!(words.is_none_or(|words| sent.contains(words)), "{sent}");
        }
    }
}

/// A message that itself failed, or that everything stopped in before its
/// harness said a word of it, leaves what it told to the next one.
#[tokio::test]
async fn a_message_that_failed_leaves_the_cut_off_call_to_the_next() {
    let thread = "chat:mainmainmain";
    let dir = temp("hub-cut-failed");
    let asked = Asked::default();
    Context::configure(&dir, "example", &Settings::default()).unwrap();
    {
        let archive = archive(&dir);
        archive.admit(thread, &asking("one", None), false).unwrap();
        let call = serde_json::json!({"sessionUpdate": "tool_call", "toolCallId": "t1",
            "title": "Pay the invoice", "status": "in_progress"});
        let call = serde_json::from_value(call).unwrap();
        archive.gather(thread, call).unwrap();
    }
    // Stopped as the next was kept.
    archive(&dir)
        .admit(thread, &asking("two", None), false)
        .unwrap();
    let at = served(personal(&dir, &asked, "example")).await;
    for (text, told) in [("fail", true), ("three", true), ("four", false)] {
        let answered = say(&at, thread, text, Said::default()).await.1;
        assert_eq!(answered.is_err(), text == "fail");
        let sent = asked.lock().unwrap().last().unwrap().clone();
        let says = sent.contains("cut off during \"Pay the invoice\"");
        assert_eq!(says, told, "{text}: {sent}");
    }
}

#[tokio::test]
async fn a_message_stopped_before_it_is_sent_leaves_its_history_to_the_next() {
    static STOP: Mutex<Option<Arc<Hub>>> = Mutex::new(None);
    let dir = temp("hub-stopped-import");
    let asked = Asked::default();
    let thread = "telegram:42";
    let mut hub = personal(&dir, &asked, "example");
    let archive = Arc::get_mut(&mut hub).unwrap().continuity.as_mut().unwrap();
    Arc::get_mut(archive).unwrap().append = |file, line| {
        // The owner stops it as it's being kept.
        if String::from_utf8_lossy(line).contains("stop me") {
            // What's supplied later holds these words too.
            if let Some(hub) = STOP.lock().unwrap().take() {
                hub.cancel("telegram:42");
            }
        }
        std::io::Write::write_all(file, line)
    };
    let import = asp::State {
        sessions: Some(vec![history(thread)]),
        ..Default::default()
    };
    hub.import(import).await.unwrap();
    *STOP.lock().unwrap() = Some(hub.clone());
    let at = served(hub).await;
    say(&at, thread, "stop me", Said::default())
        .await
        .1
        .unwrap();
    say(&at, thread, "go on", Said::default()).await.1.unwrap();
    let asked = asked.lock().unwrap();
    assert!(!asked.iter().any(|asked| asked.ends_with("stop me")));
    assert!(asked.last().unwrap().contains("green replaces blue"));
}
