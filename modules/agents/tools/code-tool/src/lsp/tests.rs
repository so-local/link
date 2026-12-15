use super::*;

#[test]
fn a_path_and_its_uri_round_trip() {
    for path in ["/a/b.rs", "/with space/ü.rs", "/odd%name#1?.rs"] {
        let uri = uri_of(Path::new(path));
        assert!(!uri[7..].contains([' ', '#', '?']), "{uri}");
        assert_eq!(path_of(&uri).unwrap(), Path::new(path));
    }
    assert_eq!(path_of("file:///x%20y").unwrap(), Path::new("/x y"));
    assert_eq!(path_of("file://localhost/x").unwrap(), Path::new("/x"));
    assert!(path_of("https://example.com/x").is_none());
    assert!(path_of("file://elsewhere/x").is_none());
}

#[test]
fn messages_are_framed_by_their_length() {
    let mut out = Vec::new();
    write_message(&mut out, &json!({"a": "é"})).unwrap();
    write_message(&mut out, &json!({"b": 2})).unwrap();
    let mut input = std::io::Cursor::new(out);
    assert_eq!(
        read_message(&mut input).unwrap().unwrap(),
        json!({"a": "é"})
    );
    assert_eq!(read_message(&mut input).unwrap().unwrap(), json!({"b": 2}));
    assert!(read_message(&mut input).unwrap().is_none());
    let huge = format!("Content-Length: {}\r\n\r\n", limits().body_max + 1);
    assert!(read_message(&mut std::io::Cursor::new(huge)).is_err());
    let cut = "Content-Length: 10\r\n\r\n{}";
    assert!(read_message(&mut std::io::Cursor::new(cut)).is_err());
    // A header line without its end is bounded, never read whole.
    let endless = "X".repeat(limits().header_max * 4);
    let err = read_message(&mut std::io::Cursor::new(endless)).unwrap_err();
    assert!(format!("{err:#}").contains("header line past"), "{err:#}");
}

/// A reply no caller waits on, late or never asked, is dropped; work
/// in progress and a file's diagnostics are bounded.
#[test]
fn what_a_server_sends_is_bounded() {
    let mut state = State::default();
    for token in 0..limits().progress_max * 2 {
        heard(
            &mut state,
            "$/progress",
            json!({"token": token, "value": {"kind": "begin"}}),
        );
    }
    assert_eq!(state.progress.len(), limits().progress_max);
    let many: Vec<Value> = (0..limits().diagnostics_max + 5)
        .map(|n| json!({"message": n.to_string()}))
        .collect();
    heard(
        &mut state,
        "textDocument/publishDiagnostics",
        json!({"uri": "file:///a.rs", "diagnostics": many}),
    );
    assert_eq!(
        state.diagnostics["file:///a.rs"].len(),
        limits().diagnostics_max
    );
}

/// Diagnostics published under another encoding of a file's URI are
/// that file's.
#[test]
fn a_file_is_one_file_however_its_uri_is_encoded() {
    let mut state = State::default();
    heard(
        &mut state,
        "textDocument/publishDiagnostics",
        json!({"uri": "file:///w/%61%20b.rs", "diagnostics": [{"message": "x"}]}),
    );
    let ours = uri_of(Path::new("/w/a b.rs"));
    assert_eq!(state.diagnostics[&ours].len(), 1);
    assert_eq!(state.published[&ours], 1);
}

#[test]
fn work_in_progress_and_diagnostics_are_followed() {
    let mut state = State::default();
    assert!(heard(
        &mut state,
        "$/progress",
        json!({"token": 1, "value": {"kind": "begin"}})
    ));
    assert_eq!(state.progress.len(), 1);
    heard(
        &mut state,
        "$/progress",
        json!({"token": 1, "value": {"kind": "end"}}),
    );
    assert!(state.progress.is_empty());
    let uri = "file:///a.rs";
    heard(
        &mut state,
        "textDocument/publishDiagnostics",
        json!({"uri": uri, "diagnostics": [{"message": "x"}]}),
    );
    assert_eq!(state.diagnostics[uri].len(), 1);
    heard(
        &mut state,
        "textDocument/publishDiagnostics",
        json!({"uri": uri, "diagnostics": []}),
    );
    assert!(!state.diagnostics.contains_key(uri));
    assert_eq!(state.published[uri], 2);
    assert!(!heard(&mut state, "window/logMessage", json!({})));
}

#[test]
fn a_server_s_requests_are_answered_as_a_client_offering_its_settings() {
    let root = Path::new("/r");
    let none = json!({});
    let config = answer(
        "workspace/configuration",
        Some(&json!({"items": [{}, {}]})),
        root,
        &none,
        json!(3),
    );
    assert_eq!(
        config,
        json!({"jsonrpc": "2.0", "id": 3, "result": [{}, {}]})
    );
    // Each section asked, from the settings, dotted or whole.
    let settings =
        json!({"rust-analyzer": {"workspace": {"symbol": {"search": {"kind": "all_symbols"}}}}});
    let config = answer(
        "workspace/configuration",
        Some(&json!({"items": [
            {"section": "rust-analyzer"},
            {"section": "rust-analyzer.workspace.symbol.search.kind"},
            {"section": "gopls"},
        ]})),
        root,
        &settings,
        json!(4),
    );
    assert_eq!(
        config["result"],
        json!([settings["rust-analyzer"], "all_symbols", null])
    );
    let edit = answer("workspace/applyEdit", None, root, &none, json!("e"));
    assert_eq!(edit["result"]["applied"], false);
    let unknown = answer("custom/thing", None, root, &none, json!(4));
    assert_eq!(unknown["error"]["code"], -32601);
    // Watching files is refused; another registration is taken.
    let watch = json!({"registrations": [
        {"id": "1", "method": "workspace/didChangeWatchedFiles", "registerOptions": {}}]});
    let refused = answer(
        "client/registerCapability",
        Some(&watch),
        root,
        &none,
        json!(5),
    );
    assert_eq!(refused["error"]["code"], -32803);
    let other = json!({"registrations": [{"id": "2", "method": "textDocument/didSave"}]});
    let taken = answer(
        "client/registerCapability",
        Some(&other),
        root,
        &none,
        json!(6),
    );
    assert_eq!(taken["result"], Value::Null);
}
