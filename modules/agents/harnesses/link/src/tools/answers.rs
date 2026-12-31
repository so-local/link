//! A call's answer, as text and parts within its size ([`Answered`]).

use super::*;

/// A tool's answer to a call, for the model: its text, whether it
/// failed, and the images and documents it holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answered {
    pub text: String,
    pub failed: bool,
    pub media: Vec<Media>,
    pub media_sources: Vec<usize>,
    /// The bytes of each part the model gets marked, as they were sent, by
    /// its place among `media`: the owner's file of it.
    pub media_sent: std::collections::BTreeMap<usize, Vec<u8>>,
    pub media_omissions: std::collections::BTreeMap<usize, String>,
    pub observation: Observation,
    pub original_text_bytes: usize,
    pub cut_text_bytes: usize,
    pub read_authority: Option<link_harness_wire::evidence::ReadAuthority>,
    /// What the bridge says holds in the conversation, where the call
    /// wasn't made for that.
    pub held: Option<link_interactions::stops::News>,
}

impl Answered {
    /// An answer saying `why` the call failed.
    pub fn failed(why: &str) -> Self {
        Self {
            text: why.to_string(),
            failed: true,
            ..Self::default()
        }
    }

    pub(super) fn unknown(why: &str) -> Self {
        Self {
            observation: Observation::Unknown,
            ..Self::failed(why)
        }
    }
}

/// A tool's answer (`tools/call`'s result): its text parts, what else
/// it holds named by kind, the text cut to `max` bytes; its images
/// (`image`) and the images and documents of its resources (`blob`), as
/// a message's are taken, at most [`crate::event::PARTS_MAX`] (one that
/// isn't taken is named, and why); and whether it says it failed.
pub fn answered(result: Value, max: usize) -> Answered {
    let mut parts = Vec::<std::borrow::Cow<'_, str>>::new();
    let mut media = Vec::new();
    let mut media_sources = Vec::new();
    let mut media_omissions = std::collections::BTreeMap::new();
    let mut take = |index: usize, kind: &str, name: Option<&str>, data: &Value, mime: &Value| {
        let decoded = data
            .as_str()
            .ok_or_else(|| "it holds no data".to_string())
            .and_then(crate::event::decode)
            .and_then(|bytes| Media::new(mime.as_str().unwrap_or_default(), name, bytes));
        match decoded {
            Ok(_) if media.len() >= crate::event::PARTS_MAX => {
                let why = format!(
                    "[{kind} left out: an answer holds at most {} images and documents]",
                    crate::event::PARTS_MAX
                );
                media_omissions.insert(index, why.clone());
                why
            }
            Ok(taken) => {
                let named = taken.named();
                media.push(taken);
                media_sources.push(index);
                named
            }
            Err(why) => {
                let why = format!("[{kind} left out: {why}]");
                media_omissions.insert(index, why.clone());
                why
            }
        }
    };
    for (index, part) in result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        match part["type"].as_str() {
            Some("text") => parts.push(part["text"].as_str().unwrap_or_default().into()),
            Some("image") => {
                parts.push(take(index, "image", None, &part["data"], &part["mimeType"]).into())
            }
            Some("resource") => {
                let resource = &part["resource"];
                match (resource["text"].as_str(), resource.get("blob")) {
                    (Some(text), _) => parts.push(text.into()),
                    (None, Some(blob)) => {
                        let name = resource["uri"]
                            .as_str()
                            .and_then(|uri| uri.rsplit('/').next());
                        parts.push(
                            take(index, "a resource", name, blob, &resource["mimeType"]).into(),
                        );
                    }
                    (None, None) => parts.push("[a resource]".into()),
                }
            }
            Some(kind) => parts.push(format!("[{}]", link_format::clean(kind)).into()),
            None => {}
        }
    }
    let mut text = parts.join("\n");
    if text.is_empty()
        && let Some(structured) = result.get("structuredContent")
    {
        text = structured.to_string();
    }
    drop(parts);
    let failed = result["isError"] == true;
    let held = held(&result);
    Answered {
        original_text_bytes: text.len(),
        cut_text_bytes: text.len().saturating_sub(text.floor_char_boundary(max)),
        text: cut(text, max),
        failed,
        media,
        media_sources,
        media_sent: std::collections::BTreeMap::new(),
        media_omissions,
        observation: Observation::Reply(result),
        read_authority: None,
        held,
    }
}

fn held(result: &Value) -> Option<link_interactions::stops::News> {
    let news = result["_meta"].get(link_connection_contract::access::STOPS_META)?;
    serde::Deserialize::deserialize(news)
        .inspect_err(|err| crate::warn!("a call was held, and why can't be read: {err}"))
        // Logged above. The bridge refuses the turn's next call too.
        .ok()
}

