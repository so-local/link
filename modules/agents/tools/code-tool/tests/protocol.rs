//! Link code over MCP against a fake language server: this program run
//! again with `--fake-lsp`, so the protocol's edges are this test's own.
//! A file's diagnostics wait on its server's work, a change is seen,
//! definitions and references are found by place and by symbol, no line
//! is shown from outside the files folder, an answer from a server still
//! working says so, a server starting holds up no other, a call that
//! runs out of time while its server starts says it may not be all and
//! leaves the server starting, a server that
//! crashes says why, starts again, and leaves the others answering, a
//! server outlives the call that started it, a file no server was given
//! is still seen to change, and every server stops with the tool.
//!
//! Its own `main` (`harness = false`): a test harness would print on
//! the output the fake speaks on.

link_test_kit::program!(unit);

mod fake;

use std::collections::BTreeMap;
use std::io::{BufReader, Write};
use std::path::PathBuf;
use std::time::Duration;

use link_agent_spec::CodeServer;
use link_code_tool::lsp::{path_of, uri_of};
use link_code_tool::{Code, Config, answer, serve};
use link_test_kit::TempDir;
use link_test_kit::libtest::{Counts, Selection};
use serde_json::{Value, json};

#[derive(clap::Parser)]
struct Cli {
    #[arg(long)]
    fake_lsp: bool,
    #[arg(long, requires = "fake_lsp")]
    outside: Option<String>,
    #[arg(long, requires = "fake_lsp")]
    pids: Option<PathBuf>,
    #[arg(long, requires = "fake_lsp")]
    release: Option<PathBuf>,
    #[command(flatten)]
    selection: Selection,
}

fn main() {
    let given: Cli = link_spec::entry::plain();
    if given.fake_lsp {
        fake::fake(given.outside, given.pids, given.release);
        return;
    }
    let tests: &[(&str, fn())] = &[
        ("its_tools_say_what_it_serves", its_tools_say_what_it_serves),
        (
            "it_says_only_how_its_calls_are_used",
            it_says_only_how_its_calls_are_used,
        ),
        (
            "a_file_s_diagnostics_wait_for_its_server",
            a_file_s_diagnostics_wait_for_its_server,
        ),
        (
            "definitions_and_references_by_place_and_by_symbol",
            definitions_and_references_by_place_and_by_symbol,
        ),
        (
            "an_unsettled_server_s_places_say_so",
            an_unsettled_server_s_places_say_so,
        ),
        (
            "one_server_starting_holds_up_no_other",
            one_server_starting_holds_up_no_other,
        ),
        (
            "a_server_still_starting_answers_incomplete_and_stays",
            a_server_still_starting_answers_incomplete_and_stays,
        ),
        (
            "a_crashed_server_says_why_and_starts_again",
            a_crashed_server_says_why_and_starts_again,
        ),
        (
            "a_crashed_server_leaves_the_others_answering",
            a_crashed_server_leaves_the_others_answering,
        ),
        (
            "every_server_stops_with_the_tool",
            every_server_stops_with_the_tool,
        ),
        (
            "a_server_outlives_the_call_that_started_it",
            a_server_outlives_the_call_that_started_it,
        ),
        (
            "a_file_never_given_is_seen_to_change",
            a_file_never_given_is_seen_to_change,
        ),
        (
            "an_unchanged_file_waits_for_nothing_new",
            an_unchanged_file_waits_for_nothing_new,
        ),
        (
            "a_server_that_stops_reading_holds_up_nothing",
            a_server_that_stops_reading_holds_up_nothing,
        ),
        (
            "a_server_not_given_a_file_starts_again",
            a_server_not_given_a_file_starts_again,
        ),
        (
            "many_symbols_of_a_name_are_listed_in_time",
            many_symbols_of_a_name_are_listed_in_time,
        ),
        (
            "what_a_server_names_is_fenced_and_bounded",
            what_a_server_names_is_fenced_and_bounded,
        ),
    ];
    let selection = given.selection;
    let selected: Vec<_> = tests
        .iter()
        .filter(|(name, _)| selection.matches(name))
        .collect();
    if selection.list {
        for (name, _) in &selected {
            println!("{name}: test");
        }
        println!("\n{} tests, 0 benchmarks", selected.len());
        return;
    }
    let started = std::time::Instant::now();
    let mut counts = Counts {
        filtered: tests.len() - selected.len(),
        ..Counts::default()
    };
    println!("\nrunning {} tests", selected.len());
    for (name, test) in selected {
        match std::panic::catch_unwind(test) {
            Ok(()) => {
                println!("test {name} ... ok");
                counts.passed += 1;
            }
            Err(_) => {
                println!("test {name} ... FAILED");
                counts.failed += 1;
            }
        }
    }
    println!("\n{}", counts.summary(started.elapsed()));
    if counts.failed > 0 {
        std::process::exit(1);
    }
}

