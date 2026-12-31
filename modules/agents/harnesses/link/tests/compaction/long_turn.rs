//! A turn of many rounds, far larger than its window: the window holds, and
//! what leaves it is summarized or said to have left, never dropped in
//! silence.

use super::*;

const ROUNDS: usize = 40;
/// What the window holds of the conversation, in tokens.
const FULL: usize = 1_000;

/// A model that searches every round it may, and answers a summary as
/// `summary`.
fn searching(summary: &str) -> common::Model {
    common::model(common::scripted(&format!(
        r#"
otherwise = "Answer {{n}}"

[[rules]]
when = "[Link: everything above"
say = "{summary}"

[[rules]]
when = "Build the shed"
tool = "^notepad__search$"
arguments = {{ text = "anything" }}
again = true
say = "Built."
no_tool = "Built."

[usage]
input = 30
output = 5
costs = false
"#
    )))
}

async fn building(name: &str, own: &str, summary: &str) -> (World, Thread) {
    let (url, _) = fake_notepad_saying(&format!("Found <{{n}}>. {}", "word ".repeat(40))).await;
    let model = searching(summary);
    let at = model.url();
    let world = world_at(
        TempDir::new(name),
        model,
        at,
        &format!("[turns]\nrounds = {ROUNDS}\n[window]\nsave_notes = false\n{own}"),
        vec![("LNK_TOOL_NOTEPAD".into(), url)],
        Some(FULL),
        "fake",
        false,
    )
    .await;
    (world, Thread::new("telegram:42").unwrap())
}

impl World {
    async fn told(&self, thread: &Thread, text: &str) -> String {
        let (pieces, _heard) = tokio::sync::mpsc::channel(1024);
        let answer = self.harness.turn(&self.agent, thread, text, pieces);
        answer.await.unwrap().text
    }
}

/// The conversation `request` sent, without its instructions.
fn sent(request: &Value) -> String {
    let messages = request["messages"].as_array().unwrap().iter();
    let said = messages.filter(|m| m["role"] != "system");
    said.map(|m| m["content"].as_str().unwrap_or_default().to_string() + "\n")
        .collect()
}

/// Each tool's answer in `request` follows its call.
fn calls_whole(request: &Value) -> bool {
    let messages = request["messages"].as_array().unwrap();
    let called = |id: &Value, before: usize| {
        messages[..before]
            .iter()
            .filter_map(|m| m["tool_calls"].as_array())
            .flatten()
            .any(|call| call["id"] == *id)
    };
    (messages.iter().enumerate()).all(|(i, m)| m["role"] != "tool" || called(&m["tool_call_id"], i))
}

/// Every request of a turn far larger than its window fits the window, and
/// holds the message it answers. All that left is in a summary's request,
/// and the turn after starts with the summary of it.
#[tokio::test]
async fn a_turn_larger_than_its_window_is_summarized_as_it_goes() {
    let (world, thread) = building("long-turn", "", "The shed so far.").await;
    let told = world.told(&thread, "Build the shed.").await;
    assert!(told.starts_with("Answer "), "{told}");
    let asked = world.asked();
    let (summaries, rounds): (Vec<_>, Vec<_>) = asked.iter().partition(|asked| summarizing(asked));
    assert_eq!(rounds.len(), ROUNDS + 1);
    for asked in &rounds {
        let sent = sent(asked);
        assert!(sent.contains("Build the shed."), "{sent}");
        assert!(sent.len() / 4 <= FULL + FULL / 10, "{} bytes", sent.len());
        assert!(calls_whole(asked));
    }
    // It moves by about half the window at a time, so the prompts in
    // between start the same, for the provider's cache.
    assert!((2..=8).contains(&summaries.len()), "{}", summaries.len());
    assert!(summaries.iter().all(|asked| calls_whole(asked)));
    let last = sent(rounds.last().unwrap());
    assert!(last.contains("The shed so far."), "{last}");
    for n in 1..=ROUNDS {
        let found = format!("Found <{n}>.");
        assert!(
            last.contains(&found) || summaries.iter().any(|asked| sent(asked).contains(&found)),
            "{found} left in silence"
        );
    }
    // What the turn after is asked with.
    world.told(&thread, "Now commit it.").await;
    let after = world.asked().split_off(asked.len());
    let answered = after.iter().find(|asked| !summarizing(asked)).unwrap();
    let after = sent(answered);
    assert!(after.contains("The shed so far."), "{after}");
    assert!(
        after.contains("Build the shed.") && after.contains("Now commit it."),
        "{after}"
    );
}

