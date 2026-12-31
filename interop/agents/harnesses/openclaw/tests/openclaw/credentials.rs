//! The credentials OpenClaw is handed and keeps: none on a command line
//! this adapter builds, and what it keeps in an agent's home listed by
//! `lnk secret list` (`link-core` beside this folder, built there).

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use link_test_kit::TempDir;
use serde_json::{Value, json};

/// The sandbox proxy's secret, in the addresses Link hands it.
const SECRET: &str = "0123456789abcdef0123456789abcdef";
const BOT_TOKEN: &str = "123:the-telegram-bot-token";
const GATEWAY_TOKEN: &str = "the-gateway-token-0123456789";

fn adapter() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_lnk-openclaw"))
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// `lnk-openclaw <args>` in home `home`, `stdin` on its standard input.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn run(home: &Path, args: &[&str], stdin: &str) -> std::process::Output {
    use std::io::Write;
    let mut child = Command::new(adapter())
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(home))
        .env("LNK_AGENT_ID", "aaaaaaaaaaaa")
        .env("LNK_OWNER", "me@box")
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn configure(home: &Path, settings: &Value) {
    let out = run(home, &["configure"], &settings.to_string());
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn env_file(home: &Path) -> String {
    std::fs::read_to_string(home.join(".openclaw/.env")).unwrap()
}

#[test]
fn no_secret_is_on_a_command_line_it_builds() {
    let home = TempDir::new("openclaw-argv");
    // OpenClaw, as one that records each command line it's run with.
    let openclaw = link_files::layout::Hidden::OpenclawPrograms
        .in_home(&home)
        .join("bin/openclaw");
    std::fs::create_dir_all(openclaw.parent().unwrap()).unwrap();
    link_test_kit::write_program(
        &openclaw,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$HOME/argv.log\"\n",
    )
    .unwrap();
    let proxy = |path: &str| format!("http://127.0.0.1:40781/_link/url/{SECRET}/{path}");
    let model = proxy("local/11434");
    configure(
        &home,
        &json!({
            "files": home.join("Link").display().to_string(),
            "model": {"provider": "ollama", "name": "qwen3:8b", "base_url": model},
            "tools": {"gh": proxy("mcp/gh")},
            "memory": proxy("mcp/memory-main"),
            "telegram": {
                "bot_token": BOT_TOKEN,
                "allowed_users": [1],
                "api_root": "http://127.0.0.1:40781/_link/secret/telegram",
            },
        }),
    );
    let argv = std::fs::read_to_string(home.join("argv.log")).unwrap();
    assert!(argv.contains("models.providers.ollama"), "{argv}");
    for secret in [SECRET, BOT_TOKEN] {
        assert!(!argv.contains(secret), "{secret} on a command line: {argv}");
    }
    // The address is in its `.env`, which the provider's entry names.
    assert!(argv.contains("${LNK_OPENCLAW_MODEL_URL}"), "{argv}");
    assert!(
        env_file(&home).contains(&format!("LNK_OPENCLAW_MODEL_URL=\"{model}\"")),
        "{}",
        env_file(&home)
    );
    // The tools' own addresses are the hub's to pass on, this user's alone.
    let config = home.join(".openclaw/link-served.json");
    assert!(std::fs::read_to_string(&config).unwrap().contains(SECRET));
    let mode = std::fs::metadata(&config).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "{mode:o}");

    // The stand-in writes no settings: what `config set` would have.
    let config = home.join(".openclaw/openclaw.json");
    let mut written: Value = std::fs::read_to_string(&config)
        .map(|text| serde_json::from_str(&text).unwrap())
        .unwrap_or_else(|_| json!({}));
    written["models"]["providers"]["ollama"] = json!({"baseUrl": "${LNK_OPENCLAW_MODEL_URL}"});
    std::fs::write(&config, written.to_string()).unwrap();

    // A model with no address of its own: the variable goes once no
    // provider's entry names it.
    configure(
        &home,
        &json!({
            "files": home.join("Link").display().to_string(),
            "model": {"provider": "anthropic", "api_key": "sk-ant-api03-the-model-key"},
        }),
    );
    let argv = std::fs::read_to_string(home.join("argv.log")).unwrap();
    assert!(
        argv.contains("config unset models.providers.ollama"),
        "{argv}"
    );
    assert!(!argv.contains("sk-ant-api03"), "{argv}");
    assert!(
        !env_file(&home).contains("LNK_OPENCLAW_MODEL_URL"),
        "{}",
        env_file(&home)
    );
}

