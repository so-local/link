//! A provider that takes less in one request than a chat's photos hold.

use std::sync::Mutex;

use axum::{Router, body::Bytes, extract::State, http::StatusCode, response::IntoResponse};
use base64::Engine;

use super::*;

/// The most the stand-in provider takes in one request.
const TAKES: usize = 8 << 20;

/// What the stand-in was asked: each request's bytes, and what it held
/// when it was taken.
type Requests = Arc<Mutex<Vec<(usize, Option<serde_json::Value>)>>>;

/// A provider that answers "Seen", or 413 for a request past `takes`.
async fn provider(takes: usize) -> (String, Requests) {
    let requests = Requests::default();
    let app = Router::new()
        .fallback(async move |State(requests): State<Requests>, body: Bytes| {
            let taken = body.len() <= takes;
            let held = taken.then(|| serde_json::from_slice(&body).unwrap());
            requests.lock().unwrap().push((body.len(), held));
            match taken {
                false => (StatusCode::PAYLOAD_TOO_LARGE, "Payload Too Large").into_response(),
                true => axum::Json(serde_json::json!({
                    "choices": [{"message": {"content": "Seen"}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 3, "completion_tokens": 1}
                }))
                .into_response(),
            }
        })
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(requests.clone());
    let port = common::serve(app).await;
    (format!("http://127.0.0.1:{port}/v1"), requests)
}

/// A photo of `bytes` bytes named `name`.
fn photo(name: &str, bytes: usize) -> ContentBlock {
    let mut photo = base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .unwrap();
    photo.resize(bytes, 0);
    document(
        name,
        "image/png",
        &base64::engine::general_purpose::STANDARD.encode(photo),
    )
}

/// How many images the last request held, and all its text.
fn last(requests: &Requests) -> (usize, String) {
    let requests = requests.lock().unwrap();
    let held = requests.last().unwrap().1.as_ref().unwrap();
    let parts: Vec<_> = held["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .collect();
    let images = parts.iter().filter(|p| p["type"] == "image_url").count();
    let texts = held["messages"].as_array().unwrap().iter();
    let texts = texts
        .filter_map(|message| message["content"].as_str())
        .chain(parts.iter().filter_map(|p| p["text"].as_str()));
    (images, texts.collect::<Vec<_>>().join("\n"))
}

/// Photos past what the provider takes at once are sent with fewer, the
/// latest kept, and the turns after start with what it took.
#[tokio::test]
async fn a_chat_goes_on_where_its_photos_are_too_much_at_once() {
    let (url, requests) = provider(TAKES).await;
    let (_root, endpoint) = served("large", "openrouter", url, None).await;
    let send = async |blocks| common::prompt(&endpoint, "the-key", "telegram:42", blocks).await;
    for name in ["one.png", "two.png", "three.png"] {
        let answer = send(vec![photo(name, 3_000_000)]).await;
        assert_eq!(answer.unwrap(), "Seen", "{name}");
    }
    let (images, text) = last(&requests);
    assert_eq!(images, 1);
    let left = "was left out: this model takes less at once";
    assert!(text.contains(&format!("[image: one.png] {left}")), "{text}");
    assert!(text.contains(&format!("[image: two.png] {left}")), "{text}");
    assert!(!text.contains(&format!("[image: three.png] {left}")));
    assert_eq!(requests.lock().unwrap().len(), 4);

    assert_eq!(send(vec![super::text("And now?")]).await.unwrap(), "Seen");
    let sizes: Vec<usize> = requests.lock().unwrap().iter().map(|r| r.0).collect();
    assert_eq!(sizes.len(), 5, "{sizes:?}");
    assert!(sizes[4] <= TAKES, "{sizes:?}");
    assert_eq!(last(&requests).0, 1);

    // One larger than what was taken, yet less than what was refused, is
    // tried rather than left out.
    let answer = send(vec![photo("four.png", 5_000_000)]).await;
    assert_eq!(answer.unwrap(), "Seen");
    assert_eq!(requests.lock().unwrap().len(), 6);
    assert_eq!(last(&requests).0, 1);
}

/// The photo just sent that's too much alone is answered without, and the
/// person is told so, once.
#[tokio::test]
async fn a_photo_left_out_as_it_came_is_said_in_the_answer() {
    let (url, requests) = provider(TAKES).await;
    let (_root, endpoint) = served("alone", "openrouter", url, None).await;
    let send = async |blocks| common::prompt(&endpoint, "the-key", "telegram:42", blocks).await;
    let answer = send(vec![photo("big.png", 7_000_000)]).await.unwrap();
    assert!(
        answer.starts_with("Seen\n\n[Link: ") && answer.contains("[image: big.png]"),
        "{answer}"
    );
    assert_eq!(last(&requests).0, 0);
    assert_eq!(send(vec![super::text("And now?")]).await.unwrap(), "Seen");
    assert_eq!(requests.lock().unwrap().len(), 3);
}

/// Words too many with photos beside them: once they're refused with none,
/// as many are never sent again.
#[tokio::test]
async fn words_too_many_are_refused_once_whatever_the_photos() {
    let (url, requests) = provider(60_000).await;
    let (_root, endpoint) = served("words", "openrouter", url, None).await;
    let send = async |blocks| common::prompt(&endpoint, "the-key", "telegram:42", blocks).await;
    let long = || super::text(&"word ".repeat(20_000));
    for turn in 0..3 {
        let before = requests.lock().unwrap().len();
        let said = send(vec![long(), photo("one.png", 100_000)]).await;
        let said = said.unwrap_err();
        assert!(said.contains("send it in parts"), "{said}");
        let made = requests.lock().unwrap().len() - before;
        match turn {
            0 => assert_eq!(made, 2),
            // A few bytes shorter than the first, it may be tried.
            _ => assert!(made <= 1, "turn {turn}: {made}"),
        }
        // The next message leaves it behind, and is answered.
        assert_eq!(send(vec![super::text("Go on.")]).await.unwrap(), "Seen");
    }
}