/// A file written once is still named after many summaries that forget it,
/// so the agent knows where to look.
#[tokio::test]
async fn a_summary_that_forgets_a_file_still_names_it() {
    let (url, _) = fake_notepad_saying(&format!("Found. {}", "word ".repeat(40))).await;
    let model = common::model(common::scripted(
        r#"
otherwise = "Noted."

[[rules]]
when = "[Link: everything above"
say = "A trip was planned."

[[rules]]
when = "It's settled"
tool = "^file__write$"
arguments = { file_path = "memory/trip.md", content = "The hotel is booked." }
say = "Written."
no_tool = "No tool."

[usage]
input = 30
output = 5
costs = false
"#,
    ));
    let at = model.url();
    let world = world_at(
        TempDir::new("named-file"),
        model,
        at,
        "[window]\nsave_notes = false\n",
        vec![("LNK_TOOL_FILE".into(), url)],
        Some(FULL),
        "fake",
        false,
    )
    .await;
    let thread = Thread::new("telegram:42").unwrap();
    world.told(&thread, "It's settled: the first hotel.").await;
    let mut asked = 0;
    for _ in 0..12 {
        world.told(&thread, &"More words. ".repeat(100)).await;
        asked = world.asked().iter().filter(|a| summarizing(a)).count();
    }
    assert!(asked >= 2, "{asked} summaries");
    world.told(&thread, "Which hotel?").await;
    let asked = world.asked();
    let last = asked.iter().rfind(|asked| !summarizing(asked)).unwrap();
    let last = sent(last);
    assert!(last.contains("A trip was planned."), "{last}");
    assert!(!last.contains("the first hotel"), "{last}");
    assert!(last.contains("- memory/trip.md"), "{last}");
}

/// Messages that each take over half the window, with calls between them:
/// each is in what a summary was asked of, or still in the window.
#[tokio::test]
async fn every_large_message_reaches_a_summary() {
    let (url, _) = fake_notepad_saying(&format!("Found. {}", "word ".repeat(200))).await;
    let model = common::model(common::scripted(
        r#"
otherwise = "Noted."

[[rules]]
when = "[Link: everything above"
say = "What was said."

[[rules]]
when = "Passage"
tool = "^notepad__search$"
arguments = { text = "it" }
say = "Noted."
no_tool = "No tool."

[usage]
input = 30
output = 5
costs = false
"#,
    ));
    let at = model.url();
    let world = world_at(
        TempDir::new("large-messages"),
        model,
        at,
        "",
        vec![("LNK_TOOL_NOTEPAD".into(), url)],
        Some(FULL),
        "fake",
        false,
    )
    .await;
    let thread = Thread::new("telegram:42").unwrap();
    for n in 1..=5 {
        let passage = format!("Passage <{n}> begins. {}", "word ".repeat(460));
        world.told(&thread, &passage).await;
    }
    let asked = world.asked();
    let sizes: Vec<_> = asked
        .iter()
        .map(|a| (summarizing(a), sent(a).len() / 4))
        .collect();
    let last = sent(asked.iter().rfind(|asked| !summarizing(asked)).unwrap());
    let lost: Vec<usize> = (1..=5)
        .filter(|n| {
            let begins = format!("Passage <{n}> begins.");
            let reached = |a: &Value| summarizing(a) && sent(a).contains(&begins);
            !last.contains(&begins) && !asked.iter().any(reached)
        })
        .collect();
    assert!(lost.is_empty(), "{lost:?} left in silence: {sizes:?}");
}

/// Where no summary comes, each prompt says that some of it left.
#[tokio::test]
async fn what_leaves_with_no_summary_is_said_to() {
    let (world, thread) = building("long-turn-unsummarized", "", "").await;
    world.told(&thread, "Build the shed.").await;
    let last = world.asked().pop().unwrap();
    let last = sent(&last);
    assert!(!last.contains("Found <1>."));
    assert!(last.contains("left your window with no summary"), "{last}");
    assert!(last.contains("Build the shed."), "{last}");
}

/// A turn toward a goal ends within a request of the goal's tokens, saying
/// why, however many rounds it may still make. A message about something
/// else is answered whole, though the goal has none left.
#[tokio::test]
async fn a_goals_turn_ends_at_its_tokens() {
    let own = "[goals]\ntokens = 1000\n";
    let (world, thread) = building("long-turn-goal", own, "The shed so far.").await;
    let told = world.told(&thread, "/goal Build the shed").await;
    // Each request counts 35.
    let asked = world.asked().len();
    assert_eq!(asked, 1_000usize.div_ceil(35), "{told}");
    assert!(told.contains("[goals] tokens"), "{told}");
    let told = world.told(&thread, "Build the shed, never mind why.").await;
    assert!(!told.contains("[goals] tokens"), "{told}");
    let since = world.asked().split_off(asked);
    let rounds = since.iter().filter(|asked| !summarizing(asked)).count();
    assert_eq!(rounds, ROUNDS + 1);
}
