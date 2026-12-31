//! `lnk model runtime add`: a runtime at an address of its own is listed as the
//! ones at the default ports are (`lnk model runtime list --json`, which `lnk agent
//! start` reads), served by its model's name, and removed again.

use std::process::Stdio;

use axum::{Json, Router, routing::get};
use link_test_kit::TempDir;
use serde_json::{Value, json};

/// Ollama's own port, held from other tests, each in a process of its own:
/// by one that serves at it, and by one that lists what answers there.
fn ollamas_port() -> link_test_kit::HeldNumber {
    let wait = std::time::Duration::from_secs(30);
    link_test_kit::eventually("Ollama's port held", wait, || {
        link_test_kit::HeldNumber::hold("ollama", 11434)
    })
}

/// A model someone is building: its own port, OpenAI's `/v1/models`.
async fn start_server() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = Router::new().route(
        "/v1/models",
        get(|| async { Json(json!({"object": "list", "data": [{"id": "my-model-lnk-test"}]})) }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://localhost:{port}")
}

/// A runtime that answers and has no models is running: the list of models
/// names it, rather than say nothing runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_runtime_with_no_models_is_named_as_running() {
    let _port = ollamas_port();
    let home = TempDir::new("no-models");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://localhost:{}", listener.local_addr().unwrap().port());
    let app = Router::new().route(
        "/v1/models",
        get(|| async { Json(json!({"object": "list", "data": null})) }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let added = lnk(&home, &["runtime", "add", &url, "--name", "bare"]);
    assert!(added.status.success(), "{added:?}");
    let output = lnk(&home, &["list"]);
    let said = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    assert!(!said.contains("No model runtime is running"), "{said}");
    assert!(said.contains("bare") && said.contains(&url), "{said}");
    let output = lnk(&home, &["list", "--json"]);
    let names: Vec<String> = serde_json::from_slice(&output.stdout).unwrap();
    assert!(names.is_empty(), "{names:?}");
}

/// Uninstalling Link deletes nothing of an Ollama that answers: no part it
/// offers is Ollama's, and deleting every part asks Ollama for nothing. What
/// stays is said, with Ollama's own command. The runtimes added are Link's
/// list, and go.
#[tokio::test(flavor = "multi_thread")]
async fn an_uninstall_leaves_ollama_and_its_models() {
    let _port = ollamas_port();
    // Where Ollama answers, held here so that no real one can be asked.
    let listener = match tokio::net::TcpListener::bind("127.0.0.1:11434").await {
        Ok(listener) => listener,
        Err(err) => {
            link_test_kit::gate::lacks("Ollama's own port", err, None);
            return;
        }
    };
    let models = std::sync::Arc::new(std::sync::Mutex::new(vec!["qwen3:8b", "llama3:8b"]));
    let (listed, deleted) = (models.clone(), models.clone());
    let list = get(async move || {
        let models = listed.lock().unwrap().clone();
        let models: Vec<Value> = models.iter().map(|id| json!({"id": id})).collect();
        Json(json!({"object": "list", "data": models}))
    });
    let delete = axum::routing::delete(async move |Json(body): Json<Value>| {
        deleted.lock().unwrap().retain(|id| body["model"] != *id);
    });
    let app = Router::new()
        .route("/v1/models", list)
        .route("/api/delete", delete);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let home = TempDir::new("ollama-stays");
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let program = home.join("bin/ollama");
    link_test_kit::write_program(&program, "#!/bin/sh\nexit 1\n").unwrap();
    let uninstall = |args: &[&str]| {
        let output = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-model"), &home)
            .arg("uninstall")
            .args(args)
            .env("PATH", home.join("bin"))
            .env("LNK_SERVICES", "off")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    let url = start_server().await;
    let added = lnk(&home, &["runtime", "add", &url, "--name", "mine"]);
    assert!(added.status.success(), "{added:?}");
    let kept: Value = serde_json::from_slice(&uninstall(&["--parts", "--json"])).unwrap();
    let parts = kept["parts"].as_array().unwrap();
    assert!(!parts.is_empty(), "{kept}");
    for part in parts {
        uninstall(&["--delete", part["name"].as_str().unwrap()]);
    }
    assert_eq!(*models.lock().unwrap(), ["qwen3:8b", "llama3:8b"]);
    assert!(!kept["parts"].to_string().contains("Ollama"), "{kept}");
    let stays = kept["stays"].as_str().unwrap();
    assert!(stays.contains("ollama rm <model>"), "{stays}");
    let runtimes = String::from_utf8(lnk(&home, &["runtime", "list", "--json"]).stdout).unwrap();
    assert!(!runtimes.contains("mine"), "{runtimes}");
}

fn lnk(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-model"), home)
        .args(args)
        .env("LNK_SERVICES", "off")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn listed(config: &std::path::Path) -> Vec<Value> {
    let output = lnk(config, &["runtime", "list", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_added_address_is_listed_served_and_forgotten() {
    let config = TempDir::new("added");
    let url = start_server().await;
    let config = &config;

    let ours = |runtimes: &[Value]| {
        runtimes
            .iter()
            .find(|r| r["base_url"] == url.as_str())
            .cloned()
    };
    assert_eq!(ours(&listed(config)), None);

    let output = lnk(
        config,
        &["runtime", "add", &format!("{url}/v1"), "--name", "mymodel"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("It serves my-model-lnk-test"), "{stderr}");
    assert_eq!(
        ours(&listed(config)),
        Some(
            json!({"name": "mymodel", "base_url": url, "models": ["my-model-lnk-test"],
            "added": true, "state": "running"})
        )
    );

    // An address nothing answers at is listed too, until it's removed.
    let quiet = link_test_kit::net::HeldNumber::port();
    let quiet_url = format!("http://localhost:{}", quiet.port_number());
    let output = lnk(config, &["runtime", "add", &quiet_url, "--name", "quiet"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let row = listed(config).into_iter().find(|r| r["name"] == "quiet");
    assert_eq!(
        row,
        Some(json!({"name": "quiet", "base_url": quiet_url, "models": [],
            "added": true, "state": "not_answering"}))
    );
    assert!(
        lnk(config, &["runtime", "remove", "quiet"])
            .status
            .success()
    );
    assert!(!listed(config).iter().any(|r| r["name"] == "quiet"));

    // Served by name until the caller closes stdin.
    let mut serve = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-model"), config)
        .args(["serve", "--model", "my-model-lnk-test", "--json"])
        .env("LNK_SERVICES", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(serve.stdout.take().unwrap()),
        &mut line,
    )
    .unwrap();
    let served: Value = serde_json::from_str(&line).unwrap();
    assert!(
        served["description"]
            .as_str()
            .unwrap()
            .contains(&format!("{url}/v1 (mymodel, model my-model-lnk-test)")),
        "{served}"
    );
    drop(serve.stdin.take());
    serve.wait().unwrap();

    let output = lnk(config, &["runtime", "remove", "mymodel"]);
    assert!(output.status.success());
    assert_eq!(ours(&listed(config)), None);
    let output = lnk(config, &["runtime", "remove", &url]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no runtime added as"));

    // An address off this machine is refused.
    let output = lnk(config, &["runtime", "add", "http://example.com:5000"]);
    assert!(!output.status.success());
}
