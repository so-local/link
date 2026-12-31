//! A chat's message that joins a turn already running.

use super::*;

/// More looks at the harness, a second apart at most, than ten minutes hold.
const LOOKS: usize = 10 * 60;

/// What the chat is told of a message that joined a turn, when its harness
/// `runs` one there and has its answer after `looks`.
fn joined(name: &str, runs: bool, looks: usize) -> anyhow::Result<String> {
    use link_connection_contract::acp::fake::{self, Turn};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = link_test_kit::TempDir::new(name);
        let looked = std::sync::atomic::AtomicUsize::new(0);
        let harness = fake::serve_script(
            |_| Turn::Steered,
            move |_| match looked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < looks {
                true => Vec::new(),
                false => vec![link_connection_contract::Recovered {
                    thread: "chat:mainmainmain".into(),
                    text: "Built.".into(),
                    id: Some("9".into()),
                    ..Default::default()
                }],
            },
            |_| {},
        )
        .await;
        if runs {
            harness.harness.lock().unwrap().running = vec!["chat:mainmainmain".into()];
        }
        let chat = crate::chat::Chat::with(
            Fake::way_in_at(&dir, &harness.endpoint),
            "chat:mainmainmain".into(),
            crate::chat::Held::at(&dir.join("held.jsonl")),
            true,
        );
        let mut out = link_test_kit::io::ObservedOutput::default();
        let turn = chat.turn("Next", &mut out, std::future::pending());
        let whole = Duration::from_secs(2 * 60 * 60);
        tokio::time::timeout(whole, turn)
            .await
            .within("it waits without end")??;
        Ok(String::from_utf8(out.into_bytes()).unwrap())
    })
}

/// A message that joined a turn is answered once that turn ends, however
/// long it runs.
#[test]
fn a_joined_turn_is_waited_for_as_long_as_it_runs() {
    let shown = joined("chat-joined-long", true, LOOKS).unwrap();
    assert!(shown.contains("Built."), "{shown}");
}

/// A message that joined a turn gone on with after a crash is answered by
/// the answer that read it. The one before, which nobody waited for, is
/// shown first, under its heading, and is never taken for it.
#[test]
fn an_answer_from_before_a_joined_message_is_shown_apart() {
    use link_connection_contract::acp::fake::{self, Turn};
    let fake = Fake::new("chat-joined-apart", serde_json::json!([]));
    let kept = std::sync::Mutex::new((0, vec![("8", "Before.", true), ("9", "Yours.", false)]));
    let harness = fake.runtime.block_on(fake::serve_script(
        |_| Turn::Steered,
        move |asked| {
            let mut kept = kept.lock().unwrap();
            kept.1
                .retain(|(id, ..)| !asked.done.iter().any(|done| done == id));
            kept.0 += 1;
            // None yet as it's sent, then the first alone for a look.
            let come = [0, 0, 1].get(kept.0).copied().unwrap_or(usize::MAX);
            let recovered = kept.1.iter().take(come);
            recovered
                .map(|(id, text, unread)| link_connection_contract::Recovered {
                    thread: "chat:mainmainmain".into(),
                    text: text.to_string(),
                    id: Some(id.to_string()),
                    unread: *unread,
                    ..Default::default()
                })
                .collect()
        },
        |_| {},
    ));
    let chat = crate::chat::Chat::with(
        Fake::way_in_at(&fake.dir, &harness.endpoint),
        "chat:mainmainmain".into(),
        crate::chat::Held::at(&fake.dir.join("held.jsonl")),
        true,
    );
    let mut out = Vec::new();
    let said = chat.turn("Next", &mut out, std::future::pending());
    let said = fake.runtime.block_on(said).unwrap();
    assert_eq!(said, crate::chat::Said::Answered("Yours.".into()));
    let shown = String::from_utf8(out).unwrap();
    assert_eq!(shown, "While you were away:\nBefore.\n\nYours.\n");
    assert!(super::answers::handed(&fake, &chat).is_empty());
}

/// One whose turn ended with nothing for this chat is told so, though the record
/// of the turn it joined, whose own chat is gone, stays.
#[test]
fn a_joined_turn_that_ended_with_no_answer_is_said() {
    let err = joined("chat-joined-over", false, usize::MAX).unwrap_err();
    assert!(
        err.to_string().contains("where that turn was started"),
        "{err:#}"
    );
}