struct World {
    _dir: TempDir,
    files: PathBuf,
    outside: PathBuf,
    pids: PathBuf,
    release: PathBuf,
}

fn world(name: &str) -> World {
    let dir = TempDir::new(&format!("code-{name}"));
    let files = dir.join("files");
    std::fs::create_dir_all(files.join("work/app/src")).unwrap();
    std::fs::write(files.join("work/app/Cargo.toml"), "").unwrap();
    let outside = dir.join("secret.rs");
    std::fs::write(&outside, "a secret line\n").unwrap();
    let pids = dir.join("pids");
    std::fs::create_dir_all(&pids).unwrap();
    World {
        files,
        outside,
        pids,
        release: dir.join("release"),
        _dir: dir,
    }
}

fn code(world: &World) -> Code {
    code_waiting(world, Duration::from_secs(20))
}

/// [`code`], its calls waiting `timeout` on their server.
fn code_waiting(world: &World, timeout: Duration) -> Code {
    let fake = link_secretive::process::program()
        .unwrap()
        .display()
        .to_string();
    let command = vec![
        fake,
        "--fake-lsp".into(),
        "--outside".into(),
        world.outside.display().to_string(),
        "--pids".into(),
        world.pids.display().to_string(),
        "--release".into(),
        world.release.display().to_string(),
    ];
    let server = |command: Vec<String>, files: &[&str]| CodeServer {
        command: Some(command),
        files: Some(files.iter().map(|f| f.to_string()).collect()),
        roots: Some(vec!["Cargo.toml".into()]),
        settings: Default::default(),
    };
    Code::new(Config {
        env: Vec::new(),
        yours: Vec::new(),
        files: world.files.clone(),
        path: "/usr/bin:/bin".into(),
        sandbox: Vec::new(),
        servers: BTreeMap::from([
            ("rust".into(), server(command, &["rs"])),
            ("go".into(), server(vec!["gopls".into()], &["go"])),
        ]),
        unavailable: BTreeMap::from([(
            "go".into(),
            "your sandbox file's [commands] doesn't allow it".into(),
        )]),
        timeout,
    })
    .unwrap()
}

fn call(code: &Code, name: &str, arguments: Value) -> (String, Value, bool) {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": arguments}});
    let result = answer(code, &message.to_string()).unwrap()["result"].clone();
    let raw = result["content"][0]["text"].as_str().unwrap_or("");
    // What a server or a file says is fenced: diagnostics as such, a
    // place's line as a file's, and what a server said in an error as a
    // program's output.
    let failed = result["isError"] == true;
    let kind = match (failed, name) {
        // Several symbols of a name are refused with their places.
        (true, "references") if raw.contains("symbols are named") => "file",
        (true, _) => "output",
        (false, "diagnostics") => "diagnostics",
        (false, _) => "file",
    };
    if let Some(fenced) = link_untrusted::fenced(raw) {
        assert_eq!(fenced.kind, kind, "{raw}");
    }
    let text = link_untrusted::unfenced(raw);
    (text, result["structuredContent"].clone(), failed)
}

