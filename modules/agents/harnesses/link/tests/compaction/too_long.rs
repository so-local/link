//! A model that takes less than Link reckoned: the prompt it refuses as too
//! long is asked again once, without its older half.

use super::*;
use axum::http::StatusCode;

/// How the stand-in refuses a prompt past what it takes.
#[derive(Clone, Copy, PartialEq)]
enum Refuses {
    /// As more tokens than its window.
    Tokens,
    /// As more bytes than it takes in one request.
    Bytes,
}

/// A model that takes `takes` bytes of a conversation's words, and what it
/// was asked: each request, and whether it was refused.
#[derive(Clone)]
struct Takes {
    takes: Arc<Mutex<usize>>,
    refuses: Refuses,
    /// Whether it answers a summary.
    summarizes: bool,
    /// Whether it saves a note before a summary that may.
    notes: bool,
    /// The calls it makes of a message that says to search, one a round.
    searches: usize,
    asked: Arc<Mutex<Vec<(Value, bool)>>>,
}

/// The bytes of `request`'s conversation, without its instructions.
fn words(request: &Value) -> usize {
    let messages = request["messages"].as_array().unwrap().iter();
    messages
        .filter(|m| m["role"] != "system")
        .map(|m| m["content"].as_str().map_or(0, str::len))
        .sum()
}

impl Takes {
    fn new(takes: usize, refuses: Refuses) -> Self {
        Self {
            takes: Arc::new(Mutex::new(takes)),
            refuses,
            summarizes: true,
            notes: false,
            searches: 3,
            asked: Arc::default(),
        }
    }

    fn takes(&self, takes: usize) {
        *self.takes.lock().unwrap() = takes;
    }

    /// Its address.
    async fn serve(&self) -> String {
        let app = Router::new()
            .route("/{*any}", post(Self::answer))
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(self.clone());
        format!("http://127.0.0.1:{}/v1", common::serve(app).await)
    }

    async fn answer(State(this): State<Self>, Json(body): Json<Value>) -> axum::response::Response {
        let refused = words(&body) > *this.takes.lock().unwrap();
        this.asked.lock().unwrap().push((body.clone(), refused));
        if refused {
            return match this.refuses {
                Refuses::Tokens => {
                    let why =
                        json!({"error": {"message": "prompt is too long: 9 tokens > 8 maximum"}});
                    (StatusCode::BAD_REQUEST, Json(why)).into_response()
                }
                Refuses::Bytes => {
                    (StatusCode::PAYLOAD_TOO_LARGE, "Payload Too Large").into_response()
                }
            };
        }
        let messages = body["messages"].as_array().unwrap();
        let searching = messages
            .iter()
            .rposition(|m| m["role"] == "user" && m["content"].as_str().unwrap().contains("Search"))
            .map(|at| {
                messages[at..]
                    .iter()
                    .filter(|m| m["role"] == "tool")
                    .count()
            });
        let call = |id: String, name: &str| {
            let function = json!({"name": name, "arguments": "{\"text\": \"it\"}"});
            json!({"tool_calls": [{"index": 0, "id": id, "function": function}]})
        };
        let last = messages.last().unwrap();
        let may_note = last["content"]
            .as_str()
            .is_some_and(|text| text.contains("notepad__remember"));
        let (delta, ended) = match (summarizing(&body), searching) {
            (true, _) if this.notes && may_note && last["role"] == "user" => {
                (call("n1".into(), "notepad__remember"), "tool_calls")
            }
            (true, _) if this.summarizes => (json!({"content": "What was said."}), "stop"),
            (true, _) => (json!({"content": ""}), "stop"),
            (false, Some(done)) if done < this.searches => {
                (call(format!("c{done}"), "notepad__search"), "tool_calls")
            }
            _ => (json!({"content": "Answer now."}), "stop"),
        };
        let event = json!({"choices": [{"index": 0, "delta": delta, "finish_reason": ended}]});
        let body = format!("data: {event}\n\ndata: [DONE]\n\n");
        ([("content-type", "text/event-stream")], body).into_response()
    }

    /// What it was asked since it was last looked at, as a word each:
    /// `refused`, `summary` or `answer`.
    fn since(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.asked.lock().unwrap())
            .iter()
            .map(|(body, refused)| match (refused, summarizing(body)) {
                (true, false) => "refused",
                (true, true) => "refused summary",
                (false, true) => "summary",
                (false, false) => "answer",
            })
            .collect()
    }
}

/// A chat on `takes`, with the tools of `env` and Link's spec but `own`,
/// whose window Link reckons far larger.
async fn chat(name: &str, own: &str, env: Vec<(String, String)>, takes: &Takes) -> (World, Thread) {
    let world = world_at(
        TempDir::new(&format!("too-long-{name}")),
        common::model(common::Script::default()),
        takes.serve().await,
        own,
        env,
        Some(100_000),
        "fake",
        false,
    )
    .await;
    (world, Thread::new("telegram:42").unwrap())
}

