//! Ctrl-C while an answer comes, and the answer of a turn that goes on.

use super::answers::handed;
use super::*;
use link_connection_contract::acp::fake::{self, Turn};

/// A harness that streams `slow` without end, joins a message sent
/// meanwhile to that turn, and keeps the turn's answer for a chat
/// once it's asked for (its caller went): `Both.`, as id 9.
pub(super) fn slow_harness(
    runtime: &tokio::runtime::Runtime,
    kept: Vec<(&'static str, &'static str)>,
) -> String {
    let kept = std::sync::Arc::new(std::sync::Mutex::new(kept));
    let joined = kept.clone();
    runtime
        .block_on(fake::serve_script(
            move |asked| {
                if asked.text != "slow" {
                    joined.lock().unwrap().push(("9", "Both."));
                    return Turn::Steered;
                }
                // The first piece, then nothing: a turn going on.
                Turn::Answer(Box::pin(futures_util::StreamExt::chain(
                    futures_util::stream::once(std::future::ready("Thinking".to_string())),
                    futures_util::stream::pending(),
                )))
            },
            move |asked| {
                let mut kept = kept.lock().unwrap();
                kept.retain(|(id, _)| !asked.done.iter().any(|done| done == id));
                kept.iter()
                    .map(|(id, text)| link_connection_contract::Recovered {
                        thread: "chat:mainmainmain".into(),
                        text: text.to_string(),
                        id: Some(id.to_string()),
                        ..Default::default()
                    })
                    .collect()
            },
            |_| {},
        ))
        .endpoint
}

/// The testing kit's output, observed while a chat writes to it, shows
/// an answer as a pipe does.
impl crate::chat::Screen for link_test_kit::io::ObservedOutput {}

/// Ctrl-C tells the harness to stop. Where the turn goes on all the same,
/// the person is told so, as much of the answer shown as came; the next
/// message, joining the turn still running, is answered by that turn's
/// answer once its harness keeps it.
#[test]
fn ctrl_c_says_a_turn_it_couldnt_stop_goes_on_and_the_next_message_is_answered() {
    let fake = Fake::new("chat-stop", serde_json::json!([]));
    // An answer kept before: not the joined turn's.
    let endpoint = slow_harness(&fake.runtime, vec![("8", "Old.")]);
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &endpoint),
        "chat:mainmainmain".into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let mut out = link_test_kit::io::ObservedOutput::default();
    let written = out.written();
    let said = fake
        .runtime
        .block_on(async {
            let stop = link_test_kit::eventually_async(
                "the first streamed fragment is displayed",
                std::time::Duration::from_secs(10),
                || *written.borrow() > 0,
            );
            chat.turn("slow", &mut out, stop).await
        })
        .unwrap();
    let crate::chat::Said::Stopped(told) = said else {
        panic!("{said:?}");
    };
    assert!(told.contains("It goes on for now"), "{told}");
    assert_eq!(
        String::from_utf8(out.into_bytes()).unwrap(),
        "Thinking\n\nStopping it. Press Ctrl-C again to stop waiting.\n\n"
    );
    let mut out = Vec::new();
    let said = fake
        .runtime
        .block_on(chat.turn("Next", &mut out, std::future::pending()))
        .unwrap();
    assert_eq!(said, crate::chat::Said::Answered("Both.".into()));
    assert_eq!(String::from_utf8(out).unwrap(), "Both.\n");
    // The one kept before comes at the next chat, once.
    assert_eq!(handed(&fake, &chat), ["Old."]);
    assert!(handed(&fake, &chat).is_empty());
}

/// What a chat says of a stop is no question: where a question goes to its
/// owner apart from the answer, it doesn't.
#[test]
fn a_slow_stop_is_told_and_never_asked() {
    #[derive(Default)]
    struct Apart {
        out: link_test_kit::io::ObservedOutput,
        asked: usize,
        told: Vec<String>,
    }
    impl std::io::Write for Apart {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.out.write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl crate::chat::Screen for Apart {
        fn ask(&mut self, _: &crate::chat::Asked) -> std::io::Result<()> {
            self.asked += 1;
            Ok(())
        }
        fn tell(&mut self, notice: &str) -> std::io::Result<()> {
            self.told.push(notice.into());
            Ok(())
        }
    }
    let fake = Fake::new("chat-stop-told", serde_json::json!([]));
    let endpoint = slow_harness(&fake.runtime, Vec::new());
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &endpoint),
        "chat:mainmainmain".into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let mut out = Apart::default();
    let written = out.out.written();
    let said = fake.runtime.block_on(async {
        let stop = link_test_kit::eventually_async(
            "the first streamed fragment is displayed",
            std::time::Duration::from_secs(10),
            || *written.borrow() > 0,
        );
        chat.turn("slow", &mut out, stop).await
    });
    assert!(matches!(said.unwrap(), crate::chat::Said::Stopped(_)));
    assert_eq!(out.asked, 0);
    let shown = String::from_utf8(out.out.into_bytes()).unwrap();
    // Beside the answer, so a script that reads one never takes it for it.
    assert!(!shown.contains("Stopping it."), "{shown}");
    assert_eq!(
        out.told,
        ["Stopping it. Press Ctrl-C again to stop waiting."]
    );
}

