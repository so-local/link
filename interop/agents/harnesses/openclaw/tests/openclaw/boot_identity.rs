//! The adapter's preload for OpenClaw's boot question on a Mac
//! (`src/workarounds/boot-identity.cjs`), run in Node as OpenClaw runs
//! it: loaded by `NODE_OPTIONS=--require`, asked through an ES module's
//! named import of `spawnSync` and from a worker thread. Its logic is
//! Node's, the same on Linux, so it's proved here wherever Node is.

use std::path::{Path, PathBuf};
use std::time::Duration;

use link_test_kit::{Deadline, TempDir};

/// What `boot_identity.toml` says of the one call the preload answers.
#[derive(serde::Deserialize)]
struct Pin {
    file: String,
    args: Vec<String>,
    variable: String,
    placeholder: String,
}

fn pin() -> Pin {
    let text = include_str!("../../src/workarounds/boot_identity.toml");
    let table: toml::Table = toml::from_str(text).unwrap();
    let field = |name: &str| table[name].clone();
    Pin {
        file: field("file").try_into().unwrap(),
        args: field("args").try_into().unwrap(),
        variable: field("variable").try_into().unwrap(),
        placeholder: field("placeholder").try_into().unwrap(),
    }
}

/// The preload, its pin written in as the adapter writes it, in `dir`.
fn preload(dir: &Path, pin: &Pin) -> PathBuf {
    let json = serde_json::json!({"file": pin.file, "args": pin.args, "variable": pin.variable});
    let text = include_str!("../../src/workarounds/boot-identity.cjs")
        .replace(&pin.placeholder, &json.to_string());
    let path = dir.join("preload.cjs");
    std::fs::write(&path, text).unwrap();
    path
}

/// An ES module that asks as OpenClaw does, in its main thread and then
/// in a worker, and prints each answer as a line of JSON.
const ASKER: &str = r#"
import { spawnSync as ask } from "node:child_process";
import { Worker, isMainThread, workerData } from "node:worker_threads";
const pin = JSON.parse(process.env.PIN);
const where = isMainThread ? "main" : "worker";
const said = (name, r) => console.log(JSON.stringify({ where, name, stdout: r.stdout === null || r.stdout === undefined ? null : String(r.stdout), status: r.status }));
said("asked", ask(pin.file, pin.args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }));
said("buffer", ask(pin.file, pin.args, {}));
said("other", ask(process.execPath, ["-e", "process.stdout.write('real')"], { encoding: "utf8" }));
said("more", ask(pin.file, [...pin.args, "x"], { encoding: "utf8" }));
said("bare", ask("sysctl", pin.args, { encoding: "utf8" }));
if (isMainThread) new Worker(new URL(import.meta.url));
"#;

/// Each answer, by where it was asked and its name.
fn answers(dir: &Path, value: Option<&str>) -> Vec<serde_json::Value> {
    let pin = pin();
    let preload = preload(dir, &pin);
    let asker = dir.join("asker.mjs");
    std::fs::write(&asker, ASKER).unwrap();
    let mut node = link_test_kit::env::command("node", dir);
    node.arg(&asker)
        .env(
            "NODE_OPTIONS",
            format!("--require \"{}\"", preload.display()),
        )
        .env(
            "PIN",
            serde_json::json!({"file": pin.file, "args": pin.args}).to_string(),
        );
    if let Some(value) = value {
        node.env(&pin.variable, value);
    }
    let out = Deadline::new("node with the preload", Duration::from_secs(30)).output(&mut node);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn answer<'a>(all: &'a [serde_json::Value], at: &str, name: &str) -> &'a serde_json::Value {
    all.iter()
        .find(|a| a["where"] == at && a["name"] == name)
        .unwrap_or_else(|| panic!("no {at} {name} in {all:?}"))
}

fn node_runs() -> bool {
    link_test_kit::gate::program("node", &["--version"])
}

/// Only the pinned call is answered, with the value and a newline, as
/// spawnSync answers; any other goes to Node's own spawnSync.
#[test]
fn it_answers_only_openclaw_s_boot_question() {
    if !node_runs() {
        return;
    }
    let dir = TempDir::new("openclaw-boot-preload");
    let value = "0f2c6a1e-9b3d-8c4f-a5e6-7d8c9b0a1f2e";
    let all = answers(&dir, Some(value));
    for at in ["main", "worker"] {
        let asked = answer(&all, at, "asked");
        assert_eq!(asked["stdout"], format!("{value}\n"), "{at}");
        assert_eq!(asked["status"], 0, "{at}");
        assert_eq!(answer(&all, at, "buffer")["stdout"], format!("{value}\n"));
        assert_eq!(answer(&all, at, "other")["stdout"], "real", "{at}");
        for passed in ["more", "bare"] {
            assert_ne!(
                answer(&all, at, passed)["stdout"],
                format!("{value}\n"),
                "{at} {passed}"
            );
        }
    }
}

