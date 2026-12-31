//! A summary that fails, or stops before its end.

use super::*;

/// A summary that fails is asked for once in a turn, however many rounds
/// of calls the turn makes; the next turn asks again.
#[tokio::test]
async fn a_failed_summary_is_asked_for_once_a_turn() {
    let (url, _calls) = fake_notepad().await;
    let root = TempDir::new("compaction-failed-once");
    let asked = common::model(common::scripted(
        r#"
otherwise = "Answer {n}"

[[rules]]
when = "[Link: everything above"
say = ""

[[rules]]
when = "Search on"
tool = "^notepad__search$"
arguments = { text = "anything" }
again = true
say = "Answer at last."
no_tool = "Answer at last."

[usage]
input = 30
output = 5
costs = false
"#,
    ));
    let asked_url = asked.url();
    let world = world_at(
        root,
        asked,
        asked_url,
        "",
        vec![("LNK_TOOL_NOTEPAD".into(), url)],
        Some(600),
        "fake",
        false,
    )
    .await;
    let thread = Thread::new("telegram:42").unwrap();
    world.say(&thread, 1, 12).await;
    for _ in 0..2 {
        let before = world.asked().len();
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let searching = format!("Search on {}", "word ".repeat(80));
        let answer = world
            .harness
            .turn(&world.agent, &thread, &searching, pieces);
        assert!(answer.await.unwrap().text.starts_with("Answer "));
        let turn = world.asked().split_off(before);
        assert!(turn.len() > 8, "{} requests", turn.len());
        assert_eq!(turn.iter().filter(|asked| summarizing(asked)).count(), 1);
    }
}

/// A summary its limit cut is no summary: what it would have covered
/// stays unsummarized, for the next turn to ask again.
#[tokio::test]
async fn a_summary_cut_short_is_not_kept() {
    let summaries_asked = Arc::new(Mutex::new(0usize));
    let app = Router::new()
        .route(
            "/{*any}",
            post(
                |State(asked): State<Arc<Mutex<usize>>>, Json(body): Json<Value>| async move {
                    let (text, ended) = match summarizing(&body) {
                        true => {
                            *asked.lock().unwrap() += 1;
                            ("Summary, up to h", "length")
                        }
                        false => ("Answer whole", "stop"),
                    };
                    let event = json!({"choices": [{"index": 0, "delta": {"content": text},
                    "finish_reason": ended}]});
                    let body = format!("data: {event}\n\ndata: [DONE]\n\n");
                    ([("content-type", "text/event-stream")], body).into_response()
                },
            ),
        )
        .with_state(summaries_asked.clone());
    let url = format!("http://127.0.0.1:{}/v1", common::serve(app).await);
    let world = world_at(
        TempDir::new("compaction-cut-short"),
        common::model(common::Script::default()),
        url,
        "",
        vec![],
        Some(4000),
        "fake",
        false,
    )
    .await;
    let thread = Thread::new("telegram:42").unwrap();
    world.say(&thread, 1, 40).await;
    // Each is paid for: after two, it waits for the conversation to grow.
    let asked = *summaries_asked.lock().unwrap();
    assert!((2..=5).contains(&asked), "{asked} summaries in 40 turns");
    assert!(summaries(&world.folder("telegram-42")).is_empty());
}