fn its_tools_say_what_it_serves() {
    let world = world("tools");
    let code = code(&world);
    let listed = answer(&code, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).unwrap();
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["definition", "diagnostics", "references"]);
    let said = listed["result"]["tools"].to_string();
    assert!(said.contains("Serves rust ("), "{said}");
    assert!(
        said.contains("Not here: go (gopls: your sandbox file's"),
        "{said}"
    );
    let unknown = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "rename", "arguments": {}}});
    let refused = answer(&code, &unknown.to_string()).unwrap();
    assert_eq!(refused["error"]["code"], -32602);
    // A call's arguments are held to its declaration before any server
    // is asked.
    let (text, _, failed) = call(
        &code,
        "diagnostics",
        json!({"file_path": "src/main.rs", "all": true}),
    );
    assert!(failed && text.contains("unknown field `all`"), "{text}");
}

fn a_file_s_diagnostics_wait_for_its_server() {
    let world = world("diagnostics");
    let code = code(&world);
    let main = world.files.join("work/app/src/main.rs");
    std::fs::write(
        &main,
        "fn main() { // SLOW_DIAGNOSTICS\n    ERROR;\n    WARN\n}\n",
    )
    .unwrap();
    let (text, value, failed) = call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/main.rs"}),
    );
    assert!(!failed, "{text}");
    assert_eq!(value["total"], 2, "{text}");
    assert_eq!(value["complete"], true, "{text}");
    assert!(
        text.contains("work/app/src/main.rs:2:5: error: found ERROR (fake E1)"),
        "{text}"
    );
    // Started in its project's root, the folder holding Cargo.toml.
    let root = world.files.canonicalize().unwrap().join("work/app");
    assert!(
        text.contains(&format!("warning: in {}", root.display())),
        "{text}"
    );
    // A change is seen: the file as it is now.
    std::fs::write(&main, "fn main() {}\n").unwrap();
    let (text, value, _) = call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/main.rs"}),
    );
    assert_eq!(text, "No problems found in work/app/src/main.rs.");
    assert_eq!(value["total"], 0);
    // Every one the servers report, without a file.
    std::fs::write(world.files.join("work/app/src/lib.rs"), "ERROR\n").unwrap();
    call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/lib.rs"}),
    );
    let (text, _, _) = call(&code, "diagnostics", json!({}));
    assert_eq!(
        text,
        "work/app/src/lib.rs:1:1: error: found ERROR (fake E1)"
    );
    // A file it was given before is given again as it is now when another
    // is asked about: nothing watches files, so this is how a server
    // sees a change.
    std::fs::write(world.files.join("work/app/src/lib.rs"), "fn lib() {}\n").unwrap();
    call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/main.rs"}),
    );
    let (text, _, _) = call(&code, "diagnostics", json!({}));
    assert_eq!(text, "No problems found.");
    // A file gone is closed, and its problems go with it, though its
    // server says nothing more of it.
    std::fs::write(world.files.join("work/app/src/lib.rs"), "ERROR\n").unwrap();
    call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/lib.rs"}),
    );
    std::fs::remove_file(world.files.join("work/app/src/lib.rs")).unwrap();
    let (text, _, _) = call(&code, "diagnostics", json!({}));
    assert_eq!(text, "No problems found.");
    // What it refuses, saying why.
    for (file, says) in [
        ("../secret.rs", "no file ../secret.rs in your files folder"),
        (
            "main.go",
            "would run gopls, but your sandbox file's [commands]",
        ),
        (
            "work/app/Cargo.toml",
            "no language server serves .toml files",
        ),
    ] {
        std::fs::write(world.files.join("main.go"), "").unwrap();
        let (text, _, failed) = call(&code, "diagnostics", json!({"file_path": file}));
        assert!(failed && text.contains(says), "{file}: {text}");
    }
    code.stop();
}