impl World {
    /// The answer to `text`, or what its person is told.
    async fn asks(&self, thread: &Thread, text: &str) -> Result<String, String> {
        let (pieces, _heard) = tokio::sync::mpsc::channel(256);
        let answer = self.harness.turn(&self.agent, thread, text, pieces).await;
        answer
            .map(|answer| answer.text)
            .map_err(|err| format!("{err:#}"))
    }
}

/// Refused once, a chat is answered: its older half summarized, with no
/// note saved, and the rest asked again. The next turn starts there, so
/// it isn't refused. As many requests however long the chat.
#[tokio::test]
async fn a_prompt_refused_as_too_long_is_asked_again_without_its_older_half() {
    for (refuses, sizes) in [
        (Refuses::Tokens, &[12, 24, 36][..]),
        (Refuses::Bytes, &[12][..]),
    ] {
        for turns in sizes.iter().copied() {
            let (url, saved) = fake_notepad().await;
            let takes = Takes::new(usize::MAX, refuses);
            let env = vec![("LNK_TOOL_NOTEPAD".into(), url)];
            let (world, thread) = chat("refused", "", env, &takes).await;
            world.say(&thread, 1, turns).await;
            takes.since();
            // Each message is over 400 bytes: under what they hold in all,
            // past three quarters of it.
            takes.takes(turns * 330);
            assert_eq!(
                world.asks(&thread, "And now?").await.unwrap(),
                "Answer now."
            );
            assert_eq!(takes.since(), ["refused", "summary", "answer"], "{turns}");
            assert!(saved.lock().unwrap().is_empty(), "a note was saved");
            assert_eq!(summaries(&world.folder("telegram-42")).len(), 1);
            assert_eq!(
                world.asks(&thread, "And then?").await.unwrap(),
                "Answer now."
            );
            assert_eq!(takes.since(), ["answer"], "{turns}");
        }
    }
}

/// With no compaction, or a summary that fails, the older half leaves
/// unsummarized, and the answer still comes.
#[tokio::test]
async fn a_prompt_too_long_is_answered_with_no_summary() {
    for off in [true, false] {
        let mut takes = Takes::new(usize::MAX, Refuses::Tokens);
        takes.summarizes = false;
        let own = match off {
            true => "[window]\ncompact_at = \"never\"\n",
            false => "",
        };
        let (world, thread) = chat("unsummarized", own, vec![], &takes).await;
        world.say(&thread, 1, 12).await;
        takes.since();
        takes.takes(12 * 330);
        assert_eq!(
            world.asks(&thread, "And now?").await.unwrap(),
            "Answer now."
        );
        let asked: &[&str] = match off {
            true => &["refused", "answer"],
            false => &["refused", "summary", "answer"],
        };
        assert_eq!(takes.since(), asked);
        assert_eq!(
            world.asks(&thread, "And then?").await.unwrap(),
            "Answer now."
        );
        // The one that failed is asked for again; nothing is refused.
        assert!(!takes.since().contains(&"refused"));
    }
}

/// A model that refuses whatever it's sent is asked again once, never more.
#[tokio::test]
async fn a_turn_asks_again_once() {
    let takes = Takes::new(usize::MAX, Refuses::Tokens);
    let (world, thread) = chat("always", "", vec![], &takes).await;
    world.say(&thread, 1, 12).await;
    takes.since();
    takes.takes(10);
    let said = world.asks(&thread, "And now?").await.unwrap_err();
    assert!(said.contains("more than the model takes at once"), "{said}");
    let asked = takes.since();
    let answers = asked.iter().filter(|asked| **asked == "refused").count();
    assert_eq!(answers, 2, "{asked:?}");
}

/// A chat far past what its model takes, still refused at half its length,
/// is answered a few turns on: each starts where the one before got to.
#[tokio::test]
async fn a_chat_far_too_long_is_halved_at_each_turn() {
    for own in ["", "[window]\ncompact_at = \"never\"\n"] {
        let takes = Takes::new(usize::MAX, Refuses::Tokens);
        let (world, thread) = chat("halved", own, vec![], &takes).await;
        world.say(&thread, 1, 48).await;
        takes.since();
        takes.takes(48 * 70);
        let mut failed = 0;
        while let Err(said) = world.asks(&thread, "And now?").await {
            assert!(said.contains("more than the model takes at once"), "{said}");
            failed += 1;
            assert!(failed < 4, "it never answers again");
        }
        assert!(failed > 0, "half of it was enough");
        takes.since();
        assert_eq!(
            world.asks(&thread, "And then?").await.unwrap(),
            "Answer now."
        );
        assert!(!takes.since().contains(&"refused"));
    }
}

