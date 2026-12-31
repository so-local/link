use super::*;

/// A provider stood in for answers here: with no key, at an address
/// nothing answers, the stand-in model answers the chat, whole and
/// streamed alike.
#[tokio::test]
async fn a_stood_in_provider_answers_with_no_key_and_no_network() {
    let file = link_files::layout::Home::Models.path();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        "[[provider]]\nname = \"anthropic\"\nkind = \"stand-in\"\n",
    )
    .unwrap();
    let messages = [Message {
        role: "user".into(),
        text: "Reply with exactly: here.".into(),
        calls: Vec::new(),
        answers: Vec::new(),
        thinking: Vec::new(),
        thought_by: None,
        parts: Vec::new(),
    }];
    let prompt = Prompt {
        offers: &[],
        chat: None,
        spans: &[],
        parent: None,
        data: None,
        cache: Cache::Unasked,
        system: "s",
        messages: &messages,
        tools: &[],
        answer: 1000,
        window: 10_000,
        price: None,
        above: Default::default(),
        thinking: Think::default(),
        fast: false,
    };
    let model = Model {
        provider: "anthropic".into(),
        name: Some("claude-haiku-5-5".into()),
        // Nothing answers here: a request sent would fail.
        base_url: Some("https://127.0.0.1:9".into()),
        api_key: link_secretive::Secret::default(),
        names_requests: false,
    };
    let (sender, mut said) = mpsc::channel(32);
    let (_cancel, cancelled) = tokio::sync::watch::channel(false);
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::new();
    let answered = answer(&client, &model, &prompt, &sender, false, cancelled)
        .await
        .unwrap();
    assert_eq!(answered.text, "here");
    assert_eq!(said.recv().await.as_deref(), Some("here"));
    assert!(answered.tokens.prompt() > Some(0), "{answered:?}");
}