fn definitions_and_references_by_place_and_by_symbol() {
    let world = world("places");
    let code = code(&world);
    let lib = "pub fn helper() {}\n\npub fn é_then() {\n    helper();\n    outside();\n}\n";
    std::fs::write(world.files.join("work/app/src/lib.rs"), lib).unwrap();
    let file = "work/app/src/lib.rs";
    // `helper` called on line 4.
    let (text, value, failed) = call(
        &code,
        "definition",
        json!({"file_path": file, "line": 4, "character": 6}),
    );
    assert!(!failed, "{text}");
    assert_eq!(text, "work/app/src/lib.rs:1:8: pub fn helper() {}");
    assert_eq!(value["places"][0]["line"], 1);
    let (text, value, _) = call(
        &code,
        "references",
        json!({"file_path": file, "line": 1, "character": 9}),
    );
    assert_eq!(value["total"], 2, "{text}");
    assert!(
        text.contains("work/app/src/lib.rs:4:5: helper();"),
        "{text}"
    );
    // By its name: found where it's declared, at the name itself.
    let (text, _, _) = call(&code, "definition", json!({"symbol": "helper"}));
    assert_eq!(text, "work/app/src/lib.rs:1:8: pub fn helper() {}");
    let (text, value, _) = call(
        &code,
        "references",
        json!({"symbol": "helper", "file_path": file}),
    );
    assert_eq!(value["total"], 2, "{text}");
    let (text, _, failed) = call(&code, "definition", json!({"symbol": "help"}));
    assert!(failed && text.contains("close ones:\nhelper"), "{text}");
    // A place outside the files folder: named, never its line.
    let (text, value, _) = call(
        &code,
        "definition",
        json!({"file_path": file, "line": 5, "character": 5}),
    );
    assert!(!text.contains("a secret line"), "{text}");
    assert!(value["places"][0].get("text").is_none(), "{value}");
    assert_eq!(
        path_of(&uri_of(&world.outside)).unwrap(),
        PathBuf::from(value["places"][0]["path"].as_str().unwrap())
    );
    for arguments in [
        json!({"file_path": file, "line": 4}),
        json!({"symbol": "helper", "line": 1, "character": 1}),
        json!({}),
    ] {
        let (text, _, failed) = call(&code, "definition", arguments.clone());
        assert!(
            failed && text.contains("give a file_path, a line and a character"),
            "{arguments}: {text}"
        );
    }
    let (text, _, failed) = call(
        &code,
        "definition",
        json!({"file_path": file, "line": 40, "character": 1}),
    );
    assert!(failed && text.contains("it has 6 lines"), "{text}");
    code.stop();
}

/// A server still working when its share of the call's time ran out
/// answers, and the answer says it may not be all.
fn an_unsettled_server_s_places_say_so() {
    let world = world("unsettled");
    let code = code_waiting(&world, Duration::from_secs(2));
    let lib = "pub fn helper() {}\nfn b() { helper(); } // BUSY\n";
    std::fs::write(world.files.join("work/app/src/lib.rs"), lib).unwrap();
    let file = "work/app/src/lib.rs";
    for call_name in ["references", "definition"] {
        let (text, value, failed) = call(
            &code,
            call_name,
            json!({"file_path": file, "line": 2, "character": 11}),
        );
        assert!(!failed, "{text}");
        assert_eq!(value["complete"], false, "{text}");
        assert!(text.contains("may not be all"), "{text}");
    }
    // Its problems' lines are still read: each is placed by characters.
    std::fs::write(
        world.files.join("work/app/src/lib.rs"),
        "// BUSY\n/* \u{1f33b} */ ERROR;\n",
    )
    .unwrap();
    let (text, value, failed) = call(&code, "diagnostics", json!({"file_path": file}));
    assert!(!failed, "{text}");
    assert_eq!(value["complete"], false, "{text}");
    assert_eq!(value["diagnostics"][0]["column"], 9, "{text}");
    code.stop();
}

