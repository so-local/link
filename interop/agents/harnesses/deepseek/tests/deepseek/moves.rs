//! Moving an agent in from a `dsh` installed on its own, and back out:
//! `dsh` keeps everything in `~/.dsh`, and what a person set there
//! (keys, providers, skills, MCP servers) stays theirs both ways.

#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use link_test_kit::{Deadline, TempDir, env};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_lnk-deepseek");

/// `lnk-deepseek <args>` in `home`, with `input` on its stdin and `bin`
/// of `home` on its `PATH`: what it printed, once it succeeded.
fn run(home: &Path, args: &str, input: &str) -> String {
    let given = home.join("stdin.json");
    std::fs::write(&given, input).unwrap();
    let deadline = Deadline::new(args, Duration::from_secs(60));
    let out = deadline.output(env::command("sh", home).args([
        "-c",
        &format!("PATH=\"$HOME/bin:$PATH\" exec \"$0\" {args} < \"$1\""),
        PROGRAM,
        &given.display().to_string(),
    ]));
    assert!(
        out.status.success(),
        "lnk-deepseek {args} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn yaml(path: &Path) -> Value {
    serde_norway::from_str(&read(path)).unwrap()
}

fn rows(patch: &Value) -> Vec<Value> {
    patch.as_array().unwrap().clone()
}

fn inserted(patch: &Value) -> Vec<Value> {
    rows(patch)
        .iter()
        .flat_map(|r| r["insert"].as_array().cloned().unwrap_or_default())
        .collect()
}

fn configure(home: &Path) {
    std::fs::create_dir_all(home.join("files")).unwrap();
    let settings = json!({
        "files": home.join("files").display().to_string(),
        "model": {"provider": "ollama", "name": "small", "base_url": "http://127.0.0.1:11434", "api_key": ""},
        "endpoint_key": "the-endpoint-key",
    });
    run(home, "configure", &settings.to_string());
}

/// What its `dsh` keeps is in `~/.dsh`, where `dsh` puts it, with its
/// `.env` of keys.
#[test]
fn a_standalone_install_is_where_dsh_puts_it() {
    let home = TempDir::new("deepseek-traces");
    let traces: Value = serde_json::from_str(&run(&home, "traces", "")).unwrap();
    assert_eq!(
        traces,
        json!([
            {"kind": "home", "path": "~/.dsh"},
            {"kind": "secrets", "path": "~/.dsh/.env"},
            {"kind": "shared", "path": "~/.agents"},
        ])
    );
}

/// The keys of the store's records are named and taken out as its
/// references are, and a sign-in of an account stays.
#[test]
fn a_key_in_a_record_of_its_store_is_named_and_taken() {
    let home = TempDir::new("deepseek-records");
    let store = home.join(".dsh/.credentials.yaml");
    write(
        &store,
        "version: 1\nrefs:\n  ONE_KEY: first-key\nrecords:\n  llm-pi-ai/acme:\n    kind: api-key\n    key: second-key\n    env:\n      ACME_TOKEN: third-key\n  deepseek/account:\n    kind: grant\n    payload: {token: fourth}\n",
    );
    let said: Value = serde_json::from_str(&run(
        &home,
        &format!("secrets {}", home.join(".dsh").display()),
        "",
    ))
    .unwrap();
    assert_eq!(
        said["variables"],
        json!([
            {"name": "ONE_KEY", "value": "first-key"},
            {"name": "LLM_PI_AI_ACME_KEY", "value": "second-key"},
            {"name": "ACME_TOKEN", "value": "third-key"},
        ])
    );
    run(
        &home,
        &format!("clean {}", home.display()),
        &json!(["first-key", "second-key", "third-key"]).to_string(),
    );
    let kept = read(&store);
    for key in ["first-key", "second-key", "third-key"] {
        assert!(!kept.contains(key), "{kept}");
    }
    assert!(kept.contains("fourth"), "{kept}");
}

/// Set up to run under Link, a person's `dsh` home keeps its keys,
/// providers and skill folders, and the MCP servers its other profiles
/// named reach the profile Link runs.
#[test]
fn under_link_it_keeps_what_the_person_set() {
    let home = TempDir::new("deepseek-kept");
    let dsh = home.join(".dsh");
    write(
        &dsh.join(".credentials.yaml"),
        "version: 1\nrefs:\n  OTHER_KEY: mine\n",
    );
    write(
        &dsh.join("profiles/acp/cordis.patch.yml"),
        "- id: llm-pi-ai\n  config:\n    providers:\n      local-gw:\n        api: openai-completions\n        baseURL: http://127.0.0.1:1/v1\n        models: [{id: m}]\n- id: skill-filesystem\n  config:\n    customSkillDirs: [/srv/team-skills]\n- insert:\n    - id: mcp-here\n      name: '@deepseek-ai/dsh-mcp-client'\n      config: {serverName: here, transport: stdio, command: here-server}\n",
    );
    write(
        &dsh.join("profiles/web/cordis.patch.yml"),
        "# mine\n- id: mcp-manager\n  config:\n    servers:\n      docs:\n        transport: streamable-http\n        url: https://mcp.example.com/mcp\n      off:\n        transport: stdio\n        command: off-server\n        enabled: false\n- insert:\n    - id: mcp-mine\n      name: '@deepseek-ai/dsh-mcp-client'\n      config:\n        serverName: mine\n        transport: stdio\n        command: mine-server\n        args: [--fast]\n        cwd: !!js process.cwd()\n    - id: mcp-again\n      name: '@deepseek-ai/dsh-mcp-client'\n      config: {serverName: here, transport: stdio, command: again}\n",
    );
    configure(&home);

    let kept = yaml(&dsh.join(".credentials.yaml"));
    assert_eq!(kept["refs"]["OTHER_KEY"], "mine", "{kept}");
    assert_eq!(kept["refs"]["LNK_MODEL_CREDENTIAL"], "none", "{kept}");

    let patch = yaml(&dsh.join("link.patch.yml"));
    // Link's provider is a row of its own: theirs stay as they set them.
    assert!(
        rows(&patch).iter().all(|r| r["id"] != "llm-pi-ai"),
        "{patch}"
    );
    let link = inserted(&patch)
        .into_iter()
        .find(|r| r["id"] == "llm-pi-ai-link")
        .expect("Link's provider row");
    assert_eq!(link["config"]["provider"], "link");
    let servers: Vec<Value> = inserted(&patch)
        .into_iter()
        .filter(|r| r["name"] == "@deepseek-ai/dsh-mcp-client")
        .map(|r| r["config"].clone())
        .collect();
    assert_eq!(
        servers,
        [
            json!({"serverName": "docs", "transport": "streamable-http", "url": "https://mcp.example.com/mcp"}),
            json!({"serverName": "mine", "transport": "stdio", "command": "mine-server", "args": ["--fast"], "cwd": {"__jsExpr": "process.cwd()"}}),
        ]
    );
    let skills = rows(&patch)
        .into_iter()
        .find(|r| r["id"] == "skill-filesystem")
        .unwrap();
    let dirs = skills["config"]["customSkillDirs"].as_array().unwrap();
    assert_eq!(dirs[0], "/srv/team-skills", "{dirs:?}");
    assert_eq!(dirs.len(), 2, "{dirs:?}");
}

/// Moved out, the model Link ran it on is a provider every profile
/// knows, so its chats go on in `dsh`; what the person set stays.
#[test]
fn moved_out_every_profile_knows_links_provider() {
    let home = TempDir::new("deepseek-out");
    let dsh = home.join(".dsh");
    write(&home.join("bin/dsh"), "#!/bin/sh\n");
    write(
        &dsh.join(".credentials.yaml"),
        "version: 1\nrefs:\n  OTHER_KEY: mine\n",
    );
    let theirs = "# my own\n- id: web-fetch-http\n  disabled: true\n";
    write(&dsh.join("cordis.patch.yml"), theirs);
    let chosen = "- id: agent-default-model\n  config: {provider: local-gw, model: m}\n";
    write(&dsh.join("profiles/mine/cordis.patch.yml"), chosen);
    // Its one-shot jobs take keys from their environment.
    write(&dsh.join("profiles/headless/cordis.patch.yml"), "[]\n");
    write(&dsh.join("link.patch.yml"), "[]");
    write(&dsh.join("link-tools.json"), "{}");
    let model = json!({"provider": "ollama", "name": "small", "base_url": "http://127.0.0.1:11434", "api_key": ""});
    // Twice: a move carried on writes the same.
    for _ in 0..2 {
        run(
            &home,
            &format!("native {}", dsh.display()),
            &model.to_string(),
        );
    }

    assert!(!dsh.join("link.patch.yml").exists() && !dsh.join("link-tools.json").exists());
    let text = read(&dsh.join("cordis.patch.yml"));
    assert!(text.starts_with(theirs), "{text}");
    let patch = yaml(&dsh.join("cordis.patch.yml"));
    let providers: Vec<Value> = inserted(&patch)
        .into_iter()
        .filter(|r| r["id"] == "llm-pi-ai-link")
        .collect();
    assert_eq!(providers.len(), 1, "{patch}");
    assert_eq!(
        providers[0]["config"]["baseURL"],
        "http://127.0.0.1:11434/v1"
    );
    let kept = yaml(&dsh.join(".credentials.yaml"));
    assert_eq!(kept["refs"]["OTHER_KEY"], "mine", "{kept}");
    // `dsh` refuses an empty key.
    assert_eq!(kept["refs"]["LNK_MODEL_CREDENTIAL"], "none", "{kept}");
    let web = yaml(&dsh.join("profiles/web/cordis.patch.yml"));
    assert_eq!(
        rows(&web),
        [json!({"id": "agent-default-model", "config": {"provider": "link", "model": "small"}})]
    );
    let acp = yaml(&dsh.join("profiles/acp/cordis.patch.yml"));
    assert!(
        rows(&acp)
            .contains(&json!({"id": "acp", "config": {"provider": "link", "model": "small"}})),
        "{acp}"
    );
    // A profile with a model of its own keeps it.
    assert_eq!(read(&dsh.join("profiles/mine/cordis.patch.yml")), chosen);
    assert_eq!(
        read(&dsh.join("profiles/headless/cordis.patch.yml")),
        "[]
"
    );

    // Brought under Link again, the rows the move wrote go: Link's own
    // layer says them.
    configure(&home);
    assert_eq!(read(&dsh.join("cordis.patch.yml")), theirs);
}

/// Its schedules are in `dsh`'s stores, which a move of the machine
/// keeps: only what `dsh` makes again is left out.
#[test]
fn a_move_keeps_its_stores() {
    let home = TempDir::new("deepseek-state");
    let state: Value = serde_json::from_str(&run(&home, "state show", "")).unwrap();
    assert_eq!(state["include"][0], "~/.dsh", "{state}");
    let exclude = state["exclude"].as_array().unwrap();
    assert!(exclude.contains(&json!("~/.dsh/storages/session_projcache")));
    assert!(!exclude.contains(&json!("~/.dsh/storages")), "{state}");
}

/// A profile Link doesn't run whose settings can't be read is said and
/// left out: the agent still starts. The one it runs isn't.
#[test]
fn an_unreadable_profile_of_theirs_is_left_out() {
    let home = TempDir::new("deepseek-unreadable");
    write(
        &home.join(".dsh/profiles/web/cordis.patch.yml"),
        "- id: [\n",
    );
    configure(&home);
    assert!(home.join(".dsh/link.patch.yml").is_file());
    write(
        &home.join(".dsh/profiles/acp/cordis.patch.yml"),
        "- id: [\n",
    );
    let settings = json!({
        "files": home.join("files").display().to_string(),
        "model": {"provider": "ollama", "name": "small", "base_url": "http://127.0.0.1:11434", "api_key": ""},
        "endpoint_key": "the-endpoint-key",
    });
    let given = home.join("stdin.json");
    std::fs::write(&given, settings.to_string()).unwrap();
    let out = env::command("sh", &home)
        .args([
            "-c",
            "exec \"$0\" configure < \"$1\"",
            PROGRAM,
            &given.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("profiles/acp/cordis.patch.yml"), "{error}");
}