pub(super) fn checked(result: Value, max: usize) -> anyhow::Result<Answered> {
    anyhow::ensure!(result.is_object(), "a tools/call result isn't an object");
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("a tools/call result has no content array"))?;
    anyhow::ensure!(
        content
            .iter()
            .all(|part| part.is_object() && part["type"].is_string()),
        "a tools/call result has malformed content"
    );
    for part in content {
        match part["type"].as_str() {
            Some("text") => anyhow::ensure!(
                part["text"].is_string(),
                "a tool text block has no text string"
            ),
            Some("image") => anyhow::ensure!(
                part["data"].is_string() && part["mimeType"].is_string(),
                "a tool image block has malformed data or media type"
            ),
            Some("resource") => {
                let resource = &part["resource"];
                anyhow::ensure!(resource["uri"].is_string(), "a tool resource has no URI");
                anyhow::ensure!(
                    matches!(
                        (resource.get("text"), resource.get("blob")),
                        (Some(Value::String(_)), None) | (None, Some(Value::String(_)))
                    ),
                    "a tool resource needs exactly one text or blob string"
                );
            }
            _ => {}
        }
    }
    anyhow::ensure!(
        result.get("isError").is_none_or(Value::is_boolean),
        "a tools/call isError isn't a boolean"
    );
    anyhow::ensure!(
        result.get("structuredContent").is_none_or(Value::is_object),
        "a tools/call structuredContent isn't an object"
    );
    Ok(answered(result, max))
}

/// What the process log says of a failed call: its tool, the kind of
/// failure and its answer's size, found by the conversation and call IDs
/// the line carries. Never the answer, which may hold anything: the
/// conversation has it.
pub(super) fn failure_notice(call: &crate::event::Call, answered: &Answered) -> Option<String> {
    let how = match &answered.observation {
        Observation::Refused => "it was never sent".to_string(),
        Observation::Reply(_) => "it answered that it failed".to_string(),
        Observation::RemoteError { code, .. } => format!("its server refused it, code {code}"),
        Observation::Unknown => "no whole answer came".to_string(),
    };
    answered.failed.then(|| {
        format!(
            "Tool {} failed: {how}. The chat holds its answer, {} bytes.",
            call.name,
            answered.text.len()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's kept of an answer is the answer that came, not a copy of it.
    #[test]
    fn an_answer_is_taken_and_not_copied() {
        let text = "x".repeat(1 << 20);
        let result = json!({"content": [{"type": "text", "text": text}]});
        let at = |result: &Value| result["content"][0]["text"].as_str().unwrap().as_ptr();
        let came = at(&result);
        let answer = checked(result, 10).unwrap();
        let Observation::Reply(kept) = &answer.observation else {
            panic!("no reply kept");
        };
        assert_eq!(at(kept), came);
        assert_eq!(answer.original_text_bytes, 1 << 20);
    }

    #[test]
    fn malformed_known_content_is_not_a_completed_mcp_reply() {
        for part in [
            json!({"type":"text","text":7}),
            json!({"type":"image","data":7,"mimeType":"image/png"}),
            json!({"type":"resource","resource":{"uri":"file:///x","text":"both","blob":"both"}}),
        ] {
            assert!(checked(json!({"content":[part]}), 1024).is_err());
        }
        assert!(checked(json!({"content":null}), 1024).is_err());
        assert!(checked(Value::Null, 1024).is_err());
    }

    /// The log says which tool failed, how, and how long its answer was,
    /// never what the answer or the call held: both are in the
    /// conversation.
    #[test]
    fn a_failed_calls_log_notice_holds_none_of_its_answer() {
        let call = crate::event::Call {
            name: "browser__open".into(),
            arguments: serde_json::json!({"url":"https://example.org/private-input"}),
            ..Default::default()
        };
        for (observation, how) in [
            (Observation::Refused, "it was never sent"),
            (
                Observation::Reply(json!({"content": "blue heron"})),
                "it answered that it failed",
            ),
            (
                Observation::RemoteError {
                    code: -32602,
                    message: "blue heron".into(),
                    data: None,
                },
                "its server refused it, code -32602",
            ),
            (Observation::Unknown, "no whole answer came"),
        ] {
            let failed = Answered {
                observation,
                ..Answered::failed("Saved for Dana:\nblue heron")
            };
            assert_eq!(
                failure_notice(&call, &failed).unwrap(),
                format!("Tool browser__open failed: {how}. The chat holds its answer, 26 bytes.")
            );
        }
        assert!(failure_notice(&call, &Answered::default()).is_none());
    }

    /// A 1×1 PNG, in base64.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    #[test]
    fn answers_as_text_and_parts() {
        let mixed = answered(
            json!({"content": [
                {"type": "text", "text": "one"},
                {"type": "image", "data": PNG, "mimeType": "image/png"},
                {"type": "image", "data": "...", "mimeType": "image/png"},
                {"type": "audio", "data": "..."},
                {"type": "resource", "resource": {"uri": "file:///a", "text": "two"}},
                {"type": "resource", "resource": {"uri": "file:///b/c.pdf",
                    "blob": "JVBERi0xLjQK", "mimeType": "application/pdf"}},
            ]}),
            1 << 10,
        );
        assert_eq!(
            mixed.text,
            "one\n[image]\n[image left out: its data isn't base64]\n[audio]\ntwo\n[document: c.pdf]"
        );
        assert!(!mixed.failed);
        let kinds: Vec<_> = mixed.media.iter().map(|m| m.media.as_str()).collect();
        assert_eq!(kinds, ["image/png", "application/pdf"]);
        let failed = answered(
            json!({"content": [], "structuredContent": {"n": 1}, "isError": true}),
            1 << 10,
        );
        assert_eq!(failed.text, r#"{"n":1}"#);
        assert!(failed.failed);
        let long = answered(
            json!({"content": [{"type": "text", "text": "é".repeat(32 << 10)}]}),
            32 << 10,
        )
        .text;
        assert!(long.len() < (32 << 10) + 40, "{}", long.len());
        assert!(
            long.ends_with("more bytes cut]"),
            "{}",
            &long[long.len() - 30..]
        );
    }
}