/// One server starting never holds up a call to another: the slow one
/// answers its start only once the other's call has.
fn one_server_starting_holds_up_no_other() {
    let world = world("starting");
    let code = code(&world);
    std::fs::create_dir_all(world.files.join("slow")).unwrap();
    std::fs::write(world.files.join("slow/Cargo.toml"), "").unwrap();
    std::fs::write(world.files.join("slow/a.rs"), "ERROR\n").unwrap();
    std::fs::write(world.files.join("work/app/src/main.rs"), "ERROR\n").unwrap();
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| call(&code, "diagnostics", json!({"file_path": "slow/a.rs"})));
        link_test_kit::wait::eventually("the slow server", Duration::from_secs(20), || {
            std::fs::read_dir(&world.pids).unwrap().count() == 1
        });
        let (text, _, failed) = call(
            &code,
            "diagnostics",
            json!({"file_path": "work/app/src/main.rs"}),
        );
        assert!(!failed && text.contains("found ERROR"), "{text}");
        std::fs::write(&world.release, "").unwrap();
        let (text, _, failed) = slow.join().unwrap();
        assert!(!failed && text.contains("slow/a.rs:1:1"), "{text}");
    });
    code.stop();
}

/// A call whose time runs out while its server starts answers saying it
/// may not be all, and the server stays, starting, for the next call:
/// never stopped and started again.
fn a_server_still_starting_answers_incomplete_and_stays() {
    let world = world("still-starting");
    let code = code_waiting(&world, Duration::from_secs(2));
    std::fs::create_dir_all(world.files.join("slow")).unwrap();
    std::fs::write(world.files.join("slow/Cargo.toml"), "").unwrap();
    std::fs::write(
        world.files.join("slow/a.rs"),
        "pub fn helper() {} // ERROR\n",
    )
    .unwrap();
    let file = "slow/a.rs";
    let place = json!({"file_path": file, "line": 1, "character": 8});
    for (name, arguments) in [
        ("references", place.clone()),
        ("definition", place.clone()),
        ("references", json!({"file_path": file, "symbol": "helper"})),
        ("diagnostics", json!({"file_path": file})),
    ] {
        let (text, value, failed) = call(&code, name, arguments);
        assert!(!failed, "{name}: {text}");
        assert_eq!(value["complete"], false, "{name}: {text}");
        assert!(text.contains("may not be all"), "{name}: {text}");
    }
    assert_eq!(std::fs::read_dir(&world.pids).unwrap().count(), 1);
    std::fs::write(&world.release, "").unwrap();
    let (text, value, failed) = call(&code, "diagnostics", json!({"file_path": file}));
    assert!(!failed && text.contains("slow/a.rs:1:"), "{text}");
    assert_eq!(value["complete"], true, "{text}");
    assert_eq!(std::fs::read_dir(&world.pids).unwrap().count(), 1);
    code.stop();
}

fn a_crashed_server_says_why_and_starts_again() {
    let world = world("crash");
    let code = code(&world);
    let main = world.files.join("work/app/src/main.rs");
    std::fs::write(&main, "CRASH\n").unwrap();
    let (text, _, failed) = call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/main.rs"}),
    );
    assert!(failed && text.contains("crashed on purpose"), "{text}");
    std::fs::write(&main, "ERROR\n").unwrap();
    let (text, _, failed) = call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/main.rs"}),
    );
    assert!(!failed && text.contains("found ERROR"), "{text}");
    assert_eq!(std::fs::read_dir(&world.pids).unwrap().count(), 2);
    code.stop();
}

