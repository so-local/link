//! A stop that found nothing to end, and what counts as something.

use super::*;

/// Nothing ran and nothing waited, by its harness's word.
fn idle(told: &Stopping) -> Heard {
    Heard {
        ended: true,
        erased: told.news.deleting,
        idle: true,
        ..Heard::default()
    }
}

const NOTHING: &str = "Nothing to stop: no answer is being written here.";

/// A stop that found nothing to end says so, and one that ended a question
/// or a message kept for later says it did.
#[tokio::test]
async fn an_idle_stop_says_nothing_was_running() {
    let here = Here::new("work-idle").await;
    here.is(|harness| harness.heard = Some(idle));
    assert_eq!(here.told("/stop").await, NOTHING);
    let _asked = here.question();
    assert_eq!(here.told("/stop").await, "Stopped.");
    assert_eq!(here.told("/stop").await, NOTHING);

    let still = "It's still paused: /work resume goes on";
    here.told("/work pause").await;
    here.asks("do W").await;
    assert_eq!(here.told("/stop").await, format!("Stopped. {still}"));
    let nothing = NOTHING.trim_end_matches('.');
    assert_eq!(here.told("/stop").await, format!("{nothing}. {still}"));
    here.told("/work resume").await;
    assert!(
        here.prompts().iter().all(|asked| asked.text != "do W"
            || asked.said.stops.as_ref().is_some_and(|news| news.paused))
    );

    here.is(|harness| harness.name = "codex".into());
    assert_eq!(
        here.told("/stop").await,
        format!(
            "{nothing}. Anything it left running in the background goes on until lnk agent stop \
             --agent work"
        )
    );
}

/// Its harness being down, nobody can say what it was at: it may have gone
/// down in the middle of an answer.
#[tokio::test]
async fn a_stop_with_no_harness_up_says_it_isnt_running() {
    let mut here = Here::new("work-idle-down").await;
    here.bridge.endpoint = format!("unix:{}", here._dir.join("none.sock").display());
    assert_eq!(
        here.told("/stop").await,
        "Stopped. The agent isn't running now, and it won't go on with what you asked before this."
    );
}

/// A message its chat's queue still held as the stop came was ended by it.
#[tokio::test]
async fn a_stop_that_ends_a_message_in_the_queue_says_so() {
    let here = Here::new("work-idle-queue").await;
    here.is(|harness| harness.heard = Some(idle));
    for (texts, words) in [
        (vec!["do W", "/stop"], "Stopped."),
        (vec!["/stop"], NOTHING),
    ] {
        let (queue, messages) = crate::queue::<Said>(&here.bridge);
        for text in texts {
            queue.push(Said::direct(Some(text)));
        }
        drop(queue);
        let said = Mutex::new(Vec::new());
        let answer = async |message: Arc<Said>| {
            let answer = here.asks(message.text().unwrap()).await;
            said.lock().unwrap().push(answer);
            Ok(())
        };
        crate::per_thread(messages, answer, |_, _| std::future::ready(Ok(()))).await;
        let said = said.into_inner().unwrap();
        assert!(said.iter().any(|one| one == words), "{said:?}");
    }
}
