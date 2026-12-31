//! `lnk-telegram send` uploads a file to the owner's chat.

use axum::{Json, Router, body::Bytes, http::Uri, routing::post};
use link_connection_contract::{Bridge, SendingOn, stated};
use serde_json::json;

#[tokio::test]
async fn a_file_is_uploaded_to_the_owners_chat() {
    let folder = link_test_kit::TempDir::new("telegram-file");
    let file = folder.join("chart.csv");
    std::fs::write(&file, "a,b\n1,2\n").unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let (heard, mut hears) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let said = move |uri: Uri, body: Bytes| {
        let heard = heard.clone();
        async move {
            assert!(uri.path().ends_with("/sendDocument"), "{uri}");
            heard.send(body.to_vec()).unwrap();
            Json(json!({"ok": true, "result": {"message_id": 7}}))
        }
    };
    tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback(post(said)))
            .await
            .unwrap();
    });
    let sending = SendingOn {
        bridge: Bridge {
            settings: link_secretive::Secret::new(link_secretive::Json(
                json!({"bot_token": "1:secret-of-twenty-characters", "allowed_users": [42]}),
            )),
            ..Default::default()
        },
        chat: "42".into(),
        file: Some(file),
        ..Default::default()
    };
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-telegram"), &folder);
    command
        .arg("send")
        .env("LNK_TELEGRAM_API", &api)
        .env("NO_PROXY", "*");
    let mut child = tokio::process::Command::from(command)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let line = stated(&sending).unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut stdin, line.as_bytes())
        .await
        .unwrap();
    drop(stdin);
    let status = tokio::time::timeout(std::time::Duration::from_secs(30), child.wait());
    assert!(status.await.unwrap().unwrap().success());
    let form = String::from_utf8(hears.recv().await.unwrap()).unwrap();
    assert!(form.contains("filename=\"chart.csv\""), "{form}");
    assert!(form.contains("a,b\n1,2\n"), "{form}");
}