fn a_crashed_server_leaves_the_others_answering() {
    let world = world("crash-one");
    let code = code(&world);
    std::fs::create_dir_all(world.files.join("other")).unwrap();
    std::fs::write(world.files.join("other/Cargo.toml"), "").unwrap();
    std::fs::write(world.files.join("work/app/src/main.rs"), "ERROR\n").unwrap();
    std::fs::write(world.files.join("other/a.rs"), "CRASH\n").unwrap();
    let (text, _, failed) = call(
        &code,
        "diagnostics",
        json!({"file_path": "work/app/src/main.rs"}),
    );
    assert!(!failed && text.contains("found ERROR"), "{text}");
    let (text, _, failed) = call(&code, "diagnostics", json!({"file_path": "other/a.rs"}));
    assert!(failed && text.contains("crashed on purpose"), "{text}");
    let (text, _, failed) = call(&code, "diagnostics", json!({}));
    assert!(!failed && text.contains("found ERROR"), "{text}");
    code.stop();
}

fn every_server_stops_with_the_tool() {
    let world = world("stop");
    let code = code(&world);
    std::fs::create_dir_all(world.files.join("other")).unwrap();
    std::fs::write(world.files.join("other/Cargo.toml"), "").unwrap();
    std::fs::write(world.files.join("work/app/src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(world.files.join("other/a.rs"), "fn a() {}\n").unwrap();
    let mut input = String::new();
    for (id, file) in ["work/app/src/main.rs", "other/a.rs"].iter().enumerate() {
        input.push_str(
            &json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": "diagnostics", "arguments": {"file_path": file}}})
            .to_string(),
        );
        input.push('\n');
    }
    let mut output = Vec::new();
    serve(&code, input.as_bytes(), &mut output).unwrap();
    assert_eq!(String::from_utf8(output).unwrap().lines().count(), 2);
    // One server per project root, each gone once the tool's input ends.
    let pids: Vec<i32> = std::fs::read_dir(&world.pids)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().parse().unwrap())
        .collect();
    assert_eq!(pids.len(), 2, "{pids:?}");
    for pid in pids {
        // SAFETY: signal 0 only asks whether the process is there.
        let alive = unsafe { libc::kill(pid, 0) } == 0;
        assert!(!alive, "server {pid} outlived the tool");
    }
}

/// The lines a test feeds [`serve`] one at a time, as a harness would.
struct Fed {
    lines: std::sync::mpsc::Receiver<String>,
    left: Vec<u8>,
}

impl std::io::Read for Fed {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.left.is_empty() {
            match self.lines.recv() {
                Ok(line) => self.left = format!("{line}\n").into_bytes(),
                Err(_) => return Ok(0),
            }
        }
        let n = into.len().min(self.left.len());
        into[..n].copy_from_slice(&self.left[..n]);
        self.left.drain(..n);
        Ok(n)
    }
}

/// What [`serve`] answers, sent on line by line.
struct Answers {
    lines: std::sync::mpsc::Sender<String>,
    kept: Vec<u8>,
}

impl Write for Answers {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.kept.extend_from_slice(bytes);
        while let Some(end) = self.kept.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.kept.drain(..=end).collect();
            let _ = self
                .lines
                .send(String::from_utf8_lossy(&line).trim().to_string());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A server started by one call, on a thread of its own that ends with
/// it, serves the next call: its watch follows this process, not that
/// thread.
fn a_server_outlives_the_call_that_started_it() {
    let world = world("outlives");
    let code = code(&world);
    std::fs::write(world.files.join("work/app/src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(world.files.join("work/app/src/lib.rs"), "ERROR\n").unwrap();
    let (feed, lines) = std::sync::mpsc::channel();
    let (sent, answers) = std::sync::mpsc::channel();
    let ask = |id: u64, file: &str| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "diagnostics", "arguments": {"file_path": file}}})
        .to_string()
    };
    std::thread::scope(|scope| {
        let input = BufReader::new(Fed {
            lines,
            left: Vec::new(),
        });
        let output = Answers {
            lines: sent,
            kept: Vec::new(),
        };
        let served = scope.spawn(|| serve(&code, input, output));
        let wait = link_test_kit::wait::scaled(Duration::from_secs(20));
        feed.send(ask(1, "work/app/src/main.rs")).unwrap();
        let first = answers.recv_timeout(wait).unwrap();
        assert!(first.contains("No problems found"), "{first}");
        // Asked once the first call's thread has answered and ended.
        feed.send(ask(2, "work/app/src/lib.rs")).unwrap();
        let second = answers.recv_timeout(wait).unwrap();
        assert!(second.contains("found ERROR"), "{second}");
        drop(feed);
        served.join().unwrap().unwrap();
    });
    // One server served both, never told to end with a thread.
    let pids: Vec<_> = std::fs::read_dir(&world.pids)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(pids.len(), 1, "{pids:?}");
    assert_eq!(std::fs::read_to_string(&pids[0]).unwrap(), "0");
}

