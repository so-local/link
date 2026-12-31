use serde_json::{Value, json};

use crate::{Request, StandIn};

fn names(stand_in: &StandIn) -> Vec<String> {
    let tags: Value =
        serde_json::from_slice(&stand_in.answer(&Request::get("/api/tags")).body()).unwrap();
    (tags["models"].as_array().unwrap().iter())
        .map(|m| m["name"].as_str().unwrap().to_string())
        .collect()
}

fn delete(stand_in: &StandIn, model: &str) -> u16 {
    let request = Request {
        method: "DELETE".into(),
        ..Request::post("/api/delete", &json!({"model": model}))
    };
    stand_in.answer(&request).status
}

#[test]
fn a_voice_note_is_heard_with_its_size() {
    let stand_in = StandIn::from_toml("heard = \"test-heard {bytes} bytes\"").unwrap();
    let form = Request {
        method: "POST".into(),
        path: "/v1/audio/transcriptions".into(),
        body: b"--x\r\nname=\"file\"\r\n\r\nOggS\r\n--x--".to_vec(),
    };
    let answer: Value = serde_json::from_slice(&stand_in.answer(&form).body()).unwrap();
    assert_eq!(
        answer["text"],
        format!("test-heard {} bytes", form.body.len())
    );
}

/// The local-runtime tokenizer counts only the supplied text, including
/// its last partial four-byte token. It is not an inference request.
#[test]
fn local_tokenizer_routes_count_the_requested_text() {
    let stand_in = StandIn::default();
    for path in ["/tokenize", "/v1/tokenize"] {
        for field in ["content", "prompt"] {
            for (text, count) in [("is one two three", 4), ("", 0), ("ééé", 2)] {
                let mut body = json!({"model": "stand-in"});
                body[field] = text.into();
                let answer = stand_in.answer(&Request::post(path, &body));
                assert_eq!(answer.status, 200, "{path}: {body}");
                let got: Value = serde_json::from_slice(&answer.body()).unwrap();
                assert_eq!(got["count"], count, "{path}: {body}");
            }
        }
        let both = stand_in.answer(&Request::post(
            path,
            &json!({"model": "stand-in", "content": "is one two three", "prompt": "is one two three"}),
        ));
        assert_eq!(both.status, 200);
        assert_eq!(
            serde_json::from_slice::<Value>(&both.body()).unwrap()["count"],
            4
        );
        for body in [json!({}), json!({"content": 3}), json!({"prompt": []})] {
            let answer = stand_in.answer(&Request::post(path, &body));
            assert_eq!(answer.status, 400, "{path}: {body}");
            let got: Value = serde_json::from_slice(&answer.body()).unwrap();
            assert!(got["error"]["message"].is_string(), "{got}");
        }
        let malformed = stand_in.answer(&Request {
            method: "POST".into(),
            path: path.into(),
            body: b"{".to_vec(),
        });
        assert_eq!(malformed.status, 400);
    }
    assert!(stand_in.inferences().is_empty());
}

#[test]
fn each_text_is_embedded_as_the_scripts_vector() {
    let stand_in = StandIn::from_toml("embedding = [0.25, 0.75]").unwrap();
    let answer: Value = serde_json::from_slice(
        &(stand_in.answer(&Request::post(
            "/v1/embeddings",
            &json!({"input": ["a", "b"]}),
        )))
        .body(),
    )
    .unwrap();
    assert_eq!(answer["data"][1]["index"], 1);
    assert_eq!(answer["data"][1]["embedding"], json!([0.25, 0.75]));
}

#[test]
fn a_pull_adds_a_model_a_delete_removes_one_and_a_new_script_restores_them() {
    let script =
        "models = [\"a\"]\n[pulls]\nmissing = [\"gone\"]\ncut = [\"cut\"]\nfailing = [\"bad\"]";
    let stand_in = StandIn::from_toml(script).unwrap();
    let pull = |model: &str| stand_in.answer(&Request::post("/api/pull", &json!({"model": model})));
    let pulled = String::from_utf8(pull("b").body()).unwrap();
    assert!(pulled.ends_with("{\"status\":\"success\"}\n"), "{pulled}");
    assert_eq!(names(&stand_in), ["a", "b"]);
    for failed in ["cut", "bad"] {
        let said = String::from_utf8(pull(failed).body()).unwrap();
        assert!(!said.contains("success"), "{failed}: {said}");
    }
    assert_eq!(pull("gone").status, 404);
    assert_eq!(names(&stand_in), ["a", "b"]);
    assert_eq!(delete(&stand_in, "b"), 200);
    assert_eq!(delete(&stand_in, "absent"), 404);
    assert_eq!(delete(&stand_in, "a"), 200);
    assert!(names(&stand_in).is_empty());
    stand_in.set(crate::toml_script(script).unwrap()).unwrap();
    assert_eq!(names(&stand_in), ["a"]);
}

#[test]
fn a_watcher_sees_each_request_with_its_headers_before_its_answer() {
    use std::io::{Read, Write};
    let stand_in = StandIn::default();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let keep = seen.clone();
    stand_in.watch(move |asked| keep.lock().unwrap().push(asked.clone()));
    let listening = stand_in.listen(0).unwrap();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", listening.port())).unwrap();
    s.set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let body = json!({"messages": [{"role": "user", "content": "hi"}]}).to_string();
    write!(
        s,
        "POST /v1/messages HTTP/1.1\r\nx-api-key: k1\r\nConnection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut got = String::new();
    s.read_to_string(&mut got).unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].header("x-api-key"), Some("k1"));
}
