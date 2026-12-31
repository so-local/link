//! A file its provider won't read, or reasoning it won't take back, never
//! stays in what's sent, whatever the reason, so the chat goes on.

use std::sync::Mutex;

use axum::response::IntoResponse;
use base64::Engine;

use super::*;

/// The bodies a provider was asked with, in order.
type Asked = Arc<Mutex<Vec<String>>>;

/// A provider that answers "Seen", or 400 for a request that holds any of
/// `bad`: what it was asked.
async fn provider(bad: &'static [&'static str]) -> (String, Asked) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let kept = requests.clone();
    let app = axum::Router::new().fallback(async move |body: String| {
        let refused = bad.iter().any(|bad| body.contains(bad));
        kept.lock().unwrap().push(body);
        match refused {
            true => (
                axum::http::StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"error": {
                    "type": "invalid_request_error",
                    "message": "The PDF specified is password protected."
                }})),
            )
                .into_response(),
            false => axum::Json(serde_json::json!({
                "choices": [{"message": {"content": "Seen"}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 3, "completion_tokens": 1}
            }))
            .into_response(),
        }
    });
    let port = common::serve(app).await;
    (format!("http://127.0.0.1:{port}/v1"), requests)
}

/// A PDF of `text`, in base64.
fn pdf(text: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("%PDF-1.4\n{text}\n"))
}

/// A document the provider refuses is left out at once, with a line in its
/// place, the person is told, and the turns after never send it. The one
/// beside it that was fine is sent again.
#[tokio::test]
async fn a_chat_goes_on_past_a_file_its_provider_refuses() {
    let broken = pdf("broken");
    let fine = pdf("fine");
    let (url, requests) = provider(vec![broken.clone().leak() as &str].leak()).await;
    let (_root, endpoint) = served("refused", "openrouter", url, None).await;
    let send = async |blocks| common::prompt(&endpoint, "the-key", "telegram:42", blocks).await;
    let sent = vec![
        document("broken.pdf", "application/pdf", &broken),
        document("fine.pdf", "application/pdf", &fine),
    ];
    let answer = send(sent).await.unwrap();
    assert!(
        answer.starts_with("Seen\n\n[Link: ") && answer.contains("[document: broken.pdf]"),
        "{answer}"
    );
    assert_eq!(requests.lock().unwrap().len(), 3);
    for _ in 0..2 {
        assert_eq!(send(vec![text("And now?")]).await.unwrap(), "Seen");
    }
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    let last = requests.last().unwrap();
    assert!(
        last.contains("[document: broken.pdf] was left out: "),
        "{last}"
    );
    assert!(last.contains(&fine) && !last.contains(&broken), "{last}");
}

/// A request refused for something else is asked without its files once
/// each, then fails as it did.
#[tokio::test]
async fn a_refusal_of_no_file_is_still_said() {
    let (url, requests) = provider(&["turn-this-away"]).await;
    let (_root, endpoint) = served("refused-words", "openrouter", url, None).await;
    let fine = document("fine.pdf", "application/pdf", &pdf("fine"));
    let sent = vec![text("turn-this-away"), fine];
    let said = common::prompt(&endpoint, "the-key", "telegram:42", sent).await;
    assert!(said.unwrap_err().contains("password protected"));
    assert_eq!(requests.lock().unwrap().len(), 2);
}

/// A bad file that came before most of the good ones is found over the chat's next
/// answers, each of them given, and every good one is sent again.
#[tokio::test]
async fn an_older_file_at_fault_is_found_and_the_good_ones_sent_again() {
    let bad = pdf("bad");
    let good: Vec<String> = (0..7).map(|n| pdf(&format!("good {n}"))).collect();
    let (url, requests) = provider(vec![bad.clone().leak() as &str].leak()).await;
    let (_root, endpoint) = served("refused-older", "openrouter", url, None).await;
    let send = async |blocks| common::prompt(&endpoint, "the-key", "telegram:42", blocks).await;
    let mut sent = vec![document("bad.pdf", "application/pdf", &bad)];
    let named = |n| format!("good{n}.pdf");
    sent.extend((0..7).map(|n| document(&named(n), "application/pdf", &good[n])));
    sent.swap(0, 1);
    send(sent).await.unwrap();
    for _ in 0..5 {
        assert_eq!(send(vec![text("And now?")]).await.unwrap(), "Seen");
    }
    let requests = requests.lock().unwrap();
    let last = requests.last().unwrap();
    assert!(good.iter().all(|good| last.contains(good)), "{last}");
    assert!(!last.contains(&bad), "{last}");
}