/// An agent `main` whose OpenClaw keeps its gateway's token in its home.
fn an_agent_with_openclaw(home: &Path) {
    let openclaw = home.join(".lnk/data/agents/main/harnesses/openclaw/.openclaw");
    write(
        &openclaw.join(".env"),
        &format!(
            "LNK_OPENCLAW_GATEWAY_TOKEN=\"{GATEWAY_TOKEN}\"\nTELEGRAM_BOT_TOKEN=\"{BOT_TOKEN}\"\n"
        ),
    );
}

fn listed(held: &[Value], what: &str, of: &str) -> Value {
    held.iter()
        .find(|c| c["what"] == what && c["of"].as_str().unwrap_or("").contains(of))
        .unwrap_or_else(|| panic!("no {what} of {of} in {held:?}"))
        .clone()
}

#[test]
fn it_says_what_openclaw_keeps_in_each_agent_s_home() {
    let home = TempDir::new("openclaw-parts");
    an_agent_with_openclaw(&home);
    let out = run(&home, &["uninstall", "--parts", "--json"], "");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let kept: Value = serde_json::from_str(&text).unwrap();
    let held = kept["parts"][0]["credentials"].as_array().unwrap();
    let token = listed(held, "A harness's token", "main's OpenClaw gateway");
    assert!(
        token["kept"]
            .as_str()
            .unwrap()
            .ends_with("harnesses/openclaw/.openclaw/.env (only yours)"),
        "{token}"
    );
    for value in [GATEWAY_TOKEN, BOT_TOKEN] {
        assert!(!text.contains(value), "{value} in {text}");
    }
    // Nothing of its own: it keeps none outside the agents' folders.
    assert_eq!(kept["parts"][0]["paths"], json!([]));
}

#[test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
fn lnk_secret_list_shows_what_openclaw_keeps() {
    let home = TempDir::new("openclaw-secret-list");
    an_agent_with_openclaw(&home);
    // `lnk` asks the modules beside it: its own, and this adapter.
    let core = link_test_kit::programs_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."));
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for program in ["lnk", "lnk-secret"] {
        std::fs::copy(core.join(program), bin.join(program)).unwrap();
    }
    std::fs::copy(adapter(), bin.join("lnk-openclaw")).unwrap();
    let out = Command::new(bin.join("lnk"))
        .args(["secret", "list", "--json"])
        .env_clear()
        .env("HOME", &*home)
        .env("XDG_RUNTIME_DIR", link_test_kit::env::made_runtime(&home))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("LNK_SERVICES", "off")
        .envs(link_test_kit::keychain::isolated(&home))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let listed_here: Value = serde_json::from_str(&text).unwrap();
    let held = listed_here["credentials"].as_array().unwrap();
    listed(held, "A harness's token", "main's OpenClaw gateway");
    for value in [GATEWAY_TOKEN, BOT_TOKEN] {
        assert!(!text.contains(value), "{value} in {text}");
    }
}