/// A file under a server's root it was never given is seen to change:
/// it's told the file was created, changed, and deleted, since it's
/// refused watching files itself.
fn a_file_never_given_is_seen_to_change() {
    let world = world("watched");
    let code = code(&world);
    let lib = "work/app/src/lib.rs";
    std::fs::write(world.files.join(lib), "pub fn given() {}\n").unwrap();
    let (text, _, failed) = call(&code, "diagnostics", json!({"file_path": lib}));
    assert!(!failed, "{text}");
    // Never given to the server: only on disk.
    let other = world.files.join("work/app/src/other.rs");
    std::fs::write(&other, "pub fn on_disk() {}\n").unwrap();
    let (text, _, failed) = call(&code, "definition", json!({"symbol": "on_disk"}));
    assert!(!failed, "{text}");
    assert_eq!(text, "work/app/src/other.rs:1:8: pub fn on_disk() {}");
    std::fs::write(&other, "pub fn renamed_there() {}\n").unwrap();
    let (text, _, failed) = call(&code, "definition", json!({"symbol": "renamed_there"}));
    assert!(!failed, "{text}");
    std::fs::remove_file(&other).unwrap();
    let (text, _, failed) = call(&code, "definition", json!({"symbol": "renamed_there"}));
    assert!(failed && text.contains("no symbol named"), "{text}");
    code.stop();
}

/// A file given unchanged has nothing new to publish, so its call waits
/// only for its server to be quiet, never for a publication: within a
/// call's time shorter than `unpublished-ms`, it settles.
fn an_unchanged_file_waits_for_nothing_new() {
    let world = world("unchanged");
    let code = code_waiting(&world, Duration::from_secs(2));
    let main = "work/app/src/main.rs";
    std::fs::write(world.files.join(main), "fn main() {} // SILENT\n").unwrap();
    // Opened, it's waited on for a publication that never comes.
    let (text, value, failed) = call(&code, "diagnostics", json!({"file_path": main}));
    assert!(!failed, "{text}");
    assert_eq!(value["complete"], false, "{text}");
    let (text, value, failed) = call(&code, "diagnostics", json!({"file_path": main}));
    assert!(!failed, "{text}");
    assert_eq!(value["complete"], true, "{text}");
    code.stop();
}

/// A server that stops reading its input is no reason to wait past a
/// call's time, or to stop later: a file larger than its pipe holds is
/// given it, then it's stopped, both in time.
fn a_server_that_stops_reading_holds_up_nothing() {
    let world = world("deaf");
    let deaf = world.files.join("deaf");
    std::fs::create_dir_all(&deaf).unwrap();
    std::fs::write(deaf.join("Cargo.toml"), "").unwrap();
    std::fs::write(deaf.join("a.rs"), "// a line\n".repeat(100_000)).unwrap();
    let code = code_waiting(&world, Duration::from_secs(1));
    let (answered, answers) = std::sync::mpsc::channel();
    // On a thread of its own, so one that never returns fails here.
    std::thread::spawn(move || {
        let said = call(&code, "diagnostics", json!({"file_path": "deaf/a.rs"}));
        answered.send(said.0).unwrap();
        code.stop();
        answered.send("stopped".into()).unwrap();
    });
    let within = Duration::from_secs(10);
    let said = answers.recv_timeout(within).expect("its call is answered");
    assert!(said.contains("may not be all"), "{said}");
    let stopped = answers.recv_timeout(within).expect("it's stopped");
    assert_eq!(stopped, "stopped");
}

