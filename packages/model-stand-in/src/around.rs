//! The calls a script answers beside a turn: texts embedded, and
//! Ollama's models pulled and deleted.

use serde_json::{Value, json};

use crate::{Answer, Piece, Script};

/// What `script` answers `method` `path` with `body`, the models it lists
/// being `installed`; none for a call it doesn't answer here.
pub fn answer(
    script: &Script,
    installed: &mut Vec<String>,
    method: &str,
    path: &str,
    body: &Value,
) -> Option<Answer> {
    let ok = |value: Value| Some(Answer::json(200, &value));
    match method {
        "POST" if matches!(path, "/tokenize" | "/v1/tokenize") => {
            let text = body.get("content").or_else(|| body.get("prompt"));
            match text.and_then(Value::as_str) {
                Some(text) => ok(json!({"count": text.len().div_ceil(4)})),
                None => Some(Answer::json(
                    400,
                    &json!({"error": {"message": "tokenize needs content or prompt text"}}),
                )),
            }
        }
        "POST" if path.ends_with("/embeddings") => {
            let vector = script.embedding.as_ref()?;
            let count = match &body["input"] {
                Value::Array(texts) => texts.len(),
                Value::Null => 0,
                _ => 1,
            };
            let data: Vec<Value> = (0..count)
                .map(|index| json!({"object": "embedding", "index": index, "embedding": vector}))
                .collect();
            ok(json!({"object": "list", "data": data}))
        }
        "POST" if path == "/api/pull" => {
            let pulls = script.pulls.as_ref()?;
            let name = body["model"].as_str().unwrap_or_default().to_string();
            if pulls.missing.contains(&name) {
                return Some(Answer::json(404, &json!({"error": "model not found"})));
            }
            let mut lines = vec![json!({"status": "pulling manifest"})];
            if pulls.failing.contains(&name) {
                lines.push(json!({"error": "pull model manifest: file does not exist"}));
            } else if !pulls.cut.contains(&name) {
                if !installed.contains(&name) {
                    installed.push(name);
                }
                lines.push(json!({"status": "success"}));
            }
            let bytes = lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>();
            Some(Answer {
                content_type: "application/x-ndjson",
                pieces: vec![Piece {
                    bytes: bytes.into_bytes(),
                    text: false,
                }],
                ..Answer::json(200, &Value::Null)
            })
        }
        "DELETE" if path == "/api/delete" => {
            script.pulls.as_ref()?;
            let name = body["model"].as_str().unwrap_or_default();
            match installed.iter().position(|m| m == name) {
                Some(at) => {
                    installed.remove(at);
                    ok(json!({}))
                }
                None => Some(Answer::json(404, &json!({"error": "model not found"}))),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