/// The answer of a turn a message joined stays kept until it's shown: a
/// chat that ends as it prints loses none.
#[test]
fn a_joined_turns_answer_is_kept_until_its_shown() {
    struct Gone;
    impl std::io::Write for Gone {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl crate::chat::Screen for Gone {}
    let fake = Fake::new("chat-joined-gone", serde_json::json!([]));
    let endpoint = slow_harness(&fake.runtime, Vec::new());
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &endpoint),
        "chat:mainmainmain".into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let mut gone = Gone;
    let said = chat.turn("Next", &mut gone, std::future::pending());
    assert!(fake.runtime.block_on(said).is_err());
    assert_eq!(handed(&fake, &chat), ["Both."]);
}

/// A harness that takes each message as `turn` says, and whether it was
/// told to stop.
fn told_to_stop(
    world: &Fake,
    turn: impl Fn(tokio::sync::watch::Receiver<bool>) -> Turn + Send + Sync + 'static,
) -> (
    crate::chat::Chat,
    fake::Fake,
    tokio::sync::watch::Receiver<bool>,
) {
    let (end, ended) = tokio::sync::watch::channel(false);
    let stopped = end.subscribe();
    let harness = world.runtime.block_on(fake::serve_script(
        move |_| turn(ended.clone()),
        |_| Vec::new(),
        move |seen| {
            if let fake::Seen::Stopping(_) = seen {
                end.send_replace(true);
            }
        },
    ));
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&world.dir, &harness.endpoint),
        "chat:mainmainmain".into(),
        crate::chat::Held::at(&world.dir.join("held.jsonl")),
        false,
    );
    (chat, harness, stopped)
}

/// Ctrl-C at a question on the side stops only the wait: the chat's own
/// turn, which it runs beside, goes on.
#[test]
fn ctrl_c_at_a_question_on_the_side_stops_no_turn() {
    let fake = Fake::new("ctrl-c-aside", serde_json::json!([]));
    let (chat, harness, stopped) =
        told_to_stop(&fake, |_| Turn::once(std::future::pending::<String>()));
    let prompted = harness.asked.clone();
    let mut out = Vec::new();
    let said = fake.runtime.block_on(async {
        let begun = link_test_kit::eventually_async("it's asked", Duration::from_secs(10), || {
            !prompted.lock().unwrap().is_empty()
        });
        chat.turn("/chat:ask Why?", &mut out, begun).await
    });
    let crate::chat::Said::Stopped(told) = said.unwrap() else {
        panic!("it was answered");
    };
    assert!(
        told.contains("nothing else in the chat was stopped"),
        "{told}"
    );
    assert!(!*stopped.borrow(), "the chat's turn was stopped");
}

/// A turn that ends with its answer as it's stopped shows it.
#[test]
fn an_answer_that_came_as_its_turn_was_stopped_is_shown() {
    let fake = Fake::new("ctrl-c-answered", serde_json::json!([]));
    let (chat, harness, _stopped) = told_to_stop(&fake, |mut ended| {
        Turn::once(async move {
            ended.wait_for(|over| *over).await.unwrap();
            "Both are done.".to_string()
        })
    });
    let prompted = harness.asked.clone();
    let mut out = Vec::new();
    let said = fake.runtime.block_on(async {
        let begun = link_test_kit::eventually_async("it's asked", Duration::from_secs(10), || {
            !prompted.lock().unwrap().is_empty()
        });
        chat.turn("Do both.", &mut out, begun).await
    });
    said.unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "Both are done.\n");
}

/// A second Ctrl-C ends the wait for a turn to stop at once.
#[test]
fn a_second_ctrl_c_stops_waiting_at_once() {
    let fake = Fake::new("ctrl-c-twice", serde_json::json!([]));
    let endpoint = slow_harness(&fake.runtime, Vec::new());
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &endpoint),
        "chat:mainmainmain".into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let mut out = Vec::new();
    let (press, mut twice) = tokio::sync::mpsc::channel(2);
    press.try_send(()).unwrap();
    press.try_send(()).unwrap();
    let said = fake
        .runtime
        .block_on(crate::chat::once(&chat, "slow", Some(&mut out), &mut twice))
        .unwrap();
    let told = said.err().unwrap();
    assert!(told.starts_with("Stopped waiting."), "{told}");
}