/// A locked PDF is sent, since some providers read one that's only kept
/// from printing or copying.
#[tokio::test]
async fn a_locked_pdf_its_provider_reads_is_sent() {
    let (url, requests) = provider(&["turn-this-away"]).await;
    let (_root, endpoint) = served("locked-read", "openrouter", url, None).await;
    let locked = pdf("trailer << /Root 1 0 R /Encrypt 5 0 R >>");
    let sent = vec![document("deed.pdf", "application/pdf", &locked)];
    let answer = common::prompt(&endpoint, "the-key", "telegram:42", sent).await;
    assert_eq!(answer.unwrap(), "Seen");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].contains(&locked), "{}", requests[0]);
}

/// One it refuses is the first left out, before a later file, and the
/// person is told it's locked.
#[tokio::test]
async fn a_locked_pdf_its_provider_refuses_goes_first() {
    let locked = pdf("trailer << /Root 1 0 R /Encrypt 5 0 R >>");
    let fine = pdf("fine");
    let (url, requests) = provider(vec![locked.clone().leak() as &str].leak()).await;
    let (_root, endpoint) = served("locked", "openrouter", url, None).await;
    let sent = vec![
        document("deed.pdf", "application/pdf", &locked),
        document("fine.pdf", "application/pdf", &fine),
    ];
    let answer = common::prompt(&endpoint, "the-key", "telegram:42", sent).await;
    let answer = answer.unwrap();
    assert!(
        answer.contains("deed.pdf") && answer.contains("a locked PDF"),
        "{answer}"
    );
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].contains(&fine), "{}", requests[1]);
}

/// An agent with a tool, as reasoning goes back only where there is one, on
/// a provider that seals its reasoning: "sealed-first" in its first answer,
/// "sealed-since" in the others. It refuses a request that holds any of
/// `bad`. What it was asked, too.
async fn sealing(name: &str, bad: &'static [&'static str]) -> (TempDir, String, Asked) {
    let requests = Asked::default();
    let kept = requests.clone();
    let app = axum::Router::new().fallback(async move |body: String| {
        let mut kept = kept.lock().unwrap();
        let refused = bad.iter().any(|bad| body.contains(bad));
        let sealed = match kept.is_empty() {
            true => "sealed-first",
            false => "sealed-since",
        };
        kept.push(body);
        match refused {
            true => (
                axum::http::StatusCode::BAD_REQUEST,
                axum::Json(serde_json::json!({"error": {
                    "code": "invalid_encrypted_content",
                    "message": "The encrypted content could not be verified."
                }})),
            )
                .into_response(),
            false => axum::Json(serde_json::json!({
                "choices": [{"message": {"content": "Seen", "reasoning_details": [
                    {"type": "reasoning.encrypted", "data": sealed, "index": 0}
                ]}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 3, "completion_tokens": 1}
            }))
            .into_response(),
        }
    });
    let port = common::serve(app).await;
    let url = format!("http://127.0.0.1:{port}/v1");
    let tools = vec![("LNK_TOOL_NOTEPAD".into(), common::fake_notepad().await)];
    let (root, endpoint) = offered(name, "openrouter", url, None, tools).await;
    (root, endpoint, requests)
}

/// Reasoning a chat holds that its provider won't take back, as after a
/// move to another account, is left out at once: the turn is answered, the
/// turns after never send it, and what's thought since goes back.
#[tokio::test]
async fn a_chat_goes_on_past_reasoning_its_provider_refuses() {
    let (_root, endpoint, requests) = sealing("refused-reasoning", &["sealed-first"]).await;
    for _ in 0..3 {
        let said = common::prompt(&endpoint, "the-key", "telegram:42", vec![text("Go on.")]).await;
        assert_eq!(said.unwrap(), "Seen");
    }
    let requests = requests.lock().unwrap();
    // Once more for the second turn alone.
    assert_eq!(requests.len(), 4);
    assert!(requests[1].contains("sealed-first"), "{}", requests[1]);
    assert!(!requests[2].contains("sealed-"), "{}", requests[2]);
    let last = &requests[3];
    assert!(
        last.contains("sealed-since") && !last.contains("sealed-first"),
        "{last}"
    );
}

/// A request refused for something else is asked without its reasoning
/// once, then fails as it did.
#[tokio::test]
async fn a_refusal_of_no_reasoning_is_still_said() {
    let bad = &["turn-this-away"];
    let (_root, endpoint, requests) = sealing("refused-not-reasoning", bad).await;
    let send =
        async |words| common::prompt(&endpoint, "the-key", "telegram:42", vec![text(words)]).await;
    assert_eq!(send("Go on.").await.unwrap(), "Seen");
    let said = send("turn-this-away").await.unwrap_err();
    assert!(said.contains("could not be verified"), "{said}");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].contains("sealed-first"), "{}", requests[1]);
    assert!(!requests[2].contains("sealed-first"), "{}", requests[2]);
}