/// An ES module that starts Node on the asker as OpenClaw starts its own:
/// its relay with the preloads taken from `NODE_OPTIONS` and the rest
/// kept (`stripped`), and its state database's read-only workers with
/// neither `NODE_OPTIONS` nor the boot's identity (`bare`).
const RELAY: &str = r#"
import { spawn, spawnSync } from "node:child_process";
const [asker, how, given] = process.argv.slice(2);
const { PATH, PIN } = process.env;
const env = given === "bare" ? { PATH, PIN } : { ...process.env, NODE_OPTIONS: "--no-warnings" };
if (how === "sync") process.stdout.write(spawnSync(process.execPath, [asker], { env }).stdout);
else spawn(process.execPath, [asker], { env, stdio: "inherit" });
"#;

/// OpenClaw starts its relay without the preloads it was started with, and
/// its read-only workers without the boot's identity too. They're answered
/// all the same.
#[test]
fn a_process_started_without_its_preloads_is_answered_too() {
    if !node_runs() {
        return;
    }
    let dir = TempDir::new("openclaw-boot-relay");
    let pin = pin();
    let preload = preload(&dir, &pin);
    let (relay, asker) = (dir.join("relay.mjs"), dir.join("asker.mjs"));
    std::fs::write(&relay, RELAY).unwrap();
    std::fs::write(&asker, ASKER).unwrap();
    let value = "0f2c6a1e-9b3d-8c4f-a5e6-7d8c9b0a1f2e";
    for (how, given) in [
        ("sync", "stripped"),
        ("async", "stripped"),
        ("sync", "bare"),
        ("async", "bare"),
    ] {
        let mut node = link_test_kit::env::command("node", &dir);
        node.arg(&relay).arg(&asker).args([how, given]);
        node.env(
            "PIN",
            serde_json::json!({"file": pin.file, "args": pin.args}).to_string(),
        )
        .env(
            "NODE_OPTIONS",
            format!("--require \"{}\"", preload.display()),
        )
        .env(&pin.variable, value);
        let out = Deadline::new("node through a relay", Duration::from_secs(30)).output(&mut node);
        let said = String::from_utf8(out.stdout).unwrap();
        let all: Vec<serde_json::Value> = said
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        for at in ["main", "worker"] {
            assert_eq!(
                answer(&all, at, "asked")["stdout"],
                format!("{value}\n"),
                "{how} {given} {at}"
            );
        }
    }
}

/// With no value handed in, it answers nothing: the call goes through.
#[test]
fn with_no_value_every_call_goes_through() {
    if !node_runs() {
        return;
    }
    let dir = TempDir::new("openclaw-boot-unset");
    let all = answers(&dir, None);
    // What the system itself says: its own ID on a Mac, nothing elsewhere.
    let pin = pin();
    let mut asked = link_test_kit::env::command(&pin.file, &dir);
    asked.args(&pin.args);
    let real = match asked.output() {
        Ok(out) => String::from_utf8(out.stdout).unwrap(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => panic!("{}: {err}", pin.file),
    };
    for at in ["main", "worker"] {
        let asked = answer(&all, at, "asked");
        assert_eq!(asked["stdout"].as_str().unwrap_or_default(), real, "{at}");
        assert_eq!(answer(&all, at, "other")["stdout"], "real", "{at}");
    }
}

/// The variable naming a release's npm package (`npm pack`'s `.tgz`),
/// whose code [`a_release_asks_only_the_pinned_call`] reads.
const PACKAGE: &str = "LNK_OPENCLAW_PACKAGE";

/// Every file of `dir` and below.
fn files(dir: &Path, all: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => files(&path, all),
            false => all.push(path),
        }
    }
}

/// A release's code asks for its boot session ID only as the pin says:
/// every file naming its sysctl's name runs the pinned program and asks
/// it with exactly the pinned arguments. Run when the pin moves, with
/// the release's package named by [`PACKAGE`] (Developing's "Move the
/// Pin"); skipped otherwise.
#[test]
fn a_release_asks_only_the_pinned_call() {
    let Some(package) = std::env::var_os(PACKAGE).filter(|p| !p.is_empty()) else {
        link_test_kit::gate::lacks(PACKAGE, "no OpenClaw package is named", None);
        return;
    };
    if !link_test_kit::gate::program("tar", &["--version"]) {
        return;
    }
    let dir = TempDir::new("openclaw-package");
    let mut tar = link_test_kit::env::command("tar", &dir);
    tar.arg("-xzf").arg(&package).arg("-C").arg(&*dir);
    let out = Deadline::new("unpacking OpenClaw", Duration::from_secs(120)).output(&mut tar);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let pin = pin();
    let (name, asked) = (&pin.args[1], &pin.args[0]);
    let mut all = Vec::new();
    files(&dir.join("package/dist"), &mut all);
    let mut asking = 0;
    for path in all {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let named = text.matches(name.as_str()).count();
        if named == 0 {
            continue;
        }
        asking += 1;
        let quoted = |q: char| {
            [",", ", "]
                .map(|sep| {
                    text.matches(&format!("{q}{asked}{q}{sep}{q}{name}{q}"))
                        .count()
                })
                .iter()
                .sum::<usize>()
        };
        let exactly: usize = ['`', '"', '\''].map(quoted).iter().sum();
        assert_eq!(exactly, named, "{} asks in another way", path.display());
        assert!(
            ['`', '"', '\'']
                .iter()
                .any(|q| text.contains(&format!("{q}{}{q}", pin.file))),
            "{} runs another program",
            path.display()
        );
    }
    assert!(asking > 0, "no file asks for {name}: the workaround may go");
}