/// One message larger than its model takes has nothing to leave out: it's
/// asked once, and its person is told what to do.
#[tokio::test]
async fn one_message_too_large_is_said_so() {
    for refuses in [Refuses::Tokens, Refuses::Bytes] {
        let takes = Takes::new(2_000, refuses);
        let (world, thread) = chat("alone", "", vec![], &takes).await;
        let text = "word ".repeat(1_000);
        let said = world.asks(&thread, &text).await.unwrap_err();
        assert!(
            said.contains("send it in parts, or as a file") && !said.contains("[window]"),
            "{said}"
        );
        assert_eq!(takes.since(), ["refused"]);
    }
}

/// A turn whose own tools' answers are too large goes on: the oldest are
/// cut to their start, each saying so, and the rest stay whole.
#[tokio::test]
async fn a_turns_own_large_answers_are_cut_to_their_start() {
    let (url, _) = fake_notepad_saying(&format!("Found. {}", "word ".repeat(8_000))).await;
    let takes = Takes::new(90_000, Refuses::Tokens);
    let env = vec![("LNK_TOOL_NOTEPAD".into(), url)];
    let (world, thread) = chat("answers", "", env, &takes).await;
    assert_eq!(world.asks(&thread, "Search.").await.unwrap(), "Answer now.");
    let last = takes.asked.lock().unwrap().last().unwrap().0.clone();
    assert_eq!(
        takes.since(),
        ["answer", "answer", "answer", "refused", "answer"]
    );
    let answers: Vec<&str> = last["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(answers.len(), 3);
    assert!(answers.iter().all(|a| a.starts_with("Found. ")));
    let cut = |answer: &&str| answer.contains("the rest of this answer was left out");
    assert!(cut(&answers[0]) && !cut(&answers[2]), "the oldest first");
    // The next turn leaves that one behind, summarized from its answers'
    // starts, since they're too large for a summary whole.
    assert_eq!(
        world.asks(&thread, "And now?").await.unwrap(),
        "Answer now."
    );
    assert_eq!(
        takes.since(),
        ["refused", "refused summary", "summary", "answer"]
    );
    assert_eq!(
        world.asks(&thread, "And then?").await.unwrap(),
        "Answer now."
    );
    assert_eq!(takes.since(), ["answer"]);
}

/// A long turn whose tools fill what its model takes, again after it was
/// asked with less, is made smaller again: each answer makes way for
/// another refusal.
#[tokio::test]
async fn a_long_turn_is_made_smaller_each_time_it_fills_up() {
    let (url, _) = fake_notepad_saying(&format!("Found. {}", "word ".repeat(8_000))).await;
    let mut takes = Takes::new(90_000, Refuses::Tokens);
    takes.searches = 5;
    let env = vec![("LNK_TOOL_NOTEPAD".into(), url)];
    let (world, thread) = chat("long-turn", "", env, &takes).await;
    assert_eq!(world.asks(&thread, "Search.").await.unwrap(), "Answer now.");
    let asked = takes.since();
    assert_eq!(asked.iter().filter(|a| **a == "refused").count(), 2);
    assert_eq!(asked.last(), Some(&"answer"), "{asked:?}");
}

/// A summary refused once its note was saved is asked for again without
/// saving it twice.
#[tokio::test]
async fn a_summary_asked_for_again_saves_its_notes_once() {
    let (url, saved) = fake_notepad_saying(&"Kept. ".repeat(500)).await;
    let mut takes = Takes::new(usize::MAX, Refuses::Tokens);
    takes.notes = true;
    let env = vec![("LNK_TOOL_NOTEPAD".into(), url)];
    let (world, thread) = chat("one-note", "", env, &takes).await;
    world.say(&thread, 1, 12).await;
    takes.since();
    takes.takes(12 * 600);
    let said = world.asks(&thread, "/chat:compact").await.unwrap();
    assert!(said.starts_with("Compacted: "), "{said}");
    // Refused as the note's answer came back.
    assert_eq!(takes.since(), ["summary", "refused", "summary"]);
    assert_eq!(saved.lock().unwrap().len(), 1);
}

/// A chat already past what its model takes can be compacted by hand: the
/// older half of it, when all of it is refused, and the rest next time.
#[tokio::test]
async fn a_chat_too_large_is_compacted_by_hand() {
    let takes = Takes::new(usize::MAX, Refuses::Tokens);
    let (world, thread) = chat("by-hand", "", vec![], &takes).await;
    world.say(&thread, 1, 12).await;
    takes.since();
    takes.takes(12 * 330);
    let said = world.asks(&thread, "/chat:compact").await.unwrap();
    assert!(said.starts_with("Compacted: "), "{said}");
    assert!(said.contains("/chat:compact again"), "{said}");
    assert_eq!(takes.since(), ["refused summary", "summary"]);
    let said = world.asks(&thread, "/chat:compact").await.unwrap();
    assert!(!said.contains("again"), "{said}");
    assert_eq!(takes.since(), ["summary"]);
    assert_eq!(
        world.asks(&thread, "And now?").await.unwrap(),
        "Answer now."
    );
    assert_eq!(takes.since(), ["answer"]);
}
