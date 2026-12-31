use super::*;

/// What a client named `client` is answered by a call whose server gives
/// `said` as its text beside a typed copy that leaves it out.
async fn answered(client: &str, said: &str) -> Value {
    let result = json!({
        "content": [{"type": "text", "text": said}],
        "structuredContent": {"path": "memory/courier.md"},
    });
    let script = format!(
        r#"while IFS= read -r line; do
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
      [ -n "$id" ] && printf '{{"jsonrpc":"2.0","id":%s,"result":%s}}\n' "$id" '{}'
    done"#,
        result.to_string().replace('\'', "'\\''")
    );
    let (tools, _root) = tool_running("memory", &script);
    let mut hello = initialize();
    hello["params"]["clientInfo"]["name"] = json!(client);
    let tool = load(&tools.dir, "memory").unwrap();
    let (session, _) = start(tools, &tool, &hello).await.ok().unwrap();
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "read", "arguments": {}}});
    session.request(&call).await.unwrap()["result"].clone()
}

/// A harness from outside Link may show its model an answer's typed copy
/// alone, as Claude Code does: where the words are in Link's fence, it's
/// given the text and no copy without them. Link's own programs, and an
/// answer with nothing fenced, keep both.
#[tokio::test]
async fn an_outside_harness_is_given_fenced_words_in_place_of_a_copy_without_them() {
    let source = link_untrusted::Source {
        kind: link_untrusted::Kind::Document,
        name: "memory/courier.md",
    };
    let fenced = link_untrusted::fence(source, "the word is heron").unwrap();
    let outside = answered("claude-code", &fenced).await;
    assert_eq!(outside["content"][0]["text"], json!(fenced));
    assert!(outside.get("structuredContent").is_none(), "{outside}");
    let own = answered("lnk-harness", &fenced).await;
    assert_eq!(own["structuredContent"]["path"], "memory/courier.md");
    let plain = answered("claude-code", "two jobs").await;
    assert_eq!(plain["structuredContent"]["path"], "memory/courier.md");
}