#[test]
fn rotating_tool_endpoints_refreshes_native_files_without_structural_cli_calls() {
    let home = TempDir::new("openclaw-tool-rotation");
    let launcher = link_files::layout::Hidden::OpenclawPrograms
        .in_home(&home)
        .join("bin/openclaw");
    std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    link_test_kit::write_program(
        &launcher,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$HOME/argv.log\"\n",
    )
    .unwrap();
    let mut settings = json!({
        "files": home.join("files"),
        "model": {"provider": "ollama", "name": "qwen3:8b", "base_url": "http://127.0.0.1:11434"},
        "tools": {"kit": "http://127.0.0.1:18001/first-tool-secret"},
        "memory": "http://127.0.0.1:18001/first-memory-secret"
    });
    // As Link hands them at a start: each address holds that start's own
    // secret, wherever it is in the settings.
    let start = |settings: &mut Value, secret: &str| {
        let at = |name: &str| format!("http://127.0.0.1:18001/{secret}/{name}");
        settings["actions"] = json!({"urls": {"model": at("model")}, "actions": ["model chat"]});
        settings["model"]["actions_url"] = at("model").into();
        settings["endpoint_key"] = secret.into();
        settings["tool_marks"] =
            json!([{"endpoint": at("mcp/kit"), "digest": "0".repeat(64), "whole": true}]);
    };
    start(&mut settings, "first-start-secret");
    configure(&home, &settings);
    let first = std::fs::read(home.join("argv.log")).unwrap();
    assert!(!first.is_empty());
    settings["tools"]["kit"] = "http://127.0.0.1:18002/rotated-tool-secret".into();
    settings["memory"] = "http://127.0.0.1:18002/rotated-memory-secret".into();
    start(&mut settings, "rotated-start-secret");
    configure(&home, &settings);
    assert_eq!(
        std::fs::read(home.join("argv.log")).unwrap(),
        first,
        "rotating endpoints reran structural configuration"
    );
    let path = home.join(".openclaw/link-served.json");
    let native = std::fs::read_to_string(&path).unwrap();
    assert!(native.contains("rotated-tool-secret") && native.contains("rotated-memory-secret"));
    assert!(!native.contains("first-tool-secret") && !native.contains("first-memory-secret"));
    settings["tools"] = json!({});
    settings["memory"] = Value::Null;
    configure(&home, &settings);
    assert_eq!(std::fs::read(home.join("argv.log")).unwrap(), first);
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("rotated-tool-secret")
    );
    settings["model"]["name"] = "another-model".into();
    configure(&home, &settings);
    assert_ne!(
        std::fs::read(home.join("argv.log")).unwrap(),
        first,
        "model changes must still configure the runtime"
    );
}

/// A provider of an earlier model that OpenClaw didn't let go of is unset
/// again at the next start, though nothing else changed by then; once it's
/// gone, a start with nothing changed runs none of OpenClaw's CLI.
#[test]
fn a_provider_that_stayed_is_unset_at_the_next_start() {
    let home = TempDir::new("openclaw-provider-stayed");
    let launcher = link_files::layout::Hidden::OpenclawPrograms
        .in_home(&home)
        .join("bin/openclaw");
    std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    link_test_kit::write_program(
        &launcher,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$HOME/argv.log\"\n\
         case \"$*\" in 'config unset models.providers.'*) [ ! -e \"$HOME/stuck\" ];; esac\n",
    )
    .unwrap();
    write(
        &home.join(".openclaw/openclaw.json"),
        &json!({"models": {"providers": {"ollama": {}}}}).to_string(),
    );
    write(&home.join("stuck"), "");
    let settings = json!({"files": home.join("files"), "model": {"provider": "anthropic"}});
    let unsets = || {
        let argv = std::fs::read_to_string(home.join("argv.log")).unwrap();
        argv.matches("config unset models.providers.ollama").count()
    };
    configure(&home, &settings);
    assert_eq!(unsets(), 1);
    std::fs::remove_file(home.join("stuck")).unwrap();
    configure(&home, &settings);
    assert_eq!(unsets(), 2, "it was never tried again");
    let argv = std::fs::read(home.join("argv.log")).unwrap();
    configure(&home, &settings);
    assert_eq!(std::fs::read(home.join("argv.log")).unwrap(), argv);
}
