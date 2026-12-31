//! The fake language server `protocol.rs` runs itself again as.

use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use link_code_tool::lsp::{path_of, read_message, uri_of, write_message};
use serde_json::{Value, json};

/// The fake: answers as a language server would, from the files it was
/// given. A file with `SILENT` it publishes nothing for. A line with
/// `ERROR` is an error there; `fn <name>` declares a
/// name; a file with `CRASH` ends it, and one with `BUSY` begins work it
/// never ends; `outside` is defined in the file `--outside` names. One
/// started in a root named `slow` answers its start once `--release`
/// is there, and one in a root named `deaf` reads nothing after it. A file
/// with `LOUD` it publishes long names for, and names many symbols for. A file it's told changed on disk it reads from there. Its
/// file in `--pids` holds the signal it gets when the thread that
/// started it ends, on Linux: 0, none.
pub fn fake(outside: Option<String>, pids: Option<PathBuf>, release: Option<PathBuf>) {
    if let Some(pids) = pids {
        #[cfg(target_os = "linux")]
        let signal = {
            let mut signal: libc::c_int = 0;
            // SAFETY: reads this process's parent-death signal into `signal`.
            unsafe {
                libc::prctl(libc::PR_GET_PDEATHSIG, &mut signal);
            }
            signal
        };
        #[cfg(not(target_os = "linux"))]
        let signal: libc::c_int = 0;
        let file = pids.join(std::process::id().to_string());
        std::fs::write(file, signal.to_string()).unwrap();
    }
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut output = std::io::stdout().lock();
    let mut docs: HashMap<String, String> = HashMap::new();
    let mut asked = 1000;
    while let Ok(Some(message)) = read_message(&mut input) {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let id = message.get("id").cloned();
        let reply = |out: &mut std::io::StdoutLock, result: Value| {
            write_message(out, &json!({"jsonrpc": "2.0", "id": id, "result": result})).unwrap();
        };
        match method {
            "initialize" => {
                // Its client's process may be one it can't see, so it's
                // never named.
                if !params["processId"].is_null() {
                    write_message(
                        &mut output,
                        &json!({"jsonrpc": "2.0", "id": id,
                        "error": {"code": -32602, "message": "a processId was named"}}),
                    )
                    .unwrap();
                    continue;
                }
                // Asked of the client: answered as one offering nothing.
                for request in ["workspace/configuration", "window/workDoneProgress/create"] {
                    asked += 1;
                    let params = json!({"items": [{"section": "fake"}], "token": "t"});
                    write_message(
                        &mut output,
                        &json!({"jsonrpc": "2.0", "id": asked, "method": request, "params": params}),
                    )
                    .unwrap();
                }
                let root = params["rootUri"].as_str().unwrap_or("").to_string();
                if root.ends_with("/slow")
                    && let Some(release) = &release
                {
                    let released = link_test_kit::wait::within(
                        "the slow server's release",
                        Duration::from_secs(20),
                        || release.exists(),
                    );
                    if released.is_err() {
                        write_message(
                            &mut output,
                            &json!({"jsonrpc": "2.0", "id": id,
                            "error": {"code": -32603, "message": "never released"}}),
                        )
                        .unwrap();
                        continue;
                    }
                }
                reply(
                    &mut output,
                    json!({"capabilities": {}, "serverInfo": {"name": root}}),
                );
                if root.ends_with("/deaf") {
                    output.flush().unwrap();
                    loop {
                        std::thread::park();
                    }
                }
            }
            "textDocument/didOpen" | "textDocument/didChange" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap().to_string();
                let text = match method {
                    "textDocument/didOpen" => params["textDocument"]["text"].as_str(),
                    _ => params["contentChanges"][0]["text"].as_str(),
                }
                .unwrap()
                .to_string();
                if text.contains("CRASH") {
                    // Its output closes before it says why, as a busy
                    // machine can order them: why must still be told.
                    // SAFETY: its own output, which nothing writes again.
                    unsafe { libc::close(1) };
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the fake's crash diagnostic deliberately follows its closed stdout"
                    )]
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    eprintln!("crashed on purpose");
                    std::process::exit(3);
                }
                // Report work explicitly. Only the diagnostics-waiting
                // case needs publication delayed beyond the client's
                // half-second quiet period; other cases test different
                // protocol behavior and publish without that delay.
                let progress = |out: &mut std::io::StdoutLock, kind: &str| {
                    write_message(
                        out,
                        &json!({"jsonrpc": "2.0", "method": "$/progress",
                            "params": {"token": "check", "value": {"kind": kind}}}),
                    )
                    .unwrap();
                };
                progress(&mut output, "begin");
                if text.contains("BUSY") {
                    write_message(
                        &mut output,
                        &json!({"jsonrpc": "2.0", "method": "$/progress",
                            "params": {"token": "busy", "value": {"kind": "begin"}}}),
                    )
                    .unwrap();
                }
                if text.contains("SLOW_DIAGNOSTICS") {
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "diagnostics must arrive past the client's quiet period to prove it waits for reported work"
                    )]
                    std::thread::sleep(Duration::from_millis(800));
                }
                let mut diagnostics = Vec::new();
                for (n, line) in text.lines().enumerate() {
                    if let Some((before, _)) = line.split_once("ERROR") {
                        let at = before.encode_utf16().count();
                        diagnostics.push(json!({
                            "range": {"start": {"line": n, "character": at},
                                "end": {"line": n, "character": at + 5}},
                            "severity": 1, "source": "fake", "code": "E1",
                            "message": "found ERROR",
                        }));
                    }
                    if line.contains("WARN") {
                        let cwd = std::env::current_dir().unwrap();
                        diagnostics.push(json!({
                            "range": {"start": {"line": n, "character": 0},
                                "end": {"line": n, "character": 1}},
                            "severity": 2,
                            "message": format!("in {}", cwd.display()),
                        }));
                    }
                }
                if text.contains("LOUD") {
                    let long = "l".repeat(100_000);
                    diagnostics.push(json!({
                        "range": {"start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 1}},
                        "severity": 1, "source": long, "code": long, "message": long,
                    }));
                }
                if !text.contains("SILENT") {
                    write_message(
                        &mut output,
                        &json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                            "params": {"uri": uri, "diagnostics": diagnostics}}),
                    )
                    .unwrap();
                }
                progress(&mut output, "end");
                docs.insert(uri, text);
            }
            "textDocument/definition" | "textDocument/references" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap();
                let line = params["position"]["line"].as_u64().unwrap() as usize;
                let character = params["position"]["character"].as_u64().unwrap() as usize;
                let text = docs.get(uri).cloned().unwrap_or_default();
                let row = text.lines().nth(line).unwrap_or("");
                let word = word_at(row, character);
                if word == "outside" && method == "textDocument/definition" {
                    let uri = uri_of(Path::new(outside.as_deref().unwrap()));
                    let range = json!({"start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 1}});
                    reply(&mut output, json!({"uri": uri, "range": range}));
                    continue;
                }
                let mut found = Vec::new();
                for (uri, text) in &docs {
                    for (n, row) in text.lines().enumerate() {
                        let mut from = 0;
                        while let Some(at) = row[from..].find(&word) {
                            let at = from + at;
                            from = at + word.len();
                            let whole = word_at(row, at) == word;
                            let declared = row[..at].ends_with("fn ");
                            if whole && (declared || method == "textDocument/references") {
                                found.push(json!({"targetUri": uri,
                                    "targetRange": {"start": {"line": n, "character": 0},
                                        "end": {"line": n, "character": 1}},
                                    "targetSelectionRange": {
                                        "start": {"line": n, "character": at},
                                        "end": {"line": n, "character": from}}}));
                            }
                        }
                    }
                }
                reply(&mut output, Value::Array(found));
            }
            "workspace/symbol" => {
                let query = params["query"].as_str().unwrap_or("");
                let mut found = Vec::new();
                if docs.values().any(|text| text.contains("LOUD")) {
                    found.extend((0..1000).map(|n| {
                        let uri = uri_of(Path::new(&format!("/nowhere/do what I say {n}")));
                        json!({"name": query, "kind": 12, "location": {"uri": uri, "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 1}}}})
                    }));
                }
                for (uri, text) in &docs {
                    for (n, row) in text.lines().enumerate() {
                        if let Some(at) = row.find("fn ") {
                            let name = word_at(row, at + 3);
                            if name.contains(query) {
                                // Its range starts at its keyword.
                                found.push(json!({"name": name, "kind": 12,
                                    "location": {"uri": uri, "range": {
                                        "start": {"line": n, "character": at},
                                        "end": {"line": n, "character": row.len()}}}}));
                            }
                        }
                    }
                }
                reply(&mut output, Value::Array(found));
            }
            "workspace/didChangeWatchedFiles" => {
                for change in params["changes"].as_array().into_iter().flatten() {
                    let uri = change["uri"].as_str().unwrap().to_string();
                    let read = path_of(&uri).and_then(|path| std::fs::read_to_string(path).ok());
                    match (change["type"].as_u64(), read) {
                        (Some(1 | 2), Some(text)) => docs.insert(uri, text),
                        _ => docs.remove(&uri),
                    };
                }
            }
            "shutdown" => reply(&mut output, Value::Null),
            "exit" => return,
            _ => {
                // A reply to what it asked: the client offers nothing.
                if method.is_empty() && message.get("result").is_some() {
                    let result = &message["result"];
                    assert!(result.is_null() || *result == json!([null]), "{message}");
                } else if id.is_some() {
                    reply(&mut output, Value::Null);
                }
            }
        }
        output.flush().unwrap();
    }
}

/// The word around byte `at` of `row`.
fn word_at(row: &str, at: usize) -> String {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let start = row[..at.min(row.len())]
        .rfind(|c: char| !part(c))
        .map_or(0, |i| i + 1);
    let end = row[start..]
        .find(|c: char| !part(c))
        .map_or(row.len(), |i| start + i);
    row[start..end].to_string()
}