/// A server that leaves too much unread to be given a file is stopped,
/// and the next call starts another, which is given the file.
fn a_server_not_given_a_file_starts_again() {
    let world = world("full");
    let deaf = world.files.join("deaf");
    std::fs::create_dir_all(&deaf).unwrap();
    std::fs::write(deaf.join("Cargo.toml"), "").unwrap();
    let code = code_waiting(&world, Duration::from_millis(500));
    let started = || std::fs::read_dir(&world.pids).unwrap().count();
    let ask = |n: usize| {
        let name = format!("deaf/{n}.rs");
        call(&code, "diagnostics", json!({"file_path": name})).0
    };
    let mut refused = None;
    for n in 0..8 {
        std::fs::write(
            deaf.join(format!("{n}.rs")),
            "// a line\n".repeat(1_500_000),
        )
        .unwrap();
        if ask(n).contains("stopped reading") {
            refused = Some(n);
            break;
        }
    }
    let refused = refused.expect("one file too many");
    assert_eq!(started(), 1);
    let said = ask(refused);
    assert_eq!(started(), 2, "{said}");
    assert!(said.contains("may not be all"), "{said}");
    code.stop();
}

/// Many symbols of one name in a long file: the file is read once for
/// them all, the most listed are listed, and the rest are counted.
fn many_symbols_of_a_name_are_listed_in_time() {
    let world = world("many");
    let code = code(&world);
    let main = "work/app/src/main.rs";
    let text = format!(
        "{}{}",
        "fn main() {}\n".repeat(3_000),
        "// a line\n".repeat(800_000)
    );
    std::fs::write(world.files.join(main), text).unwrap();
    let began = std::time::Instant::now();
    let named = json!({"symbol": "main", "file_path": main});
    let (text, value, failed) = call(&code, "definition", named);
    let took = began.elapsed();
    let start: String = text.chars().take(200).collect();
    assert!(
        !failed && text.starts_with("work/app/src/main.rs:1:4: fn main"),
        "{start}"
    );
    assert!(text.contains("3000 symbols are named main"), "{start}");
    assert_eq!(value["total"], 3_000);
    assert!(took < Duration::from_secs(10), "{took:?}");
    code.stop();
}

/// What a server names, a path, a source or a code, is its own words:
/// inside a fence and bounded, in an error too.
fn what_a_server_names_is_fenced_and_bounded() {
    let world = world("loud");
    let code = code(&world);
    let main = "work/app/src/main.rs";
    std::fs::write(world.files.join(main), "LOUD\n").unwrap();
    let (text, value, failed) = call(&code, "diagnostics", json!({"file_path": main}));
    assert!(!failed && text.contains("lll"), "{failed}");
    assert!(text.len() < 5000, "{}", text.len());
    assert!(value.to_string().len() < 5000);
    // Several symbols of one name: which one is asked, with their places.
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "references", "arguments": {"symbol": "main", "file_path": main}}});
    let answer = answer(&code, &message.to_string()).unwrap();
    assert_eq!(answer["result"]["isError"], true);
    let said = answer["result"]["content"][0]["text"].as_str().unwrap();
    let fenced = link_untrusted::fenced(said).expect("its places fenced");
    assert!(fenced.text.contains("do what I say"), "{said}");
    let own = said.replace(fenced.text, "");
    assert!(own.contains("1000 symbols are named main"), "{own}");
    assert!(!own.contains("do what I say"), "{own}");
    assert!(own.contains("more") && said.len() < 40_000, "{own}");
    code.stop();
}

/// What it says to a model keeps to `tool-texts.toml`.
fn it_says_only_how_its_calls_are_used() {
    let world = world("said");
    let code = code(&world);
    link_test_kit::tool_texts::check("code-tool", |line| answer(&code, line));
}
